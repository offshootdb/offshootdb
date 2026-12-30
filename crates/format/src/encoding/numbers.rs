//! Encoding 15, squeezed numbers, for cold blocks (`docs/format.md` 7.14): what frame of
//! reference, delta and ALP make of a batch, in a squeezed batch instead of a packed one. A value
//! of up to 16 bytes that is no number, such as a uuid, is stored whole.
//!
//! Each batch takes the smallest of its forms: differences from the smallest value, differences
//! from the value before, and for floats the same of the integers that ALP finds, or of the bits.
//! One value cannot be read without its batch.

use crate::block::{EncodingId, corrupt, offset_by, round8};
use crate::encoding::Encoding;
use crate::encoding::alp::{self, Float, Scale, as_signed};
use crate::encoding::bitpack::{exact_length, read_without_shared};
use crate::encoding::column::{
    ColumnBuilder, ColumnView, StorageClass, as_f32, as_f64, as_i16, as_i16_mut, as_i32,
    as_i32_mut, as_i64, as_i64_mut, as_i128, as_i128_mut, decode_or_clear, fill_nulls,
    one_of_batch, read_fixed, write_fixed,
};
use crate::encoding::packed::SLOTS;
use crate::encoding::patch::{Patches, write_patches};
use crate::encoding::squeeze::{Squeezed, write_squeezed, write_values};
use base::{BATCH_ROWS, ColumnData, ColumnVector, Error, Result, Value};

/// The bytes in front of the reference of a batch of numbers.
const HEADER: usize = 8;
/// The numbers are differences from the reference.
const FROM_REFERENCE: u8 = 0;
/// Each number is the difference from the value before, less the smallest such difference.
const FROM_BEFORE: u8 = 1;
/// The exponent and the factor of numbers that are no decimals of a float.
const AS_THEY_ARE: u8 = 255;

/// Encoding 15.
pub struct Numbers;

/// The numbers of one batch before they are squeezed.
struct Plain {
    e: u8,
    f: u8,
    numbers: Vec<i64>,
    /// The position and the bits of each float that has no integer.
    exceptions: Vec<(u16, u64)>,
    /// The bytes of one of those.
    float_bytes: usize,
}

impl Plain {
    fn of(numbers: Vec<i64>) -> Plain {
        Plain {
            e: AS_THEY_ARE,
            f: AS_THEY_ARE,
            numbers,
            exceptions: Vec::new(),
            float_bytes: 8,
        }
    }

    /// The batch in the smaller of its two forms.
    fn written(&self) -> Result<Vec<u8>> {
        let one = self.in_form(FROM_REFERENCE)?;
        let other = self.in_form(FROM_BEFORE)?;
        Ok(if other.len() < one.len() { other } else { one })
    }

    fn in_form(&self, form: u8) -> Result<Vec<u8>> {
        let first = self.numbers.first().copied().unwrap_or(0);
        let steps: Vec<i64>;
        let from: &[i64] = if form == FROM_BEFORE {
            let pairs = self.numbers.iter().zip(self.numbers.iter().skip(1));
            steps = pairs.map(|(&a, &b)| b.wrapping_sub(a)).collect();
            &steps
        } else {
            &self.numbers
        };
        let reference = from.iter().copied().min().unwrap_or(0);
        let mut squeezed = Vec::with_capacity(self.numbers.len());
        if form == FROM_BEFORE {
            // The place of the first value, which has none before it.
            squeezed.push(0);
        }
        squeezed.extend(from.iter().map(|&n| n.wrapping_sub(reference) as u64));

        let mut out = head(form, self.e, self.f, self.exceptions.len());
        out.extend_from_slice(&reference.to_le_bytes());
        if form == FROM_BEFORE {
            out.extend_from_slice(&first.to_le_bytes());
        }
        write_squeezed(&squeezed, &mut out)?;
        if !self.exceptions.is_empty() {
            out.resize(round8(out.len()), 0);
            write_patches(&self.exceptions, self.float_bytes, &mut out)?;
        }
        Ok(out)
    }
}

