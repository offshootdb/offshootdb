//! Encoding 13, ALP-RD: floats that use all their bits (`docs/format.md` 7.12).
//!
//! The bits of every value are cut at one position `p` of the column. The right part is packed as
//! it is. The left part is a code into up to eight left parts that the sample of the column found
//! most often, or, when it is none of them, an exception.

use crate::block::{EncodingId, MAX_ALPRD_LEFT_PARTS, corrupt, offset_by, round8};
use crate::encoding::Encoding;
use crate::encoding::alp::{Float, column_sample};
use crate::encoding::column::{
    ColumnBuilder, ColumnView, StorageClass, column_len, decode_or_clear, fill_nulls,
};
use crate::encoding::packed::{Packed, SLOTS, packed_size, with_slots, write_packed};
use crate::encoding::patch::{Patches, patches_len, write_patches};
use base::{BATCH_ROWS, ColumnData, ColumnVector, Error, Result, Value};
use kernels::unpack::Lane;
use std::cmp::Reverse;

/// The bytes in front of the codes of a batch.
const HEADER: usize = 8;
/// The most bits of a left part, so that it fits a u16.
const LEFT_BITS: u8 = 16;
/// The bytes of a left part.
const LEFT_BYTES: usize = 2;
/// What an exception costs when the cut is chosen: its position and its left part.
const EXCEPTION_BITS: usize = 32;

/// Where a column is cut and the left parts it names.
struct Cut {
    p: u8,
    /// 1 to 8 of them.
    parts: Vec<u16>,
}

impl Cut {
    /// The shared part.
    fn shared(&self) -> Vec<u8> {
        let mut shared = vec![self.p, self.parts.len() as u8];
        shared.extend(self.parts.iter().flat_map(|part| part.to_le_bytes()));
        shared
    }
}

/// The bits of a code of `count` left parts.
fn code_bits(count: usize) -> usize {
    (usize::BITS - count.saturating_sub(1).leading_zeros()) as usize
}

/// The cut and the left parts of the lowest cost on the sample: `p + code width` bits for every
/// value and 32 for every exception. Among equals fewer left parts, then the lower cut.
fn choose<T: Float>(values: &[T]) -> Option<Cut> {
    let sample: Vec<u64> = column_sample(values).flatten().map(Float::bits).collect();
    let width = T::Lane::BITS;
    // The cost and the number of left parts of the best cut so far.
    let mut best: Option<((usize, usize), Cut)> = None;
    for p in width - LEFT_BITS..width {
        let mut lefts: Vec<u16> = sample.iter().map(|&bits| (bits >> p) as u16).collect();
        lefts.sort_unstable();
        // How often each left part comes: the most frequent first, then the lower.
        let mut counts: Vec<(Reverse<usize>, u16)> = lefts
            .chunk_by(|a, b| a == b)
            .filter_map(|run| Some((Reverse(run.len()), *run.first()?)))
            .collect();
        counts.sort_unstable();
        counts.truncate(MAX_ALPRD_LEFT_PARTS);
        let mut covered = 0;
        for (index, &(Reverse(count), _)) in counts.iter().enumerate() {
            covered += count;
            let size = index + 1;
            let cost = sample.len() * (usize::from(p) + code_bits(size))
                + (sample.len() - covered) * EXCEPTION_BITS;
            if best
                .as_ref()
                .is_none_or(|&(lowest, _)| (cost, size) < lowest)
            {
                let parts = counts.iter().take(size).map(|&(_, part)| part).collect();
                best = Some(((cost, size), Cut { p, parts }));
            }
        }
    }
    best.map(|(_, cut)| cut)
}

/// One batch, ready to be written.
struct Encoded<L> {
    codes: Vec<u16>,
    rights: Vec<L>,
    /// The position and the left part of each value whose left part has no code.
    exceptions: Vec<(u16, u64)>,
}

fn encode_batch<T: Float>(values: &[T], cut: &Cut) -> Encoded<T::Lane> {
    let mask = (1u64 << cut.p) - 1;
    let mut codes = Vec::with_capacity(values.len());
    let mut rights = Vec::with_capacity(values.len());
    let mut exceptions = Vec::new();
    for (position, &value) in (0u16..).zip(values) {
        let bits = value.bits();
        let left = (bits >> cut.p) as u16;
        let code = cut.parts.iter().position(|&part| part == left);
        if code.is_none() {
            exceptions.push((position, u64::from(left)));
        }
        // An exception has code 0.
        codes.push(code.unwrap_or(0) as u16);
        rights.push(T::Lane::from_u64(bits & mask));
    }
    Encoded {
        codes,
        rights,
        exceptions,
    }
}

