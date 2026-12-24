//! Encoding 6, run-length: run ends and values (`docs/format.md` 7.6). M03-S4 writes it.

use crate::block::EncodingId;
use crate::encoding::Encoding;
use base::{ColumnVector, Error, Result, Value};

/// Encoding 6.
pub struct RunLength;

impl Encoding for RunLength {
    fn id(&self) -> EncodingId {
        EncodingId::RUN_LENGTH
    }

    fn name(&self) -> &'static str {
        "runlen"
    }

    fn estimate(&self, _sample: &ColumnVector) -> Option<usize> {
        None
    }

    fn encode(&self, _column: &ColumnVector, _out: &mut Vec<u8>) -> Result<()> {
        Err(Error::NotSupported("M03-S4"))
    }

    fn decode_batch(&self, _data: &[u8], _batch: usize, out: &mut ColumnVector) -> Result<()> {
        out.clear();
        Err(Error::NotSupported("M03-S4"))
    }

    fn decode_one(&self, _data: &[u8], _row: u32) -> Result<Value> {
        Err(Error::NotSupported("M03-S4"))
    }
}
