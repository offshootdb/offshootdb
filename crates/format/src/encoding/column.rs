//! The frame of column data (`docs/format.md` 5), which every encoding shares: the prelude, the
//! validity, the shared part and the batches.
//!
//! An encoder calls [`fill_nulls`], then writes through a [`ColumnBuilder`]. A decoder reads
//! through a [`ColumnView`], appends to a [`ColumnVector`] and ends with
//! [`ColumnView::finish_batch`], all inside [`decode_or_clear`].

use crate::block::{EncodingId, MAX_BATCH_BYTES, MAX_FIXED_VALUE_BYTES, MAX_ROWS, corrupt, round8};
use crate::encoding::{self, Encoding};
use base::{
    BATCH_ROWS, Bitmap, ColumnData, ColumnType, ColumnVector, Error, Interval, Result, Value,
    VarBytes,
};
use std::borrow::Cow;
use std::ops::Range;

/// The bytes in front of the validity.
pub const PRELUDE_BYTES: usize = 16;

/// The flag of the prelude that says there are nulls.
const HAS_NULLS: u8 = 1;

/// How the values of a column are stored (`docs/format.md` 4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageClass {
    Bit,
    I16,
    I32,
    I64,
    I128,
    F32,
    F64,
    /// Values of variable length.
    Bytes,
    /// Values of this many bytes each.
    Fixed(u32),
}

impl StorageClass {
    /// The class byte of the prelude, 1 to 9.
    pub const fn tag(self) -> u8 {
        match self {
            StorageClass::Bit => 1,
            StorageClass::I16 => 2,
            StorageClass::I32 => 3,
            StorageClass::I64 => 4,
            StorageClass::I128 => 5,
            StorageClass::F32 => 6,
            StorageClass::F64 => 7,
            StorageClass::Bytes => 8,
            StorageClass::Fixed(_) => 9,
        }
    }

    /// The `value_width` field of the prelude: 0 for bits and for variable length.
    pub const fn value_width(self) -> u32 {
        match self {
            StorageClass::Bit | StorageClass::Bytes => 0,
            StorageClass::I16 => 2,
            StorageClass::I32 | StorageClass::F32 => 4,
            StorageClass::I64 | StorageClass::F64 => 8,
            StorageClass::I128 => 16,
            StorageClass::Fixed(width) => width,
        }
    }

    /// The bytes one stored value takes (`docs/format.md` 5.3), one for a bit. `None` for
    /// variable length.
    pub const fn stored_width(self) -> Option<usize> {
        match self {
            StorageClass::Bytes => None,
            StorageClass::Bit => Some(1),
            _ => Some(self.value_width() as usize),
        }
    }

    /// The class of a class byte and a value width, when they agree.
    pub fn from_prelude(tag: u8, value_width: u32) -> Option<StorageClass> {
        let class = match tag {
            1 => StorageClass::Bit,
            2 => StorageClass::I16,
            3 => StorageClass::I32,
            4 => StorageClass::I64,
            5 => StorageClass::I128,
            6 => StorageClass::F32,
            7 => StorageClass::F64,
            8 => StorageClass::Bytes,
            9 if (1..=MAX_FIXED_VALUE_BYTES as u32).contains(&value_width) => {
                StorageClass::Fixed(value_width)
            }
            _ => return None,
        };
        (class.value_width() == value_width).then_some(class)
    }

    /// The class of a column's values. A vector without elements, or a value over 8 MiB, is
    /// `InvalidArgument`.
    pub fn of(data: &ColumnData) -> Result<StorageClass> {
        Ok(match data {
            ColumnData::Bool(_) => StorageClass::Bit,
            ColumnData::I16(_) => StorageClass::I16,
            ColumnData::I32(_) | ColumnData::Date(_) => StorageClass::I32,
            ColumnData::I64(_)
            | ColumnData::Time(_)
            | ColumnData::Timestamp(_)
            | ColumnData::TimestampTz(_) => StorageClass::I64,
            ColumnData::Decimal(_) => StorageClass::I128,
            ColumnData::F32(_) => StorageClass::F32,
            ColumnData::F64(_) => StorageClass::F64,
            ColumnData::Numeric(_)
            | ColumnData::Text(_)
            | ColumnData::Bytes(_)
            | ColumnData::Json(_) => StorageClass::Bytes,
            ColumnData::Interval(_) | ColumnData::Uuid(_) => StorageClass::Fixed(16),
            ColumnData::Vector { dims, .. } => fixed(u64::from(*dims) * 4)?,
            ColumnData::HalfVector { dims, .. } => fixed(u64::from(*dims) * 2)?,
            ColumnData::BitVector { bits, .. } => fixed(u64::from(bits.div_ceil(8)))?,
        })
    }

    /// [`StorageClass::of`] the columns of a type.
    pub fn of_type(ty: ColumnType) -> Result<StorageClass> {
        StorageClass::of(&ColumnVector::new(ty).data)
    }
}

fn fixed(width: u64) -> Result<StorageClass> {
    match u32::try_from(width) {
        Ok(width) if width > 0 && width as usize <= MAX_FIXED_VALUE_BYTES => {
            Ok(StorageClass::Fixed(width))
        }
        _ => Err(Error::InvalidArgument(format!(
            "a value of fixed width takes 1 to {MAX_FIXED_VALUE_BYTES} bytes, not {width}"
        ))),
    }
}

fn wrong_class() -> Error {
    Error::InvalidArgument("the column has another storage class".into())
}

fn out_of_range() -> Error {
    Error::InvalidArgument("the rows are past the end of the column".into())
}

macro_rules! typed {
    ($get:ident, $get_mut:ident, $element:ty, $($variant:ident),+) => {
        /// The values of a column of this storage class; another column is `InvalidArgument`.
        pub fn $get(data: &ColumnData) -> Result<&[$element]> {
            match data {
                $(ColumnData::$variant(values))|+ => Ok(values),
                _ => Err(wrong_class()),
            }
        }

        /// The values of a column of this storage class, to add to.
        pub fn $get_mut(data: &mut ColumnData) -> Result<&mut Vec<$element>> {
            match data {
                $(ColumnData::$variant(values))|+ => Ok(values),
                _ => Err(wrong_class()),
            }
        }
    };
}

typed!(as_bool, as_bool_mut, bool, Bool);
typed!(as_i16, as_i16_mut, i16, I16);
typed!(as_i32, as_i32_mut, i32, I32, Date);
typed!(as_i64, as_i64_mut, i64, I64, Time, Timestamp, TimestampTz);
typed!(as_i128, as_i128_mut, i128, Decimal);
typed!(as_f32, as_f32_mut, f32, F32);
typed!(as_f64, as_f64_mut, f64, F64);

/// The values of a column of variable length; another column is `InvalidArgument`.
pub fn as_bytes(data: &ColumnData) -> Result<&VarBytes> {
    match data {
        ColumnData::Numeric(values)
        | ColumnData::Text(values)
        | ColumnData::Bytes(values)
        | ColumnData::Json(values) => Ok(values),
        _ => Err(wrong_class()),
    }
}

/// The values of a column of variable length, to add to.
pub fn as_bytes_mut(data: &mut ColumnData) -> Result<&mut VarBytes> {
    match data {
        ColumnData::Numeric(values)
        | ColumnData::Text(values)
        | ColumnData::Bytes(values)
        | ColumnData::Json(values) => Ok(values),
        _ => Err(wrong_class()),
    }
}

/// The entries of the rows of a column that keeps `width` of them per row.
fn elements<T>(values: &[T], width: usize, rows: Range<usize>) -> Result<&[T]> {
    let start = rows.start.checked_mul(width).ok_or_else(out_of_range)?;
    let end = rows.end.checked_mul(width).ok_or_else(out_of_range)?;
    values.get(start..end).ok_or_else(out_of_range)
}

