//! Encoding 4, frame of reference (`docs/format.md` 7.4). Its 128-bit form is in `decimal.rs`.
//! M03-S4 writes it.

use crate::block::EncodingId;
use crate::encoding::Encoding;
use base::{ColumnVector, Error, Result, Value};

/// Encoding 4.
pub struct Frame;

impl Encoding for Frame {
    fn id(&self) -> EncodingId {
        EncodingId::FRAME
    }

    fn name(&self) -> &'static str {
        "frame"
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
