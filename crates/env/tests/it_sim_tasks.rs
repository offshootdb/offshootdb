//! The simulator's scheduler, clock and trace, through the public interface.

#![cfg(feature = "sim")]
// Tests are exempt from the ban of contracts A3: they time themselves and read the environment.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use base::{Error, Result};
use env::{DbPath, DiskFile, Env, Faults, Mono, OpenOpts, Sim, Step, TaskHandle, TaskId, task_fn};
use std::any::Any;
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SECOND: u64 = 1_000_000_000;

/// `TEST_SEED=<n>` runs only `n`.
fn seeds(count: u64) -> Vec<u64> {
    match std::env::var("TEST_SEED") {
        Ok(seed) => vec![seed.parse().expect("TEST_SEED is a number")],
        Err(_) => (1..=count).collect(),
    }
}

fn path(name: &str) -> DbPath {
    DbPath::new(name).unwrap()
}

fn open(env: &Env, name: &str) -> Result<Arc<dyn DiskFile>> {
    let opts = OpenOpts {
        create: true,
        write: true,
        direct: false,
    };
    env.disk.open(&path(name), opts)
}

fn flag() -> Arc<AtomicBool> {
    Arc::default()
}

fn set(flag: &AtomicBool) {
    flag.store(true, Ordering::SeqCst);
}

fn is_set(flag: &AtomicBool) -> bool {
    flag.load(Ordering::SeqCst)
}

fn text(panic: Box<dyn Any + Send>) -> String {
    match panic.downcast::<String>() {
        Ok(message) => *message,
        Err(_) => "not a message".into(),
    }
}

fn all_done(env: &Env, handles: &[TaskHandle]) -> Result<()> {
    env.tasks
        .wait_until(&mut || handles.iter().all(TaskHandle::is_done), None)
}

/// A task that writes, syncs, reads and renames under every fault, and sleeps on timers. The data
/// is the same for every seed, so that only the schedule and the faults tell two runs apart.
fn busy(env: Env, number: u64) -> Box<dyn env::Task> {
    let mut round = 0;
    task_fn("busy", move || {
        round += 1;
        let name = format!("d/{}", number % 3);
        // The faults make any of these fail at times.
        let _ = (|| -> Result<()> {
            let file = open(&env, &name)?;
            file.write_at(round * 700, &[number as u8; 900])?;
            if round % 3 == 0 {
                file.sync_data()?;
                env.disk.sync_dir(&path("d"))?;
            }
            let buf = env::AlignedBuf::zeroed(512)?;
            file.read_many(vec![env::ReadReq { offset: 0, buf }])?;
            if round % 5 == 0 {
                env.disk.rename(&path(&name), &path("d/moved"))?;
            }
            Ok(())
        })();
        Ok(if round == 12 {
            Step::Done
        } else if round % 4 == number % 4 {
            Step::IdleUntil(Mono(env.clock.mono().0 + number * 1_000))
        } else {
            Step::Worked
        })
    })
}

fn busy_trace(seed: u64) -> String {
    let faults = Faults {
        sync_error_rate: 0.02,
        read_error_rate: 0.02,
        bit_flip_rate: 0.02,
        disk_full_at: Some(48 * 1024),
        short_reads: true,
        ..Faults::crashes()
    };
    let sim = Sim::new(seed, faults);
    let env = sim.env();
    env.disk.create_dir(&path("d")).unwrap();
    let handles: Vec<TaskHandle> = (0..8)
        .map(|number| env.tasks.spawn(busy(env.clone(), number)))
        .collect();
    all_done(&env, &handles).unwrap();
    let crashed = sim.crash();
    sim.trace() + &crashed.trace()
}