/// Appends the values of `rows` as `docs/format.md` 5.3 writes them, one byte for a bit. A
/// column of variable length is `InvalidArgument`: see [`value_bytes`].
pub fn write_fixed(data: &ColumnData, rows: Range<usize>, out: &mut Vec<u8>) -> Result<()> {
    macro_rules! little_endian {
        ($values:expr) => {
            for value in $values {
                out.extend_from_slice(&value.to_le_bytes());
            }
        };
    }
    match data {
        ColumnData::Bool(v) => out.extend(elements(v, 1, rows)?.iter().map(|&b| u8::from(b))),
        ColumnData::I16(v) => little_endian!(elements(v, 1, rows)?),
        ColumnData::I32(v) | ColumnData::Date(v) => little_endian!(elements(v, 1, rows)?),
        ColumnData::I64(v)
        | ColumnData::Time(v)
        | ColumnData::Timestamp(v)
        | ColumnData::TimestampTz(v) => little_endian!(elements(v, 1, rows)?),
        ColumnData::F32(v) => little_endian!(elements(v, 1, rows)?),
        ColumnData::F64(v) => little_endian!(elements(v, 1, rows)?),
        ColumnData::Decimal(v) => little_endian!(elements(v, 1, rows)?),
        ColumnData::Interval(v) => {
            for interval in elements(v, 1, rows)? {
                out.extend_from_slice(&interval.months.to_le_bytes());
                out.extend_from_slice(&interval.days.to_le_bytes());
                out.extend_from_slice(&interval.micros.to_le_bytes());
            }
        }
        ColumnData::Uuid(v) => out.extend_from_slice(elements(v, 1, rows)?.as_flattened()),
        ColumnData::Vector { dims, values } => {
            little_endian!(elements(values, usize::from(*dims), rows)?);
        }
        ColumnData::HalfVector { dims, values } => {
            little_endian!(elements(values, usize::from(*dims), rows)?);
        }
        ColumnData::BitVector { bits, bytes } => {
            out.extend_from_slice(elements(bytes, bits.div_ceil(8) as usize, rows)?);
        }
        ColumnData::Numeric(_)
        | ColumnData::Text(_)
        | ColumnData::Bytes(_)
        | ColumnData::Json(_) => return Err(wrong_class()),
    }
    Ok(())
}

/// Appends the values that `bytes` holds, each as `docs/format.md` 5.3 writes it. `offset` is
/// where `bytes` starts in the column data, for an error. A length that is not a whole number of
/// values, or a column of variable length, is `InvalidArgument`.
pub fn read_fixed(data: &mut ColumnData, bytes: &[u8], offset: usize) -> Result<()> {
    let width = StorageClass::of(data)?
        .stored_width()
        .ok_or_else(wrong_class)?;
    if !bytes.len().is_multiple_of(width) {
        return Err(Error::InvalidArgument(format!(
            "{} bytes are not values of {width} bytes",
            bytes.len()
        )));
    }
    macro_rules! little_endian {
        ($values:expr, $type:ty) => {
            $values.extend(
                bytes
                    .as_chunks()
                    .0
                    .iter()
                    .map(|&value| <$type>::from_le_bytes(value)),
            )
        };
    }
    match data {
        ColumnData::Bool(v) => {
            if let Some(at) = bytes.iter().position(|&b| b > 1) {
                return Err(corrupt(
                    "a boolean that is neither 0 nor 1",
                    (offset + at) as u64,
                ));
            }
            v.extend(bytes.iter().map(|&b| b == 1));
        }
        ColumnData::I16(v) => little_endian!(v, i16),
        ColumnData::I32(v) | ColumnData::Date(v) => little_endian!(v, i32),
        ColumnData::I64(v)
        | ColumnData::Time(v)
        | ColumnData::Timestamp(v)
        | ColumnData::TimestampTz(v) => little_endian!(v, i64),
        ColumnData::F32(v) => little_endian!(v, f32),
        ColumnData::F64(v) => little_endian!(v, f64),
        ColumnData::Decimal(v) => little_endian!(v, i128),
        ColumnData::Interval(v) => v.extend(bytes.as_chunks().0.iter().map(|&value| {
            let all = u128::from_le_bytes(value);
            Interval {
                months: all as u32 as i32,
                days: (all >> 32) as u32 as i32,
                micros: (all >> 64) as u64 as i64,
            }
        })),
        ColumnData::Uuid(v) => v.extend_from_slice(bytes.as_chunks().0),
        ColumnData::Vector { values, .. } => little_endian!(values, f32),
        ColumnData::HalfVector { values, .. } => little_endian!(values, u16),
        ColumnData::BitVector { bytes: values, .. } => values.extend_from_slice(bytes),
        ColumnData::Numeric(_)
        | ColumnData::Text(_)
        | ColumnData::Bytes(_)
        | ColumnData::Json(_) => return Err(wrong_class()),
    }
    Ok(())
}

/// The bytes of one value as `docs/format.md` 5.3 writes it, of any class. `scratch` holds them
/// when the column does not.
pub fn value_bytes<'a>(
    data: &'a ColumnData,
    row: usize,
    scratch: &'a mut Vec<u8>,
) -> Result<&'a [u8]> {
    if let Ok(values) = as_bytes(data) {
        return values.get(row).ok_or_else(out_of_range);
    }
    scratch.clear();
    write_fixed(data, row..row.saturating_add(1), scratch)?;
    Ok(scratch)
}

/// Appends one value from its bytes of `docs/format.md` 5.3, of any class. Bytes of another
/// length than the class takes are `Corrupt` at `offset`.
pub fn push_value_bytes(data: &mut ColumnData, bytes: &[u8], offset: usize) -> Result<()> {
    if let Ok(values) = as_bytes_mut(data) {
        return values.push(bytes);
    }
    if StorageClass::of(data)?.stored_width() != Some(bytes.len()) {
        return Err(corrupt("a value of the wrong length", offset as u64));
    }
    read_fixed(data, bytes, offset)
}

/// The [`Value`] of a storage class from its bytes of `docs/format.md` 5.3, which is what
/// `decode_one` returns: a value of fixed width comes as `Bytes`, and the reader turns it into
/// the column's type. Bytes that are no value of the class are `Corrupt` at `offset`.
pub fn storage_value(class: StorageClass, bytes: &[u8], offset: usize) -> Result<Value> {
    let wrong = || corrupt("a value of the wrong length", offset as u64);
    if class.stored_width().is_some_and(|w| w != bytes.len()) {
        return Err(wrong());
    }
    macro_rules! number {
        ($type:ty) => {
            <$type>::from_le_bytes(bytes.try_into().map_err(|_| wrong())?)
        };
    }
    Ok(match class {
        StorageClass::Bit => match bytes {
            [0] => Value::Bool(false),
            [1] => Value::Bool(true),
            _ => return Err(corrupt("a boolean that is neither 0 nor 1", offset as u64)),
        },
        StorageClass::I16 => Value::I16(number!(i16)),
        StorageClass::I32 => Value::I32(number!(i32)),
        StorageClass::I64 => Value::I64(number!(i64)),
        StorageClass::I128 => Value::Decimal(number!(i128)),
        StorageClass::F32 => Value::F32(number!(f32)),
        StorageClass::F64 => Value::F64(number!(f64)),
        StorageClass::Bytes | StorageClass::Fixed(_) => Value::Bytes(bytes.into()),
    })
}

