//! Reads of single rows from hot blocks in memory (M04-S4).

use super::{DatasetRun, Gathered};
use base::{Error, Result};

/// Times reads of single rows of one dataset.
pub fn measure(_run: &DatasetRun<'_>, _gathered: &mut Gathered) -> Result<()> {
    Err(Error::NotSupported("M04-S4"))
}
