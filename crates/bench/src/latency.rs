//! A latency histogram with a table of fixed size.
//!
//! Values are nanoseconds. Below 128 each value has a bucket of its own. Above that, each power
//! of two is split into 128 equal buckets, up to 2^40 (18 minutes), so the middle of a bucket is
//! within 1/256 of every value in it. The layout is that of Gil Tene's HdrHistogram with 7 bits
//! of precision; the code is our own.

use base::{Error, Result};
use serde::{Deserialize, Serialize};

/// Each power of two has `2^SUB_BITS` buckets.
const SUB_BITS: u32 = 7;
/// Values from `2^MAX_BITS` on do not fit the table.
const MAX_BITS: u32 = 40;
/// 128 buckets for the values below 128, then 128 for each power of two from 2^7 to 2^39.
const BUCKETS: usize = ((MAX_BITS - SUB_BITS + 1) as usize) << SUB_BITS;
/// With fewer values than this beyond a quantile, it is not reported.
const MIN_BEYOND: u64 = 10;

/// Latencies in nanoseconds.
#[derive(Clone)]
pub struct Histogram {
    /// One count for each bucket. It never grows.
    counts: Box<[u64]>,
    count: u64,
    max: u64,
    sum: u64,
    clamped: u64,
}

/// What a histogram holds, in a form a file can keep.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Buckets {
    /// Bucket number and count of every bucket that holds a value, in rising order.
    pub counts: Vec<(u32, u64)>,
    /// The largest value, exactly.
    pub max: u64,
    pub sum: u64,
    /// Values too large for the table, counted in its last bucket.
    pub clamped: u64,
}

impl Default for Histogram {
    fn default() -> Histogram {
        Histogram {
            counts: vec![0; BUCKETS].into_boxed_slice(),
            count: 0,
            max: 0,
            sum: 0,
            clamped: 0,
        }
    }
}

impl std::fmt::Debug for Histogram {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Histogram")
            .field("count", &self.count)
            .field("max", &self.max)
            .field("clamped", &self.clamped)
            .finish_non_exhaustive()
    }
}

impl Histogram {
    pub fn new() -> Histogram {
        Histogram::default()
    }

    /// A value of 2^40 or more goes into the last bucket and raises the clamped count. The
    /// maximum and the mean keep it as it is.
    pub fn record(&mut self, ns: u64) {
        let bucket = if ns >> MAX_BITS == 0 {
            bucket_of(ns)
        } else {
            self.clamped = self.clamped.saturating_add(1);
            BUCKETS - 1
        };
        if let Some(count) = self.counts.get_mut(bucket) {
            *count = count.saturating_add(1);
        }
        self.count = self.count.saturating_add(1);
        self.max = self.max.max(ns);
        self.sum = self.sum.saturating_add(ns);
    }

    /// Adds the values of `other`.
    pub fn merge(&mut self, other: &Histogram) {
        for (mine, theirs) in self.counts.iter_mut().zip(&other.counts) {
            *mine = mine.saturating_add(*theirs);
        }
        self.count = self.count.saturating_add(other.count);
        self.max = self.max.max(other.max);
        self.sum = self.sum.saturating_add(other.sum);
        self.clamped = self.clamped.saturating_add(other.clamped);
    }

    /// The value at rank `ceil(q * count)`, as the middle of its bucket and never above the
    /// largest value. `None` when fewer than 10 values lie beyond the quantile, which is too few
    /// to say (p99 needs 1,000 values, p99.9 needs 10,000), or when `q` is not from 0 to 1.
    pub fn quantile(&self, q: f64) -> Option<u64> {
        if !(0.0..=1.0).contains(&q) {
            return None;
        }
        // The small term undoes the rounding of `1.0 - q`: 10,000 values times 0.001 is 10.
        let beyond = (self.count as f64 * (1.0 - q) + 1e-6).floor() as u64;
        if beyond < MIN_BEYOND {
            return None;
        }
        let rank = self.count.saturating_sub(beyond).max(1);
        let mut seen = 0u64;
        for (bucket, count) in self.counts.iter().enumerate() {
            seen = seen.saturating_add(*count);
            if seen >= rank {
                return Some(middle_of(bucket).min(self.max));
            }
        }
        None
    }

