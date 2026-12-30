//! Encoding 12, ALP: floats that were short decimals (`docs/format.md` 7.11).
//!
//! A value `v` is stored as the integer `d = round(v * 10^e * 10^-f)` when `(d * 10^f) * 10^-e`
//! gives back every bit of it, and as it is, as an exception, when it does not. The writer takes
//! up to five pairs `(e, f)` from a sample of the column, and for each batch the cheapest of them.
//! Nothing is random, so equal columns give equal bytes.
//!
//! [`Float`] and the sample are shared with ALP-RD, encoding 13, and the pairs and the integers of
//! a batch with the squeezed numbers of cold blocks, encoding 15.

use crate::block::{EncodingId, MAX_ALPRD_LEFT_PARTS, corrupt, offset_by, round8};
use crate::encoding::Encoding;
use crate::encoding::column::{
    ColumnBuilder, ColumnView, StorageClass, as_f32, as_f32_mut, as_f64, as_f64_mut, column_len,
    decode_or_clear, fill_nulls,
};
use crate::encoding::packed::{Packed, packed_size, with_slots, write_packed};
use crate::encoding::patch::{Patches, patches_len, write_patches};
use base::{BATCH_ROWS, ColumnData, ColumnVector, Error, Result, Value};
use kernels::lookup;
use kernels::unpack::Lane;
use std::cmp::Reverse;

/// The batches that the sample of a column comes from.
const SAMPLE_BATCHES: usize = 8;
/// The values that one batch gives to a sample.
const SAMPLE_VALUES: usize = 32;
/// The pairs that a column keeps for its batches.
const KEPT_PAIRS: usize = 5;
/// The bytes in front of the integers of a batch.
const HEADER: usize = 8;
/// What an exception costs besides the bits of its value: its position.
const POSITION_BITS: usize = 16;

/// `10^i` for f64, as the bit patterns of `docs/format.md` 7.11.
const POWERS_F64: [u64; 19] = [
    0x3ff0_0000_0000_0000,
    0x4024_0000_0000_0000,
    0x4059_0000_0000_0000,
    0x408f_4000_0000_0000,
    0x40c3_8800_0000_0000,
    0x40f8_6a00_0000_0000,
    0x412e_8480_0000_0000,
    0x4163_12d0_0000_0000,
    0x4197_d784_0000_0000,
    0x41cd_cd65_0000_0000,
    0x4202_a05f_2000_0000,
    0x4237_4876_e800_0000,
    0x426d_1a94_a200_0000,
    0x42a2_309c_e540_0000,
    0x42d6_bcc4_1e90_0000,
    0x430c_6bf5_2634_0000,
    0x4341_c379_37e0_8000,
    0x4376_3457_85d8_a000,
    0x43ab_c16d_674e_c800,
];

/// `10^-i` for f64.
const INVERSES_F64: [u64; 19] = [
    0x3ff0_0000_0000_0000,
    0x3fb9_9999_9999_999a,
    0x3f84_7ae1_47ae_147b,
    0x3f50_624d_d2f1_a9fc,
    0x3f1a_36e2_eb1c_432d,
    0x3ee4_f8b5_88e3_68f1,
    0x3eb0_c6f7_a0b5_ed8d,
    0x3e7a_d7f2_9abc_af48,
    0x3e45_798e_e230_8c3a,
    0x3e11_2e0b_e826_d695,
    0x3ddb_7cdf_d9d7_bdbb,
    0x3da5_fd7f_e179_6495,
    0x3d71_9799_812d_ea11,
    0x3d3c_25c2_6849_7682,
    0x3d06_849b_86a1_2b9b,
    0x3cd2_03af_9ee7_5616,
    0x3c9c_d2b2_97d8_89bc,
    0x3c67_0ef5_4646_d497,
    0x3c32_725d_d1d2_43ac,
];

/// `10^i` for f32.
const POWERS_F32: [u64; 11] = [
    0x3f80_0000,
    0x4120_0000,
    0x42c8_0000,
    0x447a_0000,
    0x461c_4000,
    0x47c3_5000,
    0x4974_2400,
    0x4b18_9680,
    0x4cbe_bc20,
    0x4e6e_6b28,
    0x5015_02f9,
];

/// `10^-i` for f32.
const INVERSES_F32: [u64; 11] = [
    0x3f80_0000,
    0x3dcc_cccd,
    0x3c23_d70a,
    0x3a83_126f,
    0x38d1_b717,
    0x3727_c5ac,
    0x3586_37bd,
    0x33d6_bf95,
    0x322b_cc77,
    0x3089_705f,
    0x2edb_e6ff,
];

