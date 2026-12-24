//! A latency histogram with a table of fixed size. M02-S6 fills it.
//!
//! The methods that cannot return an error are `unimplemented!` until then.

use base::{Error, Result};
use serde::{Deserialize, Serialize};

const SLICE: &str = "M02-S6";

/// Latencies in nanoseconds.
#[derive(Clone, Debug, Default)]
pub struct Histogram {
    _private: (),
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

impl Histogram {
    pub fn new() -> Histogram {
        Histogram::default()
    }

    pub fn record(&mut self, _ns: u64) {
        unimplemented!("M02-S6")
    }

    pub fn merge(&mut self, _other: &Histogram) {
        unimplemented!("M02-S6")
    }

    /// `None` when too few values lie beyond the quantile to say.
    pub fn quantile(&self, _q: f64) -> Option<u64> {
        unimplemented!("M02-S6")
    }

    pub fn count(&self) -> u64 {
        unimplemented!("M02-S6")
    }

    pub fn max(&self) -> Option<u64> {
        unimplemented!("M02-S6")
    }

    pub fn mean(&self) -> Option<f64> {
        unimplemented!("M02-S6")
    }

    pub fn buckets(&self) -> Buckets {
        unimplemented!("M02-S6")
    }

    pub fn from_buckets(_buckets: &Buckets) -> Result<Histogram> {
        Err(Error::NotSupported(SLICE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_buckets_is_not_built() {
        let result = Histogram::from_buckets(&Buckets::default());
        assert!(matches!(result, Err(Error::NotSupported(SLICE))));
    }

    fn panics_with_the_slice(call: impl FnOnce(&mut Histogram)) {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            call(&mut Histogram::new());
        }));
        let message = result.unwrap_err();
        let message = message
            .downcast_ref::<String>()
            .cloned()
            .unwrap_or_else(|| (*message.downcast_ref::<&str>().unwrap()).to_owned());
        assert!(message.contains(SLICE), "{message}");
    }

    #[test]
    fn every_other_method_is_not_built() {
        panics_with_the_slice(|h| h.record(1));
        panics_with_the_slice(|h| h.merge(&Histogram::new()));
        panics_with_the_slice(|h| {
            let _ = h.quantile(0.5);
        });
        panics_with_the_slice(|h| {
            let _ = h.count();
        });
        panics_with_the_slice(|h| {
            let _ = h.max();
        });
        panics_with_the_slice(|h| {
            let _ = h.mean();
        });
        panics_with_the_slice(|h| {
            let _ = h.buckets();
        });
    }
}
