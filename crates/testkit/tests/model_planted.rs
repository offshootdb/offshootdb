//! The store against a `BTreeMap`: the same adds, compactions and reopens on both.

mod planted;

use env::{Faults, Sim};
use planted::store::{Bug, CounterStore};
use planted::{budget, caught, clean};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use testkit::model::{Model, run_model};
use testkit::{TestRng, seeds};

const SEEDS: u64 = 200;
const OPS: usize = 60;
const NAMES: [&str; 3] = ["", "a", "b"];

#[derive(Clone, Debug)]
enum Op {
    Add(&'static str, i64),
    Compact,
    Reopen,
}

struct Counters {
    /// Seeded by `first_failure`, not by `run_model`: the replay line names the seed of the
    /// first, so that is what must decide the operations.
    rng: RefCell<TestRng>,
    values: BTreeMap<String, i64>,
}

struct System {
    sim: Sim,
    bug: Bug,
    store: CounterStore,
}

fn open(sim: &Sim, bug: Bug) -> Result<CounterStore, String> {
    CounterStore::open(&sim.env(), &budget(), bug).map_err(|error| format!("open: {error}"))
}

impl Model for Counters {
    type Op = Op;
    /// `None` in a run that would repeat another one: it does nothing.
    type System = Option<System>;

    fn next_op(&self, _: &mut TestRng) -> Op {
        let mut rng = self.rng.borrow_mut();
        match rng.below(10) {
            0 => Op::Compact,
            1 => Op::Reopen,
            _ => Op::Add(rng.pick(&NAMES), rng.range(1, 100) as i64),
        }
    }

    fn apply(&mut self, system: &mut Option<System>, op: &Op) -> Result<(), String> {
        let Some(system) = system else { return Ok(()) };
        match *op {
            Op::Add(name, by) => {
                let sum = self.values.entry(name.to_owned()).or_default();
                *sum += by;
                let given = system.store.add(name, by).map_err(|e| e.to_string())?;
                if given != *sum {
                    return Err(format!("add gave {given}, not {sum}"));
                }
            }
            Op::Compact => system.store.compact().map_err(|e| e.to_string())?,
            Op::Reopen => system.store = open(&system.sim, system.bug)?,
        }
        Ok(())
    }

    fn check(&self, system: &Option<System>) -> Result<(), String> {
        let Some(system) = system else { return Ok(()) };
        let held = system.store.counters();
        if held == self.values {
            Ok(())
        } else {
            Err(format!("the store holds {held:?}, not {:?}", self.values))
        }
    }
}

/// The operations of one seed. A failure panics with the shortest list of them that fails.
fn run(bug: Bug, seed: u64) {
    // `run_model` runs once for each of `TEST_SEEDS`. Here they would all be the same run.
    let first = seeds(1)[0];
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        run_model(1, OPS, |repeat| {
            let system = (repeat == first).then(|| {
                let sim = Sim::new(seed, Faults::none());
                let store = open(&sim, bug).expect("a new store opens");
                System { sim, bug, store }
            });
            let model = Counters {
                rng: RefCell::new(TestRng::new(seed)),
                values: BTreeMap::new(),
            };
            (model, system)
        });
    }));
    if let Err(panic) = outcome {
        // The first and the last line of the report name the seed of `run_model`, which is not
        // `seed`. `first_failure` prints the right ones.
        let report = panic.downcast::<String>().expect("a report");
        let lines: Vec<&str> = report.lines().collect();
        panic!("{}", lines[1..lines.len() - 1].join("\n"));
    }
}

#[test]
fn lost_update_is_caught_and_shrinks_to_at_most_4_operations() {
    let (_, report) = caught(SEEDS, Bug::LostUpdate, run);
    assert!(report.starts_with("shortest list"), "{report}");
    let ops: Vec<&str> = report
        .lines()
        .filter(|line| line.starts_with("Add(") || matches!(*line, "Compact" | "Reopen"))
        .collect();
    assert!(ops.len() <= 4, "{report}");
    assert!(ops.contains(&"Compact"), "{report}");
    assert!(ops.iter().any(|op| op.starts_with("Add(\"\"")), "{report}");
}

#[test]
fn the_correct_store_agrees_with_the_model() {
    clean(SEEDS, run);
}