/// What the float encodings need of f32 and f64.
pub(crate) trait Float: Copy + 'static {
    /// The lane of its integers and of the right parts of ALP-RD, as wide as the float.
    type Lane: Lane;
    /// The bits of `10^i` and of `10^-i`.
    const POWERS: &'static [u64];
    const INVERSES: &'static [u64];

    /// The bits, in the low part of a u64.
    fn bits(self) -> u64;
    fn from_bits(bits: u64) -> Self;
    fn values(data: &ColumnData) -> Result<&[Self]>;
    fn values_mut(data: &mut ColumnData) -> Result<&mut Vec<Self>>;

    /// `d` for this value under a pair, when `d` gives back every bit of it.
    fn to_integer(self, scale: &Scale<Self>) -> Option<i64>;

    /// `(float(d) * F[f]) * G[e]`, the lane read as a signed number: each step rounded to
    /// nearest, two multiplications in this order, never fused.
    fn from_integer(d: Self::Lane, factor: Self, inverse: Self) -> Self;

    /// Appends the float whose bits are `parts[code]` for each code. A code without a part is
    /// `InvalidArgument`.
    fn look_up(
        parts: [u64; MAX_ALPRD_LEFT_PARTS],
        codes: &[u16],
        out: &mut Vec<Self>,
    ) -> Result<()>;
}

impl Float for f64 {
    type Lane = u64;
    const POWERS: &'static [u64] = &POWERS_F64;
    const INVERSES: &'static [u64] = &INVERSES_F64;

    fn bits(self) -> u64 {
        self.to_bits()
    }

    fn from_bits(bits: u64) -> f64 {
        f64::from_bits(bits)
    }

    fn values(data: &ColumnData) -> Result<&[f64]> {
        as_f64(data)
    }

    fn values_mut(data: &mut ColumnData) -> Result<&mut Vec<f64>> {
        as_f64_mut(data)
    }

    fn to_integer(self, scale: &Scale<f64>) -> Option<i64> {
        /// 2^53: every integer up to here is an f64.
        const LIMIT: f64 = 9_007_199_254_740_992.0;
        let scaled = self * scale.up * scale.down;
        // Before the cast, so that no cast can saturate unnoticed. A NaN stops here too.
        if !self.is_finite() || scaled.abs() > LIMIT {
            return None;
        }
        let d = scaled.round_ties_even() as i64;
        (scale.decode(d as u64).to_bits() == self.to_bits()).then_some(d)
    }

    fn from_integer(d: u64, factor: f64, inverse: f64) -> f64 {
        nearest(d) * factor * inverse
    }

    fn look_up(
        parts: [u64; MAX_ALPRD_LEFT_PARTS],
        codes: &[u16],
        out: &mut Vec<f64>,
    ) -> Result<()> {
        lookup::append(&parts.map(u64::to_le_bytes), codes, out)
    }
}

/// `d as i64 as f64`.
#[inline(always)]
fn nearest(d: u64) -> f64 {
    if cfg!(all(
        target_arch = "x86_64",
        not(target_feature = "avx512dq")
    )) {
        by_halves(d)
    } else {
        d as i64 as f64
    }
}

/// [`nearest`] with whole numbers and additions alone. Before AVX-512 no x86_64 processor converts
/// several numbers of 64 bits at once, and the compiler then takes them out of the wide registers one
/// by one.
///
/// The halves of `d` go into the lowest bits of two powers of two, which makes a float of each
/// without rounding. Only their sum is rounded, as the conversion is.
#[inline(always)]
fn by_halves(d: u64) -> f64 {
    /// The bits of 2^52 and of 2^84 + 2^63, and both together. The 2^63 is the sign of `d`, as the
    /// upper half has its highest bit turned around.
    const LOW: u64 = 0x4330_0000_0000_0000;
    const HIGH: u64 = 0x4530_0000_8000_0000;
    const BOTH: f64 = f64::from_bits(0x4530_0000_8010_0000);
    let low = f64::from_bits(d & 0xFFFF_FFFF | LOW);
    let high = f64::from_bits(d >> 32 ^ HIGH);
    high - BOTH + low
}

impl Float for f32 {
    type Lane = u32;
    const POWERS: &'static [u64] = &POWERS_F32;
    const INVERSES: &'static [u64] = &INVERSES_F32;

    fn bits(self) -> u64 {
        u64::from(self.to_bits())
    }

    fn from_bits(bits: u64) -> f32 {
        f32::from_bits(bits as u32)
    }

    fn values(data: &ColumnData) -> Result<&[f32]> {
        as_f32(data)
    }

