//! Encoding 9, FSST: a symbol table and a code per symbol (`docs/format.md` 7.9). M03-S5 writes
//! it.

use crate::block::EncodingId;
use crate::encoding::Encoding;
use base::{ColumnVector, Error, Result, Value};

/// Encoding 9.
pub struct Fsst;

impl Encoding for Fsst {
    fn id(&self) -> EncodingId {
        EncodingId::FSST
    }

    fn name(&self) -> &'static str {
        "fsst"
    }

    fn estimate(&self, _sample: &ColumnVector) -> Option<usize> {
        None
    }

    fn encode(&self, _column: &ColumnVector, _out: &mut Vec<u8>) -> Result<()> {
        Err(Error::NotSupported("M03-S5"))
    }

    fn decode_batch(&self, _data: &[u8], _batch: usize, out: &mut ColumnVector) -> Result<()> {
        out.clear();
        Err(Error::NotSupported("M03-S5"))
    }

    fn decode_one(&self, _data: &[u8], _row: u32) -> Result<Value> {
        Err(Error::NotSupported("M03-S5"))
    }
}

/// Writes a symbol table made for `value` and then the codes of `value`, as a long value chunk
/// stores them (`docs/format.md` 8.2).
pub fn compress_one(_value: &[u8], _out: &mut Vec<u8>) -> Result<()> {
    Err(Error::NotSupported("M03-S5"))
}

/// Reads what [`compress_one`] wrote and appends the value, which must be exactly `raw_len`
/// bytes.
pub fn expand_one(_bytes: &[u8], _raw_len: usize, _out: &mut Vec<u8>) -> Result<()> {
    Err(Error::NotSupported("M03-S5"))
}
