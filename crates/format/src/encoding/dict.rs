//! Encoding 8, dictionary: entries and packed codes (`docs/format.md` 7.8). M03-S5 writes it.

use crate::block::EncodingId;
use crate::encoding::Encoding;
use base::{ColumnVector, Error, Result, Value};

/// Encoding 8.
pub struct Dictionary;

impl Encoding for Dictionary {
    fn id(&self) -> EncodingId {
        EncodingId::DICTIONARY
    }

    fn name(&self) -> &'static str {
        "dict"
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