/// The column as an encoder that stores something for each row wants it: a null row repeats the
/// value before it, or zero when there is none, and a value of variable length is empty. The
/// validity stays. A column without nulls is borrowed.
pub fn fill_nulls(column: &ColumnVector) -> Result<Cow<'_, ColumnVector>> {
    let Some(validity) = present_of(column)? else {
        return Ok(Cow::Borrowed(column));
    };
    let mut data = column.data.clone();
    match &mut data {
        ColumnData::Bool(v) => repeat_before(v, 1, validity),
        ColumnData::I16(v) => repeat_before(v, 1, validity),
        ColumnData::I32(v) | ColumnData::Date(v) => repeat_before(v, 1, validity),
        ColumnData::I64(v)
        | ColumnData::Time(v)
        | ColumnData::Timestamp(v)
        | ColumnData::TimestampTz(v) => repeat_before(v, 1, validity),
        ColumnData::F32(v) => repeat_before(v, 1, validity),
        ColumnData::F64(v) => repeat_before(v, 1, validity),
        ColumnData::Decimal(v) => repeat_before(v, 1, validity),
        ColumnData::Interval(v) => repeat_before(v, 1, validity),
        ColumnData::Uuid(v) => repeat_before(v, 1, validity),
        ColumnData::Vector { dims, values } => {
            repeat_before(values, usize::from(*dims), validity);
        }
        ColumnData::HalfVector { dims, values } => {
            repeat_before(values, usize::from(*dims), validity);
        }
        ColumnData::BitVector { bits, bytes } => {
            repeat_before(bytes, bits.div_ceil(8) as usize, validity);
        }
        ColumnData::Numeric(v)
        | ColumnData::Text(v)
        | ColumnData::Bytes(v)
        | ColumnData::Json(v) => empty_nulls(v, validity)?,
    }
    Ok(Cow::Owned(ColumnVector {
        data,
        validity: column.validity.clone(),
    }))
}

/// The validity of a column that has a null. A validity of another length than the column is
/// `InvalidArgument`.
fn present_of(column: &ColumnVector) -> Result<Option<&Bitmap>> {
    let Some(validity) = &column.validity else {
        return Ok(None);
    };
    if validity.len() != column.len() {
        return Err(Error::InvalidArgument(format!(
            "a validity of {} rows on a column of {}",
            validity.len(),
            column.len()
        )));
    }
    Ok((validity.count_present() < validity.len()).then_some(validity))
}

/// Gives each null row of `width` entries those of the row before it.
fn repeat_before<T: Copy + Default>(values: &mut [T], width: usize, validity: &Bitmap) {
    if width == 0 {
        return;
    }
    let mut before = vec![T::default(); width];
    for (row, entries) in values.chunks_exact_mut(width).enumerate() {
        if validity.get(row) {
            before.copy_from_slice(entries);
        } else {
            entries.copy_from_slice(&before);
        }
    }
}

/// Sets the entries of each null row to zero.
fn zero_nulls<T: Copy + Default>(values: &mut [T], width: usize, validity: &Bitmap) {
    if width == 0 {
        return;
    }
    // Few rows are null, so only they are visited.
    let words = values.chunks_mut(width * 64).zip(validity.words());
    for (values, &present) in words {
        if present == 0 {
            // Nulls often come many together. The bits behind the last row are zero too.
            values.fill(T::default());
            continue;
        }
        let mut absent = !present;
        while absent != 0 {
            let row = absent.trailing_zeros() as usize;
            absent &= absent - 1;
            if let Some(entries) = values.get_mut(row * width..(row + 1) * width) {
                entries.fill(T::default());
            }
        }
    }
}

/// Makes the value of each null row empty.
fn empty_nulls(values: &mut VarBytes, validity: &Bitmap) -> Result<()> {
    // Our writer stores nothing for a null row, so there is most often nothing to move. Which rows
    // are null is no branch, as nobody can guess it, and everything has the 32 bits of an offset, so
    // that the compiler looks at several rows together.
    let (starts, ends) = (&values.offsets, values.offsets.get(1..).unwrap_or_default());
    let halves = validity.words().iter();
    let halves = halves.flat_map(|&word| [word as u32, (word >> 32) as u32]);
    let mut held = 0;
    for ((starts, ends), present) in starts.chunks(32).zip(ends.chunks(32)).zip(halves) {
        for ((start, end), row) in starts.iter().zip(ends).zip(0..32) {
            let null = (present >> row & 1) ^ 1;
            held |= (start ^ end) & null.wrapping_neg();
        }
    }
    if held == 0 {
        return Ok(());
    }
    let mut emptied = VarBytes::new();
    for row in 0..values.len() {
        let value = if validity.get(row) {
            values.get(row).ok_or_else(out_of_range)?
        } else {
            &[]
        };
        emptied.push(value)?;
    }
    *values = emptied;
    Ok(())
}

/// The row ranges of the batches of `rows` rows.
pub fn batch_ranges(rows: usize) -> impl Iterator<Item = Range<usize>> {
    (0..rows.div_ceil(BATCH_ROWS)).map(move |batch| batch_range(rows, batch))
}

/// The rows of one batch; empty past the last.
fn batch_range(rows: usize, batch: usize) -> Range<usize> {
    let start = batch.saturating_mul(BATCH_ROWS).min(rows);
    start..start.saturating_add(BATCH_ROWS).min(rows)
}

/// The bytes of the validity of a column with nulls.
fn validity_len(rows: usize, nulls: usize) -> usize {
    if nulls == 0 { 0 } else { 8 * rows.div_ceil(64) }
}

/// The exact length of column data with batches of these lengths, for an estimate that writes
/// nothing. `batch_lens` has one entry per batch.
pub fn column_len(
    rows: usize,
    nulls: usize,
    shared_len: usize,
    batch_lens: impl IntoIterator<Item = usize>,
) -> usize {
    let batches = rows.div_ceil(BATCH_ROWS);
    let table_end = PRELUDE_BYTES + validity_len(rows, nulls) + 4 + 4 * (batches + 1);
    let first = round8(round8(table_end) + shared_len);
    batch_lens
        .into_iter()
        .fold(first, |end, len| round8(end) + len)
}

/// Runs a decoder into an emptied column and empties it again when the decoder fails, so that
/// no caller sees half a batch.
pub fn decode_or_clear(
    out: &mut ColumnVector,
    decode: impl FnOnce(&mut ColumnVector) -> Result<()>,
) -> Result<()> {
    out.clear();
    // Every batch comes by here, so the result is not moved to be looked at.
    decode(out).inspect_err(|_| out.clear())
}

/// A column type of a storage class, for a column that is only used inside this crate.
pub(super) fn type_of(class: StorageClass) -> ColumnType {
    match class {
        StorageClass::Bit => ColumnType::Bool,
        StorageClass::I16 => ColumnType::I16,
        StorageClass::I32 => ColumnType::I32,
        StorageClass::I64 => ColumnType::I64,
        StorageClass::I128 => ColumnType::Decimal {
            precision: 38,
            scale: 0,
        },
        StorageClass::F32 => ColumnType::F32,
        StorageClass::F64 => ColumnType::F64,
        StorageClass::Bytes => ColumnType::Bytes,
        StorageClass::Fixed(width) => ColumnType::BitVector { bits: 8 * width },
    }
}

/// One value of an encoding that cannot give one alone, for `decode_one`: its batch is decoded.
pub(super) fn one_of_batch(encoding: &dyn Encoding, data: &[u8], row: u32) -> Result<Value> {
    let mut view = ColumnView::empty();
    view.read_as(data, encoding.id())?;
    let (batch, index) = view.locate(row)?;
    if view.is_null(row as usize) {
        return Ok(Value::Null);
    }
    let mut values = ColumnVector::new(type_of(view.class()));
    encoding.decode_batch(data, batch, &mut values)?;
    let mut scratch = Vec::new();
    let bytes = value_bytes(&values.data, index, &mut scratch)?;
    storage_value(view.class(), bytes, view.batch_offset(batch))
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

/// Column data whose frame has been checked: every length and offset that the frame states holds.
/// What the shared part and the batches hold is for the encoding to check.
#[derive(Clone, Copy, Debug)]
pub struct ColumnView<'a> {
    encoding: EncodingId,
    class: StorageClass,
    rows: usize,
    nulls: usize,
    data: &'a [u8],
    validity: &'a [u8],
    shared: &'a [u8],
    /// `batches + 1` offsets of four bytes each.
    offsets: &'a [u8],
}

