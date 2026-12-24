//! The bytes of [`crate::types::Value::Numeric`]: a number of any precision whose bytes sort like
//! the number. Built in M01-S3.

use crate::error::{Error, Result};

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

/// The bytes of a number.
pub fn encode(parts: &NumericParts) -> Result<Vec<u8>> {
    let _ = parts;
    Err(Error::NotSupported("M01-S3"))
}

/// The number that `bytes` hold.
pub fn decode(bytes: &[u8]) -> Result<NumericParts> {
    let _ = bytes;
    Err(Error::NotSupported("M01-S3"))
}

/// The bytes that decide the order: everything but the display scale.
pub fn order_part(bytes: &[u8]) -> Result<&[u8]> {
    let _ = bytes;
    Err(Error::NotSupported("M01-S3"))
}