#[test]
fn a_seed_gives_the_same_trace_and_seeds_differ() {
    let mut traces = BTreeSet::new();
    let seeds = seeds(20);
    for &seed in &seeds {
        let (first, second) = (busy_trace(seed), busy_trace(seed));
        let differ = first.lines().zip(second.lines()).find(|(a, b)| a != b);
        assert!(
            first == second,
            "TEST_SEED={seed} gave two traces: {differ:?}"
        );
        for part in ["\tstep\t", "\twrite\t", "\tclock\t", "\tfault\t"] {
            assert!(first.contains(part), "seed {seed} has no {part:?} line");
        }
        let odd = first.lines().find(|line| line.split('\t').count() != 9);
        assert_eq!(odd, None, "seed {seed}: not nine columns");
        traces.insert(first);
    }
    if seeds.len() == 20 {
        assert!(traces.len() >= 15, "{} different traces", traces.len());
    }
}

/// Which task stepped, in order.
fn schedule(seed: u64, extra_disk_calls: bool) -> Vec<String> {
    let sim = Sim::new(seed, Faults::none());
    let env = sim.env();
    let handles: Vec<TaskHandle> = (0..4)
        .map(|_| {
            let (env, mut left) = (env.clone(), 8);
            env.tasks.clone().spawn(task_fn("count", move || {
                if extra_disk_calls {
                    env.disk.free_bytes()?;
                }
                left -= 1;
                Ok(if left == 0 { Step::Done } else { Step::Worked })
            }))
        })
        .collect();
    all_done(&env, &handles).unwrap();
    let steps = sim.trace();
    let steps = steps.lines().filter(|line| line.contains("\tstep\t"));
    steps
        .map(|line| line.split('\t').nth(2).unwrap().to_owned())
        .collect()
}

#[test]
fn disk_calls_do_not_change_the_schedule() {
    for seed in seeds(20) {
        assert_eq!(schedule(seed, false), schedule(seed, true), "seed {seed}");
    }
}

#[test]
fn the_randomness_of_the_env_comes_from_the_seed() {
    let bytes = |seed| {
        let mut out = [0; 32];
        Sim::new(seed, Faults::none()).env().rng.fill(&mut out);
        out
    };
    assert_eq!(bytes(1), bytes(1));
    assert_ne!(bytes(1), bytes(2));
}

#[test]
fn two_tasks_that_wait_for_each_other_are_a_deadlock() {
    for seed in seeds(20) {
        let sim = Sim::new(seed, Faults::none());
        let env = sim.env();
        let (alice, bob) = (flag(), flag());
        let waits = |name, mine: &Arc<AtomicBool>, theirs: &Arc<AtomicBool>| {
            let (env, mine, theirs) = (env.clone(), mine.clone(), theirs.clone());
            env.tasks.clone().spawn(task_fn(name, move || {
                env.tasks.wait_until(&mut || is_set(&theirs), None)?;
                set(&mine);
                Ok(Step::Done)
            }))
        };
        let handles = [waits("alice", &alice, &bob), waits("bob", &bob, &alice)];

        let waited = catch_unwind(AssertUnwindSafe(|| all_done(&env, &handles)));
        let message = text(waited.unwrap_err());
        for part in [
            "simulator deadlock",
            &format!("seed {seed}:"),
            "alice#1 waits inside a step",
            "bob#2 waits inside a step",
        ] {
            assert!(message.contains(part), "seed {seed}: {message}");
        }
        assert_eq!(env.disk.free_bytes(), Err(Error::ShuttingDown));
    }
}

#[test]
fn a_wait_that_nothing_can_end_is_a_deadlock_without_any_task() {
    let sim = Sim::new(9, Faults::none());
    let env = sim.env();
    let waited = catch_unwind(AssertUnwindSafe(|| {
        env.tasks.wait_until(&mut || false, None)
    }));
    let message = text(waited.unwrap_err());
    assert!(message.contains("simulator deadlock, seed 9:"), "{message}");
}

/// The first task waits for the second, which then waits, in the middle of its step, for the
/// first to go on. Returns how the wait of the test's thread ended.
fn nested(seed: u64, wake: bool) -> std::result::Result<(), String> {
    let sim = Sim::new(seed, Faults::none());
    let env = sim.env();
    let (made, went_on) = (flag(), flag());
    let first = {
        let (env, made, went_on) = (env.clone(), made.clone(), went_on.clone());
        env.tasks.clone().spawn(task_fn("first", move || {
            env.tasks.wait_until(&mut || is_set(&made), None)?;
            set(&went_on);
            Ok(Step::Done)
        }))
    };
    let second = {
        let (env, made, went_on, first) = (env.clone(), made.clone(), went_on.clone(), first.id());
        env.tasks.clone().spawn(task_fn("second", move || {
            set(&made);
            if wake {
                env.tasks.wake(first);
            }
            env.tasks.wait_until(&mut || is_set(&went_on), None)?;
            Ok(Step::Done)
        }))
    };
    let handles = [first, second];
    catch_unwind(AssertUnwindSafe(|| all_done(&env, &handles).unwrap())).map_err(text)
}

