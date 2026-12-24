//! The size of each dataset, in our format and in every other database (M04-S4).

use super::{DatasetRun, Gathered};
use base::{Error, Result};

/// Sizes one dataset in every system.
pub fn measure(_run: &DatasetRun<'_>, _gathered: &mut Gathered) -> Result<()> {
    Err(Error::NotSupported("M04-S4"))
}
