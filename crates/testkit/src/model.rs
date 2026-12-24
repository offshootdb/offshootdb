//! Comparing a system with a model, and cutting a failing list of operations down to size.

use crate::seeds::{TestRng, panic_message, replay_command, seeds};
use std::cell::Cell;
use std::fmt::{Debug, Write as _};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

/// Operations between two checks.
const CHECK_EVERY: usize = 16;
/// Shrinking stops after this many replays or this long, with the shortest list so far.
const LIMIT: Limit = Limit {
    replays: 2_000,
    time: Duration::from_secs(60),
};

#[derive(Clone, Copy)]
struct Limit {
    replays: u32,
    time: Duration,
}

/// A simple version of a system, and the operations that run on both.
pub trait Model {
    type Op: Clone + Debug;
    type System;

    /// The next operation. It may depend on what the model holds.
    fn next_op(&self, rng: &mut TestRng) -> Self::Op;

    /// Does the operation on both sides. An error means they answered differently.
    ///
    /// Shrinking leaves operations out, so this must accept any part of a generated list: an
    /// operation that no longer makes sense does nothing.
    fn apply(&mut self, system: &mut Self::System, op: &Self::Op) -> Result<(), String>;

    /// Compares everything the two sides hold.
    fn check(&self, system: &Self::System) -> Result<(), String>;
}

/// Why a run failed, and after how many operations.
struct Failure {
    ran: usize,
    message: String,
}

/// Runs operations on a new pair from `make` until `next` has no more, checking after every 16
/// and at the end. A panic is a failure.
fn drive<M: Model>(
    make: &impl Fn(u64) -> (M, M::System),
    seed: u64,
    mut next: impl FnMut(&M, usize) -> Option<M::Op>,
) -> Result<(), Failure> {
    let ran = Cell::new(0);
    let run = || {
        let (mut model, mut system) = make(seed);
        while let Some(op) = next(&model, ran.get()) {
            ran.set(ran.get() + 1);
            let count = ran.get();
            model
                .apply(&mut system, &op)
                .map_err(|e| format!("operation {count} failed: {e}"))?;
            if count.is_multiple_of(CHECK_EVERY) {
                model
                    .check(&system)
                    .map_err(|e| format!("check after {count} operations failed: {e}"))?;
            }
        }
        let count = ran.get();
        if count == 0 || !count.is_multiple_of(CHECK_EVERY) {
            model
                .check(&system)
                .map_err(|e| format!("check after {count} operations failed: {e}"))?;
        }
        Ok(())
    };
    let outcome = catch_unwind(AssertUnwindSafe(run))
        .unwrap_or_else(|panic| Err(format!("panic: {}", panic_message(panic.as_ref()))));
    outcome.map_err(|message| Failure {
        ran: ran.get(),
        message,
    })
}

fn replay<M: Model>(
    make: &impl Fn(u64) -> (M, M::System),
    seed: u64,
    ops: &[M::Op],
) -> Result<(), Failure> {
    drive(make, seed, |_: &M, index| ops.get(index).cloned())
}

/// A failing list after shrinking.
struct Shrunk<Op> {
    ops: Vec<Op>,
    message: String,
    replays: u32,
    /// The limit on replays or time ended the search.
    cut_short: bool,
}

/// Removes halves, then quarters and so on down to single operations, keeping each removal after
/// which the list still fails, until no single operation can go. `None` when the list does not
/// fail a second time.
fn shrink<M: Model>(
    make: &impl Fn(u64) -> (M, M::System),
    seed: u64,
    mut ops: Vec<M::Op>,
    limit: Limit,
) -> Option<Shrunk<M::Op>> {
    let start_time = Instant::now();
    let failure = replay(make, seed, &ops).err()?;
    let mut message = failure.message;
    // Nothing after the failing operation ran, so none of it is needed.
    ops.truncate(failure.ran);
    let mut replays = 1;
    let mut chunk = (ops.len() / 2).max(1);
    let mut cut_short = false;
    loop {
        let mut removed = false;
        let mut start = 0;
        while start < ops.len() {
            if replays >= limit.replays || start_time.elapsed() >= limit.time {
                cut_short = true;
                break;
            }
            let mut fewer = ops.clone();
            fewer.drain(start..ops.len().min(start + chunk));
            replays += 1;
            match replay(make, seed, &fewer) {
                Ok(()) => start += chunk,
                Err(failure) => {
                    fewer.truncate(failure.ran);
                    ops = fewer;
                    message = failure.message;
                    removed = true;
                }
            }
        }
        if cut_short || (chunk == 1 && !removed) {
            break;
        }
        chunk = (chunk / 2).max(1);
    }
    Some(Shrunk {
        ops,
        message,
        replays,
        cut_short,
    })
}

