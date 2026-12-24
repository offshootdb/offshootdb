//! Parquet files as a rival. M02-S5 fills it.

use super::{Rival, RivalOpts};
use base::{Error, Result};

const SLICE: &str = "M02-S5";

/// The settings tried, the default first. None until the adapter is built.
pub const PROFILES: &[&str] = &[];

pub(crate) fn open(_opts: &RivalOpts) -> Result<Box<dyn Rival>> {
    Err(Error::NotSupported(SLICE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_is_not_built() {
        let result = crate::rivals::open("parquet", &RivalOpts::default());
        assert!(matches!(result, Err(Error::NotSupported(SLICE))));
        let profiles = crate::rivals::profiles("parquet");
        assert!(matches!(profiles, Err(Error::NotSupported(SLICE))));
    }
}
