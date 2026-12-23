//! The one memory budget every large allocation goes through (contracts B2).
//!
//! Each [`BudgetLine`] has a floor: bytes it is sure to get. `committed` is the cache's floor plus,
//! for every other line, the larger of its floor and what it uses. It never passes the total, so no
//! line can take another's floor. The cache may borrow whatever is not in use, because it can give
//! it back: a request that finds no room asks the pressure hook for it.
//!
//! `committed` rises before a line's use does and falls after it, so at no moment is it less than
//! the lines' use calls for. Every rise is checked against the total.
//!
//! The counters guard no memory of their own, so only their order with each other matters, and
//! every access is `SeqCst`. No lock is taken unless a request has found no room, or to set the
//! hook.

use crate::error::{Error, Result};
use crate::sync::Ordering::SeqCst;
use crate::sync::{Arc, AtomicU64, Mutex, MutexGuard};
use std::sync::PoisonError;

/// What memory is used for (spec 6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BudgetLine {
    WriteBuffer,
    BranchMeta,
    VectorCentres,
    TopIndex,
    Process,
    Cache,
    Query,
    Connections,
}

/// In the order of the enum, so that a line is its own index.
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

/// How often one request asks the hook for room.
const MAX_ASKS: u32 = 8;

type Shrink = Arc<dyn Fn(u64) -> u64 + Send + Sync>;

pub struct Budget {
    total: u64,
    floors: [u64; LINES.len()],
    used: [AtomicU64; LINES.len()],
    peaks: [AtomicU64; LINES.len()],
    committed: AtomicU64,
    total_used: AtomicU64,
    peak_total: AtomicU64,
    hook: Mutex<Option<Shrink>>,
}

