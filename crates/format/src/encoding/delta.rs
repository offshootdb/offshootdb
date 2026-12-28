//! Encoding 5, delta: bases and packed deltas in lanes (`docs/format.md` 7.5).
//!
//! With lanes of `T` bits a batch is cut into `S = 1,024 / T` lanes of `T` values that follow one
//! another. A batch stores the base of each lane, then all 1,024 deltas as one packed batch with
//! a reference. The deltas of a lane are one packed lane, so one value costs at most `T` of them.

use crate::block::{EncodingId, corrupt};
use crate::encoding::Encoding;
use crate::encoding::bitpack::{
    Integer, parse_without_shared, rows_and_nulls, whole_packed, with_integer,
};
use crate::encoding::column::{
    ColumnBuilder, ColumnView, StorageClass, column_len, decode_or_clear, fill_nulls,
};
use crate::encoding::packed::{Packed, SLOTS, packed_size, with_slots, write_packed};
use base::{BATCH_ROWS, ColumnVector, Result, Value};
use kernels::delta;
use kernels::unpack::Lane;

/// The bytes of the bases of a batch, whatever its lanes.
const BASE_BYTES: usize = 128;
/// The most lanes, those of i16.
const MAX_LANES: usize = BASE_BYTES / 2;

/// Encoding 5.
pub struct Delta;

/// The bits of the values of a batch, a short batch padded with copies of its last value.
fn padded<I: Integer>(values: &[I]) -> [I::Lane; SLOTS] {
    let last = values.last().map_or_else(Default::default, |v| v.to_lane());
    let mut slots = [last; SLOTS];
    for (slot, &value) in slots.iter_mut().zip(values) {
        *slot = value.to_lane();
    }
    slots
}

/// A batch as delta lanes: the base of each lane, the unused ones zero, and the 1,024 deltas.
fn split<L: Lane>(slots: &[L; SLOTS]) -> ([L; MAX_LANES], [L; SLOTS]) {
    let t = usize::from(L::BITS);
    let lanes = SLOTS / t;
    let above = 64 - u32::from(L::BITS);
    // The T-bit delta as a signed number.
    let signed = |pair: &[L]| match pair {
        &[from, to] => {
            let delta = to.to_u64().wrapping_sub(from.to_u64());
            Some((delta << above) as i64 >> above)
        }
        _ => None,
    };
    let smallest = slots
        .chunks_exact(t)
        .flat_map(|lane| lane.windows(2).filter_map(signed))
        .min()
        .unwrap_or(0) as u64;

    let mut bases = [L::default(); MAX_LANES];
    let mut deltas = [L::default(); SLOTS];
    for (l, (lane, base)) in slots.chunks_exact(t).zip(&mut bases).enumerate() {
        // Before row 0 stands the base, so the delta of row 0 comes out as the smallest one.
        let first = lane.first().map_or(0, |value| value.to_u64());
        let mut before = L::from_u64(first.wrapping_sub(smallest));
        *base = before;
        for (row, &value) in lane.iter().enumerate() {
            if let Some(delta) = deltas.get_mut(row * lanes + l) {
                *delta = L::from_u64(value.to_u64().wrapping_sub(before.to_u64()));
            }
            before = value;
        }
    }
    (bases, deltas)
}

fn column_size<I: Integer>(column: &ColumnVector, nulls: usize) -> Result<usize> {
    let values = I::values(&column.data)?;
    let mut lens = Vec::with_capacity(values.len().div_ceil(BATCH_ROWS));
    for batch in values.chunks(BATCH_ROWS) {
        let (_, deltas) = split(&padded(batch));
        lens.push(BASE_BYTES + packed_size(&deltas, true)?);
    }
    Ok(column_len(values.len(), nulls, 0, lens))
}