    fn values_mut(data: &mut ColumnData) -> Result<&mut Vec<f32>> {
        as_f32_mut(data)
    }

    fn to_integer(self, scale: &Scale<f32>) -> Option<i64> {
        /// 2^24: every integer up to here is an f32.
        const LIMIT: f32 = 16_777_216.0;
        let scaled = self * scale.up * scale.down;
        if !self.is_finite() || scaled.abs() > LIMIT {
            return None;
        }
        let d = scaled.round_ties_even() as i32;
        (scale.decode(d as u32).to_bits() == self.to_bits()).then_some(i64::from(d))
    }

    fn from_integer(d: u32, factor: f32, inverse: f32) -> f32 {
        d as i32 as f32 * factor * inverse
    }

    fn look_up(
        parts: [u64; MAX_ALPRD_LEFT_PARTS],
        codes: &[u16],
        out: &mut Vec<f32>,
    ) -> Result<()> {
        lookup::append(&parts.map(|part| (part as u32).to_le_bytes()), codes, out)
    }
}

/// A pair `(e, f)` with the powers it multiplies by.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Scale<T> {
    e: u8,
    f: u8,
    /// `10^e` and `10^-f`, which make the integer.
    up: T,
    down: T,
    /// `10^f` and `10^-e`, which give the value back.
    factor: T,
    inverse: T,
}

impl<T: Float> Scale<T> {
    /// `None` when `f` is above `e` or `e` is past the tables.
    pub(super) fn new(e: u8, f: u8) -> Option<Scale<T>> {
        if f > e {
            return None;
        }
        let power =
            |table: &[u64], i: u8| table.get(usize::from(i)).map(|&bits| T::from_bits(bits));
        Some(Scale {
            e,
            f,
            up: power(T::POWERS, e)?,
            down: power(T::INVERSES, f)?,
            factor: power(T::POWERS, f)?,
            inverse: power(T::INVERSES, e)?,
        })
    }

    fn decode(&self, d: T::Lane) -> T {
        T::from_integer(d, self.factor, self.inverse)
    }

    /// The value of an integer, of which the float's own width counts.
    pub(super) fn value_of(&self, d: i64) -> T {
        self.decode(T::Lane::from_u64(d as u64))
    }
}

/// The integer in a lane as a signed number.
pub(super) fn as_signed<L: Lane>(d: L) -> i64 {
    let above = 64 - u32::from(L::BITS);
    (d.to_u64() << above) as i64 >> above
}

/// Up to `count` numbers below `len`, evenly spaced from 0: all of them when there are no more.
fn spread(len: usize, count: usize) -> impl Iterator<Item = usize> {
    let count = count.min(len);
    (0..count).map(move |i| i * len / count)
}

/// 32 values of one batch, evenly spaced.
fn batch_sample<T: Copy>(batch: &[T]) -> Vec<T> {
    spread(batch.len(), SAMPLE_VALUES)
        .filter_map(|i| batch.get(i).copied())
        .collect()
}

/// The sample of a column: that of each of up to 8 batches, evenly spaced.
pub(crate) fn column_sample<T: Copy>(values: &[T]) -> impl Iterator<Item = Vec<T>> {
    spread(values.len().div_ceil(BATCH_ROWS), SAMPLE_BATCHES)
        .filter_map(move |batch| values.chunks(BATCH_ROWS).nth(batch))
        .map(batch_sample)
}

/// What a sample costs under one pair, in bits: the range of its integers for every value, and
/// for every exception its position and its bits.
fn cost<T: Float>(sample: &[T], scale: &Scale<T>) -> usize {
    let (mut lowest, mut highest, mut exceptions) = (i64::MAX, i64::MIN, 0);
    for &value in sample {
        match value.to_integer(scale) {
            Some(d) => {
                lowest = lowest.min(d);
                highest = highest.max(d);
            }
            None => exceptions += 1,
        }
    }
    // Zero when no value has an integer.
    let range = if lowest <= highest {
        highest.abs_diff(lowest)
    } else {
        0
    };
    let width = (u64::BITS - range.leading_zeros()) as usize;
    sample.len() * width + exceptions * (POSITION_BITS + usize::from(T::Lane::BITS))
}

/// The pair of the lowest cost on the sample; among equals the first.
fn cheapest<T: Float>(
    sample: &[T],
    scales: impl IntoIterator<Item = Scale<T>>,
) -> Option<Scale<T>> {
    scales.into_iter().min_by_key(|scale| cost(sample, scale))
}