/// Bytes held on one line. Dropping it gives them back.
#[derive(Debug)]
pub struct Reservation {
    budget: Arc<Budget>,
    line: BudgetLine,
    bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineUsage {
    pub line: BudgetLine,
    pub floor: u64,
    pub used: u64,
    pub peak: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BudgetUsage {
    pub total: u64,
    pub used_total: u64,
    pub peak_total: u64,
    pub lines: Vec<LineUsage>,
}

impl Budget {
    /// A budget of `total` bytes, with the bytes each line is sure to get.
    ///
    /// # Panics
    ///
    /// When the floors add up to more than `total`, or one line has two. It is called once, at
    /// start-up, with numbers that have been checked.
    pub fn new(total: u64, floors: &[(BudgetLine, u64)]) -> Arc<Budget> {
        let sum = floors
            .iter()
            .try_fold(0u64, |sum, &(_, floor)| sum.checked_add(floor));
        assert!(
            sum.is_some_and(|sum| sum <= total),
            "the floors of the memory budget add up to more than its total of {total} bytes"
        );
        let mut of_line = [None; LINES.len()];
        for &(line, floor) in floors {
            let second = of_line[line as usize].replace(floor);
            assert!(
                second.is_none(),
                "the memory budget has two floors for {line:?}"
            );
        }
        Arc::new(Budget {
            total,
            floors: of_line.map(Option::unwrap_or_default),
            used: std::array::from_fn(|_| AtomicU64::new(0)),
            peaks: std::array::from_fn(|_| AtomicU64::new(0)),
            committed: AtomicU64::new(sum.unwrap_or_default()),
            total_used: AtomicU64::new(0),
            peak_total: AtomicU64::new(0),
            hook: Mutex::new(None),
        })
    }

    /// Reserves bytes, or fails with `OverBudget` after asking the cache to shrink.
    pub fn try_reserve(self: &Arc<Self>, line: BudgetLine, bytes: u64) -> Result<Reservation> {
        self.take(line, bytes)?;
        Ok(Reservation {
            budget: Arc::clone(self),
            line,
            bytes,
        })
    }

    /// Sets the hook that frees memory: it gets the bytes wanted and returns the bytes freed. It
    /// replaces any earlier one.
    ///
    /// The hook frees memory by dropping or shrinking reservations. It must not reserve on a line
    /// other than the cache's: finding no room, that would call the hook again. The budget keeps
    /// it, so it must not own the budget strongly.
    pub fn on_pressure(&self, shrink: Box<dyn Fn(u64) -> u64 + Send + Sync>) {
        let old = self.hook().replace(Arc::from(shrink));
        // Outside the lock: dropping a hook may run any code.
        drop(old);
    }

    /// Used and peak bytes of every line. The numbers are read one after another, so while others
    /// reserve and release they may not add up.
    pub fn usage(&self) -> BudgetUsage {
        BudgetUsage {
            total: self.total,
            used_total: self.total_used.load(SeqCst),
            peak_total: self.peak_total.load(SeqCst),
            lines: LINES
                .iter()
                .map(|&line| LineUsage {
                    line,
                    floor: self.floors[line as usize],
                    used: self.used[line as usize].load(SeqCst),
                    peak: self.peaks[line as usize].load(SeqCst),
                })
                .collect(),
        }
    }

    fn take(&self, line: BudgetLine, bytes: u64) -> Result<()> {
        let over = Error::OverBudget {
            line,
            wanted: bytes,
        };
        let Some(used) = self.claim(line, bytes) else {
            return Err(over);
        };
        let Some(total_used) = self.add_to_total(line, bytes) else {
            self.unclaim(line, bytes);
            return Err(over);
        };
        self.peaks[line as usize].fetch_max(used, SeqCst);
        self.peak_total.fetch_max(total_used, SeqCst);
        Ok(())
    }

    /// Commits what the bytes add above the line's floor, then raises the line's use. Gives the
    /// line's new use.
    ///
    /// In this order `committed` is never less than the lines' use calls for: it rises before a use
    /// does and falls after. The other order lets a release count on bytes not yet committed.
    fn claim(&self, line: BudgetLine, bytes: u64) -> Option<u64> {
        let at = line as usize;
        if line == BudgetLine::Cache {
            let before = add_within(&self.used[at], bytes, u64::MAX).ok()?;
            return Some(before + bytes);
        }
        let mut before = self.used[at].load(SeqCst);
        loop {
            let used = before.checked_add(bytes)?;
            let part = self.above(at, used) - self.above(at, before);
            if add_within(&self.committed, part, self.total).is_err() {
                // A use that has changed since may call for less.
                let now = self.used[at].load(SeqCst);
                if now == before {
                    return None;
                }
                before = now;
                continue;
            }
            match self.used[at].compare_exchange(before, used, SeqCst, SeqCst) {
                Ok(_) => return Some(used),
                Err(now) => {
                    self.committed.fetch_sub(part, SeqCst);
                    before = now;
                }
            }
        }
    }

    /// Takes `bytes` that are held off the line, then off what it committed above its floor.
    fn unclaim(&self, line: BudgetLine, bytes: u64) {
        let at = line as usize;
        let was = self.used[at].fetch_sub(bytes, SeqCst);
        if line != BudgetLine::Cache {
            let back = self.above(at, was) - self.above(at, was - bytes);
            self.committed.fetch_sub(back, SeqCst);
        }
    }

    fn above(&self, at: usize, used: u64) -> u64 {
        used.saturating_sub(self.floors[at])
    }

    /// Counts the bytes in the total, asking the hook for room if there is none. Gives the new
    /// total in use.
    fn add_to_total(&self, line: BudgetLine, bytes: u64) -> Option<u64> {
        let mut asked = 0;
        loop {
            let in_use = match add_within(&self.total_used, bytes, self.total) {
                Ok(before) => return Some(before + bytes),
                Err(in_use) => in_use,
            };
            // The cache is what gives room back, so it never asks.
            if line == BudgetLine::Cache || asked == MAX_ASKS {
                return None;
            }
            let missing = in_use.checked_add(bytes)? - self.total;
            // The lock is let go before the call: the hook releases reservations.
            let shrink = self.hook().clone()?;
            shrink(missing);
            asked += 1;
        }
    }

    fn release(&self, line: BudgetLine, bytes: u64) {
        self.unclaim(line, bytes);
        self.total_used.fetch_sub(bytes, SeqCst);
    }

    fn hook(&self) -> MutexGuard<'_, Option<Shrink>> {
        self.hook.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Adds `by` unless the counter would overflow or pass `limit`. Gives the value before, or the
/// value that had no room.
fn add_within(counter: &AtomicU64, by: u64, limit: u64) -> std::result::Result<u64, u64> {
    let mut now = counter.load(SeqCst);
    loop {
        let Some(next) = now.checked_add(by).filter(|&next| next <= limit) else {
            return Err(now);
        };
        match counter.compare_exchange(now, next, SeqCst, SeqCst) {
            Ok(_) => return Ok(now),
            Err(other) => now = other,
        }
    }
}

impl std::fmt::Debug for Budget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Budget")
            .field("total", &self.total)
            .finish_non_exhaustive()
    }
}

impl Reservation {
    /// Holds `by` more bytes. On failure the reservation keeps its old size.
    pub fn grow(&mut self, by: u64) -> Result<()> {
        self.budget.take(self.line, by)?;
        // No more than the line's use, which did not overflow.
        self.bytes += by;
        Ok(())
    }

