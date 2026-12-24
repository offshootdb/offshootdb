//! The run behind `cargo xtask lab baseline`: every rival on the same seeded rows. M02-S6 fills
//! it.

use crate::runs::RunArgs;
use base::{Error, Result};
use std::path::PathBuf;

const SLICE: &str = "M02-S6";

/// Returns the result files it wrote.
pub fn run(_args: &RunArgs) -> Result<Vec<PathBuf>> {
    Err(Error::NotSupported(SLICE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_is_not_built() {
        let result = run(&RunArgs::default());
        assert!(matches!(result, Err(Error::NotSupported(SLICE))));
    }
}
