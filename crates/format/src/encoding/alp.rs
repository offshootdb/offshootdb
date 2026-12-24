//! Encoding 12, ALP: floats that were short decimals (`docs/format.md` 7.11). M03-S6 writes it.

use crate::block::EncodingId;
use crate::encoding::Encoding;
use base::{ColumnVector, Error, Result, Value};

/// Encoding 12.
pub struct Alp;

impl Encoding for Alp {
    fn id(&self) -> EncodingId {
        EncodingId::ALP
    }

    fn name(&self) -> &'static str {
        "alp"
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