    /// Gives back `by` bytes, or everything if it holds less.
    pub fn shrink(&mut self, by: u64) {
        let by = by.min(self.bytes);
        self.budget.release(self.line, by);
        self.bytes -= by;
    }

    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.budget.release(self.line, self.bytes);
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;
    use std::sync::atomic::{AtomicU32, Ordering};

    use BudgetLine::{BranchMeta, Cache, Connections, Query, WriteBuffer};

    fn over(line: BudgetLine, wanted: u64) -> Error {
        Error::OverBudget { line, wanted }
    }

    fn line(budget: &Budget, line: BudgetLine) -> LineUsage {
        budget.usage().lines[line as usize].clone()
    }

    /// A hook that counts its calls and takes what `frees` says from the cache's reservation.
    fn cache_hook(
        budget: &Budget,
        cache: Reservation,
        frees: impl Fn(u64) -> u64 + Send + Sync + 'static,
    ) -> Arc<AtomicU32> {
        let calls = Arc::new(AtomicU32::new(0));
        let counted = Arc::clone(&calls);
        let cache = StdMutex::new(cache);
        budget.on_pressure(Box::new(move |wanted| {
            counted.fetch_add(1, Ordering::Relaxed);
            let freed = frees(wanted);
            cache.lock().unwrap().shrink(freed);
            freed
        }));
        calls
    }

    #[test]
    fn a_line_is_its_own_index() {
        for (index, line) in LINES.into_iter().enumerate() {
            assert_eq!(line as usize, index);
        }
    }

    #[test]
    fn the_floors_are_kept_and_the_cache_borrows_the_rest() {
        let budget = Budget::new(100, &[(WriteBuffer, 30), (BranchMeta, 20), (Cache, 10)]);
        // Query has no floor: it gets what no floor holds.
        assert_eq!(budget.try_reserve(Query, 41).unwrap_err(), over(Query, 41));
        let query = budget.try_reserve(Query, 40).unwrap();
        // The other lines' floors are still theirs.
        let buffer = budget.try_reserve(WriteBuffer, 30).unwrap();
        let branches = budget.try_reserve(BranchMeta, 20).unwrap();
        assert!(budget.try_reserve(WriteBuffer, 1).is_err());
        // The cache's floor is all that is left.
        let cache = budget.try_reserve(Cache, 10).unwrap();
        assert!(budget.try_reserve(Cache, 1).is_err());
        drop((query, buffer, branches, cache));

        // Unused, everything can be lent to the cache.
        let cache = budget.try_reserve(Cache, 100).unwrap();
        assert_eq!(budget.usage().used_total, 100);
        drop(cache);
        assert_eq!(budget.usage().used_total, 0);
    }

    #[test]
    fn a_line_grows_past_its_floor_into_what_is_free_and_gives_it_back() {
        let budget = Budget::new(100, &[(Query, 30), (Connections, 30)]);
        let mut query = budget.try_reserve(Query, 70).unwrap();
        assert!(budget.try_reserve(Connections, 31).is_err());
        query.shrink(20);
        assert_eq!(query.bytes(), 50);
        let connections = budget.try_reserve(Connections, 50).unwrap();
        assert_eq!(query.grow(1), Err(over(Query, 1)));
        assert_eq!(query.bytes(), 50);
        drop(connections);
        assert_eq!(query.grow(20), Ok(()));
        assert_eq!(query.bytes(), 70);
    }

    #[test]
    fn shrink_stops_at_what_is_held_and_drop_gives_back_the_rest() {
        let budget = Budget::new(100, &[]);
        let mut one = budget.try_reserve(Query, 30).unwrap();
        let other = budget.try_reserve(Query, 5).unwrap();
        one.shrink(1_000);
        assert_eq!(one.bytes(), 0);
        assert_eq!(line(&budget, Query).used, 5);
        one.shrink(u64::MAX);
        assert_eq!(one.grow(7), Ok(()));
        drop(one);
        assert_eq!(line(&budget, Query).used, 5);
        drop(other);
        assert_eq!(budget.usage().used_total, 0);
    }

    #[test]
    fn nothing_and_everything() {
        let budget = Budget::new(u64::MAX, &[(Query, u64::MAX)]);
        let everything = budget.try_reserve(Query, u64::MAX).unwrap();
        assert!(budget.try_reserve(Query, 0).is_ok());
        for any in LINES {
            assert_eq!(
                budget.try_reserve(any, 1).unwrap_err(),
                over(any, 1),
                "{any:?}"
            );
        }
        drop(everything);
        let none = Budget::new(0, &[]);
        assert!(none.try_reserve(Cache, 0).is_ok());
        assert!(none.try_reserve(Cache, 1).is_err());
    }

