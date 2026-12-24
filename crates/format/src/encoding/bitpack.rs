//! Encoding 3, bit-packed: packed numbers without a reference (`docs/format.md` 7.3).
//!
//! Frame of reference is the same with a reference, and delta stores packed batches too, so what
//! the integer encodings share is here. So are the three small checks that the other encodings of
//! this kind need: the rows of a sample, an empty shared part and the exact length of a batch.

use crate::block::{EncodingId, MAX_ROWS, corrupt, offset_by, round8};
use crate::encoding::Encoding;
use crate::encoding::column::{
    ColumnBuilder, ColumnView, PRELUDE_BYTES, StorageClass, as_i16, as_i16_mut, as_i32, as_i32_mut,
    as_i64, as_i64_mut, column_len, decode_or_clear, fill_nulls,
};
use crate::encoding::packed::{Packed, SLOTS, packed_size, write_packed};
use base::{BATCH_ROWS, ColumnData, ColumnVector, Error, Result, Value};
use kernels::unpack::Lane;

/// Encoding 3.
pub struct BitPacked;

/// An integer of storage class 2, 3 or 4, and the lane of its packed batches.
pub(crate) trait Integer: Copy + 'static {
    type Lane: Lane;
    /// The value's bits.
    fn to_lane(self) -> Self::Lane;
    fn from_lane(lane: Self::Lane) -> Self;
    fn is_negative(self) -> bool;
    fn values(data: &ColumnData) -> Result<&[Self]>;
    fn values_mut(data: &mut ColumnData) -> Result<&mut Vec<Self>>;
    fn value(self) -> Value;
}

macro_rules! integer {
    ($type:ty, $lane:ty, $variant:ident, $values:ident, $values_mut:ident) => {
        impl Integer for $type {
            type Lane = $lane;

            fn to_lane(self) -> $lane {
                self as $lane
            }

            fn from_lane(lane: $lane) -> $type {
                lane as $type
            }

            fn is_negative(self) -> bool {
                self < 0
            }

            fn values(data: &ColumnData) -> Result<&[$type]> {
                $values(data)
            }

            fn values_mut(data: &mut ColumnData) -> Result<&mut Vec<$type>> {
                $values_mut(data)
            }

            fn value(self) -> Value {
                Value::$variant(self)
            }
        }
    };
}

integer!(i16, u16, I16, as_i16, as_i16_mut);
integer!(i32, u32, I32, as_i32, as_i32_mut);
integer!(i64, u64, I64, as_i64, as_i64_mut);

/// Calls a function that is generic over [`Integer`] with the integer of a storage class. Another
/// class is `InvalidArgument`.
macro_rules! with_integer {
    ($class:expr, $function:ident $arguments:tt) => {
        match $class {
            $crate::encoding::column::StorageClass::I16 => $function::<i16> $arguments,
            $crate::encoding::column::StorageClass::I32 => $function::<i32> $arguments,
            $crate::encoding::column::StorageClass::I64 => $function::<i64> $arguments,
            _ => Err(base::Error::InvalidArgument(
                "the column holds no integers".into(),
            )),
        }
    };
}
pub(crate) use with_integer;

/// The rows and nulls of a sample that column data can hold, for an estimate: `None` for no
/// rows, more than a column holds, or a validity of another length.
pub(crate) fn rows_and_nulls(sample: &ColumnVector) -> Option<(usize, usize)> {
    let rows = sample.len();
    if rows == 0 || rows > MAX_ROWS {
        return None;
    }
    match &sample.validity {
        None => Some((rows, 0)),
        Some(validity) if validity.len() == rows => Some((rows, rows - validity.count_present())),
        Some(_) => None,
    }
}

/// Where the shared part of column data starts.
pub(crate) fn shared_offset(view: &ColumnView<'_>) -> usize {
    let validity = if view.nulls() == 0 {
        0
    } else {
        8 * view.rows().div_ceil(64)
    };
    round8(PRELUDE_BYTES + validity + 4 + 4 * (view.batches() + 1))
}

/// [`ColumnView::parse_as`] for an encoding without a shared part: column data that has one is
/// `Corrupt`.
pub(crate) fn parse_without_shared(data: &[u8], encoding: EncodingId) -> Result<ColumnView<'_>> {
    let view = ColumnView::parse_as(data, encoding)?;
    check_no_shared(&view)?;
    Ok(view)
}

fn check_no_shared(view: &ColumnView<'_>) -> Result<()> {
    if view.shared().is_empty() {
        Ok(())
    } else {
        Err(corrupt(
            "a shared part where the encoding has none",
            shared_offset(view) as u64,
        ))
    }
}

/// `Corrupt` unless the batch, `len` bytes that start at `at`, is exactly the `needed` bytes of
/// its content. The offset is where the two part.
pub(crate) fn exact_length(at: usize, len: usize, needed: usize) -> Result<()> {
    if len == needed {
        Ok(())
    } else {
        Err(corrupt(
            "a batch of another length than its content",
            (at + len.min(needed)) as u64,
        ))
    }
}

/// The packed batch that is the whole of `bytes`, which start at `at` in the column data.
pub(crate) fn whole_packed<L: Lane>(
    bytes: &[u8],
    with_reference: bool,
    at: usize,
) -> Result<Packed<'_, L>> {
    let packed = Packed::<L>::parse(bytes, with_reference).map_err(|error| offset_by(error, at))?;
    exact_length(at, bytes.len(), packed.encoded_len())?;
    Ok(packed)
}

