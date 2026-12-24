//! Encoding 3, bit-packed: packed numbers without a reference (`docs/format.md` 7.3). M03-S4
//! writes it.

use crate::block::EncodingId;
use crate::encoding::Encoding;
use base::{ColumnVector, Error, Result, Value};

/// Encoding 3.
pub struct BitPacked;

impl Encoding for BitPacked {
    fn id(&self) -> EncodingId {
        EncodingId::BITPACKED
    }

    fn name(&self) -> &'static str {
        "bitpack"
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