#[test]
fn a_task_can_wait_for_one_that_waits_for_it_to_go_on() {
    for seed in seeds(100) {
        assert_eq!(nested(seed, true), Ok(()), "seed {seed}");
    }
}

/// A waiter that passes is news to the others: here nothing else tells the second task that the
/// first went on, since the first waits again in the same step.
#[test]
fn the_end_of_a_wait_is_progress() {
    for seed in seeds(20) {
        let sim = Sim::new(seed, Faults::none());
        let env = sim.env();
        let (made, went_on, seen) = (flag(), flag(), flag());
        let first = {
            let (env, made, went_on) = (env.clone(), made.clone(), went_on.clone());
            let seen = seen.clone();
            env.tasks.clone().spawn(task_fn("first", move || {
                env.tasks.wait_until(&mut || is_set(&made), None)?;
                set(&went_on);
                env.tasks.wait_until(&mut || is_set(&seen), None)?;
                Ok(Step::Done)
            }))
        };
        // The first is inside its wait before there is a second.
        sim.run(1).unwrap();
        let second = {
            let (env, first) = (env.clone(), first.id());
            env.tasks.clone().spawn(task_fn("second", move || {
                set(&made);
                env.tasks.wake(first);
                env.tasks.wait_until(&mut || is_set(&went_on), None)?;
                set(&seen);
                Ok(Step::Done)
            }))
        };
        let handles = [first, second];
        assert_eq!(all_done(&env, &handles), Ok(()), "seed {seed}");
    }
}

/// As on a real machine, a waiter looks again only when something says so.
#[test]
fn a_missing_wake_is_found_as_a_deadlock() {
    let outcomes: Vec<bool> = (1..=50).map(|seed| nested(seed, false).is_ok()).collect();
    assert!(outcomes.contains(&true), "no seed runs the second first");
    assert!(outcomes.contains(&false), "no seed finds the missing wake");
}

#[test]
fn a_timer_fires_without_real_time_passing() {
    let started = std::time::Instant::now();
    let sim = Sim::new(1, Faults::none());
    let env = sim.env();
    let (mono, wall) = (env.clock.mono(), env.clock.wall_micros());
    let due = Mono(mono.0 + 3_600 * SECOND);
    let fired = flag();
    let _timer = {
        let (env, fired) = (env.clone(), fired.clone());
        env.tasks.clone().spawn(task_fn("timer", move || {
            if env.clock.mono() < due {
                return Ok(Step::IdleUntil(due));
            }
            set(&fired);
            Ok(Step::Done)
        }))
    };
    env.tasks.wait_until(&mut || is_set(&fired), None).unwrap();
    assert_eq!(env.clock.mono(), due);
    assert_eq!(env.clock.wall_micros(), wall + 3_600_000_000);
    assert!(started.elapsed() < Duration::from_secs(60));
}

#[test]
fn a_passed_deadline_is_a_timeout() {
    let sim = Sim::new(1, Faults::none());
    let env = sim.env();
    let start = env.clock.mono().0;
    let due = Mono(start + 5 * SECOND);
    let waited = env.tasks.wait_until(&mut || false, Some(due));
    assert_eq!(waited, Err(Error::Timeout));
    assert_eq!(env.clock.mono(), due);
    // Already passed: no time goes by, and a true `ready` still wins.
    let waited = env.tasks.wait_until(&mut || false, Some(Mono(0)));
    assert_eq!(waited, Err(Error::Timeout));
    assert_eq!(env.tasks.wait_until(&mut || true, Some(Mono(0))), Ok(()));
    assert_eq!(env.clock.mono(), due);
}

