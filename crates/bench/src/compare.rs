//! Whether a metric moved between two results, or only the noise did.
//!
//! The interval is a percentile bootstrap of the ratio of medians: both sets of runs are drawn
//! again with replacement, many times over (Efron, "Bootstrap methods: another look at the
//! jackknife", 1979).

use crate::record::{Better, Metric};
use base::{Error, Result};

/// With fewer runs than this on either side nothing is said: two sets of 3 runs separate by
/// chance one time in ten.
const MIN_RUNS: usize = 5;
const RESAMPLES: usize = 10_000;
/// How many resamples lie beyond each end of the interval: 2.5%.
const TAIL: usize = RESAMPLES / 40;
/// The same files give the same answer.
const SEED: u64 = 1;
/// A change of less than this part of the median is not reported, however sure.
const MARGIN: f64 = 0.02;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Faster,
    Slower,
    NoClearChange,
    TooFewRuns,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Comparison {
    /// The median after over the median before. NaN when a side has no run.
    pub ratio: f64,
    /// The interval of the ratio; `None` with too few runs for one.
    pub low: Option<f64>,
    pub high: Option<f64>,
    pub change: Change,
}

/// Compares [`Metric::runs`]. [`Change::Faster`] means better as [`Better::of`] the unit reads
/// it, so for a size it means smaller. Other names or units, and a median of zero or less, are
/// `InvalidArgument`.
pub fn compare(before: &Metric, after: &Metric) -> Result<Comparison> {
    let invalid = |why: &str| {
        Error::InvalidArgument(format!(
            "metric {} of {} and {} of {}: {why}",
            before.name, before.system, after.name, after.system
        ))
    };
    if before.name != after.name || before.unit != after.unit {
        return Err(invalid("they differ in name or unit"));
    }
    let better = Better::of(&before.unit)?;
    let mut medians = [None; 2];
    for (middle, metric) in medians.iter_mut().zip([before, after]) {
        if !metric.runs.iter().all(|run| run.is_finite()) {
            return Err(invalid("a run holds a number that is not finite"));
        }
        *middle = median(&mut metric.runs.clone());
        if middle.is_some_and(|median| median <= 0.0) {
            return Err(invalid("a median is zero or less"));
        }
    }
    let ratio = match medians {
        [Some(before), Some(after)] => after / before,
        _ => f64::NAN,
    };
    if before.runs.len() < MIN_RUNS || after.runs.len() < MIN_RUNS {
        return Ok(Comparison {
            ratio,
            low: None,
            high: None,
            change: Change::TooFewRuns,
        });
    }
    let (low, high) = interval(&before.runs, &after.runs);
    // The small term counts a change of exactly the margin, whatever the division rounds to.
    let moved = (ratio - 1.0).abs() >= MARGIN - 1e-9;
    let sure = (ratio > 1.0 && low > 1.0) || (ratio < 1.0 && high < 1.0);
    let change = if !(moved && sure) {
        Change::NoClearChange
    } else if (ratio < 1.0) == (better == Better::Lower) {
        Change::Faster
    } else {
        Change::Slower
    };
    Ok(Comparison {
        ratio,
        low: Some(low),
        high: Some(high),
        change,
    })
}

/// The 2.5% and 97.5% points of the ratio of medians over the resamples. Neither side is empty.
fn interval(before: &[f64], after: &[f64]) -> (f64, f64) {
    let mut draws = Draws(SEED);
    let mut before = Resampler::of(before);
    let mut after = Resampler::of(after);
    let mut ratios: Vec<f64> = (0..RESAMPLES)
        .map(|_| {
            let first = before.median(&mut draws);
            after.median(&mut draws) / first
        })
        .collect();
    let mut point = |index: usize| {
        if index >= ratios.len() {
            return f64::NAN;
        }
        *ratios.select_nth_unstable_by(index, f64::total_cmp).1
    };
    (point(TAIL), point(RESAMPLES - 1 - TAIL))
}

