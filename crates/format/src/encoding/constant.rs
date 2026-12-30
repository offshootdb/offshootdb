//! Encoding 2, constant: one value in the shared part (`docs/format.md` 7.2).
//!
//! All rows that are not null have the same bits, so 0 and -0 are two values and a NaN is itself.
//! Every batch is empty. A column of nulls only has an empty shared part too.
//!
//! The one value is all that the bytes hold, so a few bytes can stand for any number of rows.
//! The reader checks what a batch decodes to against the 8 MiB of `docs/format.md` 12 before it
//! takes memory.

use crate::block::{EncodingId, MAX_BATCH_BYTES, corrupt};
use crate::encoding::Encoding;
use crate::encoding::bitpack::{exact_length, rows_and_nulls, shared_offset};
use crate::encoding::column::{
    ColumnBuilder, ColumnView, StorageClass, as_bytes_mut, batch_ranges, column_len,
    decode_or_clear, fill_nulls, read_fixed, storage_value, value_bytes,
};
use base::{Bitmap, ColumnData, ColumnVector, Error, Result, Value, VarBytes};
use std::ops::Range;

/// The bytes of copies of a value of fixed width that go into a column at once.
const COPY_BYTES: usize = 4096;

/// Encoding 2.
pub struct Constant;

/// The one value of a column, empty when every row is null, or `None` when two rows differ.
fn only_value(column: &ColumnVector) -> Result<Option<Vec<u8>>> {
    let mut value: Option<Vec<u8>> = None;
    let mut scratch = Vec::new();
    for row in (0..column.len()).filter(|&row| !column.is_null(row)) {
        let bytes = value_bytes(&column.data, row, &mut scratch)?;
        match &value {
            None => value = Some(bytes.to_vec()),
            Some(first) if first.as_slice() != bytes => return Ok(None),
            Some(_) => {}
        }
    }
    Ok(Some(value.unwrap_or_default()))
}

/// Whether the batch of these rows decodes to 8 MiB at most: `value_width` for every row, or for
/// variable length the value for every row that is present.
fn fits(
    class: StorageClass,
    value_len: usize,
    rows: Range<usize>,
    present: impl Fn(usize) -> bool,
) -> bool {
    let bytes = match class.stored_width() {
        Some(width) => rows.len().saturating_mul(width),
        // Even with a value in every row, so that no row needs a look.
        None if rows.len().saturating_mul(value_len) <= MAX_BATCH_BYTES => return true,
        None => rows
            .filter(|&row| present(row))
            .count()
            .saturating_mul(value_len),
    };
    bytes <= MAX_BATCH_BYTES
}

/// The value in the shared part, `None` when every row is null. A shared part that is not one
/// value of the class is `Corrupt`.
fn value_of<'a>(view: &ColumnView<'a>) -> Result<Option<&'a [u8]>> {
    let shared = view.shared();
    let wrong = || {
        corrupt(
            "a shared part that is not one value",
            shared_offset(view) as u64,
        )
    };
    if view.nulls() == view.rows() {
        return if shared.is_empty() {
            Ok(None)
        } else {
            Err(wrong())
        };
    }
    match view.class().stored_width() {
        Some(width) if shared.len() != width => Err(wrong()),
        _ => Ok(Some(shared)),
    }
}

/// A batch of this encoding is empty.
fn check_batch(view: &ColumnView<'_>, batch: usize) -> Result<()> {
    let bytes = view.batch(batch)?;
    exact_length(view.batch_offset(batch), bytes.len(), 0)
}

/// Appends `count` copies of a value of fixed width, which stands at `at` in the column data.
fn push_copies(data: &mut ColumnData, value: &[u8], count: usize, at: usize) -> Result<()> {
    let per_step = (COPY_BYTES / value.len().max(1)).clamp(1, count.max(1));
    let step = value.repeat(per_step);
    let mut left = count;
    while left > 0 {
        let now = left.min(per_step);
        let bytes = step.get(..now * value.len()).unwrap_or_default();
        read_fixed(data, bytes, at)?;
        left -= now;
    }
    Ok(())
}

/// Appends the value once for each of `rows` rows, and an empty one for each that is null. `values` is
/// empty, and [`fits`] has seen that they are at most 8 MiB together.
fn push_texts(values: &mut VarBytes, value: &[u8], present: Option<&Bitmap>, rows: usize) {
    let len = value.len() as u32;
    let copies = present.map_or(rows, Bitmap::count_present);
    if len == 0 || copies == 0 {
        values.offsets.resize(1 + rows, 0);
        return;
    }
    match present {
        Some(present) if copies < rows => {
            let mut end = 0;
            values.offsets.extend((0..rows).map(|row| {
                end += len * u32::from(present.get(row));
                end
            }));
        }
        _ => values
            .offsets
            .extend((1..=rows as u32).map(|row| row * len)),
    }
    match *value {
        [byte] => values.bytes.resize(copies, byte),
        _ => values
            .bytes
            .extend(std::iter::repeat_n(value, copies).flatten()),
    }
}