impl<'a> ColumnView<'a> {
    /// A view of no column, to be read into.
    ///
    /// Every batch of every column reads one. A view that comes back in a `Result` is copied where it
    /// is used, in other pieces than it was written in, and a processor waits for each such piece. That
    /// took longer than all the checks. So a decoder has the view on its own stack from the start.
    pub(crate) const fn empty() -> ColumnView<'a> {
        ColumnView {
            encoding: EncodingId(0),
            class: StorageClass::Bit,
            rows: 0,
            nulls: 0,
            data: &[],
            validity: &[],
            shared: &[],
            offsets: &[],
        }
    }

    /// Checks the frame of `data`, which is one column data and nothing else. An unknown
    /// encoding or flag is `NotSupported`; every other impossible value is `Corrupt`, with its
    /// offset in `data`.
    pub fn parse(data: &'a [u8]) -> Result<ColumnView<'a>> {
        let mut view = ColumnView::empty();
        view.read(data)?;
        Ok(view)
    }

    /// [`ColumnView::parse`] into this view, which is of no use when it fails.
    pub(crate) fn read(&mut self, data: &'a [u8]) -> Result<()> {
        let short = || corrupt("column data that ends inside its frame", data.len() as u64);
        let prelude: &[u8; PRELUDE_BYTES] = data.first_chunk().ok_or_else(short)?;
        let encoding = EncodingId(u16_at(prelude, 0).ok_or_else(short)?);
        let &[_, _, tag, flags, ..] = prelude;
        let value_width = u32_at(prelude, 4).ok_or_else(short)?;
        let rows = u32_at(prelude, 8).ok_or_else(short)? as usize;
        let nulls = u32_at(prelude, 12).ok_or_else(short)? as usize;

        if !encoding::is_listed(encoding) {
            return Err(Error::NotSupported("an unknown encoding id"));
        }
        if flags & !HAS_NULLS != 0 {
            return Err(Error::NotSupported("an unknown flag of column data"));
        }
        let class = StorageClass::from_prelude(tag, value_width)
            .ok_or_else(|| corrupt("an impossible storage class or value width", 2))?;
        if !encoding::takes(encoding, class) {
            return Err(corrupt("an encoding on a class it does not take", 0));
        }
        if rows == 0 || rows > MAX_ROWS {
            return Err(corrupt("a row count out of range", 8));
        }
        if nulls > rows {
            return Err(corrupt("more nulls than rows", 12));
        }
        if (flags & HAS_NULLS != 0) != (nulls > 0) {
            return Err(corrupt("a null flag that does not match the null count", 3));
        }

        let after_validity = PRELUDE_BYTES + validity_len(rows, nulls);
        let validity = data.get(PRELUDE_BYTES..after_validity).ok_or_else(short)?;
        if nulls > 0 {
            check_validity(validity, rows, nulls)?;
        }

        let shared_len = u32_at(data, after_validity).ok_or_else(short)? as usize;
        let batches = rows.div_ceil(BATCH_ROWS);
        let table = after_validity + 4;
        let table_end = table + 4 * (batches + 1);
        let offsets = data.get(table..table_end).ok_or_else(short)?;
        let shared_start = round8(table_end);
        let shared_end = shared_start.checked_add(shared_len).ok_or_else(short)?;
        let shared = data.get(shared_start..shared_end).ok_or_else(short)?;

        *self = ColumnView {
            encoding,
            class,
            rows,
            nulls,
            data,
            validity,
            shared,
            offsets,
        };
        let mut end = round8(shared_end);
        if self.offset(0) != end {
            return Err(corrupt(
                "a first batch that does not follow the shared part",
                table as u64,
            ));
        }
        // Every offset without a branch, which wide loops do. One that is wrong is then looked for.
        let (entries, _) = offsets.as_chunks();
        let pairs = || entries.iter().zip(entries.iter().skip(1));
        let wrong = |(before, next): (&[u8; 4], &[u8; 4])| {
            let before = u64::from(u32::from_le_bytes(*before));
            let next = u64::from(u32::from_le_bytes(*next));
            (next < ((before + 7) & !7)) | (next > data.len() as u64)
        };
        if pairs().fold(false, |any, pair| any | wrong(pair)) {
            let batch = pairs().position(wrong).map_or(0, |before| before + 1);
            return Err(corrupt(
                "a batch offset that falls or passes the column",
                (table + 4 * batch) as u64,
            ));
        }
        end = self.offset(batches);
        if end != data.len() {
            return Err(corrupt(
                "a column that does not end with its last batch",
                (table + 4 * batches) as u64,
            ));
        }
        Ok(())
    }

    /// [`ColumnView::parse`] for the decoder of one encoding: column data of another is
    /// `Corrupt`.
    pub fn parse_as(data: &'a [u8], encoding: EncodingId) -> Result<ColumnView<'a>> {
        let mut view = ColumnView::empty();
        view.read_as(data, encoding)?;
        Ok(view)
    }

    /// [`ColumnView::parse_as`] into this view, which is of no use when it fails.
    #[inline]
    pub(crate) fn read_as(&mut self, data: &'a [u8], encoding: EncodingId) -> Result<()> {
        self.read(data)?;
        if self.encoding != encoding {
            return Err(corrupt("column data of another encoding", 0));
        }
        Ok(())
    }

    /// The offset at `index` of the table, which `parse` has checked to hold `batches + 1`.
    fn offset(&self, index: usize) -> usize {
        u32_at(self.offsets, 4 * index).map_or(0, |offset| offset as usize)
    }

    pub fn encoding(&self) -> EncodingId {
        self.encoding
    }

    pub fn class(&self) -> StorageClass {
        self.class
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn nulls(&self) -> usize {
        self.nulls
    }

    pub fn batches(&self) -> usize {
        self.rows.div_ceil(BATCH_ROWS)
    }

    /// Whether a row is null. False past the last row.
    pub fn is_null(&self, row: usize) -> bool {
        self.nulls > 0
            && row < self.rows
            && self
                .validity
                .get(row / 8)
                .is_some_and(|byte| byte >> (row % 8) & 1 == 0)
    }

    /// The validity of the whole column, `None` when no row is null.
    pub fn validity(&self) -> Result<Option<Bitmap>> {
        if self.nulls == 0 {
            return Ok(None);
        }
        let words = self
            .validity
            .as_chunks()
            .0
            .iter()
            .map(|&word| u64::from_le_bytes(word))
            .collect();
        Bitmap::from_words(words, self.rows).map(Some)
    }

    /// The validity of the rows of one batch, `None` when none of them is null.
    pub(super) fn batch_validity(&self, batch: usize) -> Result<Option<Bitmap>> {
        if self.nulls == 0 {
            return Ok(None);
        }
        // A batch starts on a whole word, as 1,024 rows are 16 of them, and the bits behind the
        // last row are zero.
        const _: () = assert!(BATCH_ROWS.is_multiple_of(64));
        let rows = self.batch_rows(batch);
        let words = self.validity.as_chunks().0.get(rows.start / 64..);
        let words = words.unwrap_or_default().iter();
        let words: Vec<u64> = words
            .take(rows.len().div_ceil(64))
            .map(|&word| u64::from_le_bytes(word))
            .collect();
        let present = Bitmap::from_words(words, rows.len())?;
        Ok((present.count_present() < rows.len()).then_some(present))
    }

    /// The shared part, as the encoding wrote it.
    pub fn shared(&self) -> &'a [u8] {
        hand_out(self.shared);
        self.shared
    }

    /// The bytes of one batch. A batch past the last is `InvalidArgument`.
    pub fn batch(&self, batch: usize) -> Result<&'a [u8]> {
        if batch >= self.batches() {
            return Err(Error::InvalidArgument(format!(
                "batch {batch} is past the {} batches",
                self.batches()
            )));
        }
        let bytes = self
            .data
            .get(self.batch_offset(batch)..self.offset(batch + 1))
            .ok_or_else(|| corrupt("a batch offset that falls or passes the column", 0))?;
        hand_out(bytes);
        Ok(bytes)
    }

    /// The rows of one batch; empty past the last.
    pub fn batch_rows(&self, batch: usize) -> Range<usize> {
        batch_range(self.rows, batch)
    }

    /// Where a batch starts in the column data, for the offset of an error.
    pub fn batch_offset(&self, batch: usize) -> usize {
        round8(self.offset(batch))
    }

    /// The batch of a row and the row's place in it. A row past the last is `InvalidArgument`.
    pub fn locate(&self, row: u32) -> Result<(usize, usize)> {
        let row = row as usize;
        if row >= self.rows {
            return Err(Error::InvalidArgument(format!(
                "row {row} is past the {} rows",
                self.rows
            )));
        }
        Ok((row / BATCH_ROWS, row % BATCH_ROWS))
    }

    /// Whether `data` is a column that this column's values fit, else `InvalidArgument`.
    pub fn check_output(&self, data: &ColumnData) -> Result<()> {
        if StorageClass::of(data)? == self.class {
            Ok(())
        } else {
            Err(wrong_class())
        }
    }

    /// Ends a decoder: `out` holds what the batch stores for each of its rows. Sets the validity,
    /// and puts zero or an empty value into the null rows.
    pub fn finish_batch(&self, batch: usize, out: &mut ColumnVector) -> Result<()> {
        let rows = self.batch_rows(batch);
        if out.len() != rows.len() {
            return Err(corrupt(
                "a batch that decodes to another number of rows",
                self.batch_offset(batch) as u64,
            ));
        }
        out.validity = None;
        let Some(present) = self.batch_validity(batch)? else {
            return Ok(());
        };
        match &mut out.data {
            ColumnData::Bool(v) => zero_nulls(v, 1, &present),
            ColumnData::I16(v) => zero_nulls(v, 1, &present),
            ColumnData::I32(v) | ColumnData::Date(v) => zero_nulls(v, 1, &present),
            ColumnData::I64(v)
            | ColumnData::Time(v)
            | ColumnData::Timestamp(v)
            | ColumnData::TimestampTz(v) => zero_nulls(v, 1, &present),
            ColumnData::F32(v) => zero_nulls(v, 1, &present),
            ColumnData::F64(v) => zero_nulls(v, 1, &present),
            ColumnData::Decimal(v) => zero_nulls(v, 1, &present),
            ColumnData::Interval(v) => zero_nulls(v, 1, &present),
            ColumnData::Uuid(v) => zero_nulls(v, 1, &present),
            ColumnData::Vector { dims, values } => {
                zero_nulls(values, usize::from(*dims), &present);
            }
            ColumnData::HalfVector { dims, values } => {
                zero_nulls(values, usize::from(*dims), &present);
            }
            ColumnData::BitVector { bits, bytes } => {
                zero_nulls(bytes, bits.div_ceil(8) as usize, &present);
            }
            ColumnData::Numeric(v)
            | ColumnData::Text(v)
            | ColumnData::Bytes(v)
            | ColumnData::Json(v) => empty_nulls(v, &present)?,
        }
        out.validity = Some(present);
        Ok(())
    }
}

