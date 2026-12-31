//! Encoding 4, frame of reference: packed numbers with a reference (`docs/format.md` 7.4). The
//! integer form is that of `bitpack.rs` with a reference in every batch; the 128-bit form, for
//! decimals, is in `decimal.rs`.
//!
//! The differences from the reference are unsigned and wrap, so a batch that spans a whole type
//! is stored too, at full width.

use crate::block::EncodingId;
use crate::encoding::Encoding;
use crate::encoding::bitpack::{decode_one_packed, decode_packed, encode_packed, estimate_packed};
use crate::encoding::column::{ColumnView, StorageClass, decode_or_clear, fill_nulls};
use crate::encoding::decimal;
use base::{ColumnVector, Result, Value};

/// Encoding 4.
pub struct Frame;

impl Encoding for Frame {
    fn id(&self) -> EncodingId {
        EncodingId::FRAME
    }

    fn name(&self) -> &'static str {
        "frame"
    }

    fn estimate(&self, sample: &ColumnVector) -> Option<usize> {
        if StorageClass::of(&sample.data).ok()? == StorageClass::I128 {
            return decimal::estimate(sample);
        }
        estimate_packed(&*fill_nulls(sample).ok()?, true)
    }

    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
        if StorageClass::of(&column.data)? == StorageClass::I128 {
            return decimal::encode(column, out);
        }
        encode_packed(&*fill_nulls(column)?, EncodingId::FRAME, true, out)
    }

    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
        decode_or_clear(out, |out| {
            let mut view = ColumnView::empty();
            view.read_as(data, EncodingId::FRAME)?;
            if view.class() == StorageClass::I128 {
                return decimal::decode_batch(data, batch, out);
            }
            decode_packed(&view, batch, true, out)
        })
    }

    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
        let mut view = ColumnView::empty();
        view.read_as(data, EncodingId::FRAME)?;
        if view.class() == StorageClass::I128 {
            return decimal::decode_one(data, row);
        }
        decode_one_packed(&view, row, true)
    }

    fn decimal_bounds(&self, data: &[u8], batch: usize) -> Option<(i128, i128)> {
        decimal::bounds(data, batch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{ColumnData, ColumnType};

    fn survives(values: &[i64]) -> Vec<u8> {
        let mut column = ColumnVector::new(ColumnType::I64);
        column.data = ColumnData::I64(values.to_vec());
        let mut bytes = Vec::new();
        Frame.encode(&column, &mut bytes).unwrap();
        assert_eq!(Frame.estimate(&column), Some(bytes.len()));
        let mut out = ColumnVector::new(ColumnType::I64);
        for (batch, want) in values.chunks(1_024).enumerate() {
            Frame.decode_batch(&bytes, batch, &mut out).unwrap();
            assert_eq!(out.data, ColumnData::I64(want.to_vec()), "batch {batch}");
        }
        for (row, &want) in values.iter().enumerate() {
            let got = Frame.decode_one(&bytes, row as u32);
            assert_eq!(got, Ok(Value::I64(want)), "row {row}");
        }
        bytes
    }

    /// Two values alone are cheapest as a reference and patches, many over the whole range need
    /// every one of the 64 bits.
    #[test]
    fn the_range_of_i64_survives() {
        let ends: Vec<i64> = (0..1_500)
            .map(|i| if i % 2 == 0 { i64::MIN } else { i64::MAX })
            .collect();
        // Behind a frame of 32 bytes: lanes of 64 bits, width 0 and 512 patches.
        assert_eq!(survives(&ends)[32..36], [64, 0, 0, 2]);

        let mut spread: Vec<i64> = (0..1_500i64)
            .map(|i| i.wrapping_mul(0x9E37_79B9_7F4A_7C15_u64 as i64))
            .collect();
        spread[7] = i64::MIN;
        spread[8] = i64::MAX;
        assert_eq!(survives(&spread)[32..36], [64, 64, 0, 0]);
    }
}
