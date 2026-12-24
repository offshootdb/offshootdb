//! Keys as bytes whose byte order equals the order of the values (contracts B1). The order is
//! PostgreSQL's. These bytes go to disk.
//!
//! A key is its values one after the other. Each value is a marker byte, 0x01 present or 0x02
//! null, and for a present value the bytes below. In a descending column every byte of the value
//! is inverted, the marker included, so nulls sort last ascending and first descending. No value
//! is the start of another of the same type, so the next column never decides between two values.
//!
//! | Type | Bytes, big-endian |
//! |---|---|
//! | Bool | 0 or 1 |
//! | I16, I32, I64, Date, Time, Timestamp, TimestampTz | the integer with its sign bit flipped |
//! | Decimal | the `i128` with its sign bit flipped, 16 bytes |
//! | F32, F64 | -0 as 0 and every NaN as one; then all bits inverted if negative, else the sign bit flipped |
//! | Uuid | its 16 bytes |
//! | Text, Bytes | 0x00 as 0x00 0xFF, then 0x00 0x01 at the end |
//! | Interval | (months * 30 + days) * 86,400,000,000 + micros as `i128`, sign bit flipped, 16 bytes |
//! | Numeric | [`numeric::order_part`] |

use crate::error::{Error, Result};
use crate::numeric;
use crate::types::{ColumnType, MAX_KEY_BYTES, Value};

const PRESENT: u8 = 0x01;
const NULL: u8 = 0x02;
/// The byte after a zero byte that is part of a text or bytes value.
const ESCAPED_ZERO: u8 = 0xFF;
/// The byte after a zero byte that ends a text or bytes value.
const END: u8 = 0x01;

/// The one NaN that is written.
const F32_NAN: u32 = 0x7FC0_0000;
const F64_NAN: u64 = 0x7FF8_0000_0000_0000;

const MICROS_PER_DAY: i128 = 86_400_000_000;
/// A month counts as 30 days, as in PostgreSQL's comparison of intervals.
const MICROS_PER_MONTH: i128 = 30 * MICROS_PER_DAY;

/// Appends the key of `values` to `out`. `desc` has one entry per value, or is empty for all
/// ascending.
///
/// `InvalidArgument` when `desc` has another length, a value is JSON or a vector, a numeric does
/// not hold what [`numeric::encode`] writes, or the key would be over [`MAX_KEY_BYTES`]. `out` is
/// then as it was.
pub fn encode_key(values: &[Value], desc: &[bool], out: &mut Vec<u8>) -> Result<()> {
    check_desc(desc, values.len())?;
    let start = out.len();
    let mut key = Writer {
        limit: start + MAX_KEY_BYTES,
        out,
    };
    for (column, value) in values.iter().enumerate() {
        let from = key.out.len();
        if let Err(error) = key.value(column, value) {
            key.out.truncate(start);
            return Err(error);
        }
        if desc.get(column) == Some(&true)
            && let Some(written) = key.out.get_mut(from..)
        {
            written.iter_mut().for_each(|byte| *byte = !*byte);
        }
    }
    Ok(())
}

/// The values of a key. `types` and `desc` are those of the key columns.
///
/// The values are equal under SQL to the ones encoded, not always bit for bit: -0 comes back as
/// 0, any NaN as the one NaN, a numeric without trailing zeros (and with a display scale of at
/// most 16,383), and an interval split again into months, days and microseconds, each limited to
/// its type and the rest carried down. Columns keep their exact bits elsewhere.
///
/// `Corrupt` for any bytes [`encode_key`] would not write. `InvalidArgument` when `desc` has
/// another length or a type cannot be a key. No allocation is sized by a number read from
/// `bytes`: each value holds at most the bytes it was read from, but for a numeric, which gets its
/// two bytes of display scale back.
pub fn decode_key(bytes: &[u8], types: &[ColumnType], desc: &[bool]) -> Result<Vec<Value>> {
    check_desc(desc, types.len())?;
    if let Some(column) = types.iter().position(|ty| !ty.can_be_key()) {
        return Err(not_a_key_type(column));
    }
    if bytes.len() > MAX_KEY_BYTES {
        return Err(corrupt(MAX_KEY_BYTES));
    }
    let mut key = Reader {
        bytes,
        at: 0,
        flip: 0,
    };
    // Every value takes at least one byte.
    let mut values = Vec::with_capacity(types.len().min(bytes.len()));
    for (column, &ty) in types.iter().enumerate() {
        key.flip = if desc.get(column) == Some(&true) {
            0xFF
        } else {
            0
        };
        let marker_at = key.at;
        values.push(match key.byte()? {
            NULL => Value::Null,
            PRESENT => key.value(column, ty)?,
            _ => return Err(corrupt(marker_at)),
        });
    }
    if key.at != bytes.len() {
        return Err(corrupt(key.at));
    }
    Ok(values)
}

