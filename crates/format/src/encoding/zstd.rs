//! Encodings 10 and 11, zstd without and with a dictionary (`docs/format.md` 7.10). In this
//! module the crate `zstd` is `::zstd`. M03-S5 writes it.

use crate::block::EncodingId;
use crate::encoding::Encoding;
use base::{ColumnVector, Error, Result, Value};
// M03-S5 uses the crate; until then this keeps it from being reported as unused.
use ::zstd as _;

/// Encoding 10.
pub struct Zstd;

impl Encoding for Zstd {
    fn id(&self) -> EncodingId {
        EncodingId::ZSTD
    }

    fn name(&self) -> &'static str {
        "zstd"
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

/// Encoding 11.
pub struct ZstdDictionary;

impl Encoding for ZstdDictionary {
    fn id(&self) -> EncodingId {
        EncodingId::ZSTD_DICT
    }

    fn name(&self) -> &'static str {
        "zstd_dict"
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

/// Writes one zstd frame of `bytes`, without a dictionary.
pub fn compress_frame(_bytes: &[u8], _out: &mut Vec<u8>) -> Result<()> {
    Err(Error::NotSupported("M03-S5"))
}

/// Appends the `raw_len` bytes of the frame, which `dictionary` belongs to; an empty one means
/// none. Every size is checked before memory is taken.
pub fn expand_frame(
    _frame: &[u8],
    _raw_len: usize,
    _dictionary: &[u8],
    _out: &mut Vec<u8>,
) -> Result<()> {
    Err(Error::NotSupported("M03-S5"))
}
