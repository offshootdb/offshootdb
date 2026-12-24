//! What the planted-bug tests share: the store, and the two ways such a test ends.

// Each test file uses its own part of this module.
#![allow(dead_code)]

pub mod store;

use base::Budget;
use std::sync::Arc;
use store::Bug;
use testkit::first_failure;

/// A budget far larger than the store needs.
pub fn budget() -> Arc<Budget> {
    Budget::new(64 << 20, &[])
}

/// A test that expects a bug: `body` fails for one of the seeds 1 to `count`. Gives the first such
/// seed and its message.
pub fn caught(count: u64, bug: Bug, body: impl Fn(Bug, u64)) -> (u64, String) {
    let found = first_failure(count, |seed| body(bug, seed));
    assert!(
        found.is_some(),
        "the planted bug {bug:?} was not caught in {count} seeds (with TEST_SEED set, only that \
         one seed runs)"
    );
    found.unwrap()
}

/// Its twin: the same `body` with the correct store passes all the same seeds.
pub fn clean(count: u64, body: impl Fn(Bug, u64)) {
    let found = first_failure(count, |seed| body(Bug::None, seed));
    assert_eq!(found, None, "the correct store failed");
}