fn write_batches<I: Integer>(column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
    let values = I::values(&column.data)?;
    let mut builder = ColumnBuilder::new(out, EncodingId::DELTA, column)?;
    let bits = <I::Lane as Lane>::BITS;
    for batch in values.chunks(BATCH_ROWS) {
        let (bases, deltas) = split(&padded(batch));
        let out = builder.batch();
        for base in bases.iter().take(SLOTS / usize::from(bits)) {
            let bytes = base.to_u64().to_le_bytes();
            out.extend(bytes.iter().take(usize::from(bits / 8)));
        }
        write_packed(&deltas, true, out)?;
    }
    builder.finish()
}

/// A batch whose length has been checked: the bytes of its bases, and its packed deltas.
fn parts<'a, L: Lane>(view: &ColumnView<'a>, batch: usize) -> Result<(&'a [u8], Packed<'a, L>)> {
    let bytes = view.batch(batch)?;
    let at = view.batch_offset(batch);
    let (bases, deltas) = bytes.split_at_checked(BASE_BYTES).ok_or_else(|| {
        corrupt(
            "a batch of another length than its content",
            (at + bytes.len()) as u64,
        )
    })?;
    Ok((bases, whole_packed(deltas, true, at + BASE_BYTES)?))
}

/// The base of one lane, from the bytes of the bases.
fn base_of<L: Lane>(bases: &[u8], lane: usize) -> L {
    let bytes = bases.chunks_exact(usize::from(L::BITS / 8)).nth(lane);
    let number = bytes.map_or(0, |bytes| {
        bytes
            .iter()
            .rev()
            .fold(0, |number, &byte| number << 8 | u64::from(byte))
    });
    L::from_u64(number)
}

fn read_batch<I: Integer>(
    view: &ColumnView<'_>,
    batch: usize,
    out: &mut ColumnVector,
) -> Result<()> {
    let (bytes, packed) = parts::<I::Lane>(view, batch)?;
    let lanes = SLOTS / usize::from(<I::Lane as Lane>::BITS);
    let mut bases = [I::Lane::default(); MAX_LANES];
    let (bases, _) = bases.split_at_mut(lanes);
    for (lane, base) in bases.iter_mut().enumerate() {
        *base = base_of(bytes, lane);
    }
    let rows = view.batch_rows(batch).len();
    let to = I::values_mut(&mut out.data)?;
    with_slots(|deltas| {
        packed.unpack(deltas)?;
        with_slots(|values| {
            delta::undelta(bases, deltas, values)?;
            to.extend(values.iter().take(rows).map(|&v| I::from_lane(v)));
            Ok(())
        })
    })?;
    view.finish_batch(batch, out)
}

/// Adds up one lane up to the row: at most `T` deltas.
fn read_number<I: Integer>(view: &ColumnView<'_>, (batch, index): (usize, usize)) -> Result<Value> {
    let (bytes, packed) = parts::<I::Lane>(view, batch)?;
    let t = usize::from(<I::Lane as Lane>::BITS);
    let (lane, row) = (index / t, index % t);
    let lanes = SLOTS / t;
    let mut value: I::Lane = base_of(bytes, lane);
    for r in 0..=row {
        value = value.wrapping_add(packed.get(r * lanes + lane)?);
    }
    Ok(I::from_lane(value).value())
}

impl Encoding for Delta {
    fn id(&self) -> EncodingId {
        EncodingId::DELTA
    }

