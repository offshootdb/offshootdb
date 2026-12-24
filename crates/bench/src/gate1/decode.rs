//! How fast one thread decodes our hot blocks, and the same rows in Parquet (M04-S4).

use super::{DatasetRun, Gathered};
use base::{Error, Result};

/// Times the decoding of one dataset.
pub fn measure(_run: &DatasetRun<'_>, _gathered: &mut Gathered) -> Result<()> {
    Err(Error::NotSupported("M04-S4"))
}