/// Fills `out`, a cleared buffer, with the bits of the values of one batch.
fn lanes<I: Integer>(values: &[I], out: &mut Vec<I::Lane>) {
    out.clear();
    out.extend(values.iter().map(|&value| value.to_lane()));
}

/// The exact length of a column of packed batches.
fn column_size<I: Integer>(
    column: &ColumnVector,
    nulls: usize,
    with_reference: bool,
) -> Result<usize> {
    let values = I::values(&column.data)?;
    let mut numbers = Vec::new();
    let mut lens = Vec::with_capacity(values.len().div_ceil(BATCH_ROWS));
    for batch in values.chunks(BATCH_ROWS) {
        lanes(batch, &mut numbers);
        lens.push(packed_size(&numbers, with_reference)?);
    }
    Ok(column_len(values.len(), nulls, 0, lens))
}

/// The estimate of a column of packed batches, whose nulls have been filled.
pub(crate) fn estimate_packed(column: &ColumnVector, with_reference: bool) -> Option<usize> {
    let class = StorageClass::of(&column.data).ok()?;
    let (_, nulls) = rows_and_nulls(column)?;
    with_integer!(class, column_size(column, nulls, with_reference)).ok()
}

fn write_batches<I: Integer>(
    column: &ColumnVector,
    encoding: EncodingId,
    with_reference: bool,
    out: &mut Vec<u8>,
) -> Result<()> {
    let values = I::values(&column.data)?;
    let mut builder = ColumnBuilder::new(out, encoding, column)?;
    let mut numbers = Vec::new();
    for (batch, values) in values.chunks(BATCH_ROWS).enumerate() {
        debug_assert_eq!(builder.batch_rows(batch).len(), values.len());
        lanes(values, &mut numbers);
        write_packed(&numbers, with_reference, builder.batch())?;
    }
    builder.finish()
}

/// Appends a column of packed batches, whose nulls have been filled.
pub(crate) fn encode_packed(
    column: &ColumnVector,
    encoding: EncodingId,
    with_reference: bool,
    out: &mut Vec<u8>,
) -> Result<()> {
    let class = StorageClass::of(&column.data)?;
    with_integer!(class, write_batches(column, encoding, with_reference, out))
}

fn read_batch<I: Integer>(
    view: &ColumnView<'_>,
    batch: usize,
    with_reference: bool,
    out: &mut ColumnVector,
) -> Result<()> {
    let bytes = view.batch(batch)?;
    let packed = whole_packed::<I::Lane>(bytes, with_reference, view.batch_offset(batch))?;
    let mut numbers = [I::Lane::default(); SLOTS];
    packed.unpack(&mut numbers)?;
    let rows = view.batch_rows(batch).len();
    I::values_mut(&mut out.data)?.extend(numbers.iter().take(rows).map(|&n| I::from_lane(n)));
    view.finish_batch(batch, out)
}

/// One batch of packed numbers, for a `view` that [`decode_or_clear`] runs.
pub(crate) fn decode_packed(
    view: &ColumnView<'_>,
    batch: usize,
    with_reference: bool,
    out: &mut ColumnVector,
) -> Result<()> {
    check_no_shared(view)?;
    view.check_output(&out.data)?;
    with_integer!(view.class(), read_batch(view, batch, with_reference, out))
}

fn read_number<I: Integer>(
    view: &ColumnView<'_>,
    (batch, index): (usize, usize),
    with_reference: bool,
) -> Result<Value> {
    let bytes = view.batch(batch)?;
    let packed = whole_packed::<I::Lane>(bytes, with_reference, view.batch_offset(batch))?;
    Ok(I::from_lane(packed.get(index)?).value())
}

/// The value of one row of packed numbers.
pub(crate) fn decode_one_packed(
    view: &ColumnView<'_>,
    row: u32,
    with_reference: bool,
) -> Result<Value> {
    check_no_shared(view)?;
    let at = view.locate(row)?;
    if view.is_null(row as usize) {
        return Ok(Value::Null);
    }
    with_integer!(view.class(), read_number(view, at, with_reference))
}

fn any_negative<I: Integer>(data: &ColumnData) -> Result<bool> {
    Ok(I::values(data)?.iter().any(|value| value.is_negative()))
}

/// Whether a column of integers, its nulls filled, has a value below zero.
fn has_negative(column: &ColumnVector) -> Result<bool> {
    let class = StorageClass::of(&column.data)?;
    with_integer!(class, any_negative(&column.data))
}

impl Encoding for BitPacked {
    fn id(&self) -> EncodingId {
        EncodingId::BITPACKED
    }

    fn name(&self) -> &'static str {
        "bitpack"
    }

    fn estimate(&self, sample: &ColumnVector) -> Option<usize> {
        let column = fill_nulls(sample).ok()?;
        if has_negative(&column).ok()? {
            return None;
        }
        estimate_packed(&column, false)
    }

    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
        let column = fill_nulls(column)?;
        if has_negative(&column)? {
            return Err(Error::InvalidArgument(
                "bit-packing holds no value below zero".into(),
            ));
        }
        encode_packed(&column, EncodingId::BITPACKED, false, out)
    }

    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
        decode_or_clear(out, |out| {
            let view = ColumnView::parse_as(data, EncodingId::BITPACKED)?;
            decode_packed(&view, batch, false, out)
        })
    }

    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
        let view = parse_without_shared(data, EncodingId::BITPACKED)?;
        decode_one_packed(&view, row, false)
    }
}