impl Encoding for Constant {
    fn id(&self) -> EncodingId {
        EncodingId::CONSTANT
    }

    fn name(&self) -> &'static str {
        "constant"
    }

    fn estimate(&self, sample: &ColumnVector) -> Option<usize> {
        let class = StorageClass::of(&sample.data).ok()?;
        let (rows, nulls) = rows_and_nulls(sample)?;
        let value = only_value(sample).ok()??;
        let present = |row| !sample.is_null(row);
        batch_ranges(rows)
            .all(|range| fits(class, value.len(), range, present))
            .then(|| column_len(rows, nulls, value.len(), batch_ranges(rows).map(|_| 0)))
    }

    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
        let column = fill_nulls(column)?;
        let value = only_value(&column)?
            .ok_or_else(|| Error::InvalidArgument("the column holds more than one value".into()))?;
        let mut builder = ColumnBuilder::new(out, EncodingId::CONSTANT, &column)?;
        builder.set_shared(&value)?;
        for _ in 0..builder.batches() {
            builder.batch();
        }
        builder.finish()
    }

    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
        decode_or_clear(out, |out| {
            let mut view = ColumnView::empty();
            view.read_as(data, EncodingId::CONSTANT)?;
            view.check_output(&out.data)?;
            check_batch(&view, batch)?;
            let value = value_of(&view)?;
            let rows = view.batch_rows(batch);
            let value_len = value.map_or(0, <[u8]>::len);
            if !fits(view.class(), value_len, rows.clone(), |r| !view.is_null(r)) {
                return Err(corrupt(
                    "a batch that decodes to over 8 MiB",
                    shared_offset(&view) as u64,
                ));
            }
            match view.class().stored_width() {
                Some(width) => {
                    // A column of nulls only holds zeros.
                    let zero;
                    let value = match value {
                        Some(value) => value,
                        None => {
                            zero = vec![0; width];
                            &zero
                        }
                    };
                    push_copies(&mut out.data, value, rows.len(), shared_offset(&view))?;
                }
                None => {
                    let values = as_bytes_mut(&mut out.data)?;
                    let present = view.batch_validity(batch)?;
                    push_texts(
                        values,
                        value.unwrap_or_default(),
                        present.as_ref(),
                        rows.len(),
                    );
                }
            }
            view.finish_batch(batch, out)
        })
    }

    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
        let mut view = ColumnView::empty();
        view.read_as(data, EncodingId::CONSTANT)?;
        let (batch, _) = view.locate(row)?;
        check_batch(&view, batch)?;
        match value_of(&view)? {
            Some(value) if !view.is_null(row as usize) => {
                storage_value(view.class(), value, shared_offset(&view))
            }
            _ => Ok(Value::Null),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{ColumnType, VarBytes};

    fn column(ty: ColumnType, values: &[Value]) -> ColumnVector {
        let mut column = ColumnVector::new(ty);
        for value in values {
            column.push(value).unwrap();
        }
        column
    }

    fn written(column: &ColumnVector) -> Vec<u8> {
        let mut bytes = Vec::new();
        Constant.encode(column, &mut bytes).unwrap();
        assert_eq!(Constant.estimate(column), Some(bytes.len()));
        bytes
    }

    fn corrupt_both_ways(bytes: &[u8], ty: ColumnType) {
        let mut out = ColumnVector::new(ty);
        let batch = Constant.decode_batch(bytes, 0, &mut out);
        assert!(matches!(batch, Err(Error::Corrupt { .. })), "{batch:?}");
        assert!(out.is_empty());
    }

    #[test]
    fn zero_and_minus_zero_are_two_values() {
        let zeros = [Value::F64(0.0), Value::F64(-0.0)];
        let zeros = column(ColumnType::F64, &zeros);
        assert_eq!(Constant.estimate(&zeros), None);
        let mut out = Vec::new();
        let result = Constant.encode(&zeros, &mut out);
        assert!(matches!(result, Err(Error::InvalidArgument(_))));
        assert_eq!(out, []);

        let nan = Value::F32(f32::from_bits(0xFFC0_0042));
        let nans = column(ColumnType::F32, &[nan.clone(), Value::Null, nan.clone()]);
        let bytes = written(&nans);
        assert!(Constant.decode_one(&bytes, 2).unwrap().same_bits(&nan));
        assert_eq!(Constant.decode_one(&bytes, 1), Ok(Value::Null));
    }

    #[test]
    fn a_text_comes_out_for_every_row_that_has_it() {
        // Every row, none, and some, over more than one batch and a short one behind it.
        let present: [fn(usize) -> bool; 4] = [|_| true, |_| false, |r| r % 3 == 0, |r| r == 1_500];
        for text in ["", "N", "store and forward"] {
            for present in present {
                let row = |row| {
                    if present(row) {
                        Value::Text(text.into())
                    } else {
                        Value::Null
                    }
                };
                let values: Vec<Value> = (0..2_100).map(row).collect();
                let bytes = written(&column(ColumnType::Text, &values));
                for (batch, wanted) in values.chunks(1_024).enumerate() {
                    let mut out = column(ColumnType::Text, &[Value::Text("left over".into())]);
                    Constant.decode_batch(&bytes, batch, &mut out).unwrap();
                    // The same as values that are pushed one after the other.
                    assert_eq!(out.data, column(ColumnType::Text, wanted).data);
                    let nulls = |out: &ColumnVector| {
                        (0..wanted.len())
                            .map(|r| out.is_null(r))
                            .collect::<Vec<_>>()
                    };
                    assert_eq!(nulls(&out), nulls(&column(ColumnType::Text, wanted)));
                }
            }
        }
    }

    #[test]
    fn the_value_is_stored_once() {
        let nulls = column(ColumnType::I32, &[Value::Null, Value::Null]);
        // shared_len 0, then the frame alone: two offsets of 32.
        let bytes = written(&nulls);
        assert_eq!(bytes.len(), 40);
        assert_eq!(bytes[24..36], [0, 0, 0, 0, 40, 0, 0, 0, 40, 0, 0, 0]);
        assert_eq!(Constant.decode_one(&bytes, 0), Ok(Value::Null));

        let text = Value::Text("ant".into());
        let texts = column(ColumnType::Text, &[text.clone(), Value::Null, text]);
        let bytes = written(&texts);
        assert_eq!(bytes[24..28], [3, 0, 0, 0]);
        assert_eq!(bytes[40..43], *b"ant");
        let mut out = ColumnVector::new(ColumnType::Text);
        Constant.decode_batch(&bytes, 0, &mut out).unwrap();
        assert_eq!(out, texts);
    }

    #[test]
    fn a_shared_part_that_is_no_value_is_corrupt() {
        let bytes = written(&column(ColumnType::I32, &[Value::I32(7)]));
        for length in [0, 3, 5] {
            let mut bad = bytes.clone();
            bad[16] = length;
            // The frame still holds: the batch offsets stay at 40.
            corrupt_both_ways(&bad, ColumnType::I32);
            assert!(Constant.decode_one(&bad, 0).is_err(), "{length}");
        }
    }

    /// A value and a row count of a few bytes must not make the reader take gigabytes.
    #[test]
    fn a_batch_over_8_mib_is_refused_before_it_is_built() {
        let long = Value::Text("x".repeat(9_000).into());
        let texts = column(ColumnType::Text, &[long]);
        let mut bytes = written(&texts);
        // 1,024 rows are still one batch: 9 MB of them.
        bytes[8..12].copy_from_slice(&1_024u32.to_le_bytes());
        corrupt_both_ways(&bytes, ColumnType::Text);

        let ty = ColumnType::Vector { dims: 65_535 };
        let mut vectors = ColumnVector::new(ty);
        for _ in 0..32 {
            vectors.push(&Value::Null).unwrap();
        }
        let mut bytes = written(&vectors);
        // 1,024 vectors of 256 KB, and no value stored at all: nulls stays equal to rows.
        bytes[8..12].copy_from_slice(&1_024u32.to_le_bytes());
        bytes[12..16].copy_from_slice(&1_024u32.to_le_bytes());
        let mut out = ColumnVector::new(ty);
        assert!(Constant.decode_batch(&bytes, 0, &mut out).is_err());
        assert!(out.is_empty());
    }

    #[test]
    fn a_batch_over_8_mib_has_no_estimate_and_no_encoding() {
        let mut texts = ColumnVector::new(ColumnType::Text);
        let mut values = VarBytes::new();
        for _ in 0..1_000 {
            values.push(&[b'x'; 9_000]).unwrap();
        }
        texts.data = ColumnData::Text(values);
        assert_eq!(Constant.estimate(&texts), None);
        let mut out = Vec::new();
        assert!(Constant.encode(&texts, &mut out).is_err());
        assert_eq!(out, []);
    }
}
