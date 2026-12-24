//! The memory budget under random use from eight threads, and at its limits.
//!
//! `TEST_SEED=<n>` gives the same budgets and requests again. How the threads meet is up to the
//! machine; `loom_budget.rs` tries every way for the small cases.

#![cfg(not(loom))]

use base::sync::Arc;
use base::{Budget, BudgetLine, Error, Reservation};
use proptest::prelude::*;
use proptest::sample::select;
use proptest::test_runner::{Config, RngSeed, TestCaseResult, TestRunner};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Barrier, Mutex};

const LINES: [BudgetLine; 8] = [
    BudgetLine::WriteBuffer,
    BudgetLine::BranchMeta,
    BudgetLine::VectorCentres,
    BudgetLine::TopIndex,
    BudgetLine::Process,
    BudgetLine::Cache,
    BudgetLine::Query,
    BudgetLine::Connections,
];

fn check<S: Strategy>(strategy: S, test: impl Fn(S::Value) -> TestCaseResult) {
    let seed: u64 =
        std::env::var("TEST_SEED").map_or(1, |text| text.parse().expect("TEST_SEED is a number"));
    let config = Config {
        rng_seed: RngSeed::Fixed(seed),
        failure_persistence: None,
        ..Config::default()
    };
    if let Err(error) = TestRunner::new(config).run(&strategy, test) {
        panic!("TEST_SEED={seed}: {error}");
    }
}

/// A total and floors that fit in it.
#[derive(Clone, Debug)]
struct Shape {
    total: u64,
    floors: [u64; 8],
}

impl Shape {
    fn budget(&self) -> Arc<Budget> {
        let floors: Vec<_> = LINES.into_iter().zip(self.floors).collect();
        Budget::new(self.total, &floors)
    }

    fn floor(&self, line: BudgetLine) -> u64 {
        self.floors[line as usize]
    }
}

fn shape() -> impl Strategy<Value = Shape> {
    let floors = proptest::array::uniform8(prop_oneof![Just(0u64), 1u64..200]);
    (floors, 0u64..1_000).prop_map(|(floors, spare)| Shape {
        total: floors.iter().sum::<u64>() + spare,
        floors,
    })
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Reserve(BudgetLine, u64),
    Grow(usize, u64),
    Shrink(usize, u64),
    Drop(usize),
}

/// Sizes around the limits, now and then far past them.
fn size() -> impl Strategy<Value = u64> {
    prop_oneof![8 => 0u64..300, 2 => 300u64..3_000, 1 => Just(u64::MAX)]
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (select(&LINES[..]), size()).prop_map(|(line, bytes)| Op::Reserve(line, bytes)),
        2 => (any::<usize>(), size()).prop_map(|(at, by)| Op::Grow(at, by)),
        1 => (any::<usize>(), size()).prop_map(|(at, by)| Op::Shrink(at, by)),
        2 => any::<usize>().prop_map(Op::Drop),
    ]
}

type Held = Vec<(BudgetLine, Reservation)>;

/// Runs one thread's requests. Half of the cache's reservations go where the hook can take them.
fn work(budget: &Arc<Budget>, ops: &[Op], cache: &Mutex<Vec<Reservation>>) -> Held {
    let total = budget.usage().total;
    let mut held = Held::new();
    for &op in ops {
        match op {
            Op::Reserve(line, bytes) => {
                if let Ok(got) = budget.try_reserve(line, bytes) {
                    assert_eq!(got.bytes(), bytes);
                    if line == BudgetLine::Cache && bytes % 2 == 0 {
                        cache.lock().unwrap().push(got);
                    } else {
                        held.push((line, got));
                    }
                }
            }
            Op::Grow(at, by) => {
                if let Some(one) = pick(&mut held, at) {
                    let before = one.bytes();
                    let after = match one.grow(by) {
                        Ok(()) => before + by,
                        Err(_) => before,
                    };
                    assert_eq!(one.bytes(), after);
                }
            }
            Op::Shrink(at, by) => {
                if let Some(one) = pick(&mut held, at) {
                    let before = one.bytes();
                    one.shrink(by);
                    assert_eq!(one.bytes(), before.saturating_sub(by));
                }
            }
            Op::Drop(at) => {
                if !held.is_empty() {
                    held.swap_remove(at % held.len());
                }
            }
        }
        assert!(budget.usage().used_total <= total);
    }
    held
}

fn pick(held: &mut Held, at: usize) -> Option<&mut Reservation> {
    let len = held.len();
    Some(&mut held.get_mut(at.checked_rem(len)?)?.1)
}

/// What a hook does: drops entries until enough is free.
fn evict(cache: &Mutex<Vec<Reservation>>, wanted: u64) -> u64 {
    let mut cache = cache.lock().unwrap();
    let mut freed = 0;
    while freed < wanted {
        let Some(entry) = cache.pop() else { break };
        freed += entry.bytes();
    }
    freed
}

/// With nothing held, every line is at 0 and can reserve exactly what the other floors leave: no
/// byte has been lost and none invented.
fn nothing_is_left(budget: &Arc<Budget>, shape: &Shape) -> TestCaseResult {
    let usage = budget.usage();
    prop_assert_eq!(usage.used_total, 0);
    prop_assert!(usage.peak_total <= shape.total);
    let floors: u64 = shape.floors.iter().sum();
    for line in &usage.lines {
        prop_assert_eq!(line.used, 0, "{:?}", line.line);
        if line.line == BudgetLine::Cache {
            continue;
        }
        let most = shape.total - (floors - shape.floor(line.line));
        prop_assert!(
            budget.try_reserve(line.line, most).is_ok(),
            "{:?}",
            line.line
        );
        let more = budget.try_reserve(line.line, most + 1);
        prop_assert!(more.is_err(), "{:?}", line.line);
    }
    Ok(())
}

