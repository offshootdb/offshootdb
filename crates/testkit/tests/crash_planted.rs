//! Crash suite "planted": up to 3 tasks add to and compact one store, the power is cut after a
//! random number of disk calls, and what a reopen finds is compared with what the tasks were told.
//!
//! `cargo xtask sim planted --seeds 2000` runs it longer.

// Tests are exempt from the ban of contracts A3: they read the environment.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

mod planted;

use base::Error;
use env::{DbPath, Env, Faults, OpenOpts, Sim, Step, TaskHandle, task_fn};
use planted::store::{Bug, CounterStore, encode, header};
use planted::{budget, caught, clean};
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;
use std::sync::{Arc, Mutex};
use testkit::{TestRng, for_each_sim};

const SEEDS: u64 = 200;

/// What the tasks were told.
#[derive(Default)]
struct Told {
    /// The sum of the acknowledged adds of each counter.
    acked: BTreeMap<String, i64>,
    /// Adds that returned an error, the one in flight at the power cut among them. Each may be
    /// there or not.
    unsure: Vec<(String, i64)>,
}

/// The simulators of one seed. Their traces are printed with `TEST_TRACE=1`, and when the correct
/// store fails.
struct Worlds {
    all: Vec<Sim>,
    correct: bool,
}

impl Worlds {
    fn last(&self) -> &Sim {
        self.all.last().expect("there is a first world")
    }

    fn crash(&mut self) {
        let next = self.last().crash();
        self.all.push(next);
    }
}

impl Drop for Worlds {
    fn drop(&mut self) {
        let asked = std::env::var("TEST_TRACE").is_ok_and(|value| value == "1");
        if asked || (self.correct && std::thread::panicking()) {
            for (number, world) in self.all.iter().enumerate() {
                eprintln!("trace of world {number}:\n{}", world.trace());
            }
        }
    }
}

/// Short names, and long ones: only a record that lies across two sectors can be torn.
fn name(rng: &mut TestRng) -> String {
    if rng.chance(0.5) {
        (*rng.pick(&["a", "b", "c"])).to_owned()
    } else {
        format!("{:0>700}", rng.below(4))
    }
}

/// Small and large, up and down, so that half a number is not another likely one.
fn value(rng: &mut TestRng) -> i64 {
    rng.below(2_000_000_001) as i64 - 1_000_000_000
}

/// An error a correct store may give here: the power is gone, or a sync has failed.
fn expected(error: &Error) {
    let fine = matches!(
        error,
        Error::ShuttingDown | Error::SyncFailed { .. } | Error::ReadOnly { .. }
    );
    assert!(fine, "an unexpected error: {error}");
}

/// Opens the store and lets up to 3 tasks add and compact until they are done or the power is cut.
fn work(sim: &Sim, bug: Bug, rng: &mut TestRng) -> Told {
    // The cut may also fall into the first open.
    sim.cut_power_after(rng.range(1, 200));
    let env = sim.env();
    let store = match CounterStore::open(&env, &budget(), bug) {
        Ok(store) => Arc::new(store),
        Err(error) => {
            expected(&error);
            return Told::default();
        }
    };
    let told = Arc::new(Mutex::new(Told::default()));
    let tasks: Vec<TaskHandle> = (0..rng.range(1, 4))
        .map(|_| {
            let (store, told) = (store.clone(), told.clone());
            let mut rng = TestRng::new(rng.next_u64());
            let mut left = rng.range(1, 30);
            env.tasks.spawn(task_fn("adder", move || {
                if left == 0 {
                    return Ok(Step::Done);
                }
                left -= 1;
                if rng.chance(0.1) {
                    return Ok(match store.compact() {
                        Ok(()) => Step::Worked,
                        Err(error) => {
                            expected(&error);
                            Step::Done
                        }
                    });
                }
                let (name, by) = (name(&mut rng), value(&mut rng));
                let added = store.add(&name, by);
                let mut told = told.lock().unwrap();
                Ok(match added {
                    Ok(_) => {
                        *told.acked.entry(name).or_default() += by;
                        Step::Worked
                    }
                    // The task stops, so that at most one add of each is in doubt.
                    Err(error) => {
                        expected(&error);
                        told.unsure.push((name, by));
                        Step::Done
                    }
                })
            }))
        })
        .collect();
    sim.run(u64::MAX).expect("no task panics");
    drop(tasks);
    std::mem::take(&mut *told.lock().unwrap())
}

