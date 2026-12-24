//! Whether a metric moved between two results, or only the noise did. M02-S6 fills it.

use crate::record::Metric;
use base::{Error, Result};

const SLICE: &str = "M02-S6";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Faster,
    Slower,
    NoClearChange,
    TooFewRuns,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Comparison {
    /// The median after over the median before.
    pub ratio: f64,
    /// The interval of the ratio; `None` with too few runs for one.
    pub low: Option<f64>,
    pub high: Option<f64>,
    pub change: Change,
}

pub fn compare(_before: &Metric, _after: &Metric) -> Result<Comparison> {
    Err(Error::NotSupported(SLICE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_is_not_built() {
        let metric = Metric {
            name: "size".into(),
            system: "test".into(),
            unit: "bytes".into(),
            p50: None,
            p99: None,
            p999: None,
            mean: None,
            samples: 1,
            runs: vec![1.0],
        };
        let result = compare(&metric, &metric);
        assert!(matches!(result, Err(Error::NotSupported(SLICE))));
    }
}