/// The shortest bytes above `low` and at most `high`: `high` up to and including the first byte
/// that differs from `low`, or one byte more than `low` when `high` starts with all of `low`. For
/// `low >= high` it is `high`.
pub fn shortest_separator(low: &[u8], high: &[u8]) -> Vec<u8> {
    if low >= high {
        return high.to_vec();
    }
    let common = low.iter().zip(high).take_while(|(a, b)| a == b).count();
    high.get(..=common).unwrap_or(high).to_vec()
}

fn check_desc(desc: &[bool], columns: usize) -> Result<()> {
    if desc.is_empty() || desc.len() == columns {
        Ok(())
    } else {
        Err(Error::InvalidArgument(format!(
            "desc has {} entries for {columns} key columns",
            desc.len()
        )))
    }
}

fn not_a_key_type(column: usize) -> Error {
    Error::InvalidArgument(format!("key column {column}: its type cannot be a key"))
}

fn corrupt(offset: usize) -> Error {
    Error::Corrupt {
        what: "key",
        file: String::new(),
        offset: offset as u64,
    }
}

/// Appends ascending values, never past `limit`.
struct Writer<'a> {
    out: &'a mut Vec<u8>,
    limit: usize,
}

impl Writer<'_> {
    fn put(&mut self, bytes: &[u8]) -> Result<()> {
        if bytes.len() > self.limit.saturating_sub(self.out.len()) {
            return Err(Error::InvalidArgument(format!(
                "the key is over {MAX_KEY_BYTES} bytes"
            )));
        }
        self.out.extend_from_slice(bytes);
        Ok(())
    }

    fn value(&mut self, column: usize, value: &Value) -> Result<()> {
        if matches!(value, Value::Null) {
            return self.put(&[NULL]);
        }
        self.put(&[PRESENT])?;
        match value {
            Value::Null => Ok(()),
            Value::Bool(v) => self.put(&[u8::from(*v)]),
            // Flipping the sign bit puts the negative numbers first.
            Value::I16(v) => self.put(&(v ^ i16::MIN).to_be_bytes()),
            Value::I32(v) | Value::Date(v) => self.put(&(v ^ i32::MIN).to_be_bytes()),
            Value::I64(v) | Value::Time(v) | Value::Timestamp(v) | Value::TimestampTz(v) => {
                self.put(&(v ^ i64::MIN).to_be_bytes())
            }
            Value::Decimal(v) => self.put(&(v ^ i128::MIN).to_be_bytes()),
            Value::F32(v) => self.put(&f32_to_key(*v).to_be_bytes()),
            Value::F64(v) => self.put(&f64_to_key(*v).to_be_bytes()),
            Value::Interval {
                months,
                days,
                micros,
            } => {
                let total = interval_micros(*months, *days, *micros);
                self.put(&(total ^ i128::MIN).to_be_bytes())
            }
            Value::Uuid(v) => self.put(v),
            Value::Text(v) => self.string(v.as_bytes()),
            Value::Bytes(v) => self.string(v),
            Value::Numeric(v) => match numeric::order_part(v) {
                Ok(order) => self.put(order),
                Err(_) => Err(Error::InvalidArgument(format!(
                    "key column {column}: not the bytes of a numeric"
                ))),
            },
            Value::Json(_) | Value::Vector(_) | Value::HalfVector(_) | Value::BitVector(_) => {
                Err(not_a_key_type(column))
            }
        }
    }

    fn string(&mut self, bytes: &[u8]) -> Result<()> {
        for (index, part) in bytes.split(|&byte| byte == 0).enumerate() {
            if index > 0 {
                self.put(&[0, ESCAPED_ZERO])?;
            }
            self.put(part)?;
        }
        self.put(&[0, END])
    }
}

