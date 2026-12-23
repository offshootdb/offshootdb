//! Counters, gauges and histograms with fixed memory, cheap enough to stay on (contracts B2).
//! Built in M01-S9.
//!
//! Names read `area_thing_unit` in lower case, for example `log_sync_micros`. Make a metric with
//! [`counter!`](crate::counter), [`gauge!`](crate::gauge) or [`histogram!`](crate::histogram):
//! each call site gets one static.

#[derive(Debug)]
pub struct Counter {
    name: &'static str,
}

impl Counter {
    pub const fn new(name: &'static str) -> Counter {
        Counter { name }
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn add(&'static self, by: u64) {
        let _ = by;
        unimplemented!("M01-S9")
    }

    pub fn inc(&'static self) {
        self.add(1);
    }
}

#[derive(Debug)]
pub struct Gauge {
    name: &'static str,
}

impl Gauge {
    pub const fn new(name: &'static str) -> Gauge {
        Gauge { name }
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn set(&'static self, value: i64) {
        let _ = value;
        unimplemented!("M01-S9")
    }

    pub fn add(&'static self, by: i64) {
        let _ = by;
        unimplemented!("M01-S9")
    }
}

#[derive(Debug)]
pub struct Histogram {
    name: &'static str,
}

impl Histogram {
    pub const fn new(name: &'static str) -> Histogram {
        Histogram { name }
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn record(&'static self, value: u64) {
        let _ = value;
        unimplemented!("M01-S9")
    }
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
    /// The value below which the fraction `q` of the records lies.
    pub fn quantile(&self, q: f64) -> u64 {
        let _ = q;
        unimplemented!("M01-S9")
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

/// Every metric used so far, sorted by name, entries with one name merged.
pub fn snapshot() -> Vec<MetricSnapshot> {
    unimplemented!("M01-S9")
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
}
