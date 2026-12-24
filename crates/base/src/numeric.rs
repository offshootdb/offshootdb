//! The bytes of [`crate::types::Value::Numeric`]: a number of any precision whose bytes sort like
//! the number. They are close to PostgreSQL's binary format: digits in base 10,000, the weight of
//! the first digit and a display scale. These bytes go to disk.
//!
//! | Bytes | Meaning |
//! |---|---|
//! | 1 | class: 0x10 -infinity, 0x20 negative, 0x30 zero, 0x40 positive, 0x50 infinity, 0x60 NaN |
//! | 2 | negative and positive only: weight + 32,768 |
//! | 2 each | negative and positive only: a digit + 1, the most significant first |
//! | 2 | negative and positive only: the end mark, 0 |
//! | 2 | display scale, at most 16,383, and 0 for the infinities and NaN |
//!
//! Every integer is big-endian. In a negative number the weight, the digits and the end mark are
//! inverted, so that a larger magnitude sorts first. A number has no leading and no trailing zero
//! digit, so all but the display scale decides the order: [`order_part`].

use crate::error::{Error, Result};

const MINUS_INFINITY: u8 = 0x10;
const NEGATIVE: u8 = 0x20;
const ZERO: u8 = 0x30;
const POSITIVE: u8 = 0x40;
const PLUS_INFINITY: u8 = 0x50;
const NOT_A_NUMBER: u8 = 0x60;

const BASE: u16 = 10_000;
const MAX_DSCALE: u16 = 16_383;
/// Added to the weight, so that the lowest weight is written as 0.
const WEIGHT_BIAS: u16 = 0x8000;

/// As in PostgreSQL's binary format. Zero is `Positive` with no digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumericSign {
    Positive,
    Negative,
    NaN,
    PlusInfinity,
    MinusInfinity,
}

/// A number in base 10,000.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumericParts {
    pub sign: NumericSign,
    /// The power of 10,000 of the first digit.
    pub weight: i16,
    /// Decimal digits shown after the point.
    pub dscale: u16,
    /// Each at most 9,999, the most significant first.
    pub digits: Vec<u16>,
}

/// The bytes of a number. Leading and trailing zero digits are left out, and a number without
/// other digits is zero, whatever its sign. The infinities and NaN keep nothing but their sign.
///
/// `InvalidArgument` for a digit over 9,999, a display scale over 16,383, or a first non-zero
/// digit whose weight is below -32,768.
pub fn encode(parts: &NumericParts) -> Result<Vec<u8>> {
    if let Some(at) = parts.digits.iter().position(|&digit| digit >= BASE) {
        return invalid(format!("numeric digit {at} is over 9999"));
    }
    if parts.dscale > MAX_DSCALE {
        return invalid(format!("a numeric display scale is at most {MAX_DSCALE}"));
    }
    let (class, flip) = match parts.sign {
        NumericSign::Positive => (POSITIVE, 0),
        NumericSign::Negative => (NEGATIVE, u16::MAX),
        NumericSign::MinusInfinity => return Ok(vec![MINUS_INFINITY, 0, 0]),
        NumericSign::PlusInfinity => return Ok(vec![PLUS_INFINITY, 0, 0]),
        NumericSign::NaN => return Ok(vec![NOT_A_NUMBER, 0, 0]),
    };
    let [high, low] = parts.dscale.to_be_bytes();
    let Some(first) = parts.digits.iter().position(|&digit| digit != 0) else {
        return Ok(vec![ZERO, high, low]);
    };
    let end = parts
        .digits
        .iter()
        .rposition(|&digit| digit != 0)
        .map_or(first, |last| last + 1);
    let digits = parts.digits.get(first..end).unwrap_or_default();
    // Each leading zero left out moves the weight down by one.
    let weight = i64::try_from(first)
        .ok()
        .and_then(|zeros| i16::try_from(i64::from(parts.weight) - zeros).ok());
    let Some(weight) = weight else {
        return invalid("a numeric weight is at least -32768".into());
    };
    // Class, weight, digits, end mark, display scale.
    let mut out = Vec::with_capacity(7 + 2 * digits.len());
    out.push(class);
    let mut put = |word: u16| out.extend_from_slice(&(word ^ flip).to_be_bytes());
    put(weight.cast_unsigned() ^ WEIGHT_BIAS);
    for &digit in digits {
        put(digit + 1);
    }
    put(0);
    out.extend_from_slice(&[high, low]);
    Ok(out)
}