/// Every pair, the larger `e` first and then the larger `f`.
fn every_scale<T: Float>() -> impl Iterator<Item = Scale<T>> {
    let exponents = T::POWERS.len() as u8;
    (0..exponents)
        .rev()
        .flat_map(|e| (0..=e).rev().filter_map(move |f| Scale::new(e, f)))
}

/// The pairs that are cheapest for the most batches of the sample, at most 5: the most wins
/// first, then the larger `e`, then the larger `f`.
pub(super) fn kept_scales<T: Float>(values: &[T]) -> Vec<Scale<T>> {
    let mut wins: Vec<(usize, Scale<T>)> = Vec::new();
    for sample in column_sample(values) {
        let Some(best) = cheapest(&sample, every_scale()) else {
            continue;
        };
        match wins
            .iter_mut()
            .find(|(_, s)| (s.e, s.f) == (best.e, best.f))
        {
            Some((count, _)) => *count += 1,
            None => wins.push((1, best)),
        }
    }
    wins.sort_by_key(|&(count, s)| Reverse((count, s.e, s.f)));
    wins.into_iter().take(KEPT_PAIRS).map(|(_, s)| s).collect()
}

/// One batch, ready to be written.
pub(super) struct Encoded<L> {
    pub(super) e: u8,
    pub(super) f: u8,
    pub(super) integers: Vec<L>,
    /// The position and the bits of each value that has no integer.
    pub(super) exceptions: Vec<(u16, u64)>,
}

/// Encodes 1 to 1,024 values with the cheapest of the kept pairs.
pub(super) fn encode_batch<T: Float>(values: &[T], kept: &[Scale<T>]) -> Result<Encoded<T::Lane>> {
    let scale = cheapest(&batch_sample(values), kept.iter().copied())
        .ok_or_else(|| Error::InvalidArgument("an ALP batch without values".into()))?;
    // What the slot of an exception holds: the first integer of the batch, or 0.
    let filler = values
        .iter()
        .find_map(|value| value.to_integer(&scale))
        .unwrap_or(0);
    let mut integers = Vec::with_capacity(values.len());
    let mut exceptions = Vec::new();
    for (position, &value) in (0u16..).zip(values) {
        let d = value.to_integer(&scale).unwrap_or_else(|| {
            exceptions.push((position, value.bits()));
            filler
        });
        integers.push(T::Lane::from_u64(d as u64));
    }
    Ok(Encoded {
        e: scale.e,
        f: scale.f,
        integers,
        exceptions,
    })
}

impl<L: Lane> Encoded<L> {
    /// The bytes [`Encoded::write`] appends.
    fn len(&self) -> Result<usize> {
        let integers = HEADER + packed_size(&self.integers, true)?;
        Ok(match self.exceptions.len() {
            0 => integers,
            count => round8(integers) + patches_len(count, usize::from(L::BITS / 8)),
        })
    }

    fn write(&self, out: &mut Vec<u8>) -> Result<()> {
        let start = out.len();
        out.extend_from_slice(&[self.e, self.f, 0, 0]);
        out.extend_from_slice(&(self.exceptions.len() as u16).to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        write_packed(&self.integers, true, out)?;
        // The list starts on a multiple of 8; a list of none has no bytes and no padding.
        if !self.exceptions.is_empty() {
            out.resize(start + round8(out.len() - start), 0);
        }
        write_patches(&self.exceptions, usize::from(L::BITS / 8), out)
    }
}

fn encode<T: Float>(column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
    let column = fill_nulls(column)?;
    let values = T::values(&column.data)?;
    let mut builder = ColumnBuilder::new(out, EncodingId::ALP, &column)?;
    let kept = kept_scales(values);
    for batch in values.chunks(BATCH_ROWS) {
        encode_batch(batch, &kept)?.write(builder.batch())?;
    }
    builder.finish()
}

/// The exact bytes of the sample, or `None` when more than half of it are exceptions.
fn estimate<T: Float>(sample: &ColumnVector) -> Option<usize> {
    let rows = sample.len();
    if rows == 0 {
        return None;
    }
    let nulls = sample
        .validity
        .as_ref()
        .map_or(0, |v| v.len().saturating_sub(v.count_present()));
    let column = fill_nulls(sample).ok()?;
    let values = T::values(&column.data).ok()?;
    let kept = kept_scales(values);
    let mut exceptions = 0;
    let mut lens = Vec::new();
    for batch in values.chunks(BATCH_ROWS) {
        let encoded = encode_batch(batch, &kept).ok()?;
        exceptions += encoded.exceptions.len();
        lens.push(encoded.len().ok()?);
    }
    (2 * exceptions <= rows).then(|| column_len(rows, nulls, 0, lens))
}

/// One batch whose lengths, pair and exception positions have been checked.
struct Parsed<'a, T: Float> {
    scale: Scale<T>,
    integers: Packed<'a, T::Lane>,
    exceptions: Patches<'a>,
}

