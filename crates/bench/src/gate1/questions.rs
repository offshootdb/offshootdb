//! The run `gate1-questions`: the open questions of spec section 13 (M04-S5).

use crate::runs::RunArgs;
use base::{Error, Result};
use std::path::PathBuf;

/// Returns the result files it wrote.
pub fn run(_args: &RunArgs) -> Result<Vec<PathBuf>> {
    Err(Error::NotSupported("M04-S5"))
}