#[test]
#[allow(clippy::disallowed_methods)]
fn eight_threads_never_pass_the_total_and_leave_nothing_behind() {
    let ops = proptest::array::uniform8(proptest::collection::vec(op(), 0..60));
    check((shape(), ops, any::<bool>()), |(shape, ops, with_hook)| {
        let budget = shape.budget();
        let cache = Arc::new(Mutex::new(Vec::new()));
        if with_hook {
            let entries = Arc::clone(&cache);
            budget.on_pressure(Box::new(move |wanted| evict(&entries, wanted)));
        }
        let start = Barrier::new(ops.len());
        let held: Held = std::thread::scope(|scope| {
            let threads: Vec<_> = ops
                .iter()
                .map(|ops| {
                    let (budget, cache, start) = (&budget, &cache, &start);
                    scope.spawn(move || {
                        start.wait();
                        work(budget, ops, cache)
                    })
                })
                .collect();
            threads
                .into_iter()
                .flat_map(|thread| thread.join().unwrap())
                .collect()
        });

        let usage = budget.usage();
        let entries = cache.lock().unwrap();
        for line in &usage.lines {
            let mut owned: u64 = held
                .iter()
                .filter(|(of, _)| *of == line.line)
                .map(|(_, one)| one.bytes())
                .sum();
            if line.line == BudgetLine::Cache {
                owned += entries.iter().map(Reservation::bytes).sum::<u64>();
            }
            prop_assert_eq!(line.used, owned, "{:?}", line.line);
        }
        drop(entries);
        // What `committed` stands for fits in the total.
        let committed: u64 = usage
            .lines
            .iter()
            .map(|line| match line.line {
                BudgetLine::Cache => line.floor,
                _ => line.used.max(line.floor),
            })
            .sum();
        prop_assert!(committed <= shape.total, "{:?}", usage);
        prop_assert!(usage.used_total <= shape.total);

        drop(held);
        cache.lock().unwrap().clear();
        nothing_is_left(&budget, &shape)
    });
}

#[test]
fn with_the_cache_holding_everything_a_floor_is_had_by_asking_it() {
    let lines: Vec<_> = LINES
        .into_iter()
        .filter(|&line| line != BudgetLine::Cache)
        .collect();
    check(
        (shape(), select(lines), any::<u64>()),
        |(shape, line, part)| {
            let floor = shape.floor(line);
            prop_assume!(floor > 0);
            let bytes = 1 + part % floor;
            let budget = shape.budget();
            let all = budget.try_reserve(BudgetLine::Cache, shape.total);
            let all = Arc::new(Mutex::new(all.expect("nothing else is held")));
            let asked = Arc::new(AtomicU64::new(0));
            let (cache, seen) = (Arc::clone(&all), Arc::clone(&asked));
            budget.on_pressure(Box::new(move |wanted| {
                seen.fetch_add(wanted, Ordering::Relaxed);
                cache.lock().unwrap().shrink(wanted);
                wanted
            }));
            let got = budget.try_reserve(line, bytes);
            prop_assert!(got.is_ok(), "{:?}", got);
            prop_assert_eq!(asked.load(Ordering::Relaxed), bytes);
            prop_assert_eq!(budget.usage().used_total, shape.total);
            // Ends the cycle of the budget, its hook and the cache's reservation.
            budget.on_pressure(Box::new(|_| 0));
            Ok(())
        },
    );
}

/// A budget with something on some lines, and the rest of it lent to the cache.
fn filled(shape: &Shape, sizes: &[u64; 8]) -> (Arc<Budget>, Vec<Reservation>) {
    let budget = shape.budget();
    let mut held: Vec<Reservation> = LINES
        .into_iter()
        .zip(sizes)
        .filter_map(|(line, &bytes)| budget.try_reserve(line, bytes).ok())
        .collect();
    let free = shape.total - budget.usage().used_total;
    held.push(budget.try_reserve(BudgetLine::Cache, free).expect("free"));
    (budget, held)
}

#[test]
fn a_hook_that_frees_nothing_gives_over_budget_and_changes_nothing() {
    let sizes = proptest::array::uniform8(0u64..300);
    let strategy = (shape(), sizes, select(&LINES[..]), 1u64..500);
    check(strategy, |(shape, sizes, line, bytes)| {
        let (budget, _held) = filled(&shape, &sizes);
        budget.on_pressure(Box::new(|_| 0));
        let before = budget.usage();
        let got = budget.try_reserve(line, bytes);
        prop_assert_eq!(
            got.err(),
            Some(Error::OverBudget {
                line,
                wanted: bytes
            })
        );
        prop_assert_eq!(budget.usage(), before);
        Ok(())
    });
}

#[test]
fn u64_max_bytes_is_over_budget_on_every_line() {
    let sizes = proptest::array::uniform8(0u64..300);
    check((shape(), sizes), |(shape, sizes)| {
        let (budget, mut held) = filled(&shape, &sizes);
        budget.on_pressure(Box::new(|_| panic!("no hook can make room for this")));
        let before = budget.usage();
        let wanted = u64::MAX;
        for line in LINES {
            let got = budget.try_reserve(line, wanted);
            prop_assert_eq!(got.err(), Some(Error::OverBudget { line, wanted }));
        }
        for one in &mut held {
            let bytes = one.bytes();
            prop_assert!(one.grow(wanted).is_err());
            prop_assert_eq!(one.bytes(), bytes);
        }
        prop_assert_eq!(budget.usage(), before);
        Ok(())
    });
}
