//! A limit kept by loading, comparing and then storing, which loom shows to be broken, beside the
//! real budget, which holds. Run with
//! `RUSTFLAGS="--cfg loom" cargo test -p testkit --release --test loom_planted --target-dir target/loom`.

#![cfg(loom)]

use base::sync::Arc;
use base::{Budget, BudgetLine, Reservation};
use loom::sync::atomic::{AtomicU64, Ordering::SeqCst};
use testkit::first_failure;

const LIMIT: u64 = 10;
/// What each of the two threads asks for: one of them fits.
const PART: u64 = 6;

/// The planted mistake: three steps where one compare-and-swap is needed.
struct Loose(AtomicU64);

fn loose() -> Arc<Loose> {
    Arc::new(Loose(AtomicU64::new(0)))
}

fn take_loose(counter: &Arc<Loose>) -> Option<()> {
    let taken = counter.0.load(SeqCst);
    if taken + PART > LIMIT {
        return None;
    }
    counter.0.store(taken + PART, SeqCst);
    Some(())
}

fn real() -> Arc<Budget> {
    Budget::new(LIMIT, &[])
}

fn take_real(budget: &Arc<Budget>) -> Option<Reservation> {
    budget.try_reserve(BudgetLine::Query, PART).ok()
}

/// Two threads ask one limit for their part, in every interleaving. Panics when both get it.
fn both_ask<T, H>(new: fn() -> Arc<T>, take: fn(&Arc<T>) -> Option<H>)
where
    T: Send + Sync + 'static,
    H: Send + 'static,
{
    loom::model(move || {
        let limit = new();
        let other = limit.clone();
        let theirs = loom::thread::spawn(move || take(&other));
        let mine = take(&limit);
        let theirs = theirs.join().unwrap();
        let granted = PART * (u64::from(mine.is_some()) + u64::from(theirs.is_some()));
        assert!(
            granted <= LIMIT,
            "granted {granted}, over the limit {LIMIT}"
        );
        assert!(granted > 0, "both were refused");
    });
}

#[test]
fn a_load_then_store_limit_is_caught_going_over() {
    let found = first_failure(1, |_| both_ask(loose, take_loose));
    let (_, message) = found.expect("loom did not catch the load, compare and store counter");
    assert_eq!(message, "granted 12, over the limit 10");
}

#[test]
fn the_real_budget_stays_under_its_limit() {
    assert_eq!(first_failure(1, |_| both_ask(real, take_real)), None);
}