/// The number that `bytes` hold. Bytes that [`encode`] would not write are `Corrupt`.
pub fn decode(bytes: &[u8]) -> Result<NumericParts> {
    let order = order_part(bytes)?;
    let dscale = bytes
        .last_chunk::<2>()
        .map_or(0, |scale| u16::from_be_bytes(*scale));
    let (sign, flip) = match order.first() {
        Some(&NEGATIVE) => (NumericSign::Negative, u16::MAX),
        Some(&MINUS_INFINITY) => (NumericSign::MinusInfinity, 0),
        Some(&PLUS_INFINITY) => (NumericSign::PlusInfinity, 0),
        Some(&NOT_A_NUMBER) => (NumericSign::NaN, 0),
        _ => (NumericSign::Positive, 0),
    };
    let (words, _) = order.get(1..).unwrap_or_default().as_chunks::<2>();
    let word = |bytes: &[u8; 2]| u16::from_be_bytes(*bytes) ^ flip;
    let (weight, digits) = match words {
        [weight, digits @ .., _end] => (
            (word(weight) ^ WEIGHT_BIAS).cast_signed(),
            digits.iter().map(|digit| word(digit) - 1).collect(),
        ),
        // Zero, the infinities and NaN.
        _ => (0, Vec::new()),
    };
    Ok(NumericParts {
        sign,
        weight,
        dscale,
        digits,
    })
}

/// The bytes that decide the order: everything but the display scale. Bytes that [`encode`] would
/// not write are `Corrupt`.
pub fn order_part(bytes: &[u8]) -> Result<&[u8]> {
    let Some((order, scale)) = bytes.split_last_chunk::<2>() else {
        return Err(corrupt(0));
    };
    let length = scan(order, 0).map_err(corrupt)?;
    if length != order.len() {
        return Err(corrupt(length));
    }
    let dscale = u16::from_be_bytes(*scale);
    let special = matches!(
        order.first(),
        Some(&(MINUS_INFINITY | PLUS_INFINITY | NOT_A_NUMBER))
    );
    if dscale > MAX_DSCALE || (special && dscale != 0) {
        return Err(corrupt(order.len()));
    }
    Ok(order)
}

/// Reads the order part at the front of `bytes`, each byte first XORed with `flip` (0xFF in a
/// descending key column). Gives the bytes of that number with the smallest display scale that
/// shows every digit, and how many bytes were read. `Err` holds the offset of the first byte that
/// [`encode`] would not write. Nothing is allocated before the whole order part has been checked.
pub(crate) fn from_order_part(
    bytes: &[u8],
    flip: u8,
) -> std::result::Result<(Vec<u8>, usize), usize> {
    let length = scan(bytes, flip)?;
    let mut value = Vec::with_capacity(length + 2);
    value.extend(bytes.iter().take(length).map(|byte| byte ^ flip));
    let dscale = shortest_dscale(&value);
    value.extend_from_slice(&dscale.to_be_bytes());
    Ok((value, length))
}

