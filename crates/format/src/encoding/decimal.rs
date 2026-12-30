//! The 128-bit form of encoding 4, frame of reference, for decimals (`docs/format.md` 7.4).
//! `frame.rs` passes class 5 here.
//!
//! A batch is its smallest value in 16 bytes, then the differences from it as u64 in a packed
//! batch without a reference of its own. So a column with a batch whose values span 2^64 or more
//! cannot be written this way, and the writer of a block uses raw for it.

use crate::block::{EncodingId, corrupt, offset_by};
use crate::encoding::column::{
    ColumnBuilder, ColumnView, StorageClass, as_i128, as_i128_mut, column_len, decode_or_clear,
    fill_nulls,
};
use crate::encoding::packed::{Packed, packed_size, with_slots, write_packed};
use base::{BATCH_ROWS, ColumnVector, Error, Result, Value};
use kernels::widen;

/// The bytes of the reference of a batch.
const REFERENCE: usize = 16;

/// The reference of a batch, its smallest value, or `None` when it spans 2^64 or more.
fn reference_of(values: &[i128]) -> Option<i128> {
    let smallest = *values.iter().min()?;
    let largest = *values.iter().max()?;
    // Checked twice: the span of two i128 need not fit an i128.
    u64::try_from(largest.checked_sub(smallest)?).ok()?;
    Some(smallest)
}

/// The differences of the values of a batch from its reference, which [`reference_of`] has given.
fn differences(values: &[i128], reference: i128) -> Vec<u64> {
    values
        .iter()
        .map(|value| value.wrapping_sub(reference) as u64)
        .collect()
}

/// The bytes the sample would take, or `None` when this form does not apply: the column is not of
/// decimals, is empty, or has a batch that spans 2^64 or more.
pub fn estimate(sample: &ColumnVector) -> Option<usize> {
    let rows = sample.len();
    if rows == 0 {
        return None;
    }
    let nulls = sample
        .validity
        .as_ref()
        .map_or(0, |v| v.len().saturating_sub(v.count_present()));
    let column = fill_nulls(sample).ok()?;
    let lens = as_i128(&column.data)
        .ok()?
        .chunks(BATCH_ROWS)
        .map(|batch| {
            let differences = differences(batch, reference_of(batch)?);
            Some(REFERENCE + packed_size(&differences, false).ok()?)
        })
        .collect::<Option<Vec<_>>>()?;
    Some(column_len(rows, nulls, 0, lens))
}