/// The random numbers of the resamples: SplitMix64 (Steele, Lea and Flood, "Fast splittable
/// pseudorandom number generators", 2014). The draws of a bootstrap need no more, and it stays
/// quick in a build without optimisation, which is how the tests run.
struct Draws(u64);

impl Draws {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number below `n`, from the high bits of a product (Lemire, 2019).
    fn below(&mut self, n: usize) -> usize {
        ((u128::from(self.next()) * n as u128) >> 64) as usize
    }
}

/// Draws as many values as there are runs, with replacement, and gives their median.
struct Resampler {
    sorted: Vec<f64>,
    /// How often each run was drawn: the median follows from the counts without a sort.
    counts: Vec<u32>,
}

impl Resampler {
    fn of(runs: &[f64]) -> Resampler {
        let mut sorted = runs.to_vec();
        sorted.sort_unstable_by(f64::total_cmp);
        Resampler {
            counts: vec![0; sorted.len()],
            sorted,
        }
    }

    fn median(&mut self, draws: &mut Draws) -> f64 {
        let len = self.sorted.len();
        self.counts.fill(0);
        for _ in 0..len {
            if let Some(count) = self.counts.get_mut(draws.below(len)) {
                *count += 1;
            }
        }
        // The ranks of the two middle values, from 0; the same one for an odd count.
        let (low, high) = (len.saturating_sub(1) / 2, len / 2);
        let (mut seen, mut lower) = (0, None);
        for (value, count) in self.sorted.iter().zip(&self.counts) {
            seen += *count as usize;
            if lower.is_none() && seen > low {
                lower = Some(*value);
            }
            if seen > high {
                return f64::midpoint(lower.unwrap_or(*value), *value);
            }
        }
        f64::NAN
    }
}