impl<L: Lane> Encoded<L> {
    /// The bytes [`Encoded::write`] appends.
    fn len(&self) -> Result<usize> {
        let codes = HEADER + packed_size(&self.codes, false)?;
        let rights = round8(codes) + packed_size(&self.rights, false)?;
        Ok(match self.exceptions.len() {
            0 => rights,
            count => round8(rights) + patches_len(count, LEFT_BYTES),
        })
    }

    fn write(&self, out: &mut Vec<u8>) -> Result<()> {
        let start = out.len();
        let pad = |out: &mut Vec<u8>| out.resize(start + round8(out.len() - start), 0);
        out.extend_from_slice(&(self.exceptions.len() as u16).to_le_bytes());
        out.extend_from_slice(&[0; 6]);
        write_packed(&self.codes, false, out)?;
        pad(out);
        write_packed(&self.rights, false, out)?;
        // The list starts on a multiple of 8; a list of none has no bytes and no padding.
        if !self.exceptions.is_empty() {
            pad(out);
        }
        write_patches(&self.exceptions, LEFT_BYTES, out)
    }
}

fn no_values() -> Error {
    Error::InvalidArgument("an ALP-RD column without values".into())
}

fn encode<T: Float>(column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
    let column = fill_nulls(column)?;
    let values = T::values(&column.data)?;
    let cut = choose(values).ok_or_else(no_values)?;
    let mut builder = ColumnBuilder::new(out, EncodingId::ALP_RD, &column)?;
    builder.set_shared(&cut.shared())?;
    for batch in values.chunks(BATCH_ROWS) {
        encode_batch(batch, &cut).write(builder.batch())?;
    }
    builder.finish()
}

/// The exact bytes of the sample.
fn estimate<T: Float>(sample: &ColumnVector) -> Option<usize> {
    let rows = sample.len();
    let nulls = sample
        .validity
        .as_ref()
        .map_or(0, |v| v.len().saturating_sub(v.count_present()));
    let column = fill_nulls(sample).ok()?;
    let values = T::values(&column.data).ok()?;
    let cut = choose(values)?;
    let lens = values
        .chunks(BATCH_ROWS)
        .map(|batch| encode_batch(batch, &cut).len().ok())
        .collect::<Option<Vec<_>>>()?;
    Some(column_len(rows, nulls, cut.shared().len(), lens))
}

/// Column data whose shared part has been checked.
struct Column<'a> {
    view: ColumnView<'a>,
    p: u8,
    /// The first `count` are the left parts of the shared part.
    parts: [u16; MAX_ALPRD_LEFT_PARTS],
    count: usize,
    /// The first left part that is too wide for the cut.
    left_limit: u64,
}

fn column_of<'a, T: Float>(view: ColumnView<'a>) -> Result<Column<'a>> {
    let shared = view.shared();
    // The shared part ends where the first batch starts.
    let at = view.batch_offset(0).saturating_sub(round8(shared.len())) as u64;
    let width = T::Lane::BITS;
    let &[p, count, ref listed @ ..] = shared else {
        return Err(corrupt("an ALP-RD shared part that ends early", at));
    };
    if p < width - LEFT_BITS || p >= width {
        return Err(corrupt("a cut position out of range", at));
    }
    let count = usize::from(count);
    if !(1..=MAX_ALPRD_LEFT_PARTS).contains(&count) || listed.len() != count * LEFT_BYTES {
        return Err(corrupt("a count of left parts out of range", at + 1));
    }
    let left_limit = 1u64 << (width - p);
    let mut parts = [0; MAX_ALPRD_LEFT_PARTS];
    for (part, &bytes) in parts.iter_mut().zip(listed.as_chunks().0) {
        *part = u16::from_le_bytes(bytes);
        if u64::from(*part) >= left_limit {
            return Err(corrupt("a left part wider than the cut leaves", at + 2));
        }
    }
    Ok(Column {
        view,
        p,
        parts,
        count,
        left_limit,
    })
}

/// One batch whose lengths and exception positions have been checked.
struct Parsed<'a, L> {
    codes: Packed<'a, u16>,
    rights: Packed<'a, L>,
    exceptions: Patches<'a>,
}

