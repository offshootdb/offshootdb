//! Encoding 5, delta: bases and packed deltas in lanes (`docs/format.md` 7.5). M03-S4 writes
//! it.

use crate::block::EncodingId;
use crate::encoding::Encoding;
use base::{ColumnVector, Error, Result, Value};

/// Encoding 5.
pub struct Delta;

impl Encoding for Delta {
    fn id(&self) -> EncodingId {
        EncodingId::DELTA
    }

    fn name(&self) -> &'static str {
        "delta"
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