/// A caller whose deadline has passed still lets the others run, so polling cannot starve them.
#[test]
fn polling_with_a_passed_deadline_lets_tasks_run() {
    let sim = Sim::new(1, Faults::none());
    let env = sim.env();
    let ran = flag();
    let _task = {
        let ran = ran.clone();
        env.tasks.spawn(task_fn("once", move || {
            set(&ran);
            Ok(Step::Done)
        }))
    };
    while env.tasks.wait_until(&mut || is_set(&ran), Some(Mono(0))) == Err(Error::Timeout) {}
    assert!(is_set(&ran));
}

#[test]
fn only_advance_moves_the_clock_under_the_callers_hand() {
    let sim = Sim::new(1, Faults::none());
    let env = sim.env();
    let start = env.clock.mono().0;
    for _ in 0..1_000 {
        env.clock.wall_micros();
        assert_eq!(env.clock.mono().0, start);
    }
    sim.advance(Duration::from_secs(2));
    assert_eq!(env.clock.mono().0, start + 2 * SECOND);
}

#[test]
fn run_gives_that_many_turns_or_stops_when_all_is_idle() {
    let sim = Sim::new(1, Faults::none());
    let env = sim.env();
    let steps = Arc::new(AtomicU64::new(0));
    let busy = {
        let steps = steps.clone();
        env.tasks.spawn(task_fn("busy", move || {
            steps.fetch_add(1, Ordering::SeqCst);
            Ok(Step::Worked)
        }))
    };
    assert_eq!(sim.run(0), Ok(()));
    assert_eq!(steps.load(Ordering::SeqCst), 0);
    assert_eq!(sim.run(25), Ok(()));
    assert_eq!(steps.load(Ordering::SeqCst), 25);
    busy.stop().unwrap();

    // Idle for ever, and waiting inside a step: neither has a timer, so `run` returns.
    let go = flag();
    let _idle = env.tasks.spawn(task_fn("idle", || Ok(Step::Idle)));
    let waiter = {
        let (env, go) = (env.clone(), go.clone());
        env.tasks.clone().spawn(task_fn("waiter", move || {
            env.tasks.wait_until(&mut || is_set(&go), None)?;
            Ok(Step::Done)
        }))
    };
    assert_eq!(sim.run(u64::MAX), Ok(()));
    assert!(!waiter.is_done());
    // The test's thread made it true and says so.
    set(&go);
    env.tasks.wake(waiter.id());
    assert_eq!(sim.run(u64::MAX), Ok(()));
    assert!(waiter.is_done());
}

#[test]
fn a_wake_before_the_task_goes_idle_is_not_lost() {
    for seed in seeds(20) {
        let sim = Sim::new(seed, Faults::none());
        let env = sim.env();
        let own_id = Arc::new(AtomicU64::new(0));
        let steps = Arc::new(AtomicU64::new(0));
        let task = {
            let (env, own_id, steps) = (env.clone(), own_id.clone(), steps.clone());
            env.tasks.clone().spawn(task_fn("woken", move || {
                if steps.fetch_add(1, Ordering::SeqCst) > 0 {
                    return Ok(Step::Done);
                }
                env.tasks.wake(TaskId(own_id.load(Ordering::SeqCst)));
                Ok(Step::Idle)
            }))
        };
        own_id.store(task.id().0, Ordering::SeqCst);
        all_done(&env, std::slice::from_ref(&task)).unwrap();
        assert_eq!(steps.load(Ordering::SeqCst), 2, "seed {seed}");
        // Nobody to wake: nothing happens.
        env.tasks.wake(task.id());
        env.tasks.wake(TaskId(999));
    }
}