/// The length of the order part at the front of `bytes`, read as in [`from_order_part`].
fn scan(bytes: &[u8], flip: u8) -> std::result::Result<usize, usize> {
    let negate = match bytes.first().map(|byte| byte ^ flip) {
        Some(POSITIVE) => 0,
        Some(NEGATIVE) => u8::MAX,
        Some(MINUS_INFINITY | ZERO | PLUS_INFINITY | NOT_A_NUMBER) => return Ok(1),
        _ => return Err(0),
    };
    let flip = u16::from_be_bytes([flip ^ negate; 2]);
    let word = |at: usize| {
        bytes
            .get(at..)
            .and_then(|rest| rest.first_chunk::<2>())
            .map(|word| u16::from_be_bytes(*word) ^ flip)
            .ok_or(at)
    };
    word(1)?; // Every weight is valid.
    let mut at = 3;
    // The digit before, as written: 1 to 10,000, or 0 before the first one.
    let mut last = 0;
    loop {
        let written = word(at)?;
        if written == 0 {
            break;
        }
        let leading_zero = last == 0 && written == 1;
        if written > BASE || leading_zero {
            return Err(at);
        }
        last = written;
        at += 2;
    }
    match last {
        0 => Err(at),     // No digit at all: that is zero.
        1 => Err(at - 2), // A trailing zero.
        _ => Ok(at + 2),
    }
}

/// The smallest display scale that shows every digit of a checked order part, at most 16,383.
fn shortest_dscale(order: &[u8]) -> u16 {
    let flip = match order.first() {
        Some(&POSITIVE) => 0,
        Some(&NEGATIVE) => u16::MAX,
        _ => return 0,
    };
    let (words, _) = order.get(1..).unwrap_or_default().as_chunks::<2>();
    let [weight, before @ .., last, _end] = words else {
        return 0;
    };
    let word = |bytes: &[u8; 2]| u16::from_be_bytes(*bytes) ^ flip;
    let weight = (word(weight) ^ WEIGHT_BIAS).cast_signed();
    // How many digits of base 10,000 reach behind the point.
    let behind = i64::try_from(before.len()).unwrap_or(i64::MAX) - i64::from(weight);
    if behind <= 0 {
        return 0;
    }
    let digit = word(last) - 1;
    let zeros = [1_000, 100, 10]
        .into_iter()
        .zip([3, 2, 1])
        .find_map(|(power, zeros)| digit.is_multiple_of(power).then_some(zeros))
        .unwrap_or(0);
    let scale = behind.saturating_mul(4) - zeros;
    u16::try_from(scale).map_or(MAX_DSCALE, |scale| scale.min(MAX_DSCALE))
}

fn corrupt(offset: usize) -> Error {
    Error::Corrupt {
        what: "numeric",
        file: String::new(),
        offset: offset as u64,
    }
}

fn invalid<T>(message: String) -> Result<T> {
    Err(Error::InvalidArgument(message))
}

#[cfg(test)]
mod tests {
    use super::*;
    use NumericSign::{MinusInfinity, NaN, Negative, PlusInfinity, Positive};

    fn parts(sign: NumericSign, weight: i16, dscale: u16, digits: &[u16]) -> NumericParts {
        NumericParts {
            sign,
            weight,
            dscale,
            digits: digits.to_vec(),
        }
    }

    /// Worked out by hand from the table above.
    fn by_hand() -> Vec<(NumericParts, Vec<u8>)> {
        vec![
            (parts(Positive, 0, 0, &[]), vec![0x30, 0, 0]),
            (parts(Positive, 0, 2, &[]), vec![0x30, 0, 2]),
            (
                parts(Positive, 0, 0, &[1]),
                vec![0x40, 0x80, 0, 0, 2, 0, 0, 0, 0],
            ),
            (
                parts(Negative, 0, 2, &[1, 5_000]),
                vec![0x20, 0x7F, 0xFF, 0xFF, 0xFD, 0xEC, 0x76, 0xFF, 0xFF, 0, 2],
            ),
            (
                parts(Positive, -1, 4, &[1]),
                vec![0x40, 0x7F, 0xFF, 0, 2, 0, 0, 0, 4],
            ),
            (
                parts(Positive, i16::MIN, 0, &[9_999]),
                vec![0x40, 0, 0, 0x27, 0x10, 0, 0, 0, 0],
            ),
            (
                parts(Negative, i16::MAX, 16_383, &[9_999]),
                vec![0x20, 0, 0, 0xD8, 0xEF, 0xFF, 0xFF, 0x3F, 0xFF],
            ),
            (parts(MinusInfinity, 0, 0, &[]), vec![0x10, 0, 0]),
            (parts(PlusInfinity, 0, 0, &[]), vec![0x50, 0, 0]),
            (parts(NaN, 0, 0, &[]), vec![0x60, 0, 0]),
        ]
    }

