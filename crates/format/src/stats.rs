//! Min, max and null counts of the columns, and the numbers of a finished block
//! (`docs/format.md` 9).

use crate::block::EncodingId;
use base::{ColumnData, ColumnId, ColumnType, ColumnVector, Error, Result, Seq, VarBytes};

/// The most bytes of a min or a max.
const BOUND_BYTES: usize = 16;

/// A min or a max: up to 16 bytes, which are a value of the column only when `exact`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bound {
    pub bytes: [u8; 16],
    /// How many of `bytes` count, 0 to 16.
    pub len: u8,
    pub exact: bool,
}

impl Bound {
    /// The bytes that count.
    pub fn as_bytes(&self) -> &[u8] {
        self.bytes
            .get(..usize::from(self.len))
            .unwrap_or(&self.bytes)
    }
}

/// What a column entry says about the values of its column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColumnStats {
    pub min: Option<Bound>,
    pub max: Option<Bound>,
    /// A NaN is present, which sorts above the max.
    pub has_nan: bool,
    pub nulls: u32,
}

/// A min and a max, or neither.
type Range = (Option<Bound>, Option<Bound>);

/// The first 16 bytes of `value`, or all of it when it is shorter.
fn bound(value: &[u8], exact: bool) -> Bound {
    let mut bytes = [0; BOUND_BYTES];
    let len = value.len().min(BOUND_BYTES);
    for (to, &from) in bytes.iter_mut().zip(value) {
        *to = from;
    }
    Bound {
        bytes,
        len: len as u8,
        exact,
    }
}

/// The values of the rows that are not null.
fn present<'a, T: Copy>(column: &'a ColumnVector, values: &'a [T]) -> impl Iterator<Item = T> + 'a {
    values
        .iter()
        .enumerate()
        .filter(|&(row, _)| !column.is_null(row))
        .map(|(_, &value)| value)
}

/// The smallest and the largest value by their own order, both exact.
fn ordered<T: Ord + Copy, const N: usize>(
    values: impl Iterator<Item = T>,
    bytes: impl Fn(T) -> [u8; N],
) -> Range {
    values
        .fold(None, |range: Option<(T, T)>, value| {
            Some(range.map_or((value, value), |(low, high)| {
                (low.min(value), high.max(value))
            }))
        })
        .map(|(low, high)| (bound(&bytes(low), true), bound(&bytes(high), true)))
        .unzip()
}

/// The smallest and the largest float by number, NaN left out and noted. A zero is -0 as a min
/// and +0 as a max.
fn floats(values: impl Iterator<Item = f64>, has_nan: &mut bool) -> Option<(f64, f64)> {
    let mut range: Option<(f64, f64)> = None;
    for value in values {
        if value.is_nan() {
            *has_nan = true;
            continue;
        }
        range = Some(range.map_or((value, value), |(low, high)| {
            (low.min(value), high.max(value))
        }));
    }
    range.map(|(low, high)| {
        (
            if low == 0.0 { -0.0 } else { low },
            if high == 0.0 { 0.0 } else { high },
        )
    })
}

/// The first 16 bytes of the smallest value, which are at or below every value.
fn cut_min(value: &[u8]) -> Bound {
    bound(value, value.len() <= BOUND_BYTES)
}

/// At most 16 bytes at or above the largest value: a longer one is cut to 16, the last byte below
/// 0xFF among them is raised by one and what follows it is dropped. `None` when all 16 are 0xFF.
fn raised_max(value: &[u8]) -> Option<Bound> {
    if value.len() <= BOUND_BYTES {
        return Some(bound(value, true));
    }
    let mut max = bound(value, false);
    let last = max.bytes.iter().rposition(|&byte| byte < 0xFF)?;
    for (at, byte) in max.bytes.iter_mut().enumerate() {
        if at == last {
            *byte += 1;
        } else if at > last {
            *byte = 0;
        }
    }
    max.len = last as u8 + 1;
    Some(max)
}

/// Text and bytes compare as unsigned bytes, and a value that starts another comes first.
fn strings(column: &ColumnVector, values: &VarBytes) -> Result<Range> {
    let mut range: Option<(&[u8], &[u8])> = None;
    for row in 0..values.len() {
        if column.is_null(row) {
            continue;
        }
        let value = values.get(row).ok_or_else(|| {
            Error::InvalidArgument("the column's offsets do not fit its bytes".to_owned())
        })?;
        range = Some(range.map_or((value, value), |(low, high)| {
            (low.min(value), high.max(value))
        }));
    }
    Ok(match range {
        Some((low, high)) => (Some(cut_min(low)), raised_max(high)),
        None => (None, None),
    })
}