/// Opens the store in the last world. With sync errors that may fail: then the machine crashes
/// again.
fn reopen(worlds: &mut Worlds, bug: Bug) -> CounterStore {
    for _ in 0..50 {
        match CounterStore::open(&worlds.last().env(), &budget(), bug) {
            Ok(store) => return store,
            Err(Error::SyncFailed { .. }) => worlds.crash(),
            Err(error) => panic!("after the crash the store does not open: {error}"),
        }
    }
    panic!("after the crash the store did not open in 50 tries");
}

/// Each counter is its acknowledged adds, plus any of those in doubt. No other counter is there.
fn compare(found: &BTreeMap<String, i64>, told: &Told) {
    let unsure = told.unsure.iter().map(|(name, _)| name);
    let names: BTreeSet<&String> = found
        .keys()
        .chain(told.acked.keys())
        .chain(unsure)
        .collect();
    for name in names {
        let mut can_be = vec![told.acked.get(name).copied()];
        for (_, by) in told.unsure.iter().filter(|(unsure, _)| unsure == name) {
            let with: Vec<_> = can_be
                .iter()
                .map(|sum| Some(sum.unwrap_or(0) + by))
                .collect();
            can_be.extend(with);
        }
        let is = found.get(name).copied();
        assert!(
            can_be.contains(&is),
            "after the crash the counter {:?} of {} bytes is {is:?}, but can only be one of \
             {can_be:?}",
            name.chars().take(24).collect::<String>(),
            name.len()
        );
    }
}

/// One run: work, crash, reopen, compare.
fn run(bug: Bug, seed: u64, faults: Faults) {
    let mut rng = TestRng::new(seed);
    let mut worlds = Worlds {
        all: vec![Sim::new(seed, faults)],
        correct: bug == Bug::None,
    };
    let told = work(worlds.last(), bug, &mut rng);
    worlds.crash();
    let store = reopen(&mut worlds, bug);
    compare(&store.counters(), &told);
}

fn crashes(bug: Bug, seed: u64) {
    run(bug, seed, Faults::crashes());
}

fn crashes_and_sync_errors(bug: Bug, seed: u64) {
    let faults = Faults {
        sync_error_rate: 0.05,
        ..Faults::crashes()
    };
    run(bug, seed, faults);
}

fn caught_after_a_crash(bug: Bug, body: fn(Bug, u64)) {
    let (_, message) = caught(SEEDS, bug, body);
    assert!(message.starts_with("after the crash"), "{message}");
}

#[test]
fn skip_sync_is_caught() {
    caught_after_a_crash(Bug::SkipSync, crashes);
}

#[test]
fn skip_dir_sync_is_caught() {
    caught_after_a_crash(Bug::SkipDirSync, crashes);
}

#[test]
fn accept_torn_is_caught() {
    caught_after_a_crash(Bug::AcceptTorn, crashes);
}

/// The twin of the three above.
#[test]
fn the_correct_store_survives_crashes() {
    clean(SEEDS, crashes);
}

#[test]
fn ignore_sync_error_is_caught() {
    caught_after_a_crash(Bug::IgnoreSyncError, crashes_and_sync_errors);
}

#[test]
fn the_correct_store_survives_crashes_and_sync_errors() {
    clean(SEEDS, crashes_and_sync_errors);
}

#[test]
fn a_crash_during_reopen_three_times_changes_nothing() {
    let open = |world: &Sim| CounterStore::open(&world.env(), &budget(), Bug::None);
    for_each_sim(
        SEEDS,
        |_| Faults::crashes(),
        |sim, rng| {
            let told = work(sim, Bug::None, rng);
            // Nothing is written to the image, so each crash of it is a copy of it.
            let image = sim.crash();
            let mut worlds = Worlds {
                all: vec![image.crash()],
                correct: true,
            };
            let expected = open(worlds.last()).expect("it opens").counters();
            worlds.all.push(image.crash());
            for _ in 0..3 {
                // A reopen changes the disk 4 times: a cut before each of them, or none.
                worlds.last().cut_power_after(rng.below(5));
                match open(worlds.last()) {
                    Ok(_) | Err(Error::ShuttingDown) => {}
                    Err(error) => panic!("a reopen failed: {error}"),
                }
                worlds.crash();
            }
            let found = open(worlds.last()).expect("it opens").counters();
            assert_eq!(found, expected);
            compare(&found, &told);
        },
    );
}

/// Set in the child of the next test.
const CHILD: &str = "CRASH_PLANTED_CHILD";