/// The unused bits of the last word are zero, and the zero bits among the rows are the nulls.
fn check_validity(validity: &[u8], rows: usize, nulls: usize) -> Result<()> {
    let (words, _) = validity.as_chunks();
    // Every batch of the block comes here with all its rows, so the words are counted without a
    // branch, which wide loops do. Only the last one can have bits past the rows.
    let present: u64 = words
        .iter()
        .map(|&word| u64::from(u64::from_le_bytes(word).count_ones()))
        .sum();
    let used = rows % 64;
    let last = words.last().map_or(0, |&word| u64::from_le_bytes(word));
    if used > 0 && last >> used != 0 {
        return Err(corrupt(
            "validity bits past the last row",
            (PRELUDE_BYTES + 8 * (words.len() - 1)) as u64,
        ));
    }
    if rows as u64 != present + nulls as u64 {
        return Err(corrupt(
            "a validity that does not match the null count",
            PRELUDE_BYTES as u64,
        ));
    }
    Ok(())
}

/// Writes column data: prelude and validity at once, then the shared part, then each batch.
#[derive(Debug)]
pub struct ColumnBuilder<'a> {
    out: &'a mut Vec<u8>,
    /// Where the column data starts in `out`.
    start: usize,
    rows: usize,
    /// Where `shared_len` stands, from `start`. The offset table follows it.
    shared_len_at: usize,
    shared_written: bool,
    /// Where batch 0 starts, then where each batch but the open one ends.
    offsets: Vec<usize>,
}

impl<'a> ColumnBuilder<'a> {
    /// Starts the data of `column` at the end of `out`.
    ///
    /// `InvalidArgument`, and nothing written, when the encoding does not take the column's
    /// class, the column has no rows or more than 65,536, or one batch of it decodes to more
    /// than 8 MiB.
    pub fn new(
        out: &'a mut Vec<u8>,
        encoding: EncodingId,
        column: &ColumnVector,
    ) -> Result<ColumnBuilder<'a>> {
        let class = StorageClass::of(&column.data)?;
        if !encoding::takes(encoding, class) {
            return Err(Error::InvalidArgument(format!(
                "encoding {} does not take storage class {}",
                encoding.0,
                class.tag()
            )));
        }
        let rows = column.len();
        if rows == 0 || rows > MAX_ROWS {
            return Err(Error::InvalidArgument(format!(
                "column data holds 1 to {MAX_ROWS} rows, not {rows}"
            )));
        }
        check_batch_bytes(&column.data, class, rows)?;
        let validity = present_of(column)?;
        let nulls = validity.map_or(0, |v| rows - v.count_present());

        let start = out.len();
        out.extend_from_slice(&encoding.0.to_le_bytes());
        out.push(class.tag());
        out.push(if nulls > 0 { HAS_NULLS } else { 0 });
        out.extend_from_slice(&class.value_width().to_le_bytes());
        out.extend_from_slice(&(rows as u32).to_le_bytes());
        out.extend_from_slice(&(nulls as u32).to_le_bytes());
        if let Some(validity) = validity {
            for word in validity.words() {
                out.extend_from_slice(&word.to_le_bytes());
            }
        }
        let shared_len_at = out.len() - start;
        let table_end = shared_len_at + 4 + 4 * (rows.div_ceil(BATCH_ROWS) + 1);
        out.resize(start + round8(table_end), 0);
        Ok(ColumnBuilder {
            out,
            start,
            rows,
            shared_len_at,
            shared_written: false,
            offsets: Vec::new(),
        })
    }

    pub fn batches(&self) -> usize {
        self.rows.div_ceil(BATCH_ROWS)
    }

    /// The rows of one batch.
    pub fn batch_rows(&self, batch: usize) -> Range<usize> {
        batch_range(self.rows, batch)
    }

    /// Writes the shared part, once and before the first batch.
    pub fn set_shared(&mut self, shared: &[u8]) -> Result<()> {
        if self.shared_written || !self.offsets.is_empty() {
            return Err(Error::InvalidArgument(
                "the shared part comes once, before the batches".into(),
            ));
        }
        let len = u32::try_from(shared.len())
            .map_err(|_| Error::InvalidArgument("a shared part of 4 GiB or more".into()))?;
        self.shared_written = true;
        self.put_u32(self.shared_len_at, len);
        self.out.extend_from_slice(shared);
        Ok(())
    }

    /// Starts the next batch on a multiple of 8. The caller appends exactly its bytes to what is
    /// returned, and nothing for a batch that is empty.
    pub fn batch(&mut self) -> &mut Vec<u8> {
        if self.offsets.is_empty() {
            self.pad();
        }
        self.offsets.push(self.out.len() - self.start);
        self.pad();
        self.out
    }

    /// Ends the last batch and writes the offset table. A number of batches that does not match
    /// the rows is `InvalidArgument`.
    pub fn finish(mut self) -> Result<()> {
        self.offsets.push(self.out.len() - self.start);
        if self.offsets.len() != self.batches() + 1 {
            return Err(Error::InvalidArgument(format!(
                "{} batches written for {} rows",
                self.offsets.len() - 1,
                self.rows
            )));
        }
        for index in 0..self.offsets.len() {
            let offset = self.offsets.get(index).copied().unwrap_or(0);
            let offset = u32::try_from(offset)
                .map_err(|_| Error::InvalidArgument("column data of 4 GiB or more".into()))?;
            self.put_u32(self.shared_len_at + 4 + 4 * index, offset);
        }
        Ok(())
    }

    fn pad(&mut self) {
        let len = self.out.len() - self.start;
        self.out.resize(self.start + round8(len), 0);
    }

    /// Overwrites four bytes that `new` has put there.
    fn put_u32(&mut self, at: usize, value: u32) {
        let field = self.out.get_mut(self.start + at..);
        if let Some(field) = field.and_then(<[u8]>::first_chunk_mut) {
            *field = value.to_le_bytes();
        }
    }
}

