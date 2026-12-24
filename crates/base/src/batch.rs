//! Batches of columns (contracts B1).

use crate::bitmap::Bitmap;
use crate::error::{Error, Result};
use crate::types::{ColumnType, Value};

/// The rows of a batch that count, ascending, each below [`Batch::rows`].
pub type Selection = Vec<u16>;

/// At most [`crate::ids::BATCH_ROWS`] rows as columns.
#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    pub rows: usize,
    pub columns: Vec<ColumnVector>,
    /// `None` means every row.
    pub selection: Option<Selection>,
}

/// Values of variable length: value `i` is `bytes[offsets[i]..offsets[i + 1]]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarBytes {
    /// One entry more than there are values, starting with 0.
    pub offsets: Vec<u32>,
    pub bytes: Vec<u8>,
}

impl VarBytes {
    pub fn new() -> VarBytes {
        VarBytes {
            offsets: vec![0],
            bytes: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.offsets.len().saturating_sub(1)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `None` past the end, or when the offsets do not fit the bytes.
    pub fn get(&self, index: usize) -> Option<&[u8]> {
        let start = *self.offsets.get(index)?;
        let end = *self.offsets.get(index.checked_add(1)?)?;
        self.bytes.get(start as usize..end as usize)
    }

    /// Refuses, with `InvalidArgument`, what would pass the 4 GB that `u32` offsets reach.
    pub fn push(&mut self, value: &[u8]) -> Result<()> {
        let end = end_offset(self.offsets.last().copied().unwrap_or(0), value.len())?;
        if self.offsets.is_empty() {
            self.offsets.push(0);
        }
        self.bytes.extend_from_slice(value);
        self.offsets.push(end);
        Ok(())
    }

    pub fn clear(&mut self) {
        self.offsets.clear();
        self.offsets.push(0);
        self.bytes.clear();
    }

    pub fn heap_bytes(&self) -> usize {
        self.offsets.capacity() * size_of::<u32>() + self.bytes.capacity()
    }
}

impl Default for VarBytes {
    fn default() -> VarBytes {
        VarBytes::new()
    }
}

/// The offset after `add` more bytes.
fn end_offset(start: u32, add: usize) -> Result<u32> {
    u32::try_from(add)
        .ok()
        .and_then(|add| start.checked_add(add))
        .ok_or_else(|| Error::InvalidArgument("a column holds at most 4 GB of bytes".into()))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Interval {
    pub months: i32,
    pub days: i32,
    pub micros: i64,
}

/// The values of one column. A null row holds zero or an empty value.
#[derive(Clone, Debug, PartialEq)]
pub enum ColumnData {
    Bool(Vec<bool>),
    I16(Vec<i16>),
    I32(Vec<i32>),
    I64(Vec<i64>),
    F32(Vec<f32>),
    F64(Vec<f64>),
    Decimal(Vec<i128>),
    Numeric(VarBytes),
    Date(Vec<i32>),
    Time(Vec<i64>),
    Timestamp(Vec<i64>),
    TimestampTz(Vec<i64>),
    Interval(Vec<Interval>),
    Uuid(Vec<[u8; 16]>),
    Text(VarBytes),
    Bytes(VarBytes),
    Json(VarBytes),
    /// `dims` numbers per row, row after row.
    Vector {
        dims: u16,
        values: Vec<f32>,
    },
    HalfVector {
        dims: u16,
        values: Vec<u16>,
    },
    /// `bits.div_ceil(8)` bytes per row, row after row.
    BitVector {
        bits: u32,
        bytes: Vec<u8>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColumnVector {
    pub data: ColumnData,
    /// `None` means every row is present.
    pub validity: Option<Bitmap>,
}

impl ColumnVector {
    pub fn new(ty: ColumnType) -> ColumnVector {
        let data = match ty {
            ColumnType::Bool => ColumnData::Bool(Vec::new()),
            ColumnType::I16 => ColumnData::I16(Vec::new()),
            ColumnType::I32 => ColumnData::I32(Vec::new()),
            ColumnType::I64 => ColumnData::I64(Vec::new()),
            ColumnType::F32 => ColumnData::F32(Vec::new()),
            ColumnType::F64 => ColumnData::F64(Vec::new()),
            ColumnType::Decimal { .. } => ColumnData::Decimal(Vec::new()),
            ColumnType::Numeric => ColumnData::Numeric(VarBytes::new()),
            ColumnType::Date => ColumnData::Date(Vec::new()),
            ColumnType::Time => ColumnData::Time(Vec::new()),
            ColumnType::Timestamp => ColumnData::Timestamp(Vec::new()),
            ColumnType::TimestampTz => ColumnData::TimestampTz(Vec::new()),
            ColumnType::Interval => ColumnData::Interval(Vec::new()),
            ColumnType::Uuid => ColumnData::Uuid(Vec::new()),
            ColumnType::Text => ColumnData::Text(VarBytes::new()),
            ColumnType::Bytes => ColumnData::Bytes(VarBytes::new()),
            ColumnType::Json => ColumnData::Json(VarBytes::new()),
            ColumnType::Vector { dims } => ColumnData::Vector {
                dims,
                values: Vec::new(),
            },
            ColumnType::HalfVector { dims } => ColumnData::HalfVector {
                dims,
                values: Vec::new(),
            },
            ColumnType::BitVector { bits } => ColumnData::BitVector {
                bits,
                bytes: Vec::new(),
            },
        };
        ColumnVector {
            data,
            validity: None,
        }
    }

    /// Adds a row. A value of another type or size, or one past the reach of `u32` offsets, is
    /// `InvalidArgument` and leaves the column as it was. The precision of a decimal is checked
    /// by [`ColumnType::accepts`], not here.
    pub fn push(&mut self, value: &Value) -> Result<()> {
        let len = self.len();
        if *value == Value::Null {
            self.data.push_null()?;
            self.validity
                .get_or_insert_with(|| Bitmap::filled(len, true))
                .push(false);
        } else {
            self.data.push_value(value)?;
            if let Some(validity) = &mut self.validity {
                validity.push(true);
            }
        }
        Ok(())
    }

    /// The value of a row. A row past the end is `InvalidArgument`.
    pub fn get(&self, row: usize) -> Result<Value> {
        let len = self.len();
        if row >= len {
            return Err(Error::InvalidArgument(format!(
                "row {row} is past the {len} rows"
            )));
        }
        if self.is_null(row) {
            return Ok(Value::Null);
        }
        self.data.value(row)
    }

    /// False for a row past the end.
    pub fn is_null(&self, row: usize) -> bool {
        self.validity
            .as_ref()
            .is_some_and(|v| row < v.len() && !v.get(row))
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&mut self) {
        self.data.clear();
        self.validity = None;
    }

    /// The bytes the column holds on the heap, for the memory budget.
    pub fn heap_bytes(&self) -> usize {
        self.data.heap_bytes() + self.validity.as_ref().map_or(0, Bitmap::heap_bytes)
    }
}

fn wrong_value() -> Error {
    Error::InvalidArgument("the value does not fit the column's type".into())
}

fn no_elements() -> Error {
    Error::InvalidArgument("a vector column needs at least one element".into())
}

fn inconsistent() -> Error {
    Error::InvalidArgument("the column's offsets or lengths do not fit its values".into())
}

/// Row `row` of values that take `width` entries each.
fn fixed_row<T>(values: &[T], width: usize, row: usize) -> Option<&[T]> {
    let start = row.checked_mul(width)?;
    values.get(start..start.checked_add(width)?)
}

fn text(column: &VarBytes, row: usize) -> Result<Box<str>> {
    let bytes = column.get(row).ok_or_else(inconsistent)?;
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Error::InvalidArgument("the column holds bytes that are not UTF-8".into()))?;
    Ok(text.into())
}

impl ColumnData {
    fn len(&self) -> usize {
        match self {
            ColumnData::Bool(v) => v.len(),
            ColumnData::I16(v) => v.len(),
            ColumnData::I32(v) | ColumnData::Date(v) => v.len(),
            ColumnData::I64(v)
            | ColumnData::Time(v)
            | ColumnData::Timestamp(v)
            | ColumnData::TimestampTz(v) => v.len(),
            ColumnData::F32(v) => v.len(),
            ColumnData::F64(v) => v.len(),
            ColumnData::Decimal(v) => v.len(),
            ColumnData::Interval(v) => v.len(),
            ColumnData::Uuid(v) => v.len(),
            ColumnData::Numeric(v)
            | ColumnData::Text(v)
            | ColumnData::Bytes(v)
            | ColumnData::Json(v) => v.len(),
            ColumnData::Vector { dims, values } => {
                values.len().checked_div(usize::from(*dims)).unwrap_or(0)
            }
            ColumnData::HalfVector { dims, values } => {
                values.len().checked_div(usize::from(*dims)).unwrap_or(0)
            }
            ColumnData::BitVector { bits, bytes } => bytes
                .len()
                .checked_div(bits.div_ceil(8) as usize)
                .unwrap_or(0),
        }
    }

    fn push_null(&mut self) -> Result<()> {
        match self {
            ColumnData::Bool(v) => v.push(false),
            ColumnData::I16(v) => v.push(0),
            ColumnData::I32(v) | ColumnData::Date(v) => v.push(0),
            ColumnData::I64(v)
            | ColumnData::Time(v)
            | ColumnData::Timestamp(v)
            | ColumnData::TimestampTz(v) => v.push(0),
            ColumnData::F32(v) => v.push(0.0),
            ColumnData::F64(v) => v.push(0.0),
            ColumnData::Decimal(v) => v.push(0),
            ColumnData::Interval(v) => v.push(Interval::default()),
            ColumnData::Uuid(v) => v.push([0; 16]),
            ColumnData::Numeric(v)
            | ColumnData::Text(v)
            | ColumnData::Bytes(v)
            | ColumnData::Json(v) => v.push(&[])?,
            ColumnData::Vector { dims: 0, .. }
            | ColumnData::HalfVector { dims: 0, .. }
            | ColumnData::BitVector { bits: 0, .. } => return Err(no_elements()),
            ColumnData::Vector { dims, values } => {
                values.resize(values.len() + usize::from(*dims), 0.0);
            }
            ColumnData::HalfVector { dims, values } => {
                values.resize(values.len() + usize::from(*dims), 0);
            }
            ColumnData::BitVector { bits, bytes } => {
                bytes.resize(bytes.len() + bits.div_ceil(8) as usize, 0);
            }
        }
        Ok(())
    }

    fn push_value(&mut self, value: &Value) -> Result<()> {
        match (self, value) {
            (ColumnData::Bool(v), Value::Bool(x)) => v.push(*x),
            (ColumnData::I16(v), Value::I16(x)) => v.push(*x),
            (ColumnData::I32(v), Value::I32(x)) | (ColumnData::Date(v), Value::Date(x)) => {
                v.push(*x);
            }
            (ColumnData::I64(v), Value::I64(x))
            | (ColumnData::Time(v), Value::Time(x))
            | (ColumnData::Timestamp(v), Value::Timestamp(x))
            | (ColumnData::TimestampTz(v), Value::TimestampTz(x)) => v.push(*x),
            (ColumnData::F32(v), Value::F32(x)) => v.push(*x),
            (ColumnData::F64(v), Value::F64(x)) => v.push(*x),
            (ColumnData::Decimal(v), Value::Decimal(x)) => v.push(*x),
            (
                ColumnData::Interval(v),
                &Value::Interval {
                    months,
                    days,
                    micros,
                },
            ) => v.push(Interval {
                months,
                days,
                micros,
            }),
            (ColumnData::Uuid(v), Value::Uuid(x)) => v.push(*x),
            (ColumnData::Numeric(v), Value::Numeric(x))
            | (ColumnData::Bytes(v), Value::Bytes(x)) => v.push(x)?,
            (ColumnData::Text(v), Value::Text(x)) | (ColumnData::Json(v), Value::Json(x)) => {
                v.push(x.as_bytes())?;
            }
            (ColumnData::Vector { dims, values }, Value::Vector(x))
                if *dims > 0 && x.len() == usize::from(*dims) =>
            {
                values.extend_from_slice(x);
            }
            (ColumnData::HalfVector { dims, values }, Value::HalfVector(x))
                if *dims > 0 && x.len() == usize::from(*dims) =>
            {
                values.extend_from_slice(x);
            }
            (ColumnData::BitVector { bits, bytes }, Value::BitVector(x))
                if *bits > 0 && x.len() == bits.div_ceil(8) as usize =>
            {
                bytes.extend_from_slice(x);
            }
            _ => return Err(wrong_value()),
        }
        Ok(())
    }

    /// The value of a present row. The caller has checked that the row exists.
    fn value(&self, row: usize) -> Result<Value> {
        let value = match self {
            ColumnData::Bool(v) => v.get(row).copied().map(Value::Bool),
            ColumnData::I16(v) => v.get(row).copied().map(Value::I16),
            ColumnData::I32(v) => v.get(row).copied().map(Value::I32),
            ColumnData::I64(v) => v.get(row).copied().map(Value::I64),
            ColumnData::F32(v) => v.get(row).copied().map(Value::F32),
            ColumnData::F64(v) => v.get(row).copied().map(Value::F64),
            ColumnData::Decimal(v) => v.get(row).copied().map(Value::Decimal),
            ColumnData::Date(v) => v.get(row).copied().map(Value::Date),
            ColumnData::Time(v) => v.get(row).copied().map(Value::Time),
            ColumnData::Timestamp(v) => v.get(row).copied().map(Value::Timestamp),
            ColumnData::TimestampTz(v) => v.get(row).copied().map(Value::TimestampTz),
            ColumnData::Interval(v) => v.get(row).map(|i| Value::Interval {
                months: i.months,
                days: i.days,
                micros: i.micros,
            }),
            ColumnData::Uuid(v) => v.get(row).copied().map(Value::Uuid),
            ColumnData::Numeric(v) => v.get(row).map(|b| Value::Numeric(b.into())),
            ColumnData::Bytes(v) => v.get(row).map(|b| Value::Bytes(b.into())),
            ColumnData::Text(v) => Some(Value::Text(text(v, row)?)),
            ColumnData::Json(v) => Some(Value::Json(text(v, row)?)),
            ColumnData::Vector { dims, values } => {
                fixed_row(values, usize::from(*dims), row).map(|v| Value::Vector(v.into()))
            }
            ColumnData::HalfVector { dims, values } => {
                fixed_row(values, usize::from(*dims), row).map(|v| Value::HalfVector(v.into()))
            }
            ColumnData::BitVector { bits, bytes } => {
                fixed_row(bytes, bits.div_ceil(8) as usize, row).map(|v| Value::BitVector(v.into()))
            }
        };
        value.ok_or_else(inconsistent)
    }

    fn clear(&mut self) {
        match self {
            ColumnData::Bool(v) => v.clear(),
            ColumnData::I16(v) => v.clear(),
            ColumnData::I32(v) | ColumnData::Date(v) => v.clear(),
            ColumnData::I64(v)
            | ColumnData::Time(v)
            | ColumnData::Timestamp(v)
            | ColumnData::TimestampTz(v) => v.clear(),
            ColumnData::F32(v) => v.clear(),
            ColumnData::F64(v) => v.clear(),
            ColumnData::Decimal(v) => v.clear(),
            ColumnData::Interval(v) => v.clear(),
            ColumnData::Uuid(v) => v.clear(),
            ColumnData::Numeric(v)
            | ColumnData::Text(v)
            | ColumnData::Bytes(v)
            | ColumnData::Json(v) => v.clear(),
            ColumnData::Vector { values, .. } => values.clear(),
            ColumnData::HalfVector { values, .. } => values.clear(),
            ColumnData::BitVector { bytes, .. } => bytes.clear(),
        }
    }

    fn heap_bytes(&self) -> usize {
        fn of<T>(v: &Vec<T>) -> usize {
            v.capacity() * size_of::<T>()
        }
        match self {
            ColumnData::Bool(v) => of(v),
            ColumnData::I16(v) => of(v),
            ColumnData::I32(v) | ColumnData::Date(v) => of(v),
            ColumnData::I64(v)
            | ColumnData::Time(v)
            | ColumnData::Timestamp(v)
            | ColumnData::TimestampTz(v) => of(v),
            ColumnData::F32(v) => of(v),
            ColumnData::F64(v) => of(v),
            ColumnData::Decimal(v) => of(v),
            ColumnData::Interval(v) => of(v),
            ColumnData::Uuid(v) => of(v),
            ColumnData::Numeric(v)
            | ColumnData::Text(v)
            | ColumnData::Bytes(v)
            | ColumnData::Json(v) => v.heap_bytes(),
            ColumnData::Vector { values, .. } => of(values),
            ColumnData::HalfVector { values, .. } => of(values),
            ColumnData::BitVector { bytes, .. } => of(bytes),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every type with a few values, among them NaN payloads, -0 and the integer edges.
    fn samples() -> Vec<(ColumnType, Vec<Value>)> {
        let f32_nan = f32::from_bits(0x7FC0_1234);
        let f32_negative_nan = f32::from_bits(0xFF80_0001);
        let f64_nan = f64::from_bits(0x7FF8_0000_0000_BEEF);
        let text = |s: &str| Value::Text(s.into());
        let bytes = |b: &[u8]| Value::Bytes(b.into());
        vec![
            (
                ColumnType::Bool,
                vec![Value::Bool(true), Value::Bool(false)],
            ),
            (
                ColumnType::I16,
                vec![Value::I16(i16::MIN), Value::I16(i16::MAX)],
            ),
            (ColumnType::I32, vec![Value::I32(i32::MIN), Value::I32(-1)]),
            (
                ColumnType::I64,
                vec![Value::I64(i64::MIN), Value::I64(i64::MAX)],
            ),
            (
                ColumnType::F32,
                vec![
                    Value::F32(-0.0),
                    Value::F32(f32_nan),
                    Value::F32(f32_negative_nan),
                    Value::F32(f32::NEG_INFINITY),
                ],
            ),
            (
                ColumnType::F64,
                vec![Value::F64(-0.0), Value::F64(f64_nan), Value::F64(1.5)],
            ),
            (
                ColumnType::Decimal {
                    precision: 38,
                    scale: 2,
                },
                vec![Value::Decimal(-1), Value::Decimal(10i128.pow(37))],
            ),
            (
                ColumnType::Numeric,
                vec![
                    Value::Numeric(Box::new([0x30, 0, 0])),
                    Value::Numeric([].into()),
                ],
            ),
            (
                ColumnType::Date,
                vec![Value::Date(i32::MIN), Value::Date(0)],
            ),
            (ColumnType::Time, vec![Value::Time(86_399_999_999)]),
            (ColumnType::Timestamp, vec![Value::Timestamp(i64::MAX)]),
            (ColumnType::TimestampTz, vec![Value::TimestampTz(-1)]),
            (
                ColumnType::Interval,
                vec![Value::Interval {
                    months: 1,
                    days: -2,
                    micros: 3,
                }],
            ),
            (ColumnType::Uuid, vec![Value::Uuid([0xAB; 16])]),
            (ColumnType::Text, vec![text(""), text("a\0b"), text("𝄞")]),
            (ColumnType::Bytes, vec![bytes(&[]), bytes(&[0, 255])]),
            (ColumnType::Json, vec![Value::Json("{\"a\":1}".into())]),
            (
                ColumnType::Vector { dims: 3 },
                vec![Value::Vector(Box::new([-0.0, f32_nan, 1.0]))],
            ),
            (
                ColumnType::HalfVector { dims: 2 },
                vec![Value::HalfVector(Box::new([0x7E01, 0x8000]))],
            ),
            (
                ColumnType::BitVector { bits: 9 },
                vec![Value::BitVector(Box::new([0xFF, 0x80]))],
            ),
        ]
    }

    #[track_caller]
    fn assert_rows(column: &ColumnVector, expected: &[Value]) {
        assert_eq!(column.len(), expected.len());
        for (row, value) in expected.iter().enumerate() {
            let got = column.get(row).unwrap();
            assert!(got.same_bits(value), "row {row}: {got:?} != {value:?}");
            assert_eq!(column.is_null(row), *value == Value::Null, "row {row}");
        }
    }

    #[test]
    fn push_then_get_returns_the_same_bits() {
        for (ty, values) in samples() {
            // Present rows only, then with a null before, between and after them.
            let mut column = ColumnVector::new(ty);
            let mut expected = Vec::new();
            for value in &values {
                assert!(ty.accepts(value), "{ty:?} {value:?}");
                column.push(value).unwrap();
                expected.push(value.clone());
            }
            assert_eq!(column.validity, None, "{ty:?}");
            assert_rows(&column, &expected);

            let mut column = ColumnVector::new(ty);
            let mut expected = vec![Value::Null];
            column.push(&Value::Null).unwrap();
            for value in &values {
                column.push(value).unwrap();
                column.push(&Value::Null).unwrap();
                expected.push(value.clone());
                expected.push(Value::Null);
            }
            assert_rows(&column, &expected);
            assert!(column.get(expected.len()).is_err(), "{ty:?}");
            assert!(!column.is_null(expected.len()), "{ty:?}");
            assert!(column.heap_bytes() > 0, "{ty:?}");

            column.clear();
            assert!(column.is_empty());
            assert_eq!(column, ColumnVector::new(ty), "{ty:?}");
        }
    }

    #[test]
    fn a_null_after_present_rows_keeps_them_present() {
        let mut column = ColumnVector::new(ColumnType::I32);
        for i in 0..70 {
            column.push(&Value::I32(i)).unwrap();
        }
        column.push(&Value::Null).unwrap();
        assert_eq!(column.get(69), Ok(Value::I32(69)));
        assert_eq!(column.get(70), Ok(Value::Null));
        assert_eq!(column.validity.as_ref().unwrap().count_present(), 70);
    }

    #[test]
    fn a_null_row_holds_zero_or_nothing() {
        let mut column = ColumnVector::new(ColumnType::I64);
        column.push(&Value::Null).unwrap();
        assert_eq!(column.data, ColumnData::I64(vec![0]));
        let mut column = ColumnVector::new(ColumnType::Text);
        column.push(&Value::Null).unwrap();
        assert_eq!(
            column.data,
            ColumnData::Text(VarBytes {
                offsets: vec![0, 0],
                bytes: vec![]
            })
        );
        let mut column = ColumnVector::new(ColumnType::Vector { dims: 2 });
        column.push(&Value::Null).unwrap();
        assert_eq!(
            column.data,
            ColumnData::Vector {
                dims: 2,
                values: vec![0.0, 0.0]
            }
        );
    }

    #[test]
    fn push_refuses_a_wrong_value_and_changes_nothing() {
        for (ty, values) in samples() {
            let mut column = ColumnVector::new(ty);
            column.push(&values[0]).unwrap();
            let before = column.clone();
            for (other, wrong) in samples() {
                // Decimal precision is not the column's business, so other decimals fit.
                if other == ty {
                    continue;
                }
                let result = column.push(&wrong[0]);
                assert!(
                    matches!(result, Err(Error::InvalidArgument(_))),
                    "{ty:?} took {:?}",
                    wrong[0]
                );
                assert_eq!(column.len(), before.len());
                assert_eq!(column.validity, before.validity);
            }
        }
    }

    #[test]
    fn vectors_of_a_wrong_size_are_refused() {
        let mut column = ColumnVector::new(ColumnType::Vector { dims: 2 });
        assert!(column.push(&Value::Vector(Box::new([1.0]))).is_err());
        let mut column = ColumnVector::new(ColumnType::Vector { dims: 0 });
        assert!(column.push(&Value::Vector(Box::new([]))).is_err());
        assert!(column.push(&Value::Null).is_err());
        assert_eq!(column.len(), 0);
    }

    #[test]
    fn offsets_stop_at_u32() {
        assert_eq!(end_offset(u32::MAX - 1, 1), Ok(u32::MAX));
        assert!(end_offset(u32::MAX, 1).is_err());
        assert!(end_offset(0, usize::MAX).is_err());
        let mut full = VarBytes {
            offsets: vec![0, u32::MAX],
            bytes: vec![],
        };
        assert!(full.push(b"x").is_err());
        assert_eq!(full.offsets, vec![0, u32::MAX]);
        assert!(full.bytes.is_empty());
    }

    #[test]
    fn broken_offsets_are_an_error_not_a_panic() {
        let column = ColumnVector {
            data: ColumnData::Bytes(VarBytes {
                offsets: vec![0, 9],
                bytes: vec![1],
            }),
            validity: None,
        };
        assert!(column.get(0).is_err());
        let column = ColumnVector {
            data: ColumnData::Text(VarBytes {
                offsets: vec![0, 1],
                bytes: vec![0xFF],
            }),
            validity: None,
        };
        assert!(column.get(0).is_err());
    }
}