/// Reads a key, undoing the inversion of a descending column.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    /// 0xFF inside a descending column, otherwise 0.
    flip: u8,
}

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8> {
        let [byte] = self.array()?;
        Ok(byte)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let chunk = self
            .bytes
            .get(self.at..)
            .and_then(|rest| rest.first_chunk::<N>())
            .ok_or_else(|| corrupt(self.at))?;
        self.at += N;
        Ok(chunk.map(|byte| byte ^ self.flip))
    }

    fn value(&mut self, column: usize, ty: ColumnType) -> Result<Value> {
        let at = self.at;
        Ok(match ty {
            ColumnType::Bool => match self.byte()? {
                0 => Value::Bool(false),
                1 => Value::Bool(true),
                _ => return Err(corrupt(at)),
            },
            ColumnType::I16 => Value::I16(i16::from_be_bytes(self.array()?) ^ i16::MIN),
            ColumnType::I32 => Value::I32(i32::from_be_bytes(self.array()?) ^ i32::MIN),
            ColumnType::I64 => Value::I64(i64::from_be_bytes(self.array()?) ^ i64::MIN),
            ColumnType::Date => Value::Date(i32::from_be_bytes(self.array()?) ^ i32::MIN),
            ColumnType::Time => Value::Time(i64::from_be_bytes(self.array()?) ^ i64::MIN),
            ColumnType::Timestamp => Value::Timestamp(i64::from_be_bytes(self.array()?) ^ i64::MIN),
            ColumnType::TimestampTz => {
                Value::TimestampTz(i64::from_be_bytes(self.array()?) ^ i64::MIN)
            }
            ColumnType::Decimal { .. } => {
                Value::Decimal(i128::from_be_bytes(self.array()?) ^ i128::MIN)
            }
            ColumnType::F32 => {
                let key = u32::from_be_bytes(self.array()?);
                Value::F32(f32_from_key(key).ok_or_else(|| corrupt(at))?)
            }
            ColumnType::F64 => {
                let key = u64::from_be_bytes(self.array()?);
                Value::F64(f64_from_key(key).ok_or_else(|| corrupt(at))?)
            }
            ColumnType::Interval => {
                let total = i128::from_be_bytes(self.array()?) ^ i128::MIN;
                split_interval(total).ok_or_else(|| corrupt(at))?
            }
            ColumnType::Uuid => Value::Uuid(self.array()?),
            ColumnType::Text => {
                let text = String::from_utf8(self.string()?).map_err(|_| corrupt(at))?;
                Value::Text(text.into_boxed_str())
            }
            ColumnType::Bytes => Value::Bytes(self.string()?.into_boxed_slice()),
            ColumnType::Numeric => {
                let rest = self.bytes.get(at..).unwrap_or_default();
                let (value, length) = numeric::from_order_part(rest, self.flip)
                    .map_err(|offset| corrupt(at + offset))?;
                self.at += length;
                Value::Numeric(value.into_boxed_slice())
            }
            ColumnType::Json
            | ColumnType::Vector { .. }
            | ColumnType::HalfVector { .. }
            | ColumnType::BitVector { .. } => return Err(not_a_key_type(column)),
        })
    }

    /// The bytes of a text or bytes value, in an allocation of just their length.
    fn string(&mut self) -> Result<Vec<u8>> {
        let start = self.at;
        let mut length = 0;
        let end = loop {
            let at = self.at;
            if self.byte()? == 0 {
                match self.byte()? {
                    END => break at,
                    ESCAPED_ZERO => {}
                    _ => return Err(corrupt(at + 1)),
                }
            }
            length += 1;
        };
        let mut escaped = self
            .bytes
            .get(start..end)
            .unwrap_or_default()
            .iter()
            .map(|byte| byte ^ self.flip);
        let mut value = Vec::with_capacity(length);
        while let Some(byte) = escaped.next() {
            value.push(byte);
            if byte == 0 {
                // The 0xFF of the escape.
                escaped.next();
            }
        }
        Ok(value)
    }
}

/// The bits of a float as they are written before the order is made: -0 is 0 and every NaN one.
fn f32_bits(value: f32) -> u32 {
    if value.is_nan() {
        F32_NAN
    } else if value == 0.0 {
        0
    } else {
        value.to_bits()
    }
}

