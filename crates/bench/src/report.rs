//! Results as a Markdown report that lists losses first. M02-S6 fills it.

use crate::record::RunRecord;
use base::{Error, Result};

const SLICE: &str = "M02-S6";

/// The system name of our own numbers in a record. The product's name never goes into a file
/// (contracts B1).
pub const OURS: &str = "ours";

/// `ours` names the system whose losses are listed.
pub fn markdown(_records: &[RunRecord], _ours: &str) -> Result<String> {
    Err(Error::NotSupported(SLICE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_is_not_built() {
        assert!(matches!(
            markdown(&[], OURS),
            Err(Error::NotSupported(SLICE))
        ));
    }
}
