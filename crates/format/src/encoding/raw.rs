//! Encoding 14, raw fixed width (`docs/format.md` 7.13): a batch is its n values one after
//! another. It takes classes 2 to 7 and 9.
//!
//! The other encodings copy this shape:
//!
//! - `encode` fills the nulls, writes through [`ColumnBuilder`] and ends with `finish`;
//! - `decode_batch` runs in [`decode_or_clear`], reads through [`ColumnView`], checks the class
//!   of `out`, then the exact length of the batch, and ends with `finish_batch`;
//! - `decode_one` returns `Null` for a null row and reads no more than it needs.

use crate::block::{EncodingId, corrupt};
use crate::encoding::Encoding;
use crate::encoding::column::{
    ColumnBuilder, ColumnView, batch_ranges, column_len, decode_or_clear, fill_nulls, read_fixed,
    storage_value, write_fixed,
};
use base::{ColumnVector, Error, Result, Value};

/// Encoding 14.
pub struct Raw;

/// The bytes of one value of a view of this encoding.
fn width_of(view: &ColumnView<'_>) -> Result<usize> {
    view.class()
        .stored_width()
        .ok_or_else(|| corrupt("raw values of variable length", 2))
}

/// The bytes of a batch, which must be exactly its values.
fn values<'a>(view: &ColumnView<'a>, batch: usize, width: usize) -> Result<&'a [u8]> {
    let bytes = view.batch(batch)?;
    if bytes.len() == view.batch_rows(batch).len() * width {
        Ok(bytes)
    } else {
        Err(corrupt(
            "a raw batch of another length than its values",
            view.batch_offset(batch) as u64,
        ))
    }
}

impl Encoding for Raw {
    fn id(&self) -> EncodingId {
        EncodingId::RAW
    }

    fn name(&self) -> &'static str {
        "raw"
    }

    fn estimate(&self, sample: &ColumnVector) -> Option<usize> {
        let class = crate::encoding::column::StorageClass::of(&sample.data).ok()?;
        if !crate::encoding::takes(EncodingId::RAW, class) || sample.is_empty() {
            return None;
        }
        let width = class.stored_width()?;
        let rows = sample.len();
        let nulls = sample
            .validity
            .as_ref()
            .map_or(0, |v| v.len().saturating_sub(v.count_present()));
        Some(column_len(
            rows,
            nulls,
            0,
            batch_ranges(rows).map(|range| range.len() * width),
        ))
    }

    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
        let column = fill_nulls(column)?;
        let mut builder = ColumnBuilder::new(out, EncodingId::RAW, &column)?;
        for batch in 0..builder.batches() {
            let rows = builder.batch_rows(batch);
            write_fixed(&column.data, rows, builder.batch())?;
        }
        builder.finish()
    }

    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
        decode_or_clear(out, |out| {
            let mut view = ColumnView::empty();
            view.read_as(data, EncodingId::RAW)?;
            view.check_output(&out.data)?;
            let bytes = values(&view, batch, width_of(&view)?)?;
            read_fixed(&mut out.data, bytes, view.batch_offset(batch))?;
            view.finish_batch(batch, out)
        })
    }

    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
        let mut view = ColumnView::empty();
        view.read_as(data, EncodingId::RAW)?;
        let (batch, index) = view.locate(row)?;
        if view.is_null(row as usize) {
            return Ok(Value::Null);
        }
        let width = width_of(&view)?;
        let bytes = values(&view, batch, width)?;
        let at = view.batch_offset(batch) + index * width;
        let value = bytes
            .get(index * width..)
            .and_then(|rest| rest.get(..width))
            .ok_or_else(|| Error::InvalidArgument(format!("row {row} is past its batch")))?;
        storage_value(view.class(), value, at)
    }
}