/// Appends the column data of a column of decimals. `InvalidArgument`, and nothing written, when a
/// batch spans 2^64 or more.
pub fn encode(column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
    if StorageClass::of(&column.data)? != StorageClass::I128 {
        return Err(Error::InvalidArgument(
            "a frame of reference of 16 bytes takes decimals".into(),
        ));
    }
    let column = fill_nulls(column)?;
    let values = as_i128(&column.data)?;
    // Every batch is looked at before a byte is written.
    let references = values
        .chunks(BATCH_ROWS)
        .enumerate()
        .map(|(batch, values)| {
            reference_of(values).ok_or_else(|| {
                Error::InvalidArgument(format!("batch {batch} of decimals spans 2^64 or more"))
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let mut builder = ColumnBuilder::new(out, EncodingId::FRAME, &column)?;
    for (batch, reference) in values.chunks(BATCH_ROWS).zip(references) {
        let out = builder.batch();
        out.extend_from_slice(&reference.to_le_bytes());
        write_packed(&differences(batch, reference), false, out)?;
    }
    builder.finish()
}

/// The frame of the column data of decimals, which has no shared part.
fn read_view<'a>(view: &mut ColumnView<'a>, data: &'a [u8]) -> Result<()> {
    view.read_as(data, EncodingId::FRAME)?;
    if view.class() != StorageClass::I128 {
        return Err(corrupt("a frame of reference of another class", 2));
    }
    if !view.shared().is_empty() {
        return Err(corrupt("a shared part in a frame of reference", 0));
    }
    Ok(())
}

/// The reference and the differences of one batch, its length checked.
fn parse<'a>(view: &ColumnView<'a>, batch: usize) -> Result<(i128, Packed<'a, u64>)> {
    let bytes = view.batch(batch)?;
    let at = view.batch_offset(batch);
    let (reference, rest) = bytes
        .split_first_chunk::<REFERENCE>()
        .ok_or_else(|| corrupt("a decimal batch that ends early", (at + bytes.len()) as u64))?;
    let differences =
        Packed::parse(rest, false).map_err(|error| offset_by(error, at + REFERENCE))?;
    if REFERENCE + differences.encoded_len() != bytes.len() {
        return Err(corrupt(
            "a decimal batch of another length than its content",
            at as u64,
        ));
    }
    Ok((i128::from_le_bytes(*reference), differences))
}

/// The value a difference stands for; a sum outside i128 is `Corrupt`.
fn sum(reference: i128, difference: u64, at: usize) -> Result<i128> {
    reference
        .checked_add(i128::from(difference))
        .ok_or_else(|| corrupt("a decimal past the largest i128", at as u64))
}

/// Fills `out` with one batch; on an error it is left empty.
pub fn decode_batch(data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
    decode_or_clear(out, |out| {
        let mut view = ColumnView::empty();
        read_view(&mut view, data)?;
        view.check_output(&out.data)?;
        let (reference, packed) = parse(&view, batch)?;
        let rows = view.batch_rows(batch).len();
        let to = as_i128_mut(&mut out.data)?;
        with_slots(|differences: &mut [u64; _]| {
            packed.unpack(differences)?;
            let differences = differences.get(..rows).unwrap_or_default();
            // At least the largest difference, and found by a loop for wide registers.
            let bound = differences.iter().fold(0, |bits, d| bits | d);
            let reference_64 = i64::try_from(reference).ok();
            if let Some(reference) =
                reference_64.filter(|reference| reference.checked_add_unsigned(bound).is_some())
            {
                // Every sum fits 64 bits, so several rows are added together.
                widen::append(reference, differences, to);
                return Ok(());
            }
            // The largest sum fits, so every sum does.
            let largest = differences.iter().copied().max().unwrap_or(0);
            sum(reference, largest, view.batch_offset(batch))?;
            to.extend(
                differences
                    .iter()
                    .map(|&d| reference.wrapping_add(i128::from(d))),
            );
            Ok(())
        })?;
        view.finish_batch(batch, out)
    })
}

/// The reference, and what it is with the largest difference that the width or a patch allows. A null
/// row holds 0, which is within every precision, so it does not count.
pub fn bounds(data: &[u8], batch: usize) -> Option<(i128, i128)> {
    let mut view = ColumnView::empty();
    read_view(&mut view, data).ok()?;
    let (reference, differences) = parse(&view, batch).ok()?;
    let largest = differences.largest();
    Some((reference, reference.checked_add(largest.into())?))
}

/// The value of one row as `Decimal` or `Null`.
pub fn decode_one(data: &[u8], row: u32) -> Result<Value> {
    let mut view = ColumnView::empty();
    read_view(&mut view, data)?;
    let (batch, index) = view.locate(row)?;
    if view.is_null(row as usize) {
        return Ok(Value::Null);
    }
    let (reference, differences) = parse(&view, batch)?;
    let difference = differences.get(index)?;
    sum(reference, difference, view.batch_offset(batch)).map(Value::Decimal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{ColumnData, ColumnType};

    const DECIMAL: ColumnType = ColumnType::Decimal {
        precision: 38,
        scale: 2,
    };

    fn decimals(values: Vec<i128>) -> ColumnVector {
        ColumnVector {
            data: ColumnData::Decimal(values),
            validity: None,
        }
    }

    fn encoded(values: Vec<i128>) -> Vec<u8> {
        let mut bytes = Vec::new();
        encode(&decimals(values), &mut bytes).unwrap();
        bytes
    }

    #[test]
    fn a_batch_is_a_reference_and_differences() {
        let bytes = encoded(vec![-3, 4, -3]);
        let view = ColumnView::parse(&bytes).unwrap();
        assert_eq!(view.encoding(), EncodingId::FRAME);
        let batch = view.batch(0).unwrap();
        assert_eq!(batch[..16], (-3i128).to_le_bytes());
        // Lanes of 64 bits, no reference of the packed batch.
        assert_eq!(batch[16], 64);
        assert_eq!(batch[20..24], [0; 4]);
        assert_eq!(decode_one(&bytes, 1), Ok(Value::Decimal(4)));
    }

    #[test]
    fn a_span_of_2_to_the_64_is_refused() {
        let widest = i128::from(u64::MAX);
        for smallest in [i128::MIN, -7, 0, i128::MAX - widest] {
            assert_eq!(reference_of(&[smallest + widest, smallest]), Some(smallest));
        }
        for values in [[0, widest + 1], [-1, widest], [i128::MIN, i128::MAX]] {
            assert_eq!(reference_of(&values), None, "{values:?}");
            let column = decimals(values.to_vec());
            assert_eq!(estimate(&column), None);
            let mut out = vec![9];
            let refused = encode(&column, &mut out);
            assert!(matches!(refused, Err(Error::InvalidArgument(_))));
            assert_eq!(out, [9], "nothing is written for a refused column");
        }
    }

    /// Sums on both sides of what 64 bits hold, as those that fit take a way of their own.
    #[test]
    fn values_around_the_ends_of_64_bits_come_back() {
        let ends = [i64::MIN, 0, i64::MAX].map(i128::from);
        for end in ends {
            for start in [end - 5, end - 1, end, end + 1] {
                let values: Vec<i128> = (0..9).map(|step| start + step * step).collect();
                let bytes = encoded(values.clone());
                let mut out = ColumnVector::new(DECIMAL);
                decode_batch(&bytes, 0, &mut out).unwrap();
                assert_eq!(out.data, ColumnData::Decimal(values), "from {start}");
            }
        }
    }

    #[test]
    fn no_value_lies_outside_the_bounds() {
        // Without a patch, with one, and in the second batch.
        let mut values: Vec<i128> = (0..2_000).map(|row| -700 + row % 8).collect();
        values[1_500] = 1 << 40;
        let bytes = encoded(values.clone());
        assert_eq!(bounds(&bytes, 0), Some((-700, -693)));
        let (low, high) = bounds(&bytes, 1).unwrap();
        assert!(low <= -700 && (1 << 40..1 << 42).contains(&high));
        assert_eq!(bounds(&bytes, 2), None);
        // Bounds past the largest number are none.
        let bytes = encoded(vec![i128::MAX - 2, i128::MAX]);
        assert_eq!(bounds(&bytes, 0), None);
    }

    #[test]
    fn a_sum_past_the_largest_i128_is_corrupt() {
        let mut bytes = encoded(vec![i128::MAX - 1, i128::MAX]);
        let at = ColumnView::parse(&bytes).unwrap().batch_offset(0);
        // The reference moves up by one, so the difference of 1 no longer fits.
        bytes[at..at + 16].copy_from_slice(&i128::MAX.to_le_bytes());
        let mut out = ColumnVector::new(DECIMAL);
        let error = decode_batch(&bytes, 0, &mut out).unwrap_err();
        assert_eq!(error, corrupt("a decimal past the largest i128", at as u64));
        assert!(out.is_empty());
        assert_eq!(decode_one(&bytes, 1), Err(error));
        assert_eq!(decode_one(&bytes, 0), Ok(Value::Decimal(i128::MAX)));
    }

    #[test]
    fn only_decimals_are_taken() {
        let ints = ColumnVector {
            data: ColumnData::I64(vec![1]),
            validity: None,
        };
        let mut out = Vec::new();
        assert!(encode(&ints, &mut out).is_err());
        assert_eq!(estimate(&ints), None);
        assert_eq!(estimate(&decimals(Vec::new())), None);
        assert!(encode(&decimals(Vec::new()), &mut out).is_err());
        assert_eq!(out, []);
        // Column data of integers is not this form of encoding 4.
        let mut builder = ColumnBuilder::new(&mut out, EncodingId::FRAME, &ints).unwrap();
        builder.batch();
        builder.finish().unwrap();
        assert!(matches!(decode_one(&out, 0), Err(Error::Corrupt { .. })));
    }
}