    pub fn count(&self) -> u64 {
        self.count
    }

    /// The largest value, exactly.
    pub fn max(&self) -> Option<u64> {
        (self.count > 0).then_some(self.max)
    }

    pub fn mean(&self) -> Option<f64> {
        (self.count > 0).then(|| self.sum as f64 / self.count as f64)
    }

    pub fn buckets(&self) -> Buckets {
        let counts = self.counts.iter().enumerate();
        Buckets {
            counts: counts
                .filter(|(_, count)| **count > 0)
                .map(|(bucket, count)| (bucket as u32, *count))
                .collect(),
            max: self.max,
            sum: self.sum,
            clamped: self.clamped,
        }
    }

    /// Refuses, as `Corrupt`, what no histogram holds. The offset is that of the bad entry in
    /// `counts`, or their number when the summary does not fit them.
    pub fn from_buckets(buckets: &Buckets) -> Result<Histogram> {
        let corrupt = |entry: usize| Error::Corrupt {
            what: "histogram",
            file: String::new(),
            offset: entry as u64,
        };
        let mut histogram = Histogram::new();
        let mut top = None;
        for (entry, &(bucket, count)) in buckets.counts.iter().enumerate() {
            let bucket = bucket as usize;
            if count == 0 || top.is_some_and(|top| bucket <= top) {
                return Err(corrupt(entry));
            }
            let slot = histogram.counts.get_mut(bucket);
            *slot.ok_or_else(|| corrupt(entry))? = count;
            let total = histogram.count.checked_add(count);
            histogram.count = total.ok_or_else(|| corrupt(entry))?;
            top = Some(bucket);
        }
        // The largest value lies in the highest bucket that holds any.
        let fits = match top {
            None => buckets.max == 0 && buckets.sum == 0 && buckets.clamped == 0,
            Some(top) if buckets.max >> MAX_BITS == 0 => {
                buckets.clamped == 0 && bucket_of(buckets.max) == top
            }
            Some(top) => {
                let last = histogram.counts.last().copied().unwrap_or(0);
                top == BUCKETS - 1 && (1..=last).contains(&buckets.clamped)
            }
        };
        if !fits {
            return Err(corrupt(buckets.counts.len()));
        }
        histogram.max = buckets.max;
        histogram.sum = buckets.sum;
        histogram.clamped = buckets.clamped;
        Ok(histogram)
    }
}

/// The bucket of a value below 2^40.
fn bucket_of(value: u64) -> usize {
    // How many low bits one bucket spans: none below 256, then one more for each power of two.
    let shift = (u64::BITS - value.leading_zeros()).saturating_sub(SUB_BITS + 1);
    ((u64::from(shift) << SUB_BITS) + (value >> shift)) as usize
}