/// No batch may decode to more than 8 MiB.
fn check_batch_bytes(data: &ColumnData, class: StorageClass, rows: usize) -> Result<()> {
    for (batch, range) in batch_ranges(rows).enumerate() {
        let bytes = match class.stored_width() {
            Some(width) => range.len().saturating_mul(width),
            None => {
                let values = as_bytes(data)?;
                let mut sum = 0usize;
                for row in range {
                    sum = sum.saturating_add(values.get(row).ok_or_else(out_of_range)?.len());
                }
                sum
            }
        };
        if bytes > MAX_BATCH_BYTES {
            return Err(Error::InvalidArgument(format!(
                "batch {batch} holds {bytes} bytes, over the {MAX_BATCH_BYTES} of one batch"
            )));
        }
    }
    Ok(())
}

/// Counting the bytes of column data that a thread is handed, so that a test can show that a
/// read touched one batch and no other (feature `count-touched`). For tests only: it keeps every
/// slice it hands out until [`touched::reset`].
#[cfg(feature = "count-touched")]
pub mod touched {
    use std::cell::RefCell;

    thread_local! {
        /// The address and length of every slice handed out on this thread.
        static HANDED: RefCell<Vec<(usize, usize)>> = const { RefCell::new(Vec::new()) };
    }

    /// Forgets what this thread has been handed.
    pub fn reset() {
        HANDED.with_borrow_mut(Vec::clear);
    }

    /// The bytes handed out on this thread since [`reset`], a slice that was handed out twice
    /// counting twice.
    pub fn total() -> usize {
        HANDED.with_borrow(|handed| handed.iter().map(|&(_, len)| len).sum())
    }

    /// The part of [`total`] that lies inside `region`, such as one column's data.
    pub fn within(region: &[u8]) -> usize {
        let start = region.as_ptr() as usize;
        let end = start + region.len();
        HANDED.with_borrow(|handed| {
            handed
                .iter()
                .map(|&(at, len)| end.min(at + len).saturating_sub(start.max(at)))
                .sum()
        })
    }

    pub(super) fn add(bytes: &[u8]) {
        HANDED.with_borrow_mut(|handed| handed.push((bytes.as_ptr() as usize, bytes.len())));
    }
}

