//! Every interleaving of the memory budget's counters. Run with
//! `RUSTFLAGS="--cfg loom" cargo test -p base --release --test loom_budget --target-dir target/loom`.

#![cfg(loom)]

use base::sync::Arc;
use base::{Budget, BudgetLine, Reservation, Result};
use loom::thread;

use BudgetLine::{Cache, Connections, Process, Query};

fn reserve(
    budget: &Arc<Budget>,
    line: BudgetLine,
    bytes: u64,
) -> thread::JoinHandle<Result<Reservation>> {
    let budget = Arc::clone(budget);
    thread::spawn(move || budget.try_reserve(line, bytes))
}

/// With nothing held, each line can reserve all that the floors of the others leave, and not one
/// byte more. So `committed` is back at the floors, neither over nor under.
fn nothing_is_lost(budget: &Arc<Budget>) {
    let usage = budget.usage();
    assert_eq!(usage.used_total, 0);
    let floors: u64 = usage.lines.iter().map(|line| line.floor).sum();
    for line in &usage.lines {
        assert_eq!(line.used, 0, "{:?}", line.line);
        if line.line == Cache {
            continue;
        }
        let most = usage.total - (floors - line.floor);
        assert!(
            budget.try_reserve(line.line, most).is_ok(),
            "{:?}",
            line.line
        );
        assert!(
            budget.try_reserve(line.line, most + 1).is_err(),
            "{:?}",
            line.line
        );
    }
}

/// `committed` as the counts of the lines give it, which must fit in the total.
fn committed_fits(budget: &Budget) {
    let usage = budget.usage();
    let committed: u64 = usage
        .lines
        .iter()
        .map(|line| match line.line {
            Cache => line.floor,
            _ => line.used.max(line.floor),
        })
        .sum();
    assert!(committed <= usage.total, "{usage:?}");
    assert!(usage.used_total <= usage.total, "{usage:?}");
}

#[test]
fn two_threads_race_for_the_last_bytes_and_exactly_one_wins() {
    for (first, second) in [(Query, Query), (Query, Connections), (Query, Cache)] {
        loom::model(move || {
            let budget = Budget::new(20, &[(Process, 10)]);
            // Process uses its floor, so 10 bytes are left for everyone.
            let process = budget.try_reserve(Process, 10).unwrap();
            let one = reserve(&budget, first, 10);
            let other = reserve(&budget, second, 10);
            let one = one.join().unwrap();
            let other = other.join().unwrap();
            assert!(one.is_ok() != other.is_ok(), "{one:?} {other:?}");
            assert_eq!(budget.usage().used_total, 20);
            drop((process, one, other));
            nothing_is_lost(&budget);
        });
    }
}

#[test]
fn reserve_against_drop_never_loses_a_byte() {
    // Requests that fit whenever they come, only after the drop, and never.
    for (line, bytes) in [(Query, 5), (Query, 15), (Query, 25), (Connections, 15)] {
        loom::model(move || {
            let budget = Budget::new(30, &[(Query, 10), (Connections, 10)]);
            let held = budget.try_reserve(Query, 20).unwrap();
            let dropping = thread::spawn(move || drop(held));
            let reserving = reserve(&budget, line, bytes);
            dropping.join().unwrap();
            let got = reserving.join().unwrap();
            committed_fits(&budget);
            drop(got);
            nothing_is_lost(&budget);
        });
    }
}

#[test]
fn two_lines_growing_past_their_floors_never_commit_over_the_total() {
    for (by, winners) in [(5, 2), (8, 1), (10, 1), (11, 0)] {
        loom::model(move || {
            let budget = Budget::new(30, &[(Query, 10), (Connections, 10)]);
            let grow = |line| {
                let mut held = budget.try_reserve(line, 10).unwrap();
                thread::spawn(move || (held.grow(by).is_ok(), held))
            };
            let one = grow(Query);
            let other = grow(Connections);
            let (one_grew, one) = one.join().unwrap();
            let (other_grew, other) = other.join().unwrap();
            assert_eq!(u32::from(one_grew) + u32::from(other_grew), winners);
            assert_eq!(one.bytes(), if one_grew { 10 + by } else { 10 });
            assert_eq!(other.bytes(), if other_grew { 10 + by } else { 10 });
            committed_fits(&budget);
            drop((one, other));
            nothing_is_lost(&budget);
        });
    }
}

/// Three threads: a request that can never fit, a release on its line, and another line asking for
/// more than the first line's floor leaves. The release must not give back room that the failing
/// request never took.
#[test]
fn a_release_beside_a_failing_request_does_not_open_another_lines_floor() {
    loom::model(|| {
        let budget = Budget::new(20, &[(Query, 10)]);
        let held = budget.try_reserve(Query, 10).unwrap();
        let too_much = reserve(&budget, Query, 25);
        let dropping = thread::spawn(move || drop(held));
        let other = reserve(&budget, Connections, 11);
        dropping.join().unwrap();
        assert!(too_much.join().unwrap().is_err());
        let other = other.join().unwrap();
        assert!(other.is_err(), "took the floor of Query: {other:?}");
        nothing_is_lost(&budget);
    });
}

/// A request far too big is refused. While that happens it must not make its line refuse what the
/// line's floor holds.
#[test]
fn a_request_being_refused_does_not_cost_its_line_the_floor() {
    loom::model(|| {
        let budget = Budget::new(20, &[(Query, 10), (Connections, 10)]);
        let too_much = reserve(&budget, Query, 100);
        let within = reserve(&budget, Query, 10);
        assert!(too_much.join().unwrap().is_err());
        let within = within.join().unwrap();
        assert!(within.is_ok(), "{within:?}");
    });
}