/// The middle of a bucket below [`BUCKETS`].
fn middle_of(bucket: usize) -> u64 {
    let bucket = bucket as u64;
    let shift = (bucket >> SUB_BITS).saturating_sub(1);
    let low = (bucket - (shift << SUB_BITS)) << shift;
    low + ((1u64 << shift) >> 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(values: impl IntoIterator<Item = u64>) -> Histogram {
        let mut histogram = Histogram::new();
        for value in values {
            histogram.record(value);
        }
        histogram
    }

    #[test]
    fn the_buckets_cover_every_value_below_two_to_the_40_once() {
        let mut next = 0;
        for bucket in 0..BUCKETS {
            // A bucket starts where the one before ended, and is as wide as its power of two.
            let width = 1u64 << (bucket as u64 >> SUB_BITS).saturating_sub(1);
            let (low, high) = (next, next + width - 1);
            assert_eq!(bucket_of(low), bucket, "low end {low}");
            assert_eq!(bucket_of(high), bucket, "high end {high}");
            assert_eq!(middle_of(bucket), low + width / 2, "bucket {bucket}");
            // Half a bucket is under 1% of any value in it.
            assert!(width == 1 || (width / 2) * 100 < low, "bucket {bucket}");
            next = high + 1;
        }
        assert_eq!(next, 1 << MAX_BITS);
        assert_eq!(BUCKETS, 4_352);
    }

    #[test]
    fn every_value_below_128_has_its_own_bucket() {
        for value in 0..128u64 {
            assert_eq!(middle_of(bucket_of(value)), value);
        }
    }

    #[test]
    fn a_quantile_needs_ten_values_beyond_it() {
        for (q, least) in [(0.5, 20), (0.9, 100), (0.99, 1_000), (0.999, 10_000)] {
            assert_eq!(of(0..least - 1).quantile(q), None, "q {q}");
            assert!(of(0..least).quantile(q).is_some(), "q {q}");
        }
        assert_eq!(of(0..100_000).quantile(1.0), None);
        for q in [-0.1, 1.1, f64::NAN] {
            assert_eq!(of(0..100).quantile(q), None, "q {q}");
        }
        assert_eq!(Histogram::new().quantile(0.5), None);
    }

    #[test]
    fn a_quantile_is_the_value_at_its_rank() {
        let histogram = of(1..=100);
        assert_eq!(histogram.quantile(0.5), Some(50));
        assert_eq!(histogram.quantile(0.9), Some(90));
        assert_eq!(histogram.quantile(0.0), Some(1));
    }

    #[test]
    fn a_quantile_is_never_above_the_largest_value() {
        // 1,000,000 is below the middle of its bucket.
        let value = 1_000_000;
        assert!(middle_of(bucket_of(value)) > value);
        assert_eq!(of([value; 100]).quantile(0.5), Some(value));
    }

    #[test]
    fn count_max_and_mean_are_of_the_values() {
        let empty = Histogram::new();
        assert_eq!((empty.count(), empty.max(), empty.mean()), (0, None, None));
        let histogram = of([1, 2, 6]);
        assert_eq!(histogram.count(), 3);
        assert_eq!(histogram.max(), Some(6));
        assert_eq!(histogram.mean(), Some(3.0));
    }

    #[test]
    fn a_value_too_large_for_the_table_is_counted_as_clamped() {
        let buckets = of([(1 << 40) - 1, 1 << 40, 1 << 41]).buckets();
        assert_eq!(buckets.counts, vec![(BUCKETS as u32 - 1, 3)]);
        assert_eq!(buckets.clamped, 2);
        assert_eq!(buckets.max, 1 << 41);
    }

    #[test]
    fn buckets_give_the_histogram_back() {
        for histogram in [
            Histogram::new(),
            of([0]),
            of([5, 5, 300, 70_000]),
            of([1, 1 << 45]),
        ] {
            let buckets = histogram.buckets();
            let back = Histogram::from_buckets(&buckets).unwrap();
            assert_eq!(back.buckets(), buckets);
            assert_eq!(back.count(), histogram.count());
        }
    }

    #[test]
    fn buckets_that_no_histogram_holds_are_refused() {
        let good = of([5, 300]).buckets();
        let broken = |change: &dyn Fn(&mut Buckets)| {
            let mut buckets = good.clone();
            change(&mut buckets);
            let refused = Histogram::from_buckets(&buckets);
            assert!(matches!(refused, Err(Error::Corrupt { .. })), "{buckets:?}");
        };
        broken(&|b| b.counts[0].1 = 0);
        broken(&|b| b.counts.reverse());
        broken(&|b| b.counts[1].0 = b.counts[0].0);
        broken(&|b| b.counts[1].0 = BUCKETS as u32);
        broken(&|b| b.counts[0].1 = u64::MAX);
        broken(&|b| b.max = 5);
        broken(&|b| b.max = 1 << 40);
        broken(&|b| b.clamped = 1);
        broken(&|b| b.counts.clear());
    }
}
