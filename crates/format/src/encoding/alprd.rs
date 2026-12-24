//! Encoding 13, ALP-RD: floats cut into a left and a right part (`docs/format.md` 7.12). M03-S6
//! writes it.

use crate::block::EncodingId;
use crate::encoding::Encoding;
use base::{ColumnVector, Error, Result, Value};

/// Encoding 13.
pub struct AlpRd;

impl Encoding for AlpRd {
    fn id(&self) -> EncodingId {
        EncodingId::ALP_RD
    }

    fn name(&self) -> &'static str {
        "alprd"
    }

    fn estimate(&self, _sample: &ColumnVector) -> Option<usize> {
        None
    }

    fn encode(&self, _column: &ColumnVector, _out: &mut Vec<u8>) -> Result<()> {
        Err(Error::NotSupported("M03-S6"))
    }

    fn decode_batch(&self, _data: &[u8], _batch: usize, out: &mut ColumnVector) -> Result<()> {
        out.clear();
        Err(Error::NotSupported("M03-S6"))
    }

    fn decode_one(&self, _data: &[u8], _row: u32) -> Result<Value> {
        Err(Error::NotSupported("M03-S6"))
    }
}