    fn name(&self) -> &'static str {
        "delta"
    }

    fn estimate(&self, sample: &ColumnVector) -> Option<usize> {
        let class = StorageClass::of(&sample.data).ok()?;
        let (_, nulls) = rows_and_nulls(sample)?;
        let column = fill_nulls(sample).ok()?;
        with_integer!(class, column_size(&column, nulls)).ok()
    }

    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
        let column = fill_nulls(column)?;
        let class = StorageClass::of(&column.data)?;
        with_integer!(class, write_batches(&column, out))
    }

    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
        decode_or_clear(out, |out| {
            let view = parse_without_shared(data, EncodingId::DELTA)?;
            view.check_output(&out.data)?;
            with_integer!(view.class(), read_batch(&view, batch, out))
        })
    }

    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
        let view = parse_without_shared(data, EncodingId::DELTA)?;
        let at = view.locate(row)?;
        if view.is_null(row as usize) {
            return Ok(Value::Null);
        }
        with_integer!(view.class(), read_number(&view, at))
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
        Delta.encode(&column, &mut bytes).unwrap();
        assert_eq!(Delta.estimate(&column), Some(bytes.len()));
        let mut out = ColumnVector::new(ColumnType::I64);
        for (batch, want) in values.chunks(1_024).enumerate() {
            Delta.decode_batch(&bytes, batch, &mut out).unwrap();
            assert_eq!(out.data, ColumnData::I64(want.to_vec()), "batch {batch}");
        }
        for (row, &want) in values.iter().enumerate() {
            let got = Delta.decode_one(&bytes, row as u32);
            assert_eq!(got, Ok(Value::I64(want)), "row {row}");
        }
        bytes
    }

    /// 16 rows of i64, `1,000 - 3x`, as `docs/format.md` 5, 6 and 7.5 put them, byte by byte.
    #[test]
    fn sixteen_rows_of_i64_byte_for_byte() {
        let values: Vec<i64> = (0..16).map(|x| 1_000 - 3 * x).collect();

        // Encoding 5, class 4, no nulls, width 8, 16 rows.
        let mut expected = vec![5, 0, 4, 0, 8, 0, 0, 0, 16, 0, 0, 0, 0, 0, 0, 0];
        // No shared part. Batch 0 starts at 32 and ends at 432, and zeros fill up to it.
        expected.extend([0, 0, 0, 0, 32, 0, 0, 0, 0xB0, 1, 0, 0, 0, 0, 0, 0]);
        // Rows 16 to 1,023 are padding, 955 like row 15. The smallest delta is -3, so lane 0
        // starts at 1,000 + 3 and the 15 lanes of padding at 955 + 3.
        expected.extend(1_003i64.to_le_bytes());
        for _ in 1..16 {
            expected.extend(958i64.to_le_bytes());
        }
        // T 64, width 2, no patch, a reference of -3: a slot holds 0 for -3 and 3 for 0.
        expected.extend([64, 2, 0, 0, 1, 0, 0, 0]);
        expected.extend((-3i64).to_le_bytes());
        // Word 0 of each lane, its rows 0 to 31. In lane 0 the rows 0 to 15 step by -3, in the
        // other lanes only row 0 has that delta.
        expected.extend(0xFFFF_FFFF_0000_0000u64.to_le_bytes());
        for _ in 1..16 {
            expected.extend(0xFFFF_FFFF_FFFF_FFFCu64.to_le_bytes());
        }
        // Word 1 of each lane, its rows 32 to 63: all 3.
        expected.extend([0xFF; 128]);
        assert_eq!(expected.len(), 432);

        assert_eq!(survives(&values), expected);
    }

    /// Between the two ends of `i64` the wrapping deltas are 1 and -1.
    #[test]
    fn the_range_of_i64_survives() {
        let ends: Vec<i64> = (0..1_500)
            .map(|i| if i % 2 == 0 { i64::MIN } else { i64::MAX })
            .collect();
        // Behind a frame of 32 bytes and the bases: width 2 holds 0, 1 and 2 above -1.
        assert_eq!(survives(&ends)[160..162], [64, 2]);

        let mut spread: Vec<i64> = (0..1_500i64)
            .map(|i| (i * i).wrapping_mul(0x9E37_79B9_7F4A_7C15_u64 as i64))
            .collect();
        spread[7] = i64::MIN;
        spread[8] = i64::MAX;
        assert_eq!(survives(&spread)[160..162], [64, 64]);
    }
}
