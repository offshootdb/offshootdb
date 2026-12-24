//! The four rules of spec section 9 and their limits (M04-S4).

use crate::record::RunRecord;
use crate::runs::Verdict;
use base::{Error, Result};

/// What gate 1 says about the records of a run.
pub fn judge(_records: &[RunRecord]) -> Result<Verdict> {
    Err(Error::NotSupported("M04-S4"))
}