    #[test]
    fn hand_worked_numbers_encode_and_decode() {
        for (parts, bytes) in by_hand() {
            assert_eq!(encode(&parts), Ok(bytes.clone()), "{parts:?}");
            assert_eq!(decode(&bytes), Ok(parts), "{bytes:02x?}");
        }
    }

    #[test]
    fn encode_leaves_out_zero_digits() {
        let short = encode(&parts(Positive, 0, 1, &[5])).unwrap();
        for long in [
            parts(Positive, 1, 1, &[0, 5]),
            parts(Positive, 2, 1, &[0, 0, 5, 0, 0]),
            parts(Positive, 0, 1, &[5, 0]),
        ] {
            assert_eq!(encode(&long), Ok(short.clone()), "{long:?}");
        }
        // A zero between other digits stays.
        let inner = encode(&parts(Positive, 2, 0, &[1, 0, 1])).unwrap();
        assert_eq!(decode(&inner).unwrap().digits, [1, 0, 1]);
    }

    #[test]
    fn a_number_without_digits_is_zero_whatever_its_sign_and_weight() {
        for (sign, weight) in [(Positive, 7), (Negative, 0), (Negative, i16::MIN)] {
            let zero = encode(&parts(sign, weight, 3, &[0, 0, 0]));
            assert_eq!(zero, Ok(vec![0x30, 0, 3]), "{sign:?} {weight}");
        }
    }

    #[test]
    fn infinities_and_nan_keep_only_their_sign() {
        for (sign, class) in [(MinusInfinity, 0x10), (PlusInfinity, 0x50), (NaN, 0x60)] {
            assert_eq!(encode(&parts(sign, 3, 2, &[1])), Ok(vec![class, 0, 0]));
        }
    }

    #[test]
    fn encode_refuses_what_has_no_bytes() {
        for broken in [
            parts(Positive, 0, 0, &[10_000]),
            parts(NaN, 0, 0, &[1, u16::MAX]),
            parts(Positive, 0, 16_384, &[1]),
            parts(Positive, i16::MIN, 0, &[0, 1]),
            parts(Negative, i16::MIN + 1, 0, &[0, 0, 1]),
        ] {
            let result = encode(&broken);
            assert!(
                matches!(result, Err(Error::InvalidArgument(_))),
                "{broken:?}: {result:?}"
            );
        }
        // The lowest weight that is left after the zeros.
        let low = parts(Positive, i16::MIN + 1, 0, &[0, 1]);
        assert_eq!(decode(&encode(&low).unwrap()).unwrap().weight, i16::MIN);
    }

    #[track_caller]
    fn corrupt_at(bytes: &[u8], offset: u64) {
        let expected = Error::Corrupt {
            what: "numeric",
            file: String::new(),
            offset,
        };
        assert_eq!(decode(bytes), Err(expected.clone()), "{bytes:02x?}");
        assert_eq!(order_part(bytes), Err(expected), "{bytes:02x?}");
    }

