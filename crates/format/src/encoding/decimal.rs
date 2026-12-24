//! The 128-bit form of encoding 4, frame of reference, for decimals (`docs/format.md` 7.4).
//! `frame.rs` passes class 5 here. M03-S6 writes it.

use base::{ColumnVector, Error, Result, Value};

/// The bytes the sample would take, or `None` when this form does not apply.
pub fn estimate(_sample: &ColumnVector) -> Option<usize> {
    None
}

/// Appends the column data of a column of decimals.
pub fn encode(_column: &ColumnVector, _out: &mut Vec<u8>) -> Result<()> {
    Err(Error::NotSupported("M03-S6"))
}

/// Fills `out` with one batch; on an error it is left empty.
pub fn decode_batch(_data: &[u8], _batch: usize, out: &mut ColumnVector) -> Result<()> {
    out.clear();
    Err(Error::NotSupported("M03-S6"))
}

/// The value of one row as `Decimal` or `Null`.
pub fn decode_one(_data: &[u8], _row: u32) -> Result<Value> {
    Err(Error::NotSupported("M03-S6"))
}