fn head(form: u8, e: u8, f: u8, exceptions: usize) -> Vec<u8> {
    let [x0, x1] = (exceptions as u16).to_le_bytes();
    vec![form, e, f, 0, x0, x1, 0, 0]
}

/// The batches of a column of floats.
fn write_floats<T: Float>(values: &[T], builder: &mut ColumnBuilder<'_>) -> Result<()> {
    let kept = alp::kept_scales(values);
    for batch in values.chunks(BATCH_ROWS) {
        let decimals = alp::encode_batch(batch, &kept)?;
        let missed = decimals.exceptions.len();
        // Decimals nearly throughout: their bits would not be smaller.
        let few = 16 * missed <= batch.len();
        let mut best = if few {
            None
        } else {
            let bits = batch.iter().map(|value| value.bits() as i64).collect();
            Some(Plain::of(bits).written()?)
        };
        if 2 * missed <= batch.len() {
            let written = Plain {
                e: decimals.e,
                f: decimals.f,
                numbers: decimals.integers.iter().map(|&d| as_signed(d)).collect(),
                exceptions: decimals.exceptions,
                float_bytes: size_of::<T>(),
            }
            .written()?;
            if best.as_ref().is_none_or(|best| written.len() < best.len()) {
                best = Some(written);
            }
        }
        builder.batch().extend(best.unwrap_or_default());
    }
    Ok(())
}

fn write_integers<T: Copy + Into<i64>>(
    values: &[T],
    builder: &mut ColumnBuilder<'_>,
) -> Result<()> {
    for batch in values.chunks(BATCH_ROWS) {
        let numbers = batch.iter().map(|&value| value.into()).collect();
        builder.batch().extend(Plain::of(numbers).written()?);
    }
    Ok(())
}

/// The batches of a column of decimals. One that spans 2^64 or more is `InvalidArgument`.
fn write_decimals(values: &[i128], builder: &mut ColumnBuilder<'_>) -> Result<()> {
    for batch in values.chunks(BATCH_ROWS) {
        let smallest = batch.iter().copied().min().unwrap_or(0);
        let differences = batch
            .iter()
            // Checked twice: the span of two i128 need not fit an i128.
            .map(|value| u64::try_from(value.checked_sub(smallest)?).ok())
            .collect::<Option<Vec<u64>>>();
        let differences = differences.ok_or_else(|| {
            Error::InvalidArgument("a batch of decimals that spans 2^64 or more".into())
        })?;
        let out = builder.batch();
        out.extend(head(FROM_REFERENCE, AS_THEY_ARE, AS_THEY_ARE, 0));
        out.extend_from_slice(&smallest.to_le_bytes());
        write_squeezed(&differences, out)?;
    }
    Ok(())
}

fn write(column: &ColumnVector, class: StorageClass, out: &mut Vec<u8>) -> Result<()> {
    let mut builder = ColumnBuilder::new(out, EncodingId::SQUEEZED, column)?;
    let data = &column.data;
    match class {
        StorageClass::I16 => write_integers(as_i16(data)?, &mut builder)?,
        StorageClass::I32 => write_integers(as_i32(data)?, &mut builder)?,
        StorageClass::I64 => write_integers(as_i64(data)?, &mut builder)?,
        StorageClass::I128 => write_decimals(as_i128(data)?, &mut builder)?,
        StorageClass::F32 => write_floats(as_f32(data)?, &mut builder)?,
        StorageClass::F64 => write_floats(as_f64(data)?, &mut builder)?,
        _ => {
            let width = class.value_width() as usize;
            for batch in 0..builder.batches() {
                let mut values = Vec::new();
                write_fixed(data, builder.batch_rows(batch), &mut values)?;
                write_values(&values, width, builder.batch())?;
            }
        }
    }
    builder.finish()
}

