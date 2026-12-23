//! One parallel round of reads over several files. Built in M01-S4.

use crate::{DiskFile, ReadReq};
use base::{Error, Result};
use std::sync::Arc;

/// Reads from several files with all reads in flight together, and returns the requests in the
/// order given. If one read fails, the others are still waited for and the first error is
/// returned.
pub fn read_across(reads: Vec<(Arc<dyn DiskFile>, ReadReq)>) -> Result<Vec<ReadReq>> {
    let _ = reads;
    Err(Error::NotSupported("M01-S4"))
}