#[test]
fn stop_returns_the_error_and_lets_the_step_finish() {
    for seed in seeds(20) {
        let sim = Sim::new(seed, Faults::none());
        let env = sim.env();
        let failing = env
            .tasks
            .spawn(task_fn("failing", || Err(Error::Cancelled)));
        sim.run(10).unwrap();
        assert!(failing.is_done());
        assert_eq!(failing.stop(), Err(Error::Cancelled), "seed {seed}");

        // Stopped in the middle of a step that waits for another task: the step still ends.
        let (inside, go, finished) = (flag(), flag(), flag());
        let idle = env.tasks.spawn(task_fn("idle", || Ok(Step::Idle)));
        let slow = {
            let (env, inside, go, finished) =
                (env.clone(), inside.clone(), go.clone(), finished.clone());
            let idle = idle.id();
            env.tasks.clone().spawn(task_fn("slow", move || {
                set(&inside);
                // The test's thread looks again only after a wake.
                env.tasks.wake(idle);
                env.tasks.wait_until(&mut || is_set(&go), None)?;
                set(&finished);
                Ok(Step::Worked)
            }))
        };
        env.tasks.wait_until(&mut || is_set(&inside), None).unwrap();
        let _helper = {
            let go = go.clone();
            env.tasks.spawn(task_fn("helper", move || {
                set(&go);
                Ok(Step::Done)
            }))
        };
        assert_eq!(slow.stop(), Ok(()), "seed {seed}");
        assert!(is_set(&finished), "seed {seed}");
    }
}

/// A task that owns the handle of another stops it when it is dropped, and one that drops its own
/// handle does not wait for itself.
#[test]
fn a_task_can_hold_and_drop_handles() {
    for seed in seeds(20) {
        let sim = Sim::new(seed, Faults::none());
        let env = sim.env();
        let child = env.tasks.spawn(task_fn("child", || Ok(Step::Worked)));
        let child_id = child.id();
        let parent = env.tasks.spawn(task_fn("parent", move || {
            let _child = &child;
            Ok(Step::Done)
        }));
        let own: Arc<Mutex<Option<TaskHandle>>> = Arc::default();
        let selfish = {
            let held = own.clone();
            env.tasks.spawn(task_fn("selfish", move || {
                let handle = held.lock().unwrap().take();
                Ok(if handle.is_some() {
                    Step::Done
                } else {
                    Step::Worked
                })
            }))
        };
        *own.lock().unwrap() = Some(selfish);
        all_done(&env, std::slice::from_ref(&parent)).unwrap();
        // Only the child and the selfish task could still be busy; `run` ends once both are gone.
        assert_eq!(sim.run(1_000), Ok(()), "seed {seed}");
        assert!(own.lock().unwrap().is_none(), "seed {seed}");
        env.tasks.wake(child_id);
        let trace = sim.trace();
        let child_done = trace.lines().rev().find(|line| line.contains("child#1"));
        assert!(child_done.is_some(), "seed {seed}");
    }
}

#[test]
fn a_task_that_panics_fails_every_wait() {
    let sim = Sim::new(1, Faults::none());
    let env = sim.env();
    let broken = env
        .tasks
        .spawn(task_fn("broken", || panic!("planted panic")));
    let expected = Error::Io {
        op: "task",
        path: "broken".into(),
        kind: ErrorKind::Other,
    };
    let waited = env.tasks.wait_until(&mut || false, None);
    assert_eq!(waited, Err(expected.clone()));
    let waited = env.tasks.wait_until(&mut || true, None);
    assert_eq!(waited, Err(expected.clone()));
    assert_eq!(sim.run(10), Err(expected.clone()));
    assert_eq!(broken.stop(), Err(expected));
}

struct PanicsWhenDropped;

impl Drop for PanicsWhenDropped {
    fn drop(&mut self) {
        panic!("planted panic in a drop");
    }
}

#[test]
fn a_task_whose_drop_panics_fails_every_wait() {
    let sim = Sim::new(1, Faults::none());
    let env = sim.env();
    let held = PanicsWhenDropped;
    let task = env.tasks.spawn(task_fn("dropper", move || {
        let _held = &held;
        Ok(Step::Done)
    }));
    let expected = Err(Error::Io {
        op: "task",
        path: "dropper".into(),
        kind: ErrorKind::Other,
    });
    assert_eq!(env.tasks.wait_until(&mut || false, None), expected);
    assert_eq!(task.stop(), expected);
}