/// `for_each_sim` itself, which M01-S6 could not test without a simulator.
#[test]
fn for_each_sim_prints_the_trace_and_the_replay_line_of_a_failing_seed() {
    if std::env::var_os(CHILD).is_some() {
        for_each_sim(
            3,
            |_| Faults::none(),
            |sim, _| {
                let store = CounterStore::open(&sim.env(), &budget(), Bug::None).unwrap();
                store.add("a", 1).unwrap();
                panic!("planted");
            },
        );
    }
    let test = std::thread::current().name().unwrap().to_owned();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([&test, "--exact", "--nocapture"])
        .env(CHILD, "1")
        .env_remove("TEST_SEED")
        .env_remove("TEST_SEED_START")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{err}");
    let replay = format!("TEST_SEED=1 cargo test -p testkit --test crash_planted {test} ");
    for expected in ["trace of seed 1:\n", "\twrite\tcounters.log\t16\t", &replay] {
        assert!(err.contains(expected), "no {expected:?} in:\n{err}");
    }
}

#[test]
fn a_failed_sync_stops_every_write_until_a_reopen() {
    let faults = Faults {
        sync_error_rate: 0.1,
        ..Faults::none()
    };
    // The first seed whose store opens and then loses a sync in an add. The search has an end:
    // a store whose add never syncs must fail this test, not hang it.
    let (sim, store, acked) = (1..=SEEDS)
        .find_map(|seed| {
            let sim = Sim::new(seed, faults);
            let store = CounterStore::open(&sim.env(), &budget(), Bug::None).ok()?;
            for acked in 0..20 {
                match store.add("a", 1) {
                    Ok(value) => assert_eq!(value, acked + 1),
                    Err(Error::SyncFailed { .. }) => return Some((sim, store, acked)),
                    Err(error) => panic!("an add failed: {error}"),
                }
            }
            None
        })
        .expect("no add met a failed sync");
    assert!(matches!(store.add("a", 1), Err(Error::ReadOnly { .. })));
    assert!(matches!(store.compact(), Err(Error::ReadOnly { .. })));
    assert_eq!(store.get("a"), acked);

    let mut worlds = Worlds {
        all: vec![sim.crash()],
        correct: true,
    };
    let store = reopen(&mut worlds, Bug::None);
    // The add whose sync failed may be there or not. Every acknowledged one is.
    let found = store.get("a");
    assert!(found == acked || found == acked + 1, "{found} of {acked}");
    assert_eq!(store.add("a", 1).ok(), Some(found + 1));
}

/// A log with these bytes, synced.
fn write_log(env: &Env, bytes: &[u8]) -> u64 {
    let opts = OpenOpts {
        create: true,
        write: true,
        direct: false,
    };
    let path = DbPath::new("counters.log").unwrap();
    let file = env.disk.open(&path, opts).unwrap();
    file.truncate(0).unwrap();
    file.write_at(0, bytes).unwrap();
    file.sync_data().unwrap();
    file.len().unwrap()
}

#[test]
fn open_cuts_the_log_at_the_first_bad_record() {
    let sim = Sim::new(1, Faults::none());
    let env = sim.env();
    let mut log = header().to_vec();
    encode("a", 2, &mut log).unwrap();
    let good = log.len();
    encode("b", 3, &mut log).unwrap();
    log[good + 2] ^= 1;
    // A sound record after the bad one is not read either.
    encode("c", 4, &mut log).unwrap();
    write_log(&env, &log);

    let store = CounterStore::open(&env, &budget(), Bug::None).unwrap();
    assert_eq!(store.counters(), BTreeMap::from([("a".to_owned(), 2)]));
    let path = DbPath::new("counters.log").unwrap();
    let file = env.disk.open(&path, OpenOpts::default()).unwrap();
    assert_eq!(file.len().unwrap(), good as u64);
}

#[test]
fn a_log_that_was_cut_while_it_was_made_opens_empty() {
    for left in [&[][..], &header()[..7], &[0; 16]] {
        let sim = Sim::new(1, Faults::none());
        let env = sim.env();
        write_log(&env, left);
        let store = CounterStore::open(&env, &budget(), Bug::None).unwrap();
        assert_eq!(store.counters(), BTreeMap::new(), "{left:?}");
        assert_eq!(store.add("a", 1).ok(), Some(1));
    }
    let sim = Sim::new(1, Faults::none());
    let env = sim.env();
    write_log(&env, b"not a counter log");
    let opened = CounterStore::open(&env, &budget(), Bug::None).map(drop);
    assert!(matches!(opened, Err(Error::Corrupt { .. })), "{opened:?}");
}