fn parse<'a, L: Lane>(view: &ColumnView<'a>, batch: usize) -> Result<Parsed<'a, L>> {
    let bytes = view.batch(batch)?;
    let at = view.batch_offset(batch);
    let short = || corrupt("an ALP-RD batch that ends early", (at + bytes.len()) as u64);
    let &[x0, x1, reserved @ ..] = bytes.first_chunk::<HEADER>().ok_or_else(short)?;
    if reserved != [0; 6] {
        return Err(Error::NotSupported("a reserved byte of an ALP-RD batch"));
    }
    let count = usize::from(u16::from_le_bytes([x0, x1]));
    let rest = bytes.get(HEADER..).ok_or_else(short)?;
    let codes = Packed::parse(rest, false).map_err(|error| offset_by(error, at + HEADER))?;
    let rights_at = round8(HEADER + codes.encoded_len());
    let rest = bytes.get(rights_at..).ok_or_else(short)?;
    let rights = Packed::parse(rest, false).map_err(|error| offset_by(error, at + rights_at))?;
    let end = rights_at + rights.encoded_len();
    let list_at = if count == 0 { end } else { round8(end) };
    let list = bytes.get(list_at..).ok_or_else(short)?;
    let exceptions =
        Patches::parse(list, count, LEFT_BYTES).map_err(|error| offset_by(error, at + list_at))?;
    if list_at + exceptions.encoded_len() != bytes.len() {
        return Err(corrupt(
            "an ALP-RD batch of another length than its content",
            at as u64,
        ));
    }
    Ok(Parsed {
        codes,
        rights,
        exceptions,
    })
}

impl Column<'_> {
    fn check_code(&self, code: u16, at: usize) -> Result<()> {
        if usize::from(code) < self.count {
            Ok(())
        } else {
            Err(corrupt("a code past the left parts", at as u64))
        }
    }

    fn check_right(&self, right: u64, at: usize) -> Result<()> {
        if right >> self.p == 0 {
            Ok(())
        } else {
            Err(corrupt("a right part wider than the cut", at as u64))
        }
    }

    fn check_left(&self, left: u64, at: usize) -> Result<()> {
        if left < self.left_limit {
            Ok(())
        } else {
            Err(corrupt("an exception wider than the cut leaves", at as u64))
        }
    }

    /// The left part of a code that [`Column::check_code`] has passed.
    fn part(&self, code: u16) -> u64 {
        u64::from(self.parts.get(usize::from(code)).copied().unwrap_or(0))
    }

    /// Appends the values of one batch to `data`, which is empty.
    fn decode<T: Float>(&self, batch: usize, data: &mut ColumnData) -> Result<()> {
        let parsed = parse::<T::Lane>(&self.view, batch)?;
        let at = self.view.batch_offset(batch);
        let rows = self.view.batch_rows(batch).len();
        if let Some(rights) = parsed.rights.only_patches() {
            return self.decode_lefts(&parsed, rights, (rows, at), T::values_mut(data)?);
        }
        let mut codes = [0u16; SLOTS];
        parsed.codes.unpack(&mut codes)?;
        let parts = self.parts.map(|part| u64::from(part) << self.p);
        let values = T::values_mut(data)?;
        with_slots(|rights: &mut [T::Lane; SLOTS]| {
            parsed.rights.unpack(rights)?;
            // The largest code and every bit of the right parts, so that the loop below is plain.
            let codes = codes.iter().take(rows);
            let rights = rights.get(..rows).unwrap_or_default();
            self.check_code(codes.clone().copied().max().unwrap_or(0), at)?;
            self.check_right(rights.iter().fold(0, |all, r| all | r.to_u64()), at)?;
            values.extend(codes.zip(rights).map(|(&code, right)| {
                let place = usize::from(code) % MAX_ALPRD_LEFT_PARTS;
                T::from_bits(parts.get(place).copied().unwrap_or(0) | right.to_u64())
            }));
            for (position, left) in parsed.exceptions.iter() {
                self.check_left(left, at)?;
                // A position past the rows of a short batch is a slot that is not read.
                if let (Some(right), Some(value)) = (rights.get(position), values.get_mut(position))
                {
                    *value = T::from_bits(left << self.p | right.to_u64());
                }
            }
            Ok(())
        })
    }

    /// [`Column::decode`] when every right part is 0 but for `rights`, as it is for numbers that
    /// need few bits: nearly every value is then one of at most eight.
    fn decode_lefts<T: Float>(
        &self,
        parsed: &Parsed<'_, T::Lane>,
        rights: Patches<'_>,
        (rows, at): (usize, usize),
        values: &mut Vec<T>,
    ) -> Result<()> {
        let whole = |left: u64| T::from_bits(left << self.p);
        let parts = self.parts.map(|part| whole(u64::from(part)));
        let [first, ..] = parts;
        if let Some(codes) = parsed.codes.only_patches() {
            values.resize(rows, first);
            for (position, code) in codes.iter() {
                if let Some(value) = values.get_mut(position) {
                    self.check_code(code as u16, at)?;
                    *value = whole(self.part(code as u16));
                }
            }
        } else {
            let mut codes = [0u16; SLOTS];
            parsed.codes.unpack(&mut codes)?;
            let codes = codes.get(..rows).unwrap_or_default();
            self.check_code(codes.iter().copied().max().unwrap_or(0), at)?;
            values.extend(codes.iter().map(|&code| {
                let place = usize::from(code) % MAX_ALPRD_LEFT_PARTS;
                parts.get(place).copied().unwrap_or(first)
            }));
        }
        for (position, left) in parsed.exceptions.iter() {
            self.check_left(left, at)?;
            if let Some(value) = values.get_mut(position) {
                *value = whole(left);
            }
        }
        for (position, right) in rights.iter() {
            if let Some(value) = values.get_mut(position) {
                self.check_right(right, at)?;
                *value = T::from_bits(value.bits() | right);
            }
        }
        Ok(())
    }

    /// Number `index` of one batch.
    fn decode_at<T: Float>(&self, batch: usize, index: usize) -> Result<T> {
        let parsed = parse::<T::Lane>(&self.view, batch)?;
        let at = self.view.batch_offset(batch);
        let code = parsed.codes.get(index)?;
        self.check_code(code, at)?;
        let right = parsed.rights.get(index)?.to_u64();
        self.check_right(right, at)?;
        let left = match parsed.exceptions.get(index) {
            Some(left) => {
                self.check_left(left, at)?;
                left
            }
            None => self.part(code),
        };
        Ok(T::from_bits(left << self.p | right))
    }
}

