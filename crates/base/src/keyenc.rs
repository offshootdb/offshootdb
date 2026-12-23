//! Keys as bytes whose byte order equals the order of the values (contracts B1). Built in M01-S3.

use crate::error::{Error, Result};
use crate::types::{ColumnType, Value};

/// Appends the key of `values` to `out`. `desc` has one entry per value, or is empty for all
/// ascending.
pub fn encode_key(values: &[Value], desc: &[bool], out: &mut Vec<u8>) -> Result<()> {
    let _ = (values, desc, out);
    Err(Error::NotSupported("M01-S3"))
}

/// The values of a key.
pub fn decode_key(bytes: &[u8], types: &[ColumnType], desc: &[bool]) -> Result<Vec<Value>> {
    let _ = (bytes, types, desc);
    Err(Error::NotSupported("M01-S3"))
}

/// A short key above `low` and at most `high`.
pub fn shortest_separator(low: &[u8], high: &[u8]) -> Vec<u8> {
    let _ = (low, high);
    unimplemented!("M01-S3")
}