/// One batch of numbers whose header and lengths have been checked.
struct Parsed<'a> {
    form: u8,
    e: u8,
    f: u8,
    /// The reference, of 16 bytes for a decimal and 8 for all others.
    reference: i128,
    first: i64,
    numbers: Squeezed<'a>,
    /// Where the numbers start in the column data, for the offset of an error.
    numbers_at: usize,
    exceptions: Patches<'a>,
}

fn parse<'a>(view: &ColumnView<'a>, batch: usize) -> Result<Parsed<'a>> {
    let bytes = view.batch(batch)?;
    let at = view.batch_offset(batch);
    let short = || {
        corrupt(
            "a batch of squeezed numbers that ends early",
            (at + bytes.len()) as u64,
        )
    };
    let (&[form, e, f, r0, x0, x1, r1, r2], rest) =
        bytes.split_first_chunk::<HEADER>().ok_or_else(short)?;
    if form > FROM_BEFORE || [r0, r1, r2] != [0; 3] {
        return Err(Error::NotSupported(
            "an unknown form or reserved byte of squeezed numbers",
        ));
    }
    let count = usize::from(u16::from_le_bytes([x0, x1]));
    let float_bytes = match view.class() {
        StorageClass::F32 => 4,
        StorageClass::F64 => 8,
        _ => 0,
    };
    let plain = (e, f) == (AS_THEY_ARE, AS_THEY_ARE);
    if (float_bytes == 0 && !plain) || (plain && count > 0) {
        return Err(corrupt("decimals where there can be none", at as u64 + 1));
    }

    let decimals = view.class() == StorageClass::I128;
    let (reference, rest) = if decimals {
        let (reference, rest) = rest.split_first_chunk().ok_or_else(short)?;
        (i128::from_le_bytes(*reference), rest)
    } else {
        let (reference, rest) = rest.split_first_chunk().ok_or_else(short)?;
        (i128::from(i64::from_le_bytes(*reference)), rest)
    };
    let (first, rest) = match form {
        FROM_BEFORE if decimals => {
            return Err(corrupt("steps between decimals", at as u64));
        }
        FROM_BEFORE => {
            let (first, rest) = rest.split_first_chunk().ok_or_else(short)?;
            (i64::from_le_bytes(*first), rest)
        }
        _ => (0, rest),
    };
    let numbers_at = at + bytes.len() - rest.len();
    let rows = view.batch_rows(batch).len();
    let (numbers, rest) =
        Squeezed::parse(rest, rows).map_err(|error| offset_by(error, numbers_at))?;
    let end = bytes.len() - rest.len();
    let list_at = if count == 0 { end } else { round8(end) };
    let list = bytes.get(list_at..).ok_or_else(short)?;
    let exceptions = Patches::parse(list, count, float_bytes.max(4))
        .map_err(|error| offset_by(error, at + list_at))?;
    exact_length(at, bytes.len(), list_at + exceptions.encoded_len())?;
    Ok(Parsed {
        form,
        e,
        f,
        reference,
        first,
        numbers,
        numbers_at,
        exceptions,
    })
}

impl Parsed<'_> {
    fn unpack(&self) -> Result<[u64; SLOTS]> {
        let mut numbers = [0; SLOTS];
        self.numbers
            .unpack(&mut numbers)
            .map_err(|error| offset_by(error, self.numbers_at))?;
        Ok(numbers)
    }

    /// The first `rows` values as numbers of 64 bits, of which a narrower class takes the low
    /// ones.
    fn integers(&self, rows: usize) -> Result<Vec<i64>> {
        let reference = self.reference as i64;
        let numbers = self.unpack()?;
        let numbers = numbers.iter().take(rows);
        if self.form == FROM_REFERENCE {
            return Ok(numbers
                .map(|&number| reference.wrapping_add(number as i64))
                .collect());
        }
        let mut before = self.first;
        let mut values = Vec::with_capacity(rows);
        values.push(before);
        for &step in numbers.skip(1) {
            before = before.wrapping_add(reference).wrapping_add(step as i64);
            values.push(before);
        }
        Ok(values)
    }
}