/// The statistics of one column by the rules of the document: the min and max of the values that
/// are not null, and their number.
///
/// The column holds the real values: a value that goes to long value blocks counts with its
/// content, not with the empty value that stands for it in the column data. A column that does
/// not hold values of `ty`, or whose validity has another length, is `InvalidArgument`.
pub fn column_stats(ty: ColumnType, column: &ColumnVector) -> Result<ColumnStats> {
    use ColumnData as D;
    use ColumnType as T;
    let rows = column.len();
    let nulls = match &column.validity {
        Some(validity) if validity.len() != rows => {
            return Err(Error::InvalidArgument(format!(
                "a validity of {} rows on a column of {rows}",
                validity.len()
            )));
        }
        Some(validity) => rows - validity.count_present(),
        None => 0,
    };
    let nulls = u32::try_from(nulls)
        .map_err(|_| Error::InvalidArgument("a column of 4 billion rows".to_owned()))?;

    let mut has_nan = false;
    let (min, max) = match (ty, &column.data) {
        (T::Bool, D::Bool(v)) => ordered(present(column, v), |value| [u8::from(value)]),
        (T::I16, D::I16(v)) => ordered(present(column, v), i16::to_le_bytes),
        (T::I32, D::I32(v)) | (T::Date, D::Date(v)) => {
            ordered(present(column, v), i32::to_le_bytes)
        }
        (T::I64, D::I64(v))
        | (T::Time, D::Time(v))
        | (T::Timestamp, D::Timestamp(v))
        | (T::TimestampTz, D::TimestampTz(v)) => ordered(present(column, v), i64::to_le_bytes),
        (T::Decimal { .. }, D::Decimal(v)) => ordered(present(column, v), i128::to_le_bytes),
        (T::Uuid, D::Uuid(v)) => ordered(present(column, v), |value| value),
        // Every f32 is an f64, the sign of a zero included.
        (T::F32, D::F32(v)) => floats(present(column, v).map(f64::from), &mut has_nan)
            .map(|(low, high)| {
                (
                    bound(&(low as f32).to_le_bytes(), true),
                    bound(&(high as f32).to_le_bytes(), true),
                )
            })
            .unzip(),
        (T::F64, D::F64(v)) => floats(present(column, v), &mut has_nan)
            .map(|(low, high)| {
                (
                    bound(&low.to_le_bytes(), true),
                    bound(&high.to_le_bytes(), true),
                )
            })
            .unzip(),
        (T::Text, D::Text(v)) | (T::Bytes, D::Bytes(v)) => strings(column, v)?,
        (T::Numeric, D::Numeric(_))
        | (T::Json, D::Json(_))
        | (T::Interval, D::Interval(_))
        | (T::Vector { .. }, D::Vector { .. })
        | (T::HalfVector { .. }, D::HalfVector { .. })
        | (T::BitVector { .. }, D::BitVector { .. }) => (None, None),
        _ => {
            return Err(Error::InvalidArgument(
                "the column does not hold values of its type".to_owned(),
            ));
        }
    };
    Ok(ColumnStats {
        min,
        max,
        has_nan,
        nulls,
    })
}

/// The sizes of one column of a block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColumnSize {
    pub id: ColumnId,
    pub encoding: EncodingId,
    /// Bytes in the block.
    pub stored_bytes: u64,
    /// Bytes of the values before encoding.
    pub raw_bytes: u64,
    pub nulls: u32,
}

