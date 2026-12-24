//! The size of each dataset, in our format and in every other database (M04-S4).

use super::ours::OurTable;
use super::{DatasetRun, Gathered};
use crate::rivals::RivalOpts;
use base::{Error, Result};
use format::{BlockSpec, Temperature};
use std::path::PathBuf;

/// The least memory a rival is given for caching, as in the run `baseline`.
const LEAST_CACHE_BYTES: u64 = 1 << 30;

/// Sizes one dataset in every system.
pub fn measure(_run: &DatasetRun<'_>, _gathered: &mut Gathered) -> Result<()> {
    Err(Error::NotSupported("M04-S4"))
}

/// Our table of the dataset, verified. Rows that do not come back are a wrong answer of ours.
pub(super) fn verified(
    run: &DatasetRun<'_>,
    gathered: &mut Gathered,
    temperature: Temperature,
) -> Result<OurTable> {
    let spec = BlockSpec {
        temperature,
        ..BlockSpec::default()
    };
    let mut table = OurTable::build(run.dataset, run.seed, run.scale, spec)?;
    if let Err(error) = table.verify() {
        if matches!(error, Error::Corrupt { .. }) {
            gathered.wrong_answer("our table did not give back the rows that went in");
        }
        return Err(error);
    }
    Ok(table)
}

/// What every rival is opened with.
pub(super) fn options(run: &DatasetRun<'_>, dir: PathBuf, profile: &str) -> RivalOpts {
    RivalOpts {
        dir,
        profile: profile.to_owned(),
        cache_bytes: cache_bytes(),
        threads: threads(),
        postgres_bin: run.postgres_bin.to_path_buf(),
    }
}

fn cache_bytes() -> u64 {
    cache_bytes_of(&std::fs::read_to_string("/proc/meminfo").unwrap_or_default())
}

/// What a rival may keep in memory, on a machine that says this of itself in `/proc/meminfo`: a
/// quarter of its memory, and never less than 1 GiB, which is what the run `baseline` gives. A
/// system that says nothing, as a Mac, gets the 1 GiB.
pub fn cache_bytes_of(meminfo: &str) -> u64 {
    let total = meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))
        .and_then(|rest| rest.split_whitespace().next()?.parse::<u64>().ok());
    (total.unwrap_or(0).saturating_mul(1024) / 4).max(LEAST_CACHE_BYTES)
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
}
