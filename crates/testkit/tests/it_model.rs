//! The model runner: a planted bug is found and the list that shows it is cut to the minimum.

// Tests start processes and read variables (contracts A3).
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::Command;
use testkit::TestRng;
use testkit::model::{Model, run_model};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Add(u8),
    Remove(u8),
}

#[derive(Clone, Copy, PartialEq)]
enum Bug {
    None,
    /// Removing 13 after 5 was added does nothing.
    KeepThirteen,
    /// The same, but it panics.
    PanicOnThirteen,
}

struct SetModel(BTreeSet<u8>);

struct Set {
    values: Vec<u8>,
    added_five: bool,
    bug: Bug,
}

impl Model for SetModel {
    type Op = Op;
    type System = Set;

    fn next_op(&self, rng: &mut TestRng) -> Op {
        let value = rng.below(20) as u8;
        if rng.chance(0.6) {
            Op::Add(value)
        } else {
            Op::Remove(value)
        }
    }

    fn apply(&mut self, set: &mut Set, op: &Op) -> Result<(), String> {
        match *op {
            Op::Add(value) => {
                self.0.insert(value);
                if !set.values.contains(&value) {
                    set.values.push(value);
                }
                set.added_five |= value == 5;
            }
            Op::Remove(value) => {
                self.0.remove(&value);
                let hit = value == 13 && set.added_five && set.values.contains(&13);
                assert!(!(hit && set.bug == Bug::PanicOnThirteen), "boom");
                if !(hit && set.bug == Bug::KeepThirteen) {
                    set.values.retain(|v| *v != value);
                }
            }
        }
        Ok(())
    }

    fn check(&self, set: &Set) -> Result<(), String> {
        let held: BTreeSet<u8> = set.values.iter().copied().collect();
        if held == self.0 {
            Ok(())
        } else {
            Err(format!("the set holds {held:?}, not {:?}", self.0))
        }
    }
}

fn pair(bug: Bug) -> (SetModel, Set) {
    let set = Set {
        values: Vec::new(),
        added_five: false,
        bug,
    };
    (SetModel(BTreeSet::new()), set)
}

/// The report of a run that must fail.
fn report(bug: Bug) -> String {
    let run = || run_model(20, 200, |_| pair(bug));
    let panic = catch_unwind(AssertUnwindSafe(run)).expect_err("the planted bug was not found");
    *panic.downcast::<String>().expect("a report")
}

/// The operations of the shortest list in a report.
fn shortest(report: &str) -> Vec<&str> {
    report
        .lines()
        .filter(|line| line.starts_with("Add(") || line.starts_with("Remove("))
        .collect()
}

#[test]
fn a_planted_bug_shrinks_to_three_operations() {
    let report = report(Bug::KeepThirteen);
    let ops = shortest(&report);
    assert!(ops.len() <= 3, "{report}");
    for op in ["Add(5)", "Add(13)", "Remove(13)"] {
        assert!(ops.contains(&op), "{report}");
    }
    assert_eq!(ops.last(), Some(&"Remove(13)"), "{report}");
    let last = report.lines().last().unwrap();
    assert!(last.starts_with("TEST_SEED="), "{report}");
    assert!(
        last.ends_with(
            " cargo test -p testkit --test it_model \
             a_planted_bug_shrinks_to_three_operations -- --exact --nocapture"
        ),
        "{report}"
    );
}

#[test]
fn a_panic_counts_as_a_failure_and_shrinks() {
    let report = report(Bug::PanicOnThirteen);
    assert!(report.contains("panic: boom"), "{report}");
    assert_eq!(shortest(&report).len(), 3, "{report}");
}

#[test]
fn a_correct_system_passes_with_one_pair_per_seed() {
    let pairs = Cell::new(0);
    run_model(3, 100, |_| {
        pairs.set(pairs.get() + 1);
        pair(Bug::None)
    });
    assert_eq!(pairs.get(), testkit::seeds(3).len());
}

/// Notes how many operations had run at each check.
struct Checks<'a> {
    applied: usize,
    seen: &'a RefCell<Vec<usize>>,
}

impl Model for Checks<'_> {
    type Op = ();
    type System = ();

    fn next_op(&self, _: &mut TestRng) {}

    fn apply(&mut self, (): &mut (), (): &()) -> Result<(), String> {
        self.applied += 1;
        Ok(())
    }

    fn check(&self, (): &()) -> Result<(), String> {
        self.seen.borrow_mut().push(self.applied);
        Ok(())
    }
}

#[test]
fn checks_come_after_every_16_operations_and_at_the_end() {
    for (operations, expected) in [(40, vec![16, 32, 40]), (32, vec![16, 32]), (0, vec![0])] {
        let seen = RefCell::new(Vec::new());
        let seeds = testkit::seeds(1).len();
        run_model(1, operations, |_| {
            let model = Checks {
                applied: 0,
                seen: &seen,
            };
            (model, ())
        });
        assert_eq!(seen.into_inner(), expected.repeat(seeds));
    }
}

#[test]
fn a_failure_that_does_not_come_back_is_reported_unshrunk() {
    let first = Cell::new(true);
    let run = || {
        run_model(1, 40, |_| {
            let bug = if first.replace(false) {
                Bug::KeepThirteen
            } else {
                Bug::None
            };
            // The planted bug needs 5, 13 and then 13 again: give the set all but the last.
            let (mut model, mut set) = pair(bug);
            for op in [Op::Add(5), Op::Add(13), Op::Remove(13)] {
                model.apply(&mut set, &op).unwrap();
            }
            (model, set)
        })
    };
    let panic = catch_unwind(AssertUnwindSafe(run)).expect_err("the first run fails");
    let report = panic.downcast::<String>().unwrap();
    assert!(report.contains("do not fail when run again"), "{report}");
    assert!(report.lines().last().unwrap().starts_with("TEST_SEED="));
}

/// Set in a child process: the test then plants its bug.
const PLANT: &str = "IT_MODEL_PLANT";

#[test]
fn the_printed_line_finds_the_same_list_again() {
    if std::env::var_os(PLANT).is_some() {
        run_model(20, 200, |_| pair(Bug::KeepThirteen));
        return;
    }
    let run = |program: &str, args: &[&str]| {
        let mut command = Command::new(program);
        for name in ["TEST_SEED", "TEST_SEEDS", "TEST_SEED_START"] {
            command.env_remove(name);
        }
        let output = command.args(args).env(PLANT, "1").output().unwrap();
        let out = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(!output.status.success(), "{out}");
        out + &String::from_utf8_lossy(&output.stderr)
    };
    let binary = std::env::current_exe().unwrap();
    let test = "the_printed_line_finds_the_same_list_again";
    let first = run(binary.to_str().unwrap(), &[test, "--exact", "--nocapture"]);
    let line = first.lines().find(|line| line.starts_with("TEST_SEED="));
    let line = line.unwrap_or_else(|| panic!("no replay line in:\n{first}"));
    let again = run("sh", &["-c", line]);
    assert_eq!(shortest(&again), shortest(&first), "{again}");
    assert!(shortest(&again).len() <= 3, "{again}");
}
