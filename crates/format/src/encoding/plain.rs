//! Encoding 1, plain: lengths and bytes (`docs/format.md` 7.1). A batch is the length of each
//! value as one packed batch and, from the next multiple of 8, the bytes of the values.
//!
//! The batches of FSST and zstd start in the same way, so their lengths are read and written
//! here, and so is the part of a sample that their estimates compress.

use crate::block::{EncodingId, MAX_BATCH_BYTES, corrupt, offset_by, round8};
use crate::encoding::Encoding;
use crate::encoding::column::{
    ColumnBuilder, ColumnView, PRELUDE_BYTES, as_bytes, as_bytes_mut, batch_ranges, column_len,
    decode_or_clear, fill_nulls,
};
use crate::encoding::packed::{Packed, SLOTS, packed_size, write_packed};
use base::{Bitmap, ColumnData, ColumnVector, Error, Result, Value, VarBytes};
use std::ops::Range;

/// The most bytes of values that an estimate compresses.
const ESTIMATE_BYTES: usize = 256 * 1024;

/// Encoding 1.
pub struct Plain;

pub(super) fn missing_row() -> Error {
    Error::InvalidArgument("the column's offsets do not fit its bytes".into())
}

/// Puts the values of `rows` one after another into `bytes`, and the length of each into
/// `lengths`. Both are emptied first.
pub(super) fn gather(
    values: &VarBytes,
    rows: Range<usize>,
    bytes: &mut Vec<u8>,
    lengths: &mut Vec<u32>,
) -> Result<()> {
    bytes.clear();
    lengths.clear();
    for row in rows {
        let value = values.get(row).ok_or_else(missing_row)?;
        bytes.extend_from_slice(value);
        lengths.push(u32::try_from(value.len()).map_err(|_| missing_row())?);
    }
    Ok(())
}

/// Appends the packed batch of the lengths, then zeros up to the next multiple of 8, counted
/// from where the batch starts.
pub(super) fn write_lengths(lengths: &[u32], out: &mut Vec<u8>) -> Result<()> {
    let start = out.len();
    write_packed(lengths, false, out)?;
    out.resize(start + round8(out.len() - start), 0);
    Ok(())
}

/// The sum of at most 1,024 lengths, which 64 bits always hold. It is not checked at every step, as
/// that is no loop for wide registers and took a third of the time of a column of short texts.
pub(super) fn total_of(lengths: &[u32]) -> u64 {
    lengths
        .iter()
        .fold(0, |total: u64, &len| total.wrapping_add(u64::from(len)))
}

/// Reads the lengths at the start of a batch of `rows` values into the first places of
/// `lengths`. Gives their sum, which is at most `most`, and what follows the lengths from the
/// next multiple of 8. No memory is taken. `at` is where the batch starts in the column data, for
/// the offset of an error.
pub(super) fn read_lengths<'a>(
    batch: &'a [u8],
    at: usize,
    most: usize,
    lengths: &mut [u32; SLOTS],
    rows: usize,
) -> Result<(usize, &'a [u8])> {
    let packed = Packed::<u32>::parse(batch, false).map_err(|error| offset_by(error, at))?;
    packed.unpack(lengths)?;
    let sum = total_of(lengths.get(..rows).unwrap_or(lengths));
    if sum > most as u64 {
        return Err(corrupt(
            "lengths that add up to more than a batch",
            at as u64,
        ));
    }
    let rest = batch
        .get(round8(packed.encoded_len())..)
        .ok_or_else(|| corrupt("a batch that ends inside its lengths", at as u64))?;
    Ok((sum as usize, rest))
}

/// Value `index` of values that stand one after another with these lengths.
pub(super) fn value_at<'a>(lengths: &[u32], bytes: &'a [u8], index: usize) -> Result<&'a [u8]> {
    let before = total_of(lengths.get(..index).unwrap_or(lengths)) as usize;
    lengths
        .get(index)
        .and_then(|&len| bytes.get(before..)?.get(..len as usize))
        .ok_or_else(|| Error::InvalidArgument(format!("value {index} is past its batch")))
}

/// Adds the offsets of values of these lengths, whose bytes are already at the end of `values`.
pub(super) fn push_ends(values: &mut VarBytes, lengths: &[u32]) {
    let mut end = values.offsets.last().copied().unwrap_or(0);
    values.offsets.reserve(lengths.len());
    for &len in lengths {
        end = end.saturating_add(len);
        values.offsets.push(end);
    }
}

/// Where the shared part starts in column data (`docs/format.md` 5.1), for the offset of an
/// error.
pub(super) fn shared_at(view: &ColumnView<'_>) -> usize {
    let validity = if view.nulls() > 0 {
        8 * view.rows().div_ceil(64)
    } else {
        0
    };
    round8(PRELUDE_BYTES + validity + 4 + 4 * (view.batches() + 1))
}

/// Refuses a shared part, for an encoding that has none.
pub(super) fn no_shared(view: &ColumnView<'_>) -> Result<()> {
    if view.shared().is_empty() {
        Ok(())
    } else {
        Err(corrupt(
            "a shared part where the encoding has none",
            shared_at(view) as u64,
        ))
    }
}