fn f64_bits(value: f64) -> u64 {
    if value.is_nan() {
        F64_NAN
    } else if value == 0.0 {
        0
    } else {
        value.to_bits()
    }
}

/// An unsigned integer in the order of the floats, NaN above infinity.
fn f32_to_key(value: f32) -> u32 {
    let bits = f32_bits(value);
    if bits >> 31 == 1 {
        !bits
    } else {
        bits ^ (1 << 31)
    }
}

fn f64_to_key(value: f64) -> u64 {
    let bits = f64_bits(value);
    if bits >> 63 == 1 {
        !bits
    } else {
        bits ^ (1 << 63)
    }
}

/// The float of a key, or `None` for -0 and for a NaN other than the one that is written.
fn f32_from_key(key: u32) -> Option<f32> {
    let bits = if key >> 31 == 1 {
        key ^ (1 << 31)
    } else {
        !key
    };
    let value = f32::from_bits(bits);
    (f32_bits(value) == bits).then_some(value)
}

fn f64_from_key(key: u64) -> Option<f64> {
    let bits = if key >> 63 == 1 {
        key ^ (1 << 63)
    } else {
        !key
    };
    let value = f64::from_bits(bits);
    (f64_bits(value) == bits).then_some(value)
}

/// The length of an interval in microseconds, which orders intervals. It fits easily: the months
/// and days together are under 2^37 days.
fn interval_micros(months: i32, days: i32, micros: i64) -> i128 {
    i128::from(months) * MICROS_PER_MONTH + i128::from(days) * MICROS_PER_DAY + i128::from(micros)
}