fn read_floats<T: Float>(parsed: &Parsed<'_>, rows: usize, data: &mut ColumnData) -> Result<()> {
    let integers = parsed.integers(rows)?;
    let values = T::values_mut(data)?;
    if parsed.e == AS_THEY_ARE && parsed.f == AS_THEY_ARE {
        values.extend(integers.iter().map(|&bits| T::from_bits(bits as u64)));
        return Ok(());
    }
    let scale = Scale::<T>::new(parsed.e, parsed.f).ok_or_else(|| {
        corrupt(
            "an exponent or factor out of range",
            parsed.numbers_at as u64,
        )
    })?;
    values.extend(integers.iter().map(|&d| scale.value_of(d)));
    for (position, bits) in parsed.exceptions.iter() {
        let value = values.get_mut(position).ok_or_else(|| {
            corrupt(
                "an exception past the rows of its batch",
                parsed.numbers_at as u64,
            )
        })?;
        *value = T::from_bits(bits);
    }
    Ok(())
}

/// Appends the values of one batch to `data`, which is empty.
fn read(view: &ColumnView<'_>, batch: usize, data: &mut ColumnData) -> Result<()> {
    let rows = view.batch_rows(batch).len();
    if let StorageClass::Fixed(width) = view.class() {
        let (bytes, at) = (view.batch(batch)?, view.batch_offset(batch));
        let (whole, rest) = Squeezed::parse(bytes, rows).map_err(|error| offset_by(error, at))?;
        exact_length(at, bytes.len(), bytes.len() - rest.len())?;
        let mut values = Vec::new();
        whole
            .values(width as usize, &mut values)
            .map_err(|error| offset_by(error, at))?;
        return read_fixed(data, &values, at);
    }
    let parsed = parse(view, batch)?;
    match view.class() {
        StorageClass::I16 => {
            let numbers = parsed.integers(rows)?;
            as_i16_mut(data)?.extend(numbers.iter().map(|&n| n as i16));
        }
        StorageClass::I32 => {
            let numbers = parsed.integers(rows)?;
            as_i32_mut(data)?.extend(numbers.iter().map(|&n| n as i32));
        }
        StorageClass::I64 => as_i64_mut(data)?.extend(parsed.integers(rows)?),
        StorageClass::I128 => {
            let values = as_i128_mut(data)?;
            for &difference in parsed.unpack()?.iter().take(rows) {
                let value = parsed.reference.checked_add(i128::from(difference));
                values.push(value.ok_or_else(|| {
                    corrupt("a decimal past the largest i128", parsed.numbers_at as u64)
                })?);
            }
        }
        StorageClass::F32 => read_floats::<f32>(&parsed, rows, data)?,
        StorageClass::F64 => read_floats::<f64>(&parsed, rows, data)?,
        _ => return Err(corrupt("squeezed numbers of another class", 2)),
    }
    Ok(())
}

impl Encoding for Numbers {
    fn id(&self) -> EncodingId {
        EncodingId::SQUEEZED
    }

    fn name(&self) -> &'static str {
        "squeezed"
    }

    /// The exact bytes of the sample.
    fn estimate(&self, sample: &ColumnVector) -> Option<usize> {
        let mut out = Vec::new();
        self.encode(sample, &mut out).ok()?;
        Some(out.len())
    }

    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
        let class = StorageClass::of(&column.data)?;
        let column = fill_nulls(column)?;
        let start = out.len();
        let result = write(&column, class, out);
        if result.is_err() {
            out.truncate(start);
        }
        result
    }

    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
        decode_or_clear(out, |out| {
            let mut view = ColumnView::empty();
            read_without_shared(&mut view, data, EncodingId::SQUEEZED)?;
            view.check_output(&out.data)?;
            read(&view, batch, &mut out.data)?;
            view.finish_batch(batch, out)
        })
    }

    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
        one_of_batch(self, data, row)
    }
}