/// The rows of `range` of a column of variable length as a column, a null row empty and a value
/// cut after [`ESTIMATE_BYTES`].
pub(super) fn rows_of(column: &ColumnVector, range: Range<usize>) -> Option<ColumnVector> {
    let values = as_bytes(&column.data).ok()?;
    let mut bytes = VarBytes::new();
    let mut present = Bitmap::new();
    let mut nulls = false;
    for row in range {
        let null = column.is_null(row);
        let value = if null { &[][..] } else { values.get(row)? };
        bytes
            .push(value.get(..value.len().min(ESTIMATE_BYTES))?)
            .ok()?;
        present.push(!null);
        nulls |= null;
    }
    Some(ColumnVector {
        data: ColumnData::Bytes(bytes),
        validity: nulls.then_some(present),
    })
}

/// The size of the column data of a sample, from the size `size` gives for at most
/// [`ESTIMATE_BYTES`] of its values, scaled by the share of the sample's bytes that those are.
/// `None` when the sample is empty or not of variable length.
pub(super) fn estimate_by_share(
    sample: &ColumnVector,
    size: impl FnOnce(&ColumnVector) -> Option<usize>,
) -> Option<usize> {
    let values = as_bytes(&sample.data).ok()?;
    if sample.is_empty() {
        return None;
    }
    let len_of = |row: usize| {
        if sample.is_null(row) {
            0
        } else {
            values.get(row).map_or(0, <[u8]>::len)
        }
    };
    let total: usize = (0..sample.len()).map(len_of).sum();
    if total <= ESTIMATE_BYTES {
        return size(sample);
    }
    // The leading rows that fit; a first value that is too long by itself is cut.
    let (mut rows, mut bytes) = (0, 0);
    while rows < sample.len() && bytes < ESTIMATE_BYTES {
        let len = len_of(rows);
        if bytes > 0 && bytes + len > ESTIMATE_BYTES {
            break;
        }
        bytes += len.min(ESTIMATE_BYTES);
        rows += 1;
    }
    let part = size(&rows_of(sample, 0..rows)?)?;
    usize::try_from(part as u128 * total as u128 / bytes.max(1) as u128).ok()
}

/// The bytes of one batch of values, which must be exactly what its lengths say.
pub(super) fn values_of<'a>(
    view: &ColumnView<'a>,
    batch: usize,
    lengths: &mut [u32; SLOTS],
) -> Result<&'a [u8]> {
    let at = view.batch_offset(batch);
    let rows = view.batch_rows(batch).len();
    let (total, bytes) = read_lengths(view.batch(batch)?, at, MAX_BATCH_BYTES, lengths, rows)?;
    if bytes.len() != total {
        return Err(corrupt(
            "a plain batch of another length than its values",
            at as u64,
        ));
    }
    Ok(bytes)
}

impl Encoding for Plain {
    fn id(&self) -> EncodingId {
        EncodingId::PLAIN
    }

    fn name(&self) -> &'static str {
        "plain"
    }

    fn estimate(&self, sample: &ColumnVector) -> Option<usize> {
        let values = as_bytes(&sample.data).ok()?;
        let rows = sample.len();
        if rows == 0 {
            return None;
        }
        let mut nulls = 0;
        let mut lengths = Vec::with_capacity(SLOTS);
        let mut batches = Vec::new();
        for range in batch_ranges(rows) {
            lengths.clear();
            let mut bytes = 0;
            for row in range {
                let len = if sample.is_null(row) {
                    nulls += 1;
                    0
                } else {
                    values.get(row)?.len()
                };
                bytes += len;
                lengths.push(u32::try_from(len).ok()?);
            }
            batches.push(round8(packed_size(&lengths, false).ok()?) + bytes);
        }
        Some(column_len(rows, nulls, 0, batches))
    }

    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
        let column = fill_nulls(column)?;
        let mut builder = ColumnBuilder::new(out, EncodingId::PLAIN, &column)?;
        let values = as_bytes(&column.data)?;
        let mut bytes = Vec::new();
        let mut lengths = Vec::with_capacity(SLOTS);
        for batch in 0..builder.batches() {
            gather(values, builder.batch_rows(batch), &mut bytes, &mut lengths)?;
            let to = builder.batch();
            write_lengths(&lengths, to)?;
            to.extend_from_slice(&bytes);
        }
        builder.finish()
    }

    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
        decode_or_clear(out, |out| {
            let mut view = ColumnView::empty();
            view.read_as(data, EncodingId::PLAIN)?;
            view.check_output(&out.data)?;
            no_shared(&view)?;
            let mut lengths = [0; SLOTS];
            let bytes = values_of(&view, batch, &mut lengths)?;
            let values = as_bytes_mut(&mut out.data)?;
            values.bytes.extend_from_slice(bytes);
            let rows = view.batch_rows(batch).len();
            push_ends(values, lengths.get(..rows).unwrap_or_default());
            view.finish_batch(batch, out)
        })
    }

    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
        let mut view = ColumnView::empty();
        view.read_as(data, EncodingId::PLAIN)?;
        let (batch, index) = view.locate(row)?;
        if view.is_null(row as usize) {
            return Ok(Value::Null);
        }
        no_shared(&view)?;
        let mut lengths = [0; SLOTS];
        let bytes = values_of(&view, batch, &mut lengths)?;
        Ok(Value::Bytes(value_at(&lengths, bytes, index)?.into()))
    }
}