/// The middle value, or the mean of the two middle ones; `None` of nothing. It sorts `values`.
pub(crate) fn median(values: &mut [f64]) -> Option<f64> {
    values.sort_unstable_by(f64::total_cmp);
    let upper = *values.get(values.len() / 2)?;
    let lower = *values.get(values.len().checked_sub(1)? / 2)?;
    Some(f64::midpoint(lower, upper))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metric(unit: &str, runs: &[f64]) -> Metric {
        Metric {
            name: "point_read".into(),
            system: "test".into(),
            unit: unit.into(),
            p50: None,
            p99: None,
            p999: None,
            mean: None,
            samples: 1,
            runs: runs.to_vec(),
        }
    }

    fn change(unit: &str, before: f64, after: f64) -> Change {
        let five = |value| metric(unit, &[value; 5]);
        compare(&five(before), &five(after)).unwrap().change
    }

    #[test]
    fn better_follows_the_unit() {
        for unit in ["nanos", "micros", "seconds", "bytes"] {
            assert_eq!(change(unit, 100.0, 110.0), Change::Slower, "{unit}");
            assert_eq!(change(unit, 100.0, 90.0), Change::Faster, "{unit}");
        }
        for unit in ["per_second", "bytes_per_second"] {
            assert_eq!(change(unit, 100.0, 110.0), Change::Faster, "{unit}");
            assert_eq!(change(unit, 100.0, 90.0), Change::Slower, "{unit}");
        }
    }

    #[test]
    fn a_change_under_two_percent_is_not_reported() {
        assert_eq!(change("nanos", 100.0, 101.9), Change::NoClearChange);
        assert_eq!(change("nanos", 100.0, 98.1), Change::NoClearChange);
        assert_eq!(change("nanos", 100.0, 102.0), Change::Slower);
        assert_eq!(change("nanos", 100.0, 98.0), Change::Faster);
        assert_eq!(change("nanos", 100.0, 100.0), Change::NoClearChange);
    }

    #[test]
    fn runs_that_overlap_are_no_clear_change() {
        let before = metric("nanos", &[90.0, 100.0, 110.0, 130.0, 95.0]);
        let after = metric("nanos", &[92.0, 105.0, 108.0, 125.0, 99.0]);
        let result = compare(&before, &after).unwrap();
        assert!((result.ratio - 1.05).abs() < 1e-9, "{result:?}");
        assert!(result.low.unwrap() < 1.0 && result.high.unwrap() > 1.0);
        assert_eq!(result.change, Change::NoClearChange);
    }

    #[test]
    fn the_same_runs_give_the_same_answer() {
        let before = metric("nanos", &[90.0, 100.0, 110.0, 130.0, 95.0]);
        let after = metric("nanos", &[120.0, 135.0, 108.0, 125.0, 99.0]);
        assert_eq!(compare(&before, &after), compare(&before, &after));
    }

    #[test]
    fn fewer_than_five_runs_on_a_side_say_nothing() {
        let four = metric("nanos", &[100.0; 4]);
        let five = metric("nanos", &[200.0; 5]);
        for (before, after) in [(&four, &five), (&five, &four), (&four, &four)] {
            let result = compare(before, after).unwrap();
            assert_eq!(result.change, Change::TooFewRuns);
            assert_eq!((result.low, result.high), (None, None));
        }
        assert_eq!(compare(&four, &five).unwrap().ratio, 2.0);
        let none = compare(&metric("nanos", &[]), &five).unwrap();
        assert_eq!(none.change, Change::TooFewRuns);
        assert!(none.ratio.is_nan());
    }

    #[test]
    fn what_cannot_be_compared_is_refused() {
        let good = metric("nanos", &[100.0; 5]);
        let mut renamed = good.clone();
        renamed.name = "size".into();
        for bad in [
            renamed,
            metric("micros", &[100.0; 5]),
            metric("nanos", &[0.0; 5]),
            metric("nanos", &[0.0]),
            metric("nanos", &[-1.0; 5]),
            metric("nanos", &[1.0, f64::NAN, 1.0, 1.0, 1.0]),
        ] {
            for (before, after) in [(&good, &bad), (&bad, &good)] {
                let result = compare(before, after);
                assert!(
                    matches!(result, Err(Error::InvalidArgument(_))),
                    "{bad:?}: {result:?}"
                );
            }
        }
        let unknown = metric("rows", &[1.0; 5]);
        assert!(compare(&unknown, &unknown).is_err());
    }

    #[test]
    fn draws_are_those_of_splitmix64() {
        // The first outputs for the seed 0, as Vigna's reference code gives them.
        let mut draws = Draws(0);
        for expected in [
            0xe220_a839_7b1d_cdaf,
            0x6e78_9e6a_a1b9_65f4,
            0x06c4_5d18_8009_454f,
        ] {
            assert_eq!(draws.next(), expected);
        }
    }

    #[test]
    fn a_resample_has_the_median_of_the_values_it_drew() {
        for runs in [
            &[5.0, 1.0, 3.0, 2.0, 4.0][..],
            &[7.0, 7.0, 1.0, 9.0, 2.0, 8.0],
        ] {
            let mut resampler = Resampler::of(runs);
            let mut draws = Draws(9);
            for _ in 0..1_000 {
                let got = resampler.median(&mut draws);
                let counted = resampler.sorted.iter().zip(&resampler.counts);
                let mut drawn: Vec<f64> = counted
                    .flat_map(|(value, count)| std::iter::repeat_n(*value, *count as usize))
                    .collect();
                assert_eq!(drawn.len(), runs.len());
                assert_eq!(median(&mut drawn), Some(got), "{drawn:?}");
            }
        }
    }

    #[test]
    fn the_median_of_an_even_count_is_between_the_middle_two() {
        assert_eq!(median(&mut []), None);
        assert_eq!(median(&mut [3.0]), Some(3.0));
        assert_eq!(median(&mut [3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&mut [4.0, 1.0, 3.0, 2.0]), Some(2.5));
    }
}