/// Handles dropped while a failed test unwinds must not run the others into a second panic, which
/// would end the whole process.
#[test]
fn a_failing_test_with_a_blocked_task_still_ends() {
    let outcome = catch_unwind(|| {
        let sim = Sim::new(1, Faults::none());
        let env = sim.env();
        let waits = env.clone();
        let _blocked = env.tasks.spawn(task_fn("blocked", move || {
            waits.tasks.wait_until(&mut || false, None)?;
            Ok(Step::Done)
        }));
        sim.run(10).unwrap();
        panic!("{}", "the test failed here");
    });
    assert_eq!(text(outcome.unwrap_err()), "the test failed here");
}

#[test]
fn only_the_tests_thread_can_call_run() {
    let sim = Arc::new(Sim::new(1, Faults::none()));
    let env = sim.env();
    let answer = Arc::new(Mutex::new(None));
    let task = {
        let (sim, answer) = (sim.clone(), answer.clone());
        env.tasks.spawn(task_fn("runner", move || {
            *answer.lock().unwrap() = Some(sim.run(1));
            Ok(Step::Done)
        }))
    };
    all_done(&env, std::slice::from_ref(&task)).unwrap();
    let answer = answer.lock().unwrap().take().unwrap();
    assert!(matches!(answer, Err(Error::InvalidArgument(_))));
}

/// Writes two sectors in one step, with the power cut in between.
#[test]
fn a_power_cut_stops_a_step_between_two_writes() {
    let sim = Sim::new(1, Faults::none());
    let env = sim.env();
    let file = open(&env, "f").unwrap();
    env.disk.sync_dir(&DbPath::root()).unwrap();
    let results = Arc::new(Mutex::new(Vec::new()));
    let task = {
        let (file, results) = (file.clone(), results.clone());
        env.tasks.spawn(task_fn("writer", move || {
            let first = file.write_at(0, &[1; 512]);
            let second = file.write_at(512, &[2; 512]);
            results.lock().unwrap().extend([first, second.clone()]);
            second?;
            Ok(Step::Done)
        }))
    };
    sim.cut_power_after(1);
    sim.run(10).unwrap();
    assert_eq!(*results.lock().unwrap(), [Ok(()), Err(Error::ShuttingDown)]);
    assert_eq!(task.stop(), Err(Error::ShuttingDown));
    assert_eq!(file.len(), Err(Error::ShuttingDown));
    assert_eq!(env.disk.free_bytes(), Err(Error::ShuttingDown));
    let waited = env.tasks.wait_until(&mut || true, None);
    assert_eq!(waited, Err(Error::ShuttingDown));

    let next = sim.crash();
    let file = open(&next.env(), "f").unwrap();
    assert_eq!(file.len(), Ok(512));
}

#[test]
fn a_power_cut_wakes_a_task_that_waits() {
    let sim = Sim::new(1, Faults::none());
    let env = sim.env();
    let waiter = {
        let env = env.clone();
        env.tasks.clone().spawn(task_fn("waiter", move || {
            env.tasks.wait_until(&mut || false, None)?;
            Ok(Step::Done)
        }))
    };
    sim.run(10).unwrap();
    assert!(!waiter.is_done());
    sim.cut_power_after(0);
    sim.run(10).unwrap();
    assert_eq!(waiter.stop(), Err(Error::ShuttingDown));
}