/// As many months as `total` holds and the type allows, then as many days, the rest in
/// microseconds. All three have the sign of `total`. `None` when the rest does not fit.
fn split_interval(total: i128) -> Option<Value> {
    let limit = |count: i128| count.clamp(i32::MIN.into(), i32::MAX.into());
    let months = limit(total / MICROS_PER_MONTH);
    let rest = total - months * MICROS_PER_MONTH;
    let days = limit(rest / MICROS_PER_DAY);
    Some(Value::Interval {
        months: i32::try_from(months).ok()?,
        days: i32::try_from(days).ok()?,
        micros: i64::try_from(rest - days * MICROS_PER_DAY).ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::numeric::{NumericParts, NumericSign};

    fn key(values: &[Value], desc: &[bool]) -> Vec<u8> {
        let mut out = Vec::new();
        encode_key(values, desc, &mut out).unwrap();
        out
    }

    fn text(value: &str) -> Value {
        Value::Text(value.into())
    }

    fn bytes(value: &[u8]) -> Value {
        Value::Bytes(value.into())
    }

    fn interval(months: i32, days: i32, micros: i64) -> Value {
        Value::Interval {
            months,
            days,
            micros,
        }
    }

    fn number(weight: i16, dscale: u16, digits: &[u16]) -> Value {
        let parts = NumericParts {
            sign: NumericSign::Positive,
            weight,
            dscale,
            digits: digits.to_vec(),
        };
        Value::Numeric(numeric::encode(&parts).unwrap().into())
    }

    #[track_caller]
    fn refused(result: Result<()>) {
        assert!(
            matches!(result, Err(Error::InvalidArgument(_))),
            "{result:?}"
        );
    }

    /// Decoding `bytes` fails at `offset`.
    #[track_caller]
    fn corrupt_at(bytes: &[u8], types: &[ColumnType], desc: &[bool], offset: usize) {
        assert_eq!(
            decode_key(bytes, types, desc),
            Err(corrupt(offset)),
            "{bytes:02x?} as {types:?} {desc:?}"
        );
    }

    #[test]
    fn nulls_sort_last_ascending_and_first_descending() {
        let null = key(&[Value::Null], &[]);
        let top = key(&[bytes(&[0xFF; 4])], &[]);
        assert!(top < null);
        let null = key(&[Value::Null], &[true]);
        let bottom = key(&[bytes(&[])], &[true]);
        assert!(null < bottom);
    }

    #[test]
    fn an_empty_desc_is_all_ascending() {
        let values = [Value::I32(5), text("a"), Value::Null];
        assert_eq!(key(&values, &[]), key(&values, &[false, false, false]));
        let types = [ColumnType::I32, ColumnType::Text, ColumnType::Bool];
        let ascending = key(&values, &[]);
        assert_eq!(
            decode_key(&ascending, &types, &[false; 3]),
            decode_key(&ascending, &types, &[])
        );
    }

    #[test]
    fn encode_appends() {
        let mut out = vec![9, 9];
        encode_key(&[Value::Bool(true)], &[true], &mut out).unwrap();
        assert_eq!(out, [9, 9, 0xFE, 0xFE]);
    }

    #[test]
    fn a_desc_of_another_length_is_refused() {
        let mut out = vec![7];
        refused(encode_key(&[Value::I16(1)], &[true, false], &mut out));
        refused(encode_key(&[], &[true], &mut out));
        refused(encode_key(
            &[Value::I16(1), Value::I16(2)],
            &[true],
            &mut out,
        ));
        assert_eq!(out, [7]);
        for desc in [&[true, false][..], &[true, true, true]] {
            let result = decode_key(&[2], &[ColumnType::I16], desc);
            refused(result.map(drop));
        }
    }

    #[test]
    fn json_and_vectors_cannot_be_keys() {
        for value in [
            Value::Json("{}".into()),
            Value::Vector(Box::new([1.0])),
            Value::HalfVector(Box::new([1])),
            Value::BitVector(Box::new([1])),
        ] {
            let mut out = vec![7];
            refused(encode_key(&[Value::I64(1), value.clone()], &[], &mut out));
            assert_eq!(out, [7], "{value:?}");
        }
        for ty in [
            ColumnType::Json,
            ColumnType::Vector { dims: 1 },
            ColumnType::HalfVector { dims: 1 },
            ColumnType::BitVector { bits: 8 },
        ] {
            // Even as null, and whatever the bytes are.
            for input in [&[2, 2][..], &[0xAA]] {
                let result = decode_key(input, &[ColumnType::Bool, ty], &[]);
                refused(result.map(drop));
            }
        }
    }

    #[test]
    fn a_numeric_with_other_bytes_is_refused() {
        for broken in [&[][..], &[0x30], &[0x40, 0, 0], &[0x30, 0, 0, 0]] {
            let mut out = vec![7];
            let value = Value::Numeric(broken.into());
            refused(encode_key(&[Value::Bool(true), value], &[], &mut out));
            assert_eq!(out, [7], "{broken:02x?}");
        }
    }

    #[test]
    fn a_key_is_at_most_2704_bytes() {
        // Marker, the text and two bytes that end it.
        let fits = text(&"a".repeat(MAX_KEY_BYTES - 3));
        let over = text(&"a".repeat(MAX_KEY_BYTES - 2));
        for desc in [&[][..], &[true]] {
            // What `out` already holds does not count.
            let mut out = vec![7; 100];
            encode_key(std::slice::from_ref(&fits), desc, &mut out).unwrap();
            assert_eq!(out.len(), 100 + MAX_KEY_BYTES);
            let written = out.split_off(100);
            assert_eq!(
                decode_key(&written, &[ColumnType::Text], desc),
                Ok(vec![fits.clone()])
            );
            refused(encode_key(std::slice::from_ref(&over), desc, &mut out));
            assert_eq!(out, [7; 100]);
        }
    }

    #[test]
    fn the_limit_counts_escapes_and_every_column() {
        let zeros = MAX_KEY_BYTES.div_ceil(2) - 2; // 1,350 zero bytes take 2,700.
        let mut out = Vec::new();
        // 1 + 2,700 + 2 bytes, then one for the null.
        let values = [bytes(&vec![0; zeros]), Value::Null];
        encode_key(&values, &[], &mut out).unwrap();
        assert_eq!(out.len(), MAX_KEY_BYTES);
        let [first, _] = values;
        for values in [
            vec![first.clone(), Value::Null, Value::Null],
            vec![first.clone(), Value::Bool(true)],
            vec![bytes(&vec![0; zeros + 1])],
            vec![bytes(&vec![1; 1 << 16])],
        ] {
            let mut out = vec![7];
            refused(encode_key(&values, &[], &mut out));
            assert_eq!(out, [7]);
        }
        let huge = number(0, 0, &vec![1; MAX_KEY_BYTES]);
        refused(encode_key(&[huge], &[], &mut Vec::new()));
    }

    #[test]
    fn a_key_over_the_limit_does_not_decode() {
        let mut long = vec![PRESENT];
        long.resize(MAX_KEY_BYTES - 1, b'a');
        long.extend_from_slice(&[0, END]);
        assert_eq!(long.len(), MAX_KEY_BYTES + 1);
        corrupt_at(&long, &[ColumnType::Text], &[], MAX_KEY_BYTES);
    }

    #[test]
    fn no_bytes_are_the_key_of_no_columns() {
        assert_eq!(key(&[], &[]), []);
        assert_eq!(decode_key(&[], &[], &[]), Ok(vec![]));
        corrupt_at(&[2], &[], &[], 0);
    }

    #[test]
    fn a_missing_or_extra_byte_is_corrupt() {
        let types = [
            ColumnType::I16,
            ColumnType::Text,
            ColumnType::Numeric,
            ColumnType::Bool,
        ];
        let values = [
            Value::I16(1),
            text("a\0b"),
            number(0, 1, &[1, 5_000]),
            Value::Null,
        ];
        for desc in [&[][..], &[true, true, true, true]] {
            let whole = key(&values, desc);
            assert_eq!(
                decode_key(&whole, &types, desc).map(|v| v.len()),
                Ok(values.len())
            );
            for length in 0..whole.len() {
                let result = decode_key(&whole[..length], &types, desc);
                assert!(
                    matches!(result, Err(Error::Corrupt { what: "key", .. })),
                    "{length}: {result:?}"
                );
            }
            let mut long = whole.clone();
            long.push(0);
            corrupt_at(&long, &types, desc, whole.len());
        }
    }

    #[test]
    fn an_unknown_marker_is_corrupt() {
        for marker in [0x00, 0x03, 0xFE, 0xFF] {
            corrupt_at(&[marker, 0], &[ColumnType::Bool], &[], 0);
        }
        // Descending markers are 0xFE and 0xFD.
        for marker in [0x01, 0x02, 0xFC, 0xFF] {
            corrupt_at(&[marker, 0xFF], &[ColumnType::Bool], &[true], 0);
        }
        corrupt_at(&[2, 3], &[ColumnType::Bool, ColumnType::Bool], &[], 1);
    }

    #[test]
    fn a_bool_above_1_is_corrupt() {
        for byte in [2, 0xFF] {
            corrupt_at(&[1, byte], &[ColumnType::Bool], &[], 1);
        }
        corrupt_at(&[0xFE, 0xFD], &[ColumnType::Bool], &[true], 1);
    }

    #[test]
    fn a_bad_escape_is_corrupt() {
        for ty in [ColumnType::Text, ColumnType::Bytes] {
            for second in [0x00, 0x02, 0xFE] {
                corrupt_at(&[1, b'a', 0, second, 0, 1], &[ty], &[], 3);
            }
            corrupt_at(&[1, b'a'], &[ty], &[], 2);
            corrupt_at(&[1, b'a', 0], &[ty], &[], 3);
        }
    }

    #[test]
    fn text_that_is_not_utf8_is_corrupt() {
        for broken in [&[0x80][..], &[0xC3], &[0xED, 0xA0, 0x80], &[0xFF]] {
            let mut input = vec![PRESENT];
            input.extend_from_slice(broken);
            input.extend_from_slice(&[0, END]);
            corrupt_at(&input, &[ColumnType::Text], &[], 1);
            // The same bytes are a fine Bytes value.
            assert_eq!(
                decode_key(&input, &[ColumnType::Bytes], &[]),
                Ok(vec![bytes(broken)])
            );
        }
    }

    #[test]
    fn floats_come_back_with_one_zero_and_one_nan() {
        let other_nan = f64::from_bits(u64::MAX);
        for (value, bits) in [(-0.0, 0), (other_nan, F64_NAN)] {
            let written = key(&[Value::F64(value)], &[]);
            let back = decode_key(&written, &[ColumnType::F64], &[]).unwrap();
            assert!(back[0].same_bits(&Value::F64(f64::from_bits(bits))));
        }
        let other_nan = f32::from_bits(u32::MAX);
        for (value, bits) in [(-0.0, 0), (other_nan, F32_NAN)] {
            let written = key(&[Value::F32(value)], &[]);
            let back = decode_key(&written, &[ColumnType::F32], &[]).unwrap();
            assert!(back[0].same_bits(&Value::F32(f32::from_bits(bits))));
        }
    }

    #[test]
    fn minus_zero_and_other_nans_are_corrupt() {
        // The keys that -0 and other NaN bits would have.
        let f32s = |bits: u32| {
            let written = if bits >> 31 == 1 {
                !bits
            } else {
                bits ^ (1 << 31)
            };
            [&[PRESENT][..], &written.to_be_bytes()].concat()
        };
        let f64s = |bits: u64| {
            let written = if bits >> 63 == 1 {
                !bits
            } else {
                bits ^ (1 << 63)
            };
            [&[PRESENT][..], &written.to_be_bytes()].concat()
        };
        for bits in [1 << 31, 0x7F80_0001, 0x7FFF_FFFF, 0xFFC0_0000, u32::MAX] {
            corrupt_at(&f32s(bits), &[ColumnType::F32], &[], 1);
        }
        for bits in [
            1 << 63,
            0x7FF0_0000_0000_0001,
            0x7FFF_FFFF_FFFF_FFFF,
            0xFFF8_0000_0000_0000,
            u64::MAX,
        ] {
            corrupt_at(&f64s(bits), &[ColumnType::F64], &[], 1);
        }
    }

    #[test]
    fn an_interval_is_split_again() {
        for (written, read) in [
            (interval(1, 0, 0), interval(1, 0, 0)),
            (interval(0, 30, 0), interval(1, 0, 0)),
            (interval(0, 45, 1), interval(1, 15, 1)),
            (
                interval(0, 0, -90_000_000_000),
                interval(0, -1, -3_600_000_000),
            ),
            (interval(1, -1, 0), interval(0, 29, 0)),
            (interval(-1, 0, 1), interval(0, -29, -86_399_999_999)),
            (
                interval(i32::MAX, i32::MAX, i64::MAX),
                interval(i32::MAX, i32::MAX, i64::MAX),
            ),
            (
                interval(i32::MIN, i32::MIN, i64::MIN),
                interval(i32::MIN, i32::MIN, i64::MIN),
            ),
        ] {
            let bytes = key(std::slice::from_ref(&written), &[]);
            assert_eq!(
                decode_key(&bytes, &[ColumnType::Interval], &[]),
                Ok(vec![read]),
                "{written:?}"
            );
        }
    }

    #[test]
    fn an_interval_out_of_range_is_corrupt() {
        let highest = interval_micros(i32::MAX, i32::MAX, i64::MAX);
        let lowest = interval_micros(i32::MIN, i32::MIN, i64::MIN);
        for total in [highest + 1, lowest - 1, i128::MAX, i128::MIN] {
            let mut input = vec![PRESENT];
            input.extend_from_slice(&(total ^ i128::MIN).to_be_bytes());
            corrupt_at(&input, &[ColumnType::Interval], &[], 1);
        }
    }

    #[test]
    fn a_numeric_comes_back_without_trailing_zeros() {
        let written = key(&[number(0, 3, &[1, 5_000])], &[]);
        assert_eq!(
            decode_key(&written, &[ColumnType::Numeric], &[]),
            Ok(vec![number(0, 1, &[1, 5_000])])
        );
    }

    #[test]
    fn a_broken_numeric_is_corrupt_where_it_breaks() {
        let types = [ColumnType::Bool, ColumnType::Numeric];
        // A digit of 10,001 at byte 6.
        let broken = [1, 0, 1, 0x40, 0x80, 0, 0x27, 0x11, 0, 0];
        corrupt_at(&broken, &types, &[], 6);
        let inverted: Vec<u8> = broken.iter().map(|byte| !byte).collect();
        corrupt_at(&inverted, &types, &[true, true], 6);
    }

    #[test]
    fn the_separator_is_the_shortest_prefix_above_low() {
        for (low, high, expected) in [
            (&b"abc"[..], &b"abd"[..], &b"abd"[..]),
            (b"abcde", b"abxyz", b"abx"),
            (b"ab", b"abcd", b"abc"),
            (b"", b"abc", b"a"),
            (b"a", b"b", b"b"),
            // Not above low: high comes back as it is.
            (b"abc", b"abc", b"abc"),
            (b"b", b"abc", b"abc"),
            (b"a", b"", b""),
            (b"", b"", b""),
        ] {
            assert_eq!(shortest_separator(low, high), expected, "{low:?} {high:?}");
        }
    }
}