fn listed<Op: Debug>(ops: &[Op]) -> String {
    let mut text = String::new();
    for op in ops {
        // Writing to a string cannot fail.
        let _ = writeln!(text, "{op:?}");
    }
    text
}

/// Runs `ops_per_seed` random operations for every seed of [`seeds`], on a model and a system
/// from `make`, and checks the two after every 16 operations and at the end.
///
/// A failure panics with the shortest list of operations that still fails, one per line, and
/// the command that runs the seed again. `make` must give the same pair for the same seed.
pub fn run_model<M: Model>(
    default_count: u64,
    ops_per_seed: usize,
    make: impl Fn(u64) -> (M, M::System),
) {
    for seed in seeds(default_count) {
        let mut rng = TestRng::new(seed);
        let mut ops = Vec::new();
        let first = drive(&make, seed, |model: &M, index| {
            (index < ops_per_seed).then(|| {
                let op = model.next_op(&mut rng);
                ops.push(op.clone());
                op
            })
        });
        let Err(failure) = first else { continue };
        let all = ops.len();
        let found = match shrink(&make, seed, ops.clone(), LIMIT) {
            Some(shrunk) => {
                let limit = if shrunk.cut_short {
                    ", stopped at the limit"
                } else {
                    ""
                };
                format!(
                    "shortest list that still fails, {} operations of {all} \
                     ({} replays{limit}):\n{}it fails with: {}",
                    shrunk.ops.len(),
                    shrunk.replays,
                    listed(&shrunk.ops),
                    shrunk.message
                )
            }
            None => format!(
                "the {all} operations do not fail when run again, so they are not shrunk:\n{}",
                listed(&ops)
            ),
        };
        let replay = replay_command("TEST_SEED", &seed.to_string());
        panic!("seed {seed} failed: {}\n{found}\n{replay}", failure.message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Counts operations on both sides and fails from the `from`th on.
    struct Count {
        from: usize,
    }

    impl Model for Count {
        type Op = u8;
        type System = usize;

        fn next_op(&self, _: &mut TestRng) -> u8 {
            0
        }

        fn apply(&mut self, applied: &mut usize, _: &u8) -> Result<(), String> {
            *applied += 1;
            Ok(())
        }

        fn check(&self, applied: &usize) -> Result<(), String> {
            if *applied < self.from {
                Ok(())
            } else {
                Err("too many".into())
            }
        }
    }

    fn shrunk(replays: u32, time: Duration) -> Shrunk<u8> {
        let make = |_| (Count { from: 20 }, 0);
        let limit = Limit { replays, time };
        shrink(&make, 1, vec![0; 100], limit).expect("it fails")
    }

    #[test]
    fn shrinking_ends_when_no_single_removal_still_fails() {
        let found = shrunk(2_000, Duration::from_secs(60));
        assert_eq!((found.ops.len(), found.cut_short), (20, false));
        assert_eq!(found.message, "check after 20 operations failed: too many");
    }

    #[test]
    fn shrinking_stops_at_the_replay_and_time_limits() {
        let found = shrunk(3, Duration::from_secs(60));
        assert_eq!((found.replays, found.cut_short), (3, true));
        assert!(found.ops.len() > 20);
        let found = shrunk(2_000, Duration::ZERO);
        assert_eq!((found.replays, found.cut_short), (1, true));
        // The operations after the failure still go: they never ran.
        assert_eq!(found.ops.len(), 32);
    }

    #[test]
    fn the_limits_are_those_of_the_slice() {
        assert_eq!((LIMIT.replays, LIMIT.time.as_secs()), (2_000, 60));
    }
}