#[test]
fn a_crash_ends_the_old_world_and_starts_a_later_one() {
    let faults = Faults {
        disk_full_at: Some(1 << 20),
        ..Faults::none()
    };
    let sim = Sim::new(1, faults);
    let env = sim.env();
    let file = open(&env, "f").unwrap();
    file.write_at(0, b"kept").unwrap();
    let _lock = env.disk.lock(&path("LOCK")).unwrap();
    let idle = env.tasks.spawn(task_fn("idle", || Ok(Step::Idle)));
    let waiter = {
        let env = env.clone();
        env.tasks.clone().spawn(task_fn("waiter", move || {
            env.tasks.wait_until(&mut || false, None)?;
            Ok(Step::Done)
        }))
    };
    sim.run(10).unwrap();

    let next = sim.crash();
    assert!(idle.is_done() && waiter.is_done());
    assert_eq!(idle.stop(), Ok(()));
    assert_eq!(waiter.stop(), Err(Error::ShuttingDown));
    assert_eq!(file.write_at(0, b"lost"), Err(Error::ShuttingDown));
    assert_eq!(file.sync_data(), Err(Error::ShuttingDown));
    assert_eq!(env.disk.list(&DbPath::root()), Err(Error::ShuttingDown));
    assert_eq!(sim.run(1), Err(Error::ShuttingDown));
    let waited = env.tasks.wait_until(&mut || true, None);
    assert_eq!(waited, Err(Error::ShuttingDown));
    let late = env.tasks.spawn(task_fn("late", || Ok(Step::Done)));
    assert!(late.is_done());
    assert_eq!(late.stop(), Err(Error::ShuttingDown));

    let after = next.env();
    assert!(after.clock.mono() > env.clock.mono());
    assert!(after.clock.wall_micros() > env.clock.wall_micros());
    // The same faults, and the lock of the old world is free.
    assert_eq!(after.disk.free_bytes(), Ok((1 << 20) - 4));
    assert!(after.disk.lock(&path("LOCK")).is_ok());
    assert!(!next.trace().contains("waiter"));

    // Another image of the same crash, on its own.
    let other = sim.crash();
    open(&after, "f").unwrap().write_at(4, b"more").unwrap();
    assert_eq!(after.disk.free_bytes(), Ok((1 << 20) - 8));
    assert_eq!(other.env().disk.free_bytes(), Ok((1 << 20) - 4));
}

#[test]
fn the_trace_keeps_its_last_lines_and_counts_the_rest() {
    let sim = Sim::new(1, Faults::none());
    let env = sim.env();
    for _ in 0..100_007 {
        env.disk.free_bytes().unwrap();
    }
    let trace = sim.trace();
    let mut lines = trace.lines();
    assert_eq!(lines.next(), Some("7 earlier lines dropped"));
    assert!(lines.next().unwrap().starts_with("8\t"));
    assert_eq!(lines.count(), 99_999);
}

/// A task that is always ready and never does work: the clock stands and nothing gets on.
#[test]
fn ten_million_turns_without_progress_end_the_run() {
    let sim = Sim::new(1, Faults::none());
    let env = sim.env();
    let _spin = env
        .tasks
        .spawn(task_fn("spin", || Ok(Step::IdleUntil(Mono(0)))));
    let waited = catch_unwind(AssertUnwindSafe(|| {
        env.tasks.wait_until(&mut || false, None)
    }));
    let message = text(waited.unwrap_err());
    let expected = "no progress after 10000000 turns, seed 1";
    assert_eq!(message, expected);
}

/// Counts the process's threads, so it runs alone in a process of its own.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "linux only")]
fn a_thousand_dropped_simulators_leave_no_thread() {
    const CHILD: &str = "SIM_LEAK_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = "a_thousand_dropped_simulators_leave_no_thread";
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([name, "--exact", "--nocapture"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&child.stdout);
        let failed = String::from_utf8_lossy(&child.stderr);
        assert!(child.status.success(), "{said}{failed}");
        assert!(said.contains("1 passed"), "{said}{failed}");
        return;
    }

    let threads = || std::fs::read_dir("/proc/self/task").unwrap().count();
    let before = threads();
    for seed in 0..1_000 {
        let sim = Sim::new(seed, Faults::none());
        let env = sim.env();
        let waiter = {
            let env = env.clone();
            env.tasks.clone().spawn(task_fn("waiter", move || {
                env.tasks.wait_until(&mut || false, None)?;
                Ok(Step::Done)
            }))
        };
        let handles = [
            waiter,
            env.tasks.spawn(task_fn("idle", || Ok(Step::Idle))),
            env.tasks.spawn(task_fn("done", || Ok(Step::Done))),
            env.tasks.spawn(task_fn("never", || Ok(Step::Worked))),
        ];
        sim.run(seed % 8).unwrap();
        drop(sim);
        drop(handles);
    }
    // A joined thread can stay listed for a moment.
    for _ in 0..500 {
        if threads() == before {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(threads(), before);
}