#[inline]
fn parse<'a, T: Float>(view: &ColumnView<'a>, batch: usize) -> Result<Parsed<'a, T>> {
    let bytes = view.batch(batch)?;
    let at = view.batch_offset(batch);
    let short = || corrupt("an ALP batch that ends early", (at + bytes.len()) as u64);
    let &[e, f, r0, r1, x0, x1, r2, r3] = bytes.first_chunk::<HEADER>().ok_or_else(short)?;
    if [r0, r1, r2, r3] != [0; 4] {
        return Err(Error::NotSupported("a reserved byte of an ALP batch"));
    }
    let scale =
        Scale::new(e, f).ok_or_else(|| corrupt("an exponent or factor out of range", at as u64))?;
    let count = usize::from(u16::from_le_bytes([x0, x1]));
    let rest = bytes.get(HEADER..).ok_or_else(short)?;
    let integers = Packed::parse(rest, true).map_err(|error| offset_by(error, at + HEADER))?;
    let end = HEADER + integers.encoded_len();
    let list_at = if count == 0 { end } else { round8(end) };
    let list = bytes.get(list_at..).ok_or_else(short)?;
    let exceptions = Patches::parse(list, count, usize::from(T::Lane::BITS / 8))
        .map_err(|error| offset_by(error, at + list_at))?;
    if list_at + exceptions.encoded_len() != bytes.len() {
        return Err(corrupt(
            "an ALP batch of another length than its content",
            at as u64,
        ));
    }
    Ok(Parsed {
        scale,
        integers,
        exceptions,
    })
}

/// The frame of ALP column data, which has no shared part.
#[inline]
fn read_view<'a>(view: &mut ColumnView<'a>, data: &'a [u8]) -> Result<()> {
    view.read_as(data, EncodingId::ALP)?;
    if view.shared().is_empty() {
        Ok(())
    } else {
        Err(corrupt("a shared part in ALP column data", 0))
    }
}

/// Appends the values of one batch to `data`, which is empty.
fn decode<T: Float>(view: &ColumnView<'_>, batch: usize, data: &mut ColumnData) -> Result<()> {
    let parsed = parse::<T>(view, batch)?;
    let values = T::values_mut(data)?;
    let scale = parsed.scale;
    let rows = view.batch_rows(batch).len();
    with_slots(|integers| {
        parsed.integers.unpack(integers)?;
        values.extend(integers.iter().take(rows).map(|&d| scale.decode(d)));
        Ok(())
    })?;
    for (position, bits) in parsed.exceptions.iter() {
        // A position past the rows of a short batch is a slot that is not read.
        if let Some(value) = values.get_mut(position) {
            *value = T::from_bits(bits);
        }
    }
    Ok(())
}

/// Number `index` of one batch.
fn decode_at<T: Float>(view: &ColumnView<'_>, batch: usize, index: usize) -> Result<T> {
    let parsed = parse::<T>(view, batch)?;
    Ok(match parsed.exceptions.get(index) {
        Some(bits) => T::from_bits(bits),
        None => parsed.scale.decode(parsed.integers.get(index)?),
    })
}

/// A column that is not f32 or f64 where one has to be.
fn not_floats() -> Error {
    Error::InvalidArgument("ALP takes columns of f32 and f64".into())
}

/// Encoding 12.
pub struct Alp;

impl Encoding for Alp {
    fn id(&self) -> EncodingId {
        EncodingId::ALP
    }