/// Notes bytes that a view hands out.
fn hand_out(bytes: &[u8]) {
    #[cfg(feature = "count-touched")]
    touched::add(bytes);
    #[cfg(not(feature = "count-touched"))]
    let _ = bytes;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Column data of 1,500 i32 rows with a null at row 1 and at row 1,400.
    fn two_batches() -> (ColumnVector, Vec<u8>) {
        let mut column = ColumnVector::new(ColumnType::I32);
        for i in 0..1_500 {
            let value = if i == 1 || i == 1_400 {
                Value::Null
            } else {
                Value::I32(i + 7)
            };
            column.push(&value).unwrap();
        }
        let filled = fill_nulls(&column).unwrap();
        let mut bytes = vec![0xEE; 3];
        let mut builder = ColumnBuilder::new(&mut bytes, EncodingId::RAW, &filled).unwrap();
        assert_eq!(builder.batches(), 2);
        for batch in 0..builder.batches() {
            let rows = builder.batch_rows(batch);
            write_fixed(&filled.data, rows, builder.batch()).unwrap();
        }
        builder.finish().unwrap();
        (column, bytes.split_off(3))
    }

    #[test]
    fn the_frame_is_where_the_format_puts_it() {
        let (_, bytes) = two_batches();
        // Encoding 14, class 3, nulls, width 4, 1,500 rows, 2 nulls.
        assert_eq!(bytes[..4], [14, 0, 3, 1]);
        assert_eq!(bytes[4..16], [4, 0, 0, 0, 0xDC, 5, 0, 0, 2, 0, 0, 0]);
        // 24 words of validity, then shared_len 0 and three offsets.
        let validity = 8 * 24;
        assert_eq!(bytes[16], 0b1111_1101);
        assert_eq!(bytes[16 + validity..20 + validity], [0; 4]);
        let first = (20 + validity + 12).next_multiple_of(8);
        let offsets = [first, first + 4_096, first + 4_096 + 4 * 476];
        for (i, offset) in offsets.iter().enumerate() {
            assert_eq!(u32_at(&bytes, 20 + validity + 4 * i), Some(*offset as u32));
        }
        assert_eq!(bytes.len(), offsets[2]);
        assert_eq!(column_len(1_500, 2, 0, [4_096, 4 * 476]), bytes.len());
    }

    #[test]
    fn a_view_gives_what_the_builder_wrote() {
        let (column, bytes) = two_batches();
        let view = ColumnView::parse_as(&bytes, EncodingId::RAW).unwrap();
        assert_eq!(
            (view.encoding(), view.class(), view.rows(), view.nulls()),
            (EncodingId::RAW, StorageClass::I32, 1_500, 2)
        );
        assert_eq!(view.batches(), 2);
        assert_eq!(view.batch_rows(1), 1_024..1_500);
        assert_eq!(view.batch_rows(2), 1_500..1_500);
        assert_eq!(view.shared(), []);
        assert_eq!(view.validity().unwrap(), column.validity);
        assert!(view.is_null(1) && view.is_null(1_400) && !view.is_null(2));
        assert!(!view.is_null(1_500));
        assert_eq!(view.locate(1_499), Ok((1, 475)));
        assert!(view.locate(1_500).is_err());
        assert!(view.batch(2).is_err());
        assert_eq!(view.batch(0).unwrap().len(), 4_096);
        // A null row repeats the value before it.
        assert_eq!(
            view.batch(0).unwrap()[..12],
            [7, 0, 0, 0, 7, 0, 0, 0, 9, 0, 0, 0]
        );
        assert!(view.check_output(&ColumnData::Date(Vec::new())).is_ok());
        assert!(view.check_output(&ColumnData::I64(Vec::new())).is_err());

        let mut out = ColumnVector::new(ColumnType::I32);
        read_fixed(&mut out.data, view.batch(0).unwrap(), 0).unwrap();
        view.finish_batch(0, &mut out).unwrap();
        assert_eq!(out.get(0), Ok(Value::I32(7)));
        assert_eq!(out.get(1), Ok(Value::Null));
        assert_eq!(as_i32(&out.data).unwrap()[1], 0);
        assert!(
            view.finish_batch(1, &mut out).is_err(),
            "1,024 rows for 476"
        );
    }

    #[test]
    fn a_frame_that_does_not_add_up_is_refused() {
        let (_, bytes) = two_batches();
        let parse = |change: &dyn Fn(&mut Vec<u8>)| {
            let mut changed = bytes.clone();
            change(&mut changed);
            ColumnView::parse(&changed).map(|_| ()).unwrap_err()
        };
        for cut in [0, 15, 16, 200, 250, bytes.len() - 1] {
            let error = parse(&|b| b.truncate(cut));
            assert!(matches!(error, Error::Corrupt { .. }), "{cut}: {error}");
        }
        let longer = parse(&|b| b.push(0));
        assert!(matches!(longer, Error::Corrupt { .. }), "{longer}");
        let unknown = parse(&|b| b[0] = 18);
        assert!(matches!(unknown, Error::NotSupported(_)), "{unknown}");
        let flag = parse(&|b| b[3] |= 2);
        assert!(matches!(flag, Error::NotSupported(_)), "{flag}");
        for (at, value) in [
            (0, 1),   // plain does not take i32
            (2, 10),  // no such class
            (3, 0),   // nulls without the flag
            (4, 8),   // the width of another class
            (8, 0),   // other rows
            (12, 3),  // other nulls
            (16, 0),  // the validity does not match the nulls
            (208, 1), // a shared part that moves the first batch
            (212, 1), // the first offset
            (219, 1), // an offset that passes the column
        ] {
            let error = parse(&|b| b[at] = value);
            assert!(matches!(error, Error::Corrupt { .. }), "{at}: {error}");
        }
        let falls = parse(&|b| b[216..220].fill(0));
        assert!(matches!(falls, Error::Corrupt { .. }), "{falls}");
        // The first offset that is wrong is the one that is named, however many follow it.
        let named = |at: usize, value: u32| {
            let rows = 20 * BATCH_ROWS;
            let column = ColumnVector {
                data: ColumnData::I16(vec![7; rows]),
                validity: None,
            };
            let mut bytes = Vec::new();
            let mut builder = ColumnBuilder::new(&mut bytes, EncodingId::RAW, &column).unwrap();
            for _ in 0..builder.batches() {
                builder.batch().extend([7, 0].repeat(BATCH_ROWS));
            }
            builder.finish().unwrap();
            assert!(ColumnView::parse(&bytes).is_ok());
            // Without nulls the offsets follow the prelude and the length of the shared part.
            let entry = PRELUDE_BYTES + 4 + 4 * at;
            bytes[entry..entry + 4].copy_from_slice(&value.to_le_bytes());
            match ColumnView::parse(&bytes) {
                Err(Error::Corrupt { offset, .. }) => (offset as usize - PRELUDE_BYTES - 4) / 4,
                other => panic!("{other:?}"),
            }
        };
        for at in 1..=20 {
            assert_eq!(named(at, u32::MAX), at, "past the column");
            assert_eq!(named(at, 8), at, "below the one before it");
        }
        assert_eq!(named(5, 6 * 2_048 + 200), 6, "above the one behind it");
        // Bits past the last row.
        let stray = parse(&|b| b[16 + 8 * 23 + 7] |= 0x80);
        assert!(matches!(stray, Error::Corrupt { .. }), "{stray}");
        assert!(matches!(
            ColumnView::parse_as(&bytes, EncodingId::CONSTANT),
            Err(Error::Corrupt { .. })
        ));
    }

    #[test]
    fn the_builder_refuses_what_no_column_data_can_be() {
        let invalid = |result: Result<ColumnBuilder<'_>>| {
            matches!(result.map(|_| ()), Err(Error::InvalidArgument(_)))
        };
        let mut out = Vec::new();
        let ints = ColumnVector::new(ColumnType::I32);
        assert!(invalid(ColumnBuilder::new(
            &mut out,
            EncodingId::RAW,
            &ints
        )));
        let mut one = ColumnVector::new(ColumnType::I32);
        one.push(&Value::I32(1)).unwrap();
        assert!(invalid(ColumnBuilder::new(
            &mut out,
            EncodingId::PLAIN,
            &one
        )));
        one.validity = Some(Bitmap::filled(2, true));
        assert!(invalid(ColumnBuilder::new(&mut out, EncodingId::RAW, &one)));
        let many = ColumnVector {
            data: ColumnData::I16(vec![0; MAX_ROWS + 1]),
            validity: None,
        };
        assert!(invalid(ColumnBuilder::new(
            &mut out,
            EncodingId::RAW,
            &many
        )));
        // 1,024 vectors of 2,049 floats are one row's worth over 8 MiB.
        let wide = ColumnVector {
            data: ColumnData::Vector {
                dims: 2_049,
                values: vec![0.0; 2_049 * 1_024],
            },
            validity: None,
        };
        assert!(invalid(ColumnBuilder::new(
            &mut out,
            EncodingId::RAW,
            &wide
        )));
        assert_eq!(out, [], "nothing is written for a refused column");

        let mut one = ColumnVector::new(ColumnType::I32);
        one.push(&Value::I32(1)).unwrap();
        let builder = ColumnBuilder::new(&mut out, EncodingId::RAW, &one).unwrap();
        assert!(matches!(builder.finish(), Err(Error::InvalidArgument(_))));
        let mut builder = ColumnBuilder::new(&mut out, EncodingId::RAW, &one).unwrap();
        builder.batch();
        assert!(builder.set_shared(&[1]).is_err(), "after a batch");
    }

    #[test]
    fn nulls_are_filled_for_an_encoder_and_emptied_for_a_reader() {
        let mut text = ColumnVector {
            data: ColumnData::Text(VarBytes::new()),
            validity: None,
        };
        let values = as_bytes_mut(&mut text.data).unwrap();
        values.push(b"one").unwrap();
        values.push(b"stray").unwrap();
        values.push(b"three").unwrap();
        let mut present = Bitmap::filled(3, true);
        present.set(1, false).unwrap();
        text.validity = Some(present.clone());
        let filled = fill_nulls(&text).unwrap();
        let filled = as_bytes(&filled.data).unwrap();
        assert_eq!(filled.get(1), Some(&b""[..]));
        assert_eq!(filled.get(2), Some(&b"three"[..]));

        let mut vectors = ColumnVector {
            data: ColumnData::HalfVector {
                dims: 2,
                values: vec![7, 7, 1, 2, 9, 9],
            },
            validity: Some(present),
        };
        let ColumnData::HalfVector { values, .. } = &fill_nulls(&vectors).unwrap().data else {
            panic!("the class changed");
        };
        assert_eq!(values, &[7, 7, 7, 7, 9, 9]);
        vectors.validity = Some(Bitmap::filled(3, false));
        let ColumnData::HalfVector { values, .. } = &fill_nulls(&vectors).unwrap().data else {
            panic!("the class changed");
        };
        assert_eq!(values, &[0; 6], "zero when no value stands before");

        let whole = ColumnVector::new(ColumnType::I32);
        assert!(matches!(fill_nulls(&whole), Ok(Cow::Borrowed(_))));
    }

    /// A null row that holds bytes, which our writer never makes, at every place around the ends of
    /// the words that the check looks at.
    #[test]
    fn a_null_row_is_emptied_wherever_it_is() {
        for null in (0..100).filter(|row| [0, 1, 31, 32, 33, 63, 64, 65, 99].contains(row)) {
            let mut values = VarBytes::new();
            let mut present = Bitmap::new();
            for row in 0..100u8 {
                values.push(&vec![row; usize::from(row % 3)]).unwrap();
                present.push(row != null);
            }
            let mut want = values.clone();
            empty_nulls(&mut want, &Bitmap::filled(100, true)).unwrap();
            assert_eq!(want, values, "no null, nothing to do");
            empty_nulls(&mut values, &present).unwrap();
            for row in 0..100u8 {
                let kept = want.get(usize::from(row)).filter(|_| row != null);
                let got = values.get(usize::from(row));
                assert_eq!(
                    got,
                    Some(kept.unwrap_or_default()),
                    "{row} with {null} null"
                );
            }
        }
    }

    #[test]
    fn a_batch_gets_the_nulls_of_its_own_rows() {
        // Batches of 1,024, 1,024 and 452 rows, which is no whole number of words. The second
        // has no null; the others have one in their first and in their last row.
        let absent = [0, 63, 64, 1_023, 2_048, 2_499];
        let present = Bitmap::from_words(
            (0..2_500usize.div_ceil(64))
                .map(|word| {
                    let rows = (64 * word..64 * (word + 1)).zip(0..);
                    rows.filter(|(row, _)| *row < 2_500 && !absent.contains(row))
                        .fold(0, |bits, (_, bit)| bits | 1 << bit)
                })
                .collect(),
            2_500,
        );
        let present = present.unwrap();
        let mut texts = VarBytes::new();
        (0..2_500).for_each(|row| texts.push(format!("v{row}").as_bytes()).unwrap());
        let columns = [
            ColumnData::I64((1..=2_500).collect()),
            ColumnData::HalfVector {
                dims: 3,
                values: vec![7; 7_500],
            },
            ColumnData::Text(texts),
        ];
        for data in columns {
            let column = ColumnVector {
                data,
                validity: Some(present.clone()),
            };
            let mut bytes = Vec::new();
            let text = matches!(column.data, ColumnData::Text(_));
            let encoding = if text {
                EncodingId::PLAIN
            } else {
                EncodingId::RAW
            };
            let mut builder = ColumnBuilder::new(&mut bytes, encoding, &column).unwrap();
            for _ in 0..builder.batches() {
                builder.batch().push(0);
            }
            builder.finish().unwrap();
            let view = ColumnView::parse(&bytes).unwrap();
            for batch in 0..view.batches() {
                // What a decoder that knows nothing of nulls leaves in the null rows.
                let rows = view.batch_rows(batch);
                let mut out = ColumnVector::new(ColumnType::I64);
                match (&column.data, &mut out.data) {
                    (ColumnData::I64(v), ColumnData::I64(to)) => {
                        to.extend_from_slice(&v[rows.clone()]);
                    }
                    (ColumnData::HalfVector { dims, values }, to) => {
                        *to = ColumnData::HalfVector {
                            dims: *dims,
                            values: values[3 * rows.start..3 * rows.end].to_vec(),
                        };
                    }
                    (ColumnData::Text(v), to) => {
                        let mut part = VarBytes::new();
                        rows.clone()
                            .for_each(|r| part.push(v.get(r).unwrap()).unwrap());
                        *to = ColumnData::Text(part);
                    }
                    _ => unreachable!(),
                }
                view.finish_batch(batch, &mut out).unwrap();
                assert_eq!(out.validity.is_none(), batch == 1);
                for row in rows.clone() {
                    let (at, null) = (row - rows.start, absent.contains(&row));
                    assert_eq!(out.is_null(at), null, "row {row}");
                    let kept = match &out.data {
                        ColumnData::I64(v) => v[at] == if null { 0 } else { row as i64 + 1 },
                        ColumnData::HalfVector { values, .. } => {
                            values[3 * at..3 * at + 3] == [if null { 0 } else { 7 }; 3]
                        }
                        ColumnData::Text(v) if null => v.get(at) == Some(b""),
                        ColumnData::Text(v) => v.get(at) == Some(format!("v{row}").as_bytes()),
                        _ => unreachable!(),
                    };
                    assert!(kept, "row {row}");
                }
            }
        }
    }

    #[test]
    fn every_fixed_class_keeps_its_bytes() {
        let columns = [
            ColumnData::Bool(vec![true, false]),
            ColumnData::I16(vec![i16::MIN, 2]),
            ColumnData::Date(vec![i32::MIN, 2]),
            ColumnData::Timestamp(vec![i64::MIN, 2]),
            ColumnData::Decimal(vec![i128::MIN, 2]),
            ColumnData::F32(vec![f32::from_bits(0xFFC0_1234), -0.0]),
            ColumnData::F64(vec![f64::from_bits(0xFFF8_0000_0000_1234), -0.0]),
            ColumnData::Interval(vec![
                Interval {
                    months: -1,
                    days: 2,
                    micros: i64::MIN,
                };
                2
            ]),
            ColumnData::Uuid(vec![[9; 16], [200; 16]]),
            ColumnData::Vector {
                dims: 3,
                values: vec![f32::NAN, 1.0, 2.0, 3.0, 4.0, 5.0],
            },
            ColumnData::HalfVector {
                dims: 1,
                values: vec![1, 0xFFFF],
            },
            ColumnData::BitVector {
                bits: 20,
                bytes: vec![1, 2, 3, 4, 5, 6],
            },
        ];
        for data in columns {
            let class = StorageClass::of(&data).unwrap();
            let width = class.stored_width().unwrap();
            let mut bytes = Vec::new();
            write_fixed(&data, 0..2, &mut bytes).unwrap();
            assert_eq!(bytes.len(), 2 * width, "{class:?}");
            assert!(write_fixed(&data, 1..3, &mut Vec::new()).is_err());

            let mut empty = ColumnVector {
                data: data.clone(),
                validity: None,
            };
            empty.clear();
            let mut back = empty.data;
            read_fixed(&mut back, &bytes, 0).unwrap();
            let mut again = Vec::new();
            write_fixed(&back, 0..2, &mut again).unwrap();
            assert_eq!(again, bytes, "{class:?}");

            let mut scratch = Vec::new();
            let second = value_bytes(&data, 1, &mut scratch).unwrap();
            assert_eq!(second, &bytes[width..], "{class:?}");
            let value = storage_value(class, second, 0).unwrap();
            assert_ne!(value, Value::Null);
            assert!(storage_value(class, &second[1..], 0).is_err());
            push_value_bytes(&mut back, second, 0).unwrap();
            assert!(push_value_bytes(&mut back, &bytes, 0).is_err());
        }
        assert!(read_fixed(&mut ColumnData::Bool(Vec::new()), &[2], 0).is_err());
        assert!(read_fixed(&mut ColumnData::I32(Vec::new()), &[1, 2], 0).is_err());
        assert!(storage_value(StorageClass::Bit, &[2], 0).is_err());
    }

    #[test]
    fn classes_match_the_table_of_the_document() {
        for (ty, tag, width) in [
            (ColumnType::Bool, 1, 0),
            (ColumnType::I16, 2, 2),
            (ColumnType::Date, 3, 4),
            (ColumnType::TimestampTz, 4, 8),
            (
                ColumnType::Decimal {
                    precision: 9,
                    scale: 2,
                },
                5,
                16,
            ),
            (ColumnType::F32, 6, 4),
            (ColumnType::F64, 7, 8),
            (ColumnType::Json, 8, 0),
            (ColumnType::Numeric, 8, 0),
            (ColumnType::Interval, 9, 16),
            (ColumnType::Vector { dims: 3 }, 9, 12),
            (ColumnType::HalfVector { dims: 3 }, 9, 6),
            (ColumnType::BitVector { bits: 9 }, 9, 2),
        ] {
            let class = StorageClass::of_type(ty).unwrap();
            assert_eq!((class.tag(), class.value_width()), (tag, width), "{ty:?}");
            assert_eq!(StorageClass::from_prelude(tag, width), Some(class));
        }
        assert!(StorageClass::of_type(ColumnType::Vector { dims: 0 }).is_err());
        let bits = 8 * MAX_FIXED_VALUE_BYTES as u32;
        assert!(StorageClass::of_type(ColumnType::BitVector { bits }).is_ok());
        assert!(StorageClass::of_type(ColumnType::BitVector { bits: bits + 1 }).is_err());
        assert_eq!(StorageClass::from_prelude(9, 0), None);
        assert_eq!(StorageClass::from_prelude(3, 8), None);
        assert_eq!(StorageClass::from_prelude(0, 0), None);
    }

    #[cfg(feature = "count-touched")]
    #[test]
    fn what_a_view_hands_out_is_counted() {
        let (_, bytes) = two_batches();
        let view = ColumnView::parse(&bytes).unwrap();
        touched::reset();
        view.batch(1).unwrap();
        view.shared();
        assert_eq!(touched::total(), 4 * 476);
        assert_eq!(touched::within(&bytes), 4 * 476);
        let first = view.batch_offset(0);
        assert_eq!(touched::within(&bytes[first..first + 4_096]), 0);
        touched::reset();
        assert_eq!(touched::total(), 0);
    }
}