    #[test]
    fn peaks_stay_after_the_bytes_are_gone_and_a_refusal_leaves_none() {
        let budget = Budget::new(100, &[(Query, 10)]);
        let query = budget.try_reserve(Query, 60).unwrap();
        let cache = budget.try_reserve(Cache, 40).unwrap();
        assert!(budget.try_reserve(Query, 1).is_err());
        drop((query, cache));
        let usage = budget.usage();
        assert_eq!(
            (usage.total, usage.used_total, usage.peak_total),
            (100, 0, 100)
        );
        assert_eq!(
            line(&budget, Query),
            LineUsage {
                line: Query,
                floor: 10,
                used: 0,
                peak: 60
            }
        );
        assert_eq!(line(&budget, Cache).peak, 40);
        assert_eq!(usage.lines.len(), LINES.len());
    }

    #[test]
    fn a_request_without_room_asks_the_hook_for_what_is_missing() {
        let budget = Budget::new(100, &[(Query, 50)]);
        let kept = budget.try_reserve(Connections, 20).unwrap();
        let cache = budget.try_reserve(Cache, 70).unwrap();
        let asked = Arc::new(AtomicU64::new(0));
        let seen = Arc::clone(&asked);
        let calls = cache_hook(&budget, cache, move |wanted| {
            seen.store(wanted, SeqCst);
            wanted
        });
        // 10 are free, so 25 of the 35 are missing.
        let query = budget.try_reserve(Query, 35).unwrap();
        assert_eq!(asked.load(SeqCst), 25);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert_eq!(budget.usage().used_total, 100);
        drop((kept, query));
    }

    #[test]
    fn the_hook_is_asked_at_most_8_times() {
        for (bytes, fits) in [(8, true), (9, false)] {
            let budget = Budget::new(100, &[(Query, 50)]);
            let cache = budget.try_reserve(Cache, 100).unwrap();
            let calls = cache_hook(&budget, cache, |_| 1);
            assert_eq!(budget.try_reserve(Query, bytes).is_ok(), fits);
            assert_eq!(calls.load(Ordering::Relaxed), 8, "{bytes}");
        }
    }

    #[test]
    fn a_hook_that_frees_nothing_gives_over_budget() {
        let budget = Budget::new(100, &[(Query, 50)]);
        let cache = budget.try_reserve(Cache, 100).unwrap();
        let calls = cache_hook(&budget, cache, |_| 0);
        let before = budget.usage();
        assert_eq!(budget.try_reserve(Query, 1).unwrap_err(), over(Query, 1));
        assert_eq!(calls.load(Ordering::Relaxed), 8);
        assert_eq!(budget.usage(), before);
    }

    #[test]
    fn the_hook_is_not_asked_for_the_cache_or_for_what_the_floors_forbid() {
        let budget = Budget::new(100, &[(Query, 50)]);
        let cache = budget.try_reserve(Cache, 100).unwrap();
        let calls = cache_hook(&budget, cache, |wanted| wanted);
        assert!(budget.try_reserve(Cache, 1).is_err());
        assert!(budget.try_reserve(Connections, 51).is_err());
        assert_eq!(calls.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_second_hook_replaces_the_first_and_no_lock_is_held_during_a_call() {
        let budget = Budget::new(10, &[(Query, 5)]);
        let _cache = budget.try_reserve(Cache, 10).unwrap();
        budget.on_pressure(Box::new(|_| panic!("replaced, so never called")));
        let weak = std::sync::Arc::downgrade(&budget);
        budget.on_pressure(Box::new(move |_| {
            // Would wait for ever if the hook's own lock were held.
            let budget = weak.upgrade().unwrap();
            budget.on_pressure(Box::new(|_| 0));
            0
        }));
        assert!(budget.try_reserve(Query, 1).is_err());
    }

    #[test]
    #[should_panic(expected = "more than its total of 10 bytes")]
    fn floors_over_the_total_are_a_mistake_of_the_caller() {
        Budget::new(10, &[(Query, 6), (Cache, 5)]);
    }

    #[test]
    #[should_panic(expected = "more than its total")]
    fn so_are_floors_that_overflow() {
        Budget::new(u64::MAX, &[(Query, u64::MAX), (Cache, 1)]);
    }

    #[test]
    #[should_panic(expected = "two floors for Query")]
    fn so_are_two_floors_for_one_line() {
        Budget::new(10, &[(Query, 1), (Query, 1)]);
    }
}
