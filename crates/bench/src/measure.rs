//! Latency under a fixed rate of requests, and throughput. M02-S6 fills them.

use crate::record::Metric;
use base::{Error, Result};
use std::time::Duration;

const SLICE: &str = "M02-S6";

/// One worker's way to serve request number `i`.
pub type Worker = Box<dyn FnMut(u64) -> Result<()> + Send>;

#[derive(Clone, Debug)]
pub struct OpenLoop {
    pub metric: String,
    pub system: String,
    pub rate_per_sec: f64,
    pub workers: usize,
    pub warm_up: Duration,
    pub min_time: Duration,
    pub runs: u32,
}

/// What a load at a fixed rate gave.
#[derive(Clone, Debug)]
pub struct Load {
    /// Requests per second.
    pub offered: f64,
    pub achieved: f64,
    /// The system could not keep up, so its latencies mean nothing.
    pub saturated: bool,
    pub metric: Metric,
}

#[derive(Clone, Debug)]
pub struct Throughput {
    pub metric: String,
    pub system: String,
    pub unit: String,
    pub warm_up: Duration,
    pub min_time: Duration,
    pub runs: u32,
}

/// Starts each request at the time it is due, and measures from that time. `make` is called
/// once for each worker, with its number.
pub fn open_loop(_cfg: &OpenLoop, _make: &dyn Fn(usize) -> Result<Worker>) -> Result<Load> {
    Err(Error::NotSupported(SLICE))
}

/// Calls `op` again and again; it returns how many units it did.
pub fn throughput(_cfg: &Throughput, _op: &mut dyn FnMut() -> Result<u64>) -> Result<Metric> {
    Err(Error::NotSupported(SLICE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_loop_is_not_built() {
        let cfg = OpenLoop {
            metric: "point_read".into(),
            system: "test".into(),
            rate_per_sec: 1.0,
            workers: 1,
            warm_up: Duration::ZERO,
            min_time: Duration::ZERO,
            runs: 1,
        };
        let result = open_loop(&cfg, &|_| Ok(Box::new(|_| Ok(()))));
        assert!(matches!(result, Err(Error::NotSupported(SLICE))));
    }

    #[test]
    fn throughput_is_not_built() {
        let cfg = Throughput {
            metric: "scan_rows".into(),
            system: "test".into(),
            unit: "per_second".into(),
            warm_up: Duration::ZERO,
            min_time: Duration::ZERO,
            runs: 1,
        };
        let result = throughput(&cfg, &mut || Ok(1));
        assert!(matches!(result, Err(Error::NotSupported(SLICE))));
    }
}