    fn name(&self) -> &'static str {
        "alp"
    }

    fn estimate(&self, sample: &ColumnVector) -> Option<usize> {
        match StorageClass::of(&sample.data).ok()? {
            StorageClass::F32 => estimate::<f32>(sample),
            StorageClass::F64 => estimate::<f64>(sample),
            _ => None,
        }
    }

    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
        match StorageClass::of(&column.data)? {
            StorageClass::F32 => encode::<f32>(column, out),
            StorageClass::F64 => encode::<f64>(column, out),
            _ => Err(not_floats()),
        }
    }

    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
        decode_or_clear(out, |out| {
            let mut view = ColumnView::empty();
            read_view(&mut view, data)?;
            view.check_output(&out.data)?;
            match view.class() {
                StorageClass::F32 => decode::<f32>(&view, batch, &mut out.data)?,
                StorageClass::F64 => decode::<f64>(&view, batch, &mut out.data)?,
                _ => return Err(not_floats()),
            }
            view.finish_batch(batch, out)
        })
    }

    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
        let mut view = ColumnView::empty();
        read_view(&mut view, data)?;
        let (batch, index) = view.locate(row)?;
        if view.is_null(row as usize) {
            return Ok(Value::Null);
        }
        match view.class() {
            StorageClass::F32 => decode_at(&view, batch, index).map(Value::F32),
            StorageClass::F64 => decode_at(&view, batch, index).map(Value::F64),
            _ => Err(not_floats()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::ColumnType;

    #[test]
    fn halves_give_the_float_of_the_conversion() {
        let same = |d: u64| {
            let want = d as i64 as f64;
            assert_eq!(by_halves(d).to_bits(), want.to_bits(), "{}", d as i64);
            assert_eq!(nearest(d).to_bits(), want.to_bits(), "{}", d as i64);
        };
        // Around every power of two, on both sides of zero: there the halves carry, and from 2^53 on
        // a number lies between two floats, or in the middle of them.
        for power in 0..64 {
            for near in 0..=2_100u64 {
                let d = (1u64 << power).wrapping_add(near).wrapping_sub(1_050);
                same(d);
                same(d.wrapping_neg());
            }
        }
        // Numbers of every length, with bits all over.
        let mut d = 0x9E37_79B9_7F4A_7C15u64;
        for turn in 0..200_000 {
            d ^= d << 13;
            d ^= d >> 7;
            d ^= d << 17;
            same(d >> (turn % 64));
            same((d >> (turn % 64)).wrapping_neg());
        }
    }

    /// The four columns of the table of `docs/format.md` 7.11.
    fn tables_of_the_document() -> [Vec<u64>; 4] {
        let document = include_str!("../../../../docs/format.md");
        let header = "| i | F[i] for f64 | G[i] for f64 | F[i] for f32 | G[i] for f32 |";
        let table = document.split(header).nth(1).expect("the table of 7.11");
        let mut tables: [Vec<u64>; 4] = Default::default();
        // The rest of the header line and the line of dashes, then one row a line.
        for line in table.lines().skip(2).take_while(|l| l.starts_with('|')) {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            let row: usize = cells[1].parse().unwrap();
            for (column, table) in tables.iter_mut().enumerate() {
                let cell = cells[2 + column].trim_matches('`');
                if !cell.is_empty() {
                    assert_eq!(table.len(), row, "a gap in column {column}");
                    table.push(u64::from_str_radix(cell, 16).unwrap());
                }
            }
        }
        tables
    }

    #[test]
    fn the_tables_are_those_of_the_document() {
        let [powers_64, inverses_64, powers_32, inverses_32] = tables_of_the_document();
        assert_eq!(powers_64, POWERS_F64);
        assert_eq!(inverses_64, INVERSES_F64);
        assert_eq!(powers_32, POWERS_F32);
        assert_eq!(inverses_32, INVERSES_F32);
    }

    #[test]
    fn the_tables_hold_the_floats_nearest_to_the_powers_of_ten() {
        for i in 0..19 {
            let power: f64 = format!("1e{i}").parse().unwrap();
            let inverse: f64 = format!("1e-{i}").parse().unwrap();
            assert_eq!(POWERS_F64[i], power.to_bits(), "10^{i}");
            assert_eq!(INVERSES_F64[i], inverse.to_bits(), "10^-{i}");
        }
        for i in 0..11 {
            let power: f32 = format!("1e{i}").parse().unwrap();
            let inverse: f32 = format!("1e-{i}").parse().unwrap();
            assert_eq!(POWERS_F32[i], u64::from(power.to_bits()), "10^{i}");
            assert_eq!(INVERSES_F32[i], u64::from(inverse.to_bits()), "10^-{i}");
        }
    }

    fn f64s(values: Vec<f64>) -> ColumnVector {
        ColumnVector {
            data: ColumnData::F64(values),
            validity: None,
        }
    }

    fn encoded(column: &ColumnVector) -> Vec<u8> {
        let mut bytes = Vec::new();
        Alp.encode(column, &mut bytes).unwrap();
        bytes
    }

    /// Every value of a one-batch column, read both ways, has the bits it went in with.
    fn comes_back(values: &[f64], bytes: &[u8]) {
        let mut out = ColumnVector::new(ColumnType::F64);
        Alp.decode_batch(bytes, 0, &mut out).unwrap();
        let got = as_f64(&out.data).unwrap();
        assert_eq!(got.len(), values.len());
        for (row, (got, &value)) in got.iter().zip(values).enumerate() {
            assert_eq!(got.to_bits(), value.to_bits(), "row {row}");
            let one = Alp.decode_one(bytes, row as u32).unwrap();
            assert!(one.same_bits(&Value::F64(value)), "row {row}");
        }
    }

    /// The first batch of the column data.
    fn first_batch(bytes: &[u8]) -> &[u8] {
        ColumnView::parse(bytes).unwrap().batch(0).unwrap()
    }

    /// `e`, `f` and the exception count of the first batch.
    fn batch_header(bytes: &[u8]) -> (u8, u8, u16) {
        let batch = first_batch(bytes);
        (batch[0], batch[1], u16::from_le_bytes([batch[4], batch[5]]))
    }

    #[test]
    fn a_batch_in_which_all_1_024_values_are_exceptions() {
        // NaNs, each with its own payload.
        let values: Vec<f64> = (0..1_024u64)
            .map(|i| f64::from_bits(0x7FF8_0000_0000_0001 + i))
            .collect();
        let bytes = encoded(&f64s(values.clone()));
        assert_eq!(batch_header(&bytes).2, 1_024);
        comes_back(&values, &bytes);
        // No value has an integer, so every slot holds 0: width 0 and reference 0.
        let batch = first_batch(&bytes);
        let integers = [64, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(batch[HEADER..HEADER + 16], integers);
        // Header, integers, 2,048 bytes of positions and 8,192 of values.
        assert_eq!(batch.len(), HEADER + 16 + 2_048 + 8_192);
        assert_eq!(Alp.estimate(&f64s(values)), None);
    }

    #[test]
    fn a_price_repeated_with_one_nan_in_the_middle() {
        let mut values = vec![21.37; 1_024];
        values[512] = f64::from_bits(0xFFF8_0000_0000_BEEF);
        let bytes = encoded(&f64s(values.clone()));
        comes_back(&values, &bytes);
        let (e, f, exceptions) = batch_header(&bytes);
        assert_eq!(exceptions, 1);
        // The slot of the NaN holds the integer of the other values, so the width is 0.
        let d = 21.37f64.to_integer(&Scale::new(e, f).unwrap()).unwrap();
        let batch = first_batch(&bytes);
        assert_eq!(batch[HEADER..HEADER + 8], [64, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(batch[HEADER + 8..HEADER + 16], d.to_le_bytes());
        // The list follows: position 512, padding, then the bits of the NaN.
        assert_eq!(batch.len(), HEADER + 16 + 8 + 8);
        assert_eq!(batch[HEADER + 16..HEADER + 24], [0, 2, 0, 0, 0, 0, 0, 0]);
        assert_eq!(batch[HEADER + 24..], values[512].to_bits().to_le_bytes());
        assert_eq!(Alp.estimate(&f64s(values)), Some(bytes.len()));
    }

    #[test]
    fn what_no_writer_makes_is_refused() {
        let mut values = vec![1.5; 100];
        values[7] = f64::NAN;
        let bytes = encoded(&f64s(values));
        let at = ColumnView::parse(&bytes).unwrap().batch_offset(0);
        let refused = |at: usize, value: u8| {
            let mut bad = bytes.clone();
            bad[at] = value;
            let mut out = ColumnVector::new(ColumnType::F64);
            let error = Alp.decode_batch(&bad, 0, &mut out).unwrap_err();
            assert!(out.is_empty());
            assert_eq!(Alp.decode_one(&bad, 0), Err(error.clone()));
            error
        };
        let (e, _, _) = batch_header(&bytes);
        // e past the table, f above e, and counts of exceptions that the bytes do not hold.
        for (offset, value) in [(0, 19), (1, e + 1), (4, 2), (4, 0), (5, 8)] {
            let error = refused(at + offset, value);
            assert!(matches!(error, Error::Corrupt { .. }), "{offset}: {error}");
        }
        for offset in [2, 3, 6, 7] {
            let error = refused(at + offset, 1);
            assert!(matches!(error, Error::NotSupported(_)), "{offset}: {error}");
        }
        // f32 stops at exponent 10, f64 at 18.
        assert!(Scale::<f32>::new(10, 10).is_some());
        assert!(Scale::<f32>::new(11, 0).is_none());
        assert!(Scale::<f64>::new(18, 18).is_some());
        assert!(Scale::<f64>::new(19, 0).is_none());
    }

    #[test]
    fn exception_positions_that_do_not_rise_are_corrupt() {
        let mut values = vec![1.5; 100];
        values[3] = f64::NAN;
        values[9] = f64::INFINITY;
        let bytes = encoded(&f64s(values));
        let view = ColumnView::parse(&bytes).unwrap();
        // Two positions, padding and two values: the list is the last 24 bytes.
        let list = view.batch_offset(0) + view.batch(0).unwrap().len() - 24;
        assert_eq!(bytes[list..list + 4], [3, 0, 9, 0]);
        for second in [3u16, 2, 1_024] {
            let mut bad = bytes.clone();
            bad[list + 2..list + 4].copy_from_slice(&second.to_le_bytes());
            let mut out = ColumnVector::new(ColumnType::F64);
            let error = Alp.decode_batch(&bad, 0, &mut out).unwrap_err();
            assert!(matches!(error, Error::Corrupt { .. }), "{second}: {error}");
        }
    }

    #[test]
    fn a_shared_part_is_refused() {
        let column = f64s(vec![1.5]);
        let mut bytes = Vec::new();
        let mut builder = ColumnBuilder::new(&mut bytes, EncodingId::ALP, &column).unwrap();
        builder.set_shared(&[0]).unwrap();
        builder.batch();
        builder.finish().unwrap();
        let error = Alp.decode_one(&bytes, 0).unwrap_err();
        assert_eq!(error, corrupt("a shared part in ALP column data", 0));
    }

    #[test]
    fn column_data_of_another_class_is_corrupt() {
        let mut bytes = Vec::new();
        Alp.encode(&f64s(vec![1.5]), &mut bytes).unwrap();
        // The class byte of the prelude: integers of 64 bits, which this encoding does not take.
        bytes[2] = 4;
        let mut out = ColumnVector::new(ColumnType::I64);
        let batch = Alp.decode_batch(&bytes, 0, &mut out);
        assert!(matches!(batch, Err(Error::Corrupt { .. })), "{batch:?}");
        let one = Alp.decode_one(&bytes, 0);
        assert!(matches!(one, Err(Error::Corrupt { .. })), "{one:?}");
    }

    #[test]
    fn only_floats_are_taken() {
        let ints = ColumnVector {
            data: ColumnData::I64(vec![1]),
            validity: None,
        };
        let mut out = Vec::new();
        let refused = Alp.encode(&ints, &mut out);
        assert!(matches!(refused, Err(Error::InvalidArgument(_))));
        assert_eq!(Alp.estimate(&ints), None);
        let empty = f64s(Vec::new());
        assert!(Alp.encode(&empty, &mut out).is_err());
        assert_eq!(Alp.estimate(&empty), None);
        assert_eq!(out, []);
    }

    #[test]
    fn two_decimals_take_little_more_than_their_integers() {
        // The cents 0 to 1,023 need 10 bits each.
        let values: Vec<f64> = (0..1_024).map(|i| f64::from(i) / 100.0).collect();
        let bytes = encoded(&f64s(values.clone()));
        comes_back(&values, &bytes);
        assert_eq!(batch_header(&bytes).2, 0);
        assert!(bytes.len() < 1_024 * 10 / 8 + 100, "{} bytes", bytes.len());
    }

    #[test]
    fn integers_below_zero_stay_narrow() {
        // The cents -512 to 511 around zero need 10 bits each, in lanes of 64 and of 32 bits.
        // The packed reference reads the lanes as signed, so a range across zero is small.
        // Some f32 cents are exceptions under every pair, which changes nothing about the width.
        let cents = || (-512..512).map(f64::from);
        let doubles = f64s(cents().map(|c| c / 100.0).collect());
        let singles = ColumnVector {
            data: ColumnData::F32(cents().map(|c| c as f32 / 100.0).collect()),
            validity: None,
        };
        for (column, lane) in [(doubles, 64), (singles, 32)] {
            let bytes = encoded(&column);
            // The lane and the width of the packed integers.
            assert_eq!(first_batch(&bytes)[HEADER..HEADER + 2], [lane, 10]);
        }
    }

    #[test]
    fn a_sample_takes_values_evenly() {
        assert!(spread(0, 8).next().is_none());
        assert_eq!(spread(3, 8).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!(
            spread(20, 8).collect::<Vec<_>>(),
            [0, 2, 5, 7, 10, 12, 15, 17]
        );
        let values: Vec<usize> = (0..10 * BATCH_ROWS).collect();
        let samples: Vec<Vec<usize>> = column_sample(&values).collect();
        assert_eq!(samples.len(), 8);
        assert!(samples.iter().all(|s| s.len() == 32));
        assert_eq!(samples[1][..2], [BATCH_ROWS, BATCH_ROWS + 32]);
        assert_eq!(samples[7][0], 8 * BATCH_ROWS);
    }
}