    #[test]
    fn decode_refuses_what_encode_would_not_write() {
        corrupt_at(&[], 0);
        corrupt_at(&[0x30], 0);
        corrupt_at(&[0x30, 0], 0);
        corrupt_at(&[0, 0], 0);
        for class in [0x00, 0x11, 0x31, 0x70, 0xFF] {
            corrupt_at(&[class, 0, 0], 0);
        }
        // Bytes between a zero and its display scale.
        corrupt_at(&[0x30, 0, 0, 0], 1);
        // A display scale over 16,383, or any at all on NaN and the infinities.
        corrupt_at(&[0x30, 0x40, 0], 1);
        for class in [0x10, 0x50, 0x60] {
            corrupt_at(&[class, 0, 1], 1);
        }
        // Positive numbers: class, weight, digits, end mark, display scale.
        corrupt_at(&[0x40, 0, 0], 1); // no weight
        corrupt_at(&[0x40, 0x80, 0, 0, 0], 3); // no end mark
        corrupt_at(&[0x40, 0x80, 0, 0, 2, 0, 0], 5); // the display scale is taken
        corrupt_at(&[0x40, 0x80, 0, 0, 0, 0, 0], 3); // no digit
        corrupt_at(&[0x40, 0x80, 0, 0, 1, 0, 2, 0, 0, 0, 0], 3); // leading zero
        corrupt_at(&[0x40, 0x80, 0, 0, 2, 0, 1, 0, 0, 0, 0], 5); // trailing zero
        corrupt_at(&[0x40, 0x80, 0, 0x27, 0x11, 0, 0, 0, 0], 3); // digit 10,000
        corrupt_at(&[0x40, 0x80, 0, 0, 2, 0, 0, 9, 0, 0], 7); // after the end mark
        // A negative number is inverted: an end mark of 0 is not one.
        corrupt_at(&[0x20, 0x7F, 0xFF, 0xFF, 0xFD, 0, 0, 0, 0], 5);
    }

    #[test]
    fn the_order_part_leaves_out_the_display_scale() {
        let short = encode(&parts(Positive, 0, 1, &[1, 5_000])).unwrap();
        let long = encode(&parts(Positive, 0, 2, &[1, 5_000])).unwrap();
        assert_ne!(short, long);
        assert_eq!(order_part(&short), order_part(&long));
    }

    #[test]
    fn a_number_read_from_a_key_has_the_smallest_display_scale() {
        for (weight, digit, dscale) in [
            (0, 1, 0),               // 1
            (1, 1, 0),               // 10000
            (-1, 5_000, 1),          // 0.5
            (-1, 500, 2),            // 0.05
            (-1, 50, 3),             // 0.005
            (-1, 5, 4),              // 0.0005
            (-2, 5_000, 5),          // 0.00005
            (-4_096, 1_000, 16_381), // just inside
            (-4_096, 1, 16_383),     // 16,384 is too many
            (i16::MIN, 1, 16_383),   // far below
        ] {
            let number = parts(Negative, weight, 16_383, &[digit]);
            let bytes = encode(&number).unwrap();
            let order = order_part(&bytes).unwrap();
            for flip in [0x00, 0xFF] {
                let key: Vec<u8> = order.iter().map(|byte| byte ^ flip).collect();
                let (value, read) = from_order_part(&key, flip).unwrap();
                assert_eq!(read, key.len());
                let expected = NumericParts {
                    dscale,
                    ..number.clone()
                };
                assert_eq!(decode(&value), Ok(expected), "{weight} {digit}");
            }
        }
    }

    #[test]
    fn reading_from_a_key_stops_at_the_end_of_the_number() {
        let bytes = encode(&parts(Positive, 0, 0, &[7])).unwrap();
        let mut key = order_part(&bytes).unwrap().to_vec();
        key.extend_from_slice(&[0xAA, 0xBB]);
        assert_eq!(from_order_part(&key, 0), Ok((bytes, 7)));
        assert_eq!(from_order_part(&[0x30, 0xAA], 0), Ok((vec![0x30, 0, 0], 1)));
        assert_eq!(from_order_part(&[], 0), Err(0));
        assert_eq!(from_order_part(&[0x40, 0x80, 0, 0, 2], 0), Err(5));
    }
}