/// A column that is not f32 or f64 where one has to be.
fn not_floats() -> Error {
    Error::InvalidArgument("ALP-RD takes columns of f32 and f64".into())
}

fn decode_batch_of<T: Float>(
    view: ColumnView<'_>,
    batch: usize,
    out: &mut ColumnVector,
) -> Result<()> {
    column_of::<T>(view)?.decode::<T>(batch, &mut out.data)?;
    view.finish_batch(batch, out)
}

fn decode_one_of<T: Float>(view: ColumnView<'_>, row: u32) -> Result<Option<T>> {
    let (batch, index) = view.locate(row)?;
    if view.is_null(row as usize) {
        return Ok(None);
    }
    column_of::<T>(view)?.decode_at(batch, index).map(Some)
}

/// Encoding 13.
pub struct AlpRd;

impl Encoding for AlpRd {
    fn id(&self) -> EncodingId {
        EncodingId::ALP_RD
    }

    fn name(&self) -> &'static str {
        "alprd"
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
            let view = ColumnView::parse_as(data, EncodingId::ALP_RD)?;
            view.check_output(&out.data)?;
            match view.class() {
                StorageClass::F32 => decode_batch_of::<f32>(view, batch, out),
                StorageClass::F64 => decode_batch_of::<f64>(view, batch, out),
                _ => Err(not_floats()),
            }
        })
    }

    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
        let view = ColumnView::parse_as(data, EncodingId::ALP_RD)?;
        Ok(match view.class() {
            StorageClass::F32 => decode_one_of(view, row)?.map_or(Value::Null, Value::F32),
            StorageClass::F64 => decode_one_of(view, row)?.map_or(Value::Null, Value::F64),
            _ => return Err(not_floats()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::column::as_f64;
    use base::ColumnType;

    fn f64s(values: Vec<f64>) -> ColumnVector {
        ColumnVector {
            data: ColumnData::F64(values),
            validity: None,
        }
    }

    /// 100 doubles of one sign and exponent with mantissas all over, but for rows 40 and 70, and
    /// their column data. The cut falls between the exponent and the mantissa.
    fn sample() -> (Vec<f64>, Vec<u8>) {
        let mut values: Vec<f64> = (1..=100u64)
            .map(|i| {
                let mantissa = i.wrapping_mul(0x000B_C123_4567_89AB) & ((1 << 52) - 1);
                f64::from_bits(0x4030_0000_0000_0000 | mantissa)
            })
            .collect();
        values[40] = -1.0e300;
        values[70] = f64::from_bits(0x7FF8_0000_0000_0001);
        let mut bytes = Vec::new();
        AlpRd.encode(&f64s(values.clone()), &mut bytes).unwrap();
        (values, bytes)
    }

    #[test]
    fn a_column_is_cut_into_a_left_and_a_right_part() {
        let (values, bytes) = sample();
        let view = ColumnView::parse(&bytes).unwrap();
        // A cut at 52 and one left part, 0x403, which takes no bit of code; the two others are
        // exceptions.
        assert_eq!(view.shared(), [52, 1, 3, 4]);
        let batch = view.batch(0).unwrap();
        assert_eq!(batch[..8], [2, 0, 0, 0, 0, 0, 0, 0]);
        // Codes of width 0, then the right parts.
        assert_eq!(batch[8..16], [16, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(batch[16..18], [64, 52]);

        let mut out = ColumnVector::new(ColumnType::F64);
        AlpRd.decode_batch(&bytes, 0, &mut out).unwrap();
        for (row, (got, value)) in as_f64(&out.data).unwrap().iter().zip(&values).enumerate() {
            assert_eq!(got.to_bits(), value.to_bits(), "row {row}");
            let one = AlpRd.decode_one(&bytes, row as u32).unwrap();
            assert!(one.same_bits(&Value::F64(*value)), "row {row}");
        }
        assert_eq!(AlpRd.estimate(&f64s(values)), Some(bytes.len()));
    }

    #[test]
    fn what_no_writer_makes_is_refused() {
        let (_, bytes) = sample();
        let view = ColumnView::parse(&bytes).unwrap();
        let batch = view.batch_offset(0);
        let shared = batch - round8(view.shared().len());
        // The row that is read is one that stores its left part in the way that is damaged.
        let refused = |changes: &[(usize, u8)], row: u32| {
            let mut bad = bytes.clone();
            for &(at, value) in changes {
                bad[at] = value;
            }
            let mut out = ColumnVector::new(ColumnType::F64);
            let error = AlpRd.decode_batch(&bad, 0, &mut out).unwrap_err();
            assert!(out.is_empty());
            assert_eq!(
                AlpRd.decode_one(&bad, row),
                Err(error.clone()),
                "{changes:?}"
            );
            error
        };
        let corrupt: [&[(usize, u8)]; 6] = [
            &[(shared, 47)],
            &[(shared, 64)],
            &[(shared + 1, 0)],
            &[(shared + 1, 9)],
            &[(shared + 1, 2)],
            // A left part of 2^12, which the 12 bits above the cut cannot hold.
            &[(shared + 3, 0x10)],
        ];
        for changes in corrupt {
            let error = refused(changes, 0);
            assert!(
                matches!(error, Error::Corrupt { .. }),
                "{changes:?}: {error}"
            );
        }
        for offset in 2..8 {
            let error = refused(&[(batch + offset, 1)], 0);
            assert!(matches!(error, Error::NotSupported(_)), "{offset}: {error}");
        }
        // Codes of one bit, all ones, name a second left part that there is not.
        let mut wide = bytes.clone();
        let codes = batch + 8;
        wide.splice(codes + 8..codes + 8, [0xFF; 128]);
        wide[codes + 1] = 1;
        // The end of the one batch is the second offset of the table, which is at byte 20.
        let end = wide.len() as u32;
        wide[24..28].copy_from_slice(&end.to_le_bytes());
        let mut out = ColumnVector::new(ColumnType::F64);
        let error = AlpRd.decode_batch(&wide, 0, &mut out).unwrap_err();
        let at = batch as u64;
        assert_eq!(error, super::corrupt("a code past the left parts", at));
        assert_eq!(AlpRd.decode_one(&wide, 0), Err(error));
        // Cut at 51, the right part of row 0, which has its bit 51 set, reaches past the cut.
        let cut = refused(&[(shared, 51)], 0);
        assert_eq!(cut, super::corrupt("a right part wider than the cut", at));
        // An exception of 2^12 or more: the last byte of the column is that of row 70.
        let error = refused(&[(bytes.len() - 1, 0x10)], 70);
        let message = "an exception wider than the cut leaves";
        assert_eq!(error, super::corrupt(message, at));
    }

    #[test]
    fn column_data_of_another_class_is_corrupt() {
        let mut bytes = Vec::new();
        AlpRd.encode(&f64s(vec![1.5]), &mut bytes).unwrap();
        // The class byte of the prelude: integers of 64 bits, which this encoding does not take.
        bytes[2] = 4;
        let mut out = ColumnVector::new(ColumnType::I64);
        let batch = AlpRd.decode_batch(&bytes, 0, &mut out);
        assert!(matches!(batch, Err(Error::Corrupt { .. })), "{batch:?}");
        let one = AlpRd.decode_one(&bytes, 0);
        assert!(matches!(one, Err(Error::Corrupt { .. })), "{one:?}");
    }

    #[test]
    fn only_floats_are_taken() {
        let ints = ColumnVector {
            data: ColumnData::I32(vec![1]),
            validity: None,
        };
        let mut out = Vec::new();
        let refused = AlpRd.encode(&ints, &mut out);
        assert!(matches!(refused, Err(Error::InvalidArgument(_))));
        assert_eq!(AlpRd.estimate(&ints), None);
        let empty = f64s(Vec::new());
        assert!(AlpRd.encode(&empty, &mut out).is_err());
        assert_eq!(AlpRd.estimate(&empty), None);
        assert_eq!(out, []);
    }

    #[test]
    fn a_code_takes_as_many_bits_as_the_parts_need() {
        let bits: Vec<usize> = (1..=8).map(code_bits).collect();
        assert_eq!(bits, [0, 1, 2, 2, 3, 3, 3, 3]);
    }

    /// Prices: a few numbers of few bits, now and then one that has bits below the cut, or a left
    /// part that no code names.
    fn prices(rows: usize, few: usize) -> Vec<f64> {
        let common = [0.5, 2.5, 1.0, 3.5, 0.0];
        let price = |row: usize| match row % 101 {
            17 => 3.1,
            40 => 0.3,
            60 | 61 => 1e9 + (row % 7) as f64,
            // Not `row % few`: the writer looks at every 32nd row.
            _ => common[row / 3 % few],
        };
        (0..rows).map(price).collect()
    }

    #[test]
    fn right_parts_that_take_no_bits_come_back() {
        for (rows, few) in [
            (1, 1),
            (90, 1),
            (1_024, 1),
            (1_024, 2),
            (1_500, 5),
            (2_048, 3),
        ] {
            let values = prices(rows, few);
            let mut bytes = Vec::new();
            AlpRd.encode(&f64s(values.clone()), &mut bytes).unwrap();
            let view = ColumnView::parse(&bytes).unwrap();
            let parsed = parse::<u64>(&view, 0).unwrap();
            let rights = parsed.rights.only_patches().unwrap();
            assert_eq!(rights.is_empty(), rows < 18, "{rows}");
            assert_eq!(
                parsed.codes.only_patches().is_some(),
                few == 1,
                "{rows} {few}"
            );
            let mut row = 0;
            for batch in 0..view.batches() {
                let mut out = ColumnVector::new(ColumnType::F64);
                AlpRd.decode_batch(&bytes, batch, &mut out).unwrap();
                for value in as_f64(&out.data).unwrap() {
                    assert_eq!(value.to_bits(), values[row].to_bits(), "row {row}");
                    let one = AlpRd.decode_one(&bytes, row as u32).unwrap();
                    assert_eq!(one, Value::F64(values[row]), "row {row}");
                    row += 1;
                }
            }
            assert_eq!(row, rows);
        }
    }

    /// Both ways of reading refuse a right part that reaches past the cut.
    #[test]
    fn a_right_part_past_the_cut_is_refused_when_right_parts_take_no_bits() {
        let mut bytes = Vec::new();
        AlpRd.encode(&f64s(prices(1_024, 2)), &mut bytes).unwrap();
        let view = ColumnView::parse(&bytes).unwrap();
        let parsed = parse::<u64>(&view, 0).unwrap();
        let (row, _) = parsed.rights.only_patches().unwrap().iter().last().unwrap();
        let exceptions = parsed.exceptions.encoded_len();
        // The right parts end where the list of the exceptions starts.
        let last = bytes.len() - exceptions - 1;
        bytes[last] = 0xFF;
        let mut out = ColumnVector::new(ColumnType::F64);
        let error = AlpRd.decode_batch(&bytes, 0, &mut out).unwrap_err();
        let at = ColumnView::parse(&bytes).unwrap().batch_offset(0) as u64;
        assert_eq!(error, super::corrupt("a right part wider than the cut", at));
        assert_eq!(AlpRd.decode_one(&bytes, row as u32), Err(error));
    }
}