/// The numbers of a finished block, for the index and the metrics. The writer fills them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockStats {
    pub rows: u32,
    pub deletes: u32,
    /// The length of the data block alone, without its long value blocks.
    pub block_len: u32,
    /// The full lookup key of the first row.
    pub first_key: Vec<u8>,
    /// The full lookup key of the last row.
    pub last_key: Vec<u8>,
    pub min_seq: Seq,
    pub max_seq: Seq,
    pub raw_bytes: u64,
    /// Packed bytes that exist only because the last batch was padded.
    pub padding_bytes: u64,
    pub long_values: u32,
    pub columns: Vec<ColumnSize>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::Value;

    #[test]
    fn a_bound_gives_the_bytes_that_count() {
        let mut bound = Bound {
            bytes: [7; 16],
            len: 3,
            exact: true,
        };
        assert_eq!(bound.as_bytes(), [7; 3]);
        bound.len = 16;
        assert_eq!(bound.as_bytes(), [7; 16]);
        bound.len = 0;
        assert_eq!(bound.as_bytes(), []);
    }

    fn column(ty: ColumnType, values: &[Value]) -> ColumnVector {
        let mut column = ColumnVector::new(ty);
        for value in values {
            column.push(value).unwrap();
        }
        column
    }

    fn of(ty: ColumnType, values: &[Value]) -> ColumnStats {
        column_stats(ty, &column(ty, values)).unwrap()
    }

    fn bytes_of(values: &[&[u8]]) -> ColumnStats {
        let values: Vec<Value> = values.iter().map(|&v| Value::Bytes(v.into())).collect();
        of(ColumnType::Bytes, &values)
    }

    #[test]
    fn signed_values_compare_as_numbers_and_nulls_are_counted() {
        let stats = of(
            ColumnType::I32,
            &[Value::Null, Value::I32(5), Value::I32(-7), Value::Null],
        );
        assert_eq!(stats.nulls, 2);
        assert_eq!(stats.min, Some(bound(&(-7i32).to_le_bytes(), true)));
        assert_eq!(stats.max, Some(bound(&5i32.to_le_bytes(), true)));
        assert!(!stats.has_nan);
        let empty = of(ColumnType::I32, &[Value::Null]);
        assert_eq!((empty.min, empty.max, empty.nulls), (None, None, 1));
        let bools = of(ColumnType::Bool, &[Value::Bool(true), Value::Bool(false)]);
        assert_eq!(bools.min.unwrap().as_bytes(), [0]);
        assert_eq!(bools.max.unwrap().as_bytes(), [1]);
    }

    #[test]
    fn zeros_are_stored_down_and_up_and_nan_is_left_out() {
        let stats = of(
            ColumnType::F64,
            &[Value::F64(0.0), Value::F64(f64::NAN), Value::F64(-0.0)],
        );
        assert!(stats.has_nan);
        assert_eq!(stats.min.unwrap().as_bytes(), (-0.0f64).to_le_bytes());
        assert_eq!(stats.max.unwrap().as_bytes(), 0.0f64.to_le_bytes());
        let only_nan = of(ColumnType::F32, &[Value::F32(f32::NAN)]);
        assert!(only_nan.has_nan);
        assert_eq!((only_nan.min, only_nan.max), (None, None));
    }

    /// The two values of `docs/format.md` 13.5, and the two cases below them.
    #[test]
    fn a_long_min_is_cut_and_a_long_max_is_raised() {
        let stats = bytes_of(&[
            b"zebra crossing at night",
            b"a quiet morning by the harbour",
        ]);
        assert_eq!(stats.min, Some(bound(b"a quiet morning ", false)));
        assert_eq!(stats.max, Some(bound(b"zebra crossing b", false)));

        let mut value = vec![0x61];
        value.extend_from_slice(&[0xFF; 16]);
        let max = bytes_of(&[&value]).max.unwrap();
        assert_eq!((max.as_bytes(), max.exact), (&[0x62][..], false));
        assert_eq!(max.bytes[1..], [0; 15], "the bytes past its length");

        let all_ff = bytes_of(&[&[0xFF; 17]]);
        assert_eq!(all_ff.max, None);
        assert_eq!(all_ff.min, Some(bound(&[0xFF; 16], false)));
        // Sixteen are stored as they are.
        let sixteen = bytes_of(&[&[0xFF; 16]]);
        assert_eq!(sixteen.max, Some(bound(&[0xFF; 16], true)));
        // A value that starts another comes first.
        let prefix = bytes_of(&[b"ab", b"a", b""]);
        assert_eq!(prefix.min, Some(bound(b"", true)));
        assert_eq!(prefix.max, Some(bound(b"ab", true)));
    }

    #[test]
    fn some_types_have_no_min_or_max() {
        let stats = of(ColumnType::Json, &[Value::Json("1".into()), Value::Null]);
        assert_eq!(
            stats,
            ColumnStats {
                nulls: 1,
                ..ColumnStats::default()
            }
        );
    }

    #[test]
    fn another_column_than_the_type_is_refused() {
        let ints = column(ColumnType::I32, &[Value::I32(1)]);
        let refused = |result| matches!(result, Err(Error::InvalidArgument(_)));
        assert!(refused(column_stats(ColumnType::I64, &ints)));
        assert!(refused(column_stats(ColumnType::Date, &ints)));
        let mut short = ints.clone();
        short.validity = Some(base::Bitmap::filled(2, true));
        assert!(refused(column_stats(ColumnType::I32, &short)));
    }
}
