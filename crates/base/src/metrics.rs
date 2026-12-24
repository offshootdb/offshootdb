//! Counters, gauges and histograms with fixed memory, cheap enough to stay on (contracts B2).
//!
//! Names read `area_thing_unit` in lower case, for example `log_sync_micros`. Make a metric with
//! [`counter!`](crate::counter), [`gauge!`](crate::gauge) or [`histogram!`](crate::histogram):
//! each call site gets one static, listed the first time it is used.
//!
//! The atomics are the standard ones even under `--cfg loom`: loom's cannot live in a static.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, Once, PoisonError};

const SHARDS: usize = 8;
/// Each power of two is cut into `1 << SUB_BITS` buckets.
const SUB_BITS: u32 = 3;
const SUB_BUCKETS: usize = 1 << SUB_BITS;
/// A bucket for each value under 8, then 8 for each power of two from 2^3 to 2^63.
const BUCKETS: usize = (u64::BITS - SUB_BITS + 1) as usize * SUB_BUCKETS;

/// A metric that has been used. The list grows with the call sites in the code, not with data.
#[derive(Clone, Copy)]
enum Listed {
    Counter(&'static Counter),
    Gauge(&'static Gauge),
    Histogram(&'static Histogram),
}

static LIST: Mutex<Vec<Listed>> = Mutex::new(Vec::new());

fn list() -> MutexGuard<'static, Vec<Listed>> {
    LIST.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Aligned so that two shards never share a cache line: 128 bytes covers the lines of Apple's ARM
/// cores and the pairs of lines x86_64 fetches together.
#[derive(Debug)]
#[repr(align(128))]
struct Shard(AtomicU64);

/// A count that only goes up.
#[derive(Debug)]
pub struct Counter {
    name: &'static str,
    listed: Once,
    shards: [Shard; SHARDS],
}

impl Counter {
    pub const fn new(name: &'static str) -> Counter {
        Counter {
            name,
            listed: Once::new(),
            shards: [const { Shard(AtomicU64::new(0)) }; SHARDS],
        }
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn add(&'static self, by: u64) {
        self.listed.call_once(|| list().push(Listed::Counter(self)));
        if let Some(shard) = self.shards.get(shard_of_this_thread()) {
            shard.0.fetch_add(by, Ordering::Relaxed);
        }
    }

    pub fn inc(&'static self) {
        self.add(1);
    }

    fn value(&self) -> u64 {
        self.shards.iter().fold(0, |sum, shard| {
            sum.wrapping_add(shard.0.load(Ordering::Relaxed))
        })
    }
}

/// Threads take the shards in turn.
fn shard_of_this_thread() -> usize {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    thread_local!(static SHARD: usize = NEXT.fetch_add(1, Ordering::Relaxed) % SHARDS);
    SHARD.try_with(|shard| *shard).unwrap_or(0)
}

/// A value that goes up and down. [`snapshot`] adds up the gauges of one name, so `set` one name
/// from one call site only; `add` may come from any number of them.
#[derive(Debug)]
pub struct Gauge {
    name: &'static str,
    listed: Once,
    value: AtomicI64,
}

impl Gauge {
    pub const fn new(name: &'static str) -> Gauge {
        Gauge {
            name,
            listed: Once::new(),
            value: AtomicI64::new(0),
        }
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn set(&'static self, value: i64) {
        self.listed.call_once(|| list().push(Listed::Gauge(self)));
        self.value.store(value, Ordering::Relaxed);
    }

    pub fn add(&'static self, by: i64) {
        self.listed.call_once(|| list().push(Listed::Gauge(self)));
        self.value.fetch_add(by, Ordering::Relaxed);
    }
}

/// How often values of each size were recorded, to within one part in eight. About 4 KB.
#[derive(Debug)]
pub struct Histogram {
    name: &'static str,
    listed: Once,
    sum: AtomicU64,
    max: AtomicU64,
    buckets: [AtomicU64; BUCKETS],
}

impl Histogram {
    pub const fn new(name: &'static str) -> Histogram {
        Histogram {
            name,
            listed: Once::new(),
            sum: AtomicU64::new(0),
            max: AtomicU64::new(0),
            buckets: [const { AtomicU64::new(0) }; BUCKETS],
        }
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn record(&'static self, value: u64) {
        self.listed
            .call_once(|| list().push(Listed::Histogram(self)));
        self.sum.fetch_add(value, Ordering::Relaxed);
        self.max.fetch_max(value, Ordering::Relaxed);
        // Last, and with Release: a snapshot that counts this record also sees its sum and max.
        if let Some(bucket) = self.buckets.get(bucket_of(value)) {
            bucket.fetch_add(1, Ordering::Release);
        }
    }

    fn add_to(&self, totals: &mut Totals) {
        for (total, bucket) in totals.buckets.iter_mut().zip(&self.buckets) {
            *total = total.wrapping_add(bucket.load(Ordering::Acquire));
        }
        totals.sum = totals.sum.wrapping_add(self.sum.load(Ordering::Relaxed));
        totals.max = totals.max.max(self.max.load(Ordering::Relaxed));
    }
}

fn bucket_of(value: u64) -> usize {
    if value < SUB_BUCKETS as u64 {
        return value as usize;
    }
    let shift = value.ilog2() - SUB_BITS;
    // `value >> shift` is the top four bits of the value, from 8 to 15.
    shift as usize * SUB_BUCKETS + (value >> shift) as usize
}

/// The highest value of a bucket.
fn highest_in(bucket: usize) -> u64 {
    if bucket < 2 * SUB_BUCKETS {
        return bucket as u64;
    }
    let shift = bucket / SUB_BUCKETS - 1;
    let top = (bucket % SUB_BUCKETS + SUB_BUCKETS) as u64;
    (top << shift) + ((1u64 << shift) - 1)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistogramSnapshot {
    pub count: u64,
    pub sum: u64,
    pub max: u64,
    /// The highest value of each bucket that holds any, and how many it holds.
    pub buckets: Vec<(u64, u64)>,
}

impl HistogramSnapshot {
    /// The value below which the fraction `q` of the records lies: never less than the true one,
    /// and at most one part in eight more. 0 when there are no records.
    pub fn quantile(&self, q: f64) -> u64 {
        // The place of the record asked for, counted from 1.
        let place = ((q * self.count as f64).ceil() as u64).clamp(1, self.count.max(1));
        let mut seen = 0u64;
        for &(highest, count) in &self.buckets {
            seen = seen.saturating_add(count);
            if seen >= place {
                return highest.min(self.max);
            }
        }
        self.max
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MetricValue {
    Counter(u64),
    Gauge(i64),
    Histogram(HistogramSnapshot),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetricSnapshot {
    pub name: &'static str,
    pub value: MetricValue,
}

/// The histograms of one name, added up.
struct Totals {
    sum: u64,
    max: u64,
    buckets: Vec<u64>,
}

impl Totals {
    fn finish(self) -> HistogramSnapshot {
        let buckets: Vec<(u64, u64)> = self
            .buckets
            .iter()
            .enumerate()
            .filter(|&(_, &count)| count > 0)
            .map(|(bucket, &count)| (highest_in(bucket), count))
            .collect();
        HistogramSnapshot {
            // Taken from the buckets, so that the two always agree.
            count: buckets.iter().map(|&(_, count)| count).sum(),
            sum: self.sum,
            max: self.max,
            buckets,
        }
    }
}

/// Every metric used so far, sorted by name, entries with one name merged.
pub fn snapshot() -> Vec<MetricSnapshot> {
    // Copied, so that a metric used for the first time does not wait while values are read.
    let listed = list().clone();
    let mut counters = BTreeMap::<&str, u64>::new();
    let mut gauges = BTreeMap::<&str, i64>::new();
    let mut histograms = BTreeMap::<&str, Totals>::new();
    for metric in listed {
        match metric {
            Listed::Counter(counter) => {
                let total = counters.entry(counter.name).or_default();
                *total = total.wrapping_add(counter.value());
            }
            Listed::Gauge(gauge) => {
                let total = gauges.entry(gauge.name).or_default();
                *total = total.wrapping_add(gauge.value.load(Ordering::Relaxed));
            }
            Listed::Histogram(histogram) => {
                let totals = histograms.entry(histogram.name).or_insert_with(|| Totals {
                    sum: 0,
                    max: 0,
                    buckets: vec![0; BUCKETS],
                });
                histogram.add_to(totals);
            }
        }
    }
    let counters = counters
        .into_iter()
        .map(|(name, n)| (name, MetricValue::Counter(n)));
    let gauges = gauges
        .into_iter()
        .map(|(name, n)| (name, MetricValue::Gauge(n)));
    let histograms = histograms
        .into_iter()
        .map(|(name, totals)| (name, MetricValue::Histogram(totals.finish())));
    let mut all: Vec<MetricSnapshot> = counters
        .chain(gauges)
        .chain(histograms)
        .map(|(name, value)| MetricSnapshot { name, value })
        .collect();
    all.sort_by_key(|metric| metric.name);
    all
}

/// The [`Counter`](crate::metrics::Counter) of this call site.
#[macro_export]
macro_rules! counter {
    ($name:literal) => {{
        static METRIC: $crate::metrics::Counter = $crate::metrics::Counter::new($name);
        &METRIC
    }};
}

/// The [`Gauge`](crate::metrics::Gauge) of this call site.
#[macro_export]
macro_rules! gauge {
    ($name:literal) => {{
        static METRIC: $crate::metrics::Gauge = $crate::metrics::Gauge::new($name);
        &METRIC
    }};
}

/// The [`Histogram`](crate::metrics::Histogram) of this call site.
#[macro_export]
macro_rules! histogram {
    ($name:literal) => {{
        static METRIC: $crate::metrics::Histogram = $crate::metrics::Histogram::new($name);
        &METRIC
    }};
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    #[test]
    fn a_macro_gives_one_metric_per_call_site() {
        let counter = || crate::counter!("test_calls_total");
        assert!(std::ptr::eq(counter(), counter()));
        assert!(!std::ptr::eq(
            counter(),
            crate::counter!("test_calls_total")
        ));
        assert_eq!(counter().name(), "test_calls_total");
        assert_eq!(crate::gauge!("test_open_count").name(), "test_open_count");
        let histogram = crate::histogram!("test_wait_micros");
        assert_eq!(histogram.name(), "test_wait_micros");
    }

    /// The value of the metric `name`. Each test uses names of its own.
    fn value_of(name: &str) -> MetricValue {
        let all = snapshot();
        let mut found = all.into_iter().filter(|metric| metric.name == name);
        let first = found.next().expect("the metric has been used");
        assert_eq!(found.next(), None, "merged into one");
        first.value
    }

    fn histogram_of(name: &str) -> HistogramSnapshot {
        match value_of(name) {
            MetricValue::Histogram(histogram) => histogram,
            other => panic!("{name} is {other:?}"),
        }
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn eight_threads_adding_to_one_counter_lose_nothing() {
        let counter = crate::counter!("test_threads_added_total");
        std::thread::scope(|scope| {
            for thread in 1..=8u64 {
                scope.spawn(move || {
                    for _ in 0..50_000 {
                        counter.add(thread);
                        counter.inc();
                    }
                });
            }
        });
        assert_eq!(
            value_of("test_threads_added_total"),
            MetricValue::Counter((36 + 8) * 50_000)
        );
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn eight_threads_recording_in_one_histogram_lose_nothing() {
        let histogram = crate::histogram!("test_threads_recorded_micros");
        std::thread::scope(|scope| {
            for thread in 0..8u64 {
                scope.spawn(move || {
                    for value in 0..10_000 {
                        histogram.record(value * 8 + thread);
                    }
                });
            }
        });
        let seen = histogram_of("test_threads_recorded_micros");
        assert_eq!(seen.count, 80_000);
        assert_eq!(seen.sum, (0..80_000u64).sum::<u64>());
        assert_eq!(seen.max, 79_999);
    }

    #[test]
    fn percentiles_are_within_12_5_percent_on_a_known_set() {
        let histogram = crate::histogram!("test_known_set_micros");
        // 1 to 100,000 in an order that is not sorted: 7,919 and 100,000 share no factor.
        for i in 0..100_000u64 {
            histogram.record(i * 7_919 % 100_000 + 1);
        }
        let seen = histogram_of("test_known_set_micros");
        assert_eq!((seen.count, seen.max), (100_000, 100_000));
        assert_eq!(seen.sum, 100_000 * 100_001 / 2);
        for (q, exact) in [
            (0.000_01, 1),
            (0.001, 100),
            (0.1, 10_000),
            (0.5, 50_000),
            (0.9, 90_000),
            (0.99, 99_000),
            (0.999, 99_900),
            (1.0, 100_000u64),
        ] {
            let estimate = seen.quantile(q);
            assert!(
                estimate >= exact && estimate - exact <= exact / 8,
                "{q}: {estimate} for {exact}"
            );
        }
        assert_eq!(seen.quantile(0.0), 1);
        assert_eq!(seen.quantile(f64::NAN), 1);
        assert_eq!(seen.quantile(2.0), 100_000);
    }

    #[test]
    fn a_histogram_takes_every_u64() {
        let histogram = crate::histogram!("test_whole_range_bytes");
        for value in [0, 1, u64::MAX / 3, u64::MAX] {
            histogram.record(value);
        }
        let seen = histogram_of("test_whole_range_bytes");
        assert_eq!((seen.count, seen.max), (4, u64::MAX));
        assert_eq!(seen.quantile(0.25), 0);
        assert_eq!(seen.quantile(0.5), 1);
        assert_eq!(seen.quantile(1.0), u64::MAX);
        let nothing = HistogramSnapshot {
            count: 0,
            sum: 0,
            max: 0,
            buckets: Vec::new(),
        };
        assert_eq!(nothing.quantile(0.5), 0);
    }

    #[test]
    fn the_buckets_join_up_and_none_is_wider_than_an_eighth_of_its_values() {
        assert_eq!(BUCKETS, 496);
        let mut lowest = 0u64;
        for bucket in 0..BUCKETS {
            let highest = highest_in(bucket);
            assert_eq!(bucket_of(lowest), bucket, "from {lowest}");
            assert_eq!(bucket_of(highest), bucket, "to {highest}");
            assert!(highest - lowest <= lowest / 8, "{lowest} to {highest}");
            match highest.checked_add(1) {
                Some(next) => lowest = next,
                None => assert_eq!(bucket, BUCKETS - 1),
            }
        }
        assert_eq!(highest_in(BUCKETS - 1), u64::MAX);
        assert!(size_of::<Histogram>() <= 4 << 10);
    }

    #[test]
    fn a_snapshot_is_sorted_and_merges_one_name_from_several_call_sites() {
        crate::counter!("test_merged_b_total").add(2);
        crate::counter!("test_merged_b_total").add(3);
        crate::gauge!("test_merged_a_count").add(10);
        crate::gauge!("test_merged_a_count").add(-4);
        let set = crate::gauge!("test_merged_set_count");
        set.set(9);
        set.set(-7);
        crate::histogram!("test_merged_c_micros").record(1);
        crate::histogram!("test_merged_c_micros").record(5);

        assert_eq!(value_of("test_merged_b_total"), MetricValue::Counter(5));
        assert_eq!(value_of("test_merged_a_count"), MetricValue::Gauge(6));
        assert_eq!(value_of("test_merged_set_count"), MetricValue::Gauge(-7));
        assert_eq!(
            histogram_of("test_merged_c_micros"),
            HistogramSnapshot {
                count: 2,
                sum: 6,
                max: 5,
                buckets: vec![(1, 1), (5, 1)],
            }
        );
        let names: Vec<_> = snapshot().iter().map(|metric| metric.name).collect();
        assert!(names.is_sorted(), "{names:?}");
    }

    /// Three or more parts of lower-case letters and digits, the first starting with a letter.
    fn reads_area_thing_unit(name: &str) -> bool {
        let part = |part: &str| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        };
        name.split('_').count() >= 3
            && name.split('_').all(part)
            && name.starts_with(|c: char| c.is_ascii_lowercase())
    }

    #[test]
    fn a_badly_formed_name_is_told_apart() {
        assert!(reads_area_thing_unit("log_sync_micros"));
        assert!(reads_area_thing_unit("cache_block_hits_total"));
        for name in [
            "",
            "micros",
            "log_micros",
            "Log_sync_micros",
            "log_sync_",
            "_log_sync_micros",
            "log__sync_micros",
            "1_sync_micros",
            "log-sync_total_count",
            "log.sync.micros",
        ] {
            assert!(!reads_area_thing_unit(name), "{name}");
        }
    }

    #[allow(clippy::disallowed_methods)]
    fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() && !path.ends_with("target") {
                rust_files(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs") {
                found.push(path);
            }
        }
    }

    /// Checked in the sources, so that no name is checked while the database runs and none is
    /// missed because no test happens to use it.
    #[test]
    #[allow(clippy::disallowed_methods)]
    fn every_metric_name_in_the_code_reads_area_thing_unit() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = Vec::new();
        for top in ["crates", "xtask"] {
            rust_files(&root.join(top), &mut files);
        }
        // Built in two parts, so that this list is not taken for three uses.
        let uses = [
            concat!("counter", "!("),
            concat!("gauge", "!("),
            concat!("histogram", "!("),
        ];
        let mut names = 0;
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            for used in uses {
                for after in text.split(used).skip(1) {
                    let Some(quoted) = after.trim_start().strip_prefix('"') else {
                        continue;
                    };
                    let (name, _) = quoted.split_once('"').unwrap();
                    assert!(reads_area_thing_unit(name), "{}: {name}", file.display());
                    names += 1;
                }
            }
        }
        assert!(names >= 10, "the search found only {names}");
    }
}
