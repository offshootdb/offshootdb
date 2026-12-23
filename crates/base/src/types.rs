//! Column types, values and table schemas (contracts B1).
//!
//! Dates count days and timestamps microseconds from 2000-01-01. The integer minimum and maximum
//! mean minus and plus infinity, as in PostgreSQL.

use crate::error::{Error, Result};
use crate::ids::{ColumnId, TableId};
use std::collections::BTreeSet;

pub const DATE_MINUS_INFINITY: i32 = i32::MIN;
pub const DATE_INFINITY: i32 = i32::MAX;
pub const TIMESTAMP_MINUS_INFINITY: i64 = i64::MIN;
pub const TIMESTAMP_INFINITY: i64 = i64::MAX;

/// The longest key in bytes: PostgreSQL's btree limit.
pub const MAX_KEY_BYTES: usize = 2_704;
/// The most columns a table has.
pub const MAX_COLUMNS: usize = 1_600;
/// The most digits of a [`ColumnType::Decimal`].
pub const MAX_DECIMAL_PRECISION: u8 = 38;
pub const MIN_BLOCK_BYTES: u32 = 4_096;
pub const MAX_BLOCK_BYTES: u32 = 1 << 20;
pub const DEFAULT_BLOCK_BYTES: u32 = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColumnType {
    Bool,
    I16,
    I32,
    I64,
    F32,
    F64,
    /// An `i128` scaled by `10^scale`, with at most `precision` digits (up to 38).
    Decimal {
        precision: u8,
        scale: u8,
    },
    /// Any precision, bytes as in `numeric.rs`.
    Numeric,
    Date,
    /// Microseconds since midnight.
    Time,
    Timestamp,
    TimestampTz,
    Interval,
    Uuid,
    Text,
    Bytes,
    Json,
    Vector {
        dims: u16,
    },
    /// Each element is the bits of a 16-bit float.
    HalfVector {
        dims: u16,
    },
    /// `bits` bits in `bits.div_ceil(8)` bytes.
    BitVector {
        bits: u32,
    },
}

impl ColumnType {
    /// Whether `value` is a value of this type. Null fits every type: whether a column allows it
    /// is [`ColumnDef::nullable`]. A decimal must fit the precision and a vector the size.
    pub fn accepts(&self, value: &Value) -> bool {
        match (*self, value) {
            (_, Value::Null)
            | (ColumnType::Bool, Value::Bool(_))
            | (ColumnType::I16, Value::I16(_))
            | (ColumnType::I32, Value::I32(_))
            | (ColumnType::I64, Value::I64(_))
            | (ColumnType::F32, Value::F32(_))
            | (ColumnType::F64, Value::F64(_))
            | (ColumnType::Numeric, Value::Numeric(_))
            | (ColumnType::Date, Value::Date(_))
            | (ColumnType::Time, Value::Time(_))
            | (ColumnType::Timestamp, Value::Timestamp(_))
            | (ColumnType::TimestampTz, Value::TimestampTz(_))
            | (ColumnType::Interval, Value::Interval { .. })
            | (ColumnType::Uuid, Value::Uuid(_))
            | (ColumnType::Text, Value::Text(_))
            | (ColumnType::Bytes, Value::Bytes(_))
            | (ColumnType::Json, Value::Json(_)) => true,
            (ColumnType::Decimal { precision, .. }, Value::Decimal(v)) => 10u128
                .checked_pow(u32::from(precision))
                .is_some_and(|limit| v.unsigned_abs() < limit),
            (ColumnType::Vector { dims }, Value::Vector(v)) => v.len() == usize::from(dims),
            (ColumnType::HalfVector { dims }, Value::HalfVector(v)) => v.len() == usize::from(dims),
            (ColumnType::BitVector { bits }, Value::BitVector(v)) => {
                v.len() == bits.div_ceil(8) as usize
            }
            _ => false,
        }
    }

    /// Whether a column of this type can be part of a key. JSON and the vector types cannot.
    pub fn can_be_key(&self) -> bool {
        !matches!(
            self,
            ColumnType::Json
                | ColumnType::Vector { .. }
                | ColumnType::HalfVector { .. }
                | ColumnType::BitVector { .. }
        )
    }
}

/// One value. `PartialEq` follows the float rules of the machine (NaN is not equal to itself, -0
/// equals 0); [`Value::same_bits`] compares what is stored.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    I16(i16),
    I32(i32),
    I64(i64),
    F32(f32),
    F64(f64),
    Decimal(i128),
    Numeric(Box<[u8]>),
    Date(i32),
    Time(i64),
    Timestamp(i64),
    TimestampTz(i64),
    Interval { months: i32, days: i32, micros: i64 },
    Uuid([u8; 16]),
    Text(Box<str>),
    Bytes(Box<[u8]>),
    Json(Box<str>),
    Vector(Box<[f32]>),
    HalfVector(Box<[u16]>),
    BitVector(Box<[u8]>),
}

impl Value {
    /// Whether two values are the same bit for bit: NaN payloads and -0 count.
    pub fn same_bits(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::F32(a), Value::F32(b)) => a.to_bits() == b.to_bits(),
            (Value::F64(a), Value::F64(b)) => a.to_bits() == b.to_bits(),
            (Value::Vector(a), Value::Vector(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits())
            }
            (a, b) => a == b,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColumnDef {
    /// Never used again, even after the column is dropped.
    pub id: ColumnId,
    pub ty: ColumnType,
    pub nullable: bool,
    /// What a row written before this column existed shows. Fixed when the column is first
    /// registered.
    pub missing: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableSchema {
    pub table: TableId,
    pub version: u32,
    pub columns: Vec<ColumnDef>,
    pub key: Vec<ColumnId>,
    /// The direction of each key column. Empty means all ascending.
    pub key_desc: Vec<bool>,
    pub domain_column: Option<ColumnId>,
    /// The target size of a block on disk, [`DEFAULT_BLOCK_BYTES`] unless chosen otherwise.
    pub block_bytes: u32,
}

impl TableSchema {
    /// Refuses a schema that nothing could store. Errors name column ids, never values.
    pub fn validate(&self) -> Result<()> {
        let count = self.columns.len();
        if count > MAX_COLUMNS {
            return invalid(format!(
                "a table has at most {MAX_COLUMNS} columns, got {count}"
            ));
        }
        if !(MIN_BLOCK_BYTES..=MAX_BLOCK_BYTES).contains(&self.block_bytes) {
            return invalid(format!(
                "block_bytes must be {MIN_BLOCK_BYTES} to {MAX_BLOCK_BYTES}, got {}",
                self.block_bytes
            ));
        }
        let mut seen = BTreeSet::new();
        for column in &self.columns {
            if !seen.insert(column.id) {
                return invalid(format!("column id {} appears twice", column.id.0));
            }
            column.validate()?;
        }
        self.validate_key()?;
        if let Some(domain) = self.domain_column {
            if !seen.contains(&domain) {
                return invalid(format!("unknown domain column id {}", domain.0));
            }
            let descending = self
                .key
                .iter()
                .zip(&self.key_desc)
                .any(|(id, desc)| *id == domain && *desc);
            if descending {
                return invalid("the domain column cannot be descending".into());
            }
        }
        Ok(())
    }

    fn validate_key(&self) -> Result<()> {
        if self.key.is_empty() {
            return invalid("a table needs a key".into());
        }
        if !self.key_desc.is_empty() && self.key_desc.len() != self.key.len() {
            return invalid(format!(
                "key_desc has {} entries for {} key columns",
                self.key_desc.len(),
                self.key.len()
            ));
        }
        let mut seen = BTreeSet::new();
        for id in &self.key {
            if !seen.insert(*id) {
                return invalid(format!("column id {} is in the key twice", id.0));
            }
            let Some(column) = self.columns.iter().find(|c| c.id == *id) else {
                return invalid(format!("unknown key column id {}", id.0));
            };
            if !column.ty.can_be_key() {
                return invalid(format!(
                    "column id {} has a type that cannot be a key",
                    id.0
                ));
            }
        }
        Ok(())
    }
}

impl ColumnDef {
    fn validate(&self) -> Result<()> {
        let id = self.id.0;
        match self.ty {
            ColumnType::Decimal { precision, scale } => {
                if !(1..=MAX_DECIMAL_PRECISION).contains(&precision) {
                    return invalid(format!("column id {id}: precision must be 1 to 38"));
                }
                if scale > precision {
                    return invalid(format!("column id {id}: scale is over the precision"));
                }
            }
            ColumnType::Vector { dims: 0 }
            | ColumnType::HalfVector { dims: 0 }
            | ColumnType::BitVector { bits: 0 } => {
                return invalid(format!(
                    "column id {id}: a vector needs at least one element"
                ));
            }
            _ => {}
        }
        if let Some(missing) = &self.missing {
            if !self.ty.accepts(missing) {
                return invalid(format!(
                    "column id {id}: the missing value has another type"
                ));
            }
            if *missing == Value::Null && !self.nullable {
                return invalid(format!("column id {id}: the missing value cannot be null"));
            }
        }
        Ok(())
    }
}

fn invalid<T>(message: String) -> Result<T> {
    Err(Error::InvalidArgument(message))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(id: u32, ty: ColumnType) -> ColumnDef {
        ColumnDef {
            id: ColumnId(id),
            ty,
            nullable: true,
            missing: None,
        }
    }

    fn schema() -> TableSchema {
        TableSchema {
            table: TableId(1_000),
            version: 1,
            columns: vec![column(1, ColumnType::I64), column(2, ColumnType::Text)],
            key: vec![ColumnId(1)],
            key_desc: vec![],
            domain_column: None,
            block_bytes: DEFAULT_BLOCK_BYTES,
        }
    }

    #[track_caller]
    fn refused(change: impl FnOnce(&mut TableSchema)) {
        let mut broken = schema();
        change(&mut broken);
        let result = broken.validate();
        assert!(
            matches!(result, Err(Error::InvalidArgument(_))),
            "accepted: {broken:?}"
        );
    }

    #[track_caller]
    fn accepted(change: impl FnOnce(&mut TableSchema)) {
        let mut good = schema();
        change(&mut good);
        assert_eq!(good.validate(), Ok(()), "{good:?}");
    }

    fn many_columns(count: u32) -> Vec<ColumnDef> {
        (1..=count).map(|id| column(id, ColumnType::I32)).collect()
    }

    #[test]
    fn validate_accepts_good_schemas() {
        accepted(|_| {});
        accepted(|s| s.key_desc = vec![true]);
        accepted(|s| s.key = vec![ColumnId(2), ColumnId(1)]);
        accepted(|s| s.domain_column = Some(ColumnId(1)));
        accepted(|s| {
            s.key = vec![ColumnId(1), ColumnId(2)];
            s.key_desc = vec![false, true];
            s.domain_column = Some(ColumnId(1));
        });
        accepted(|s| s.columns = many_columns(1_600));
        accepted(|s| s.block_bytes = 4_096);
        accepted(|s| s.block_bytes = 1 << 20);
        for (precision, scale) in [(1, 0), (1, 1), (38, 38)] {
            accepted(|s| s.columns[1].ty = ColumnType::Decimal { precision, scale });
        }
        accepted(|s| s.columns[1].missing = Some(Value::Text("a".into())));
        accepted(|s| s.columns[1].missing = Some(Value::Null));
        accepted(|s| {
            s.columns[1].nullable = false;
            s.columns[1].missing = Some(Value::Text("".into()));
        });
    }

    #[test]
    fn validate_refuses_a_bad_key() {
        refused(|s| s.key = vec![]);
        refused(|s| s.key = vec![ColumnId(9)]);
        refused(|s| s.key = vec![ColumnId(1), ColumnId(1)]);
        refused(|s| s.key_desc = vec![false, false]);
        for ty in [
            ColumnType::Json,
            ColumnType::Vector { dims: 3 },
            ColumnType::HalfVector { dims: 3 },
            ColumnType::BitVector { bits: 3 },
        ] {
            refused(|s| s.columns[0].ty = ty);
        }
    }

    #[test]
    fn validate_refuses_a_bad_domain_column() {
        refused(|s| s.domain_column = Some(ColumnId(9)));
        refused(|s| {
            s.domain_column = Some(ColumnId(1));
            s.key_desc = vec![true];
        });
    }

    #[test]
    fn validate_refuses_bad_columns() {
        refused(|s| s.columns[1].id = ColumnId(1));
        refused(|s| s.columns = many_columns(1_601));
        for (precision, scale) in [(0, 0), (39, 0), (5, 6)] {
            refused(|s| s.columns[1].ty = ColumnType::Decimal { precision, scale });
        }
        refused(|s| s.columns[1].ty = ColumnType::Vector { dims: 0 });
        refused(|s| s.columns[1].ty = ColumnType::HalfVector { dims: 0 });
        refused(|s| s.columns[1].ty = ColumnType::BitVector { bits: 0 });
    }

    #[test]
    fn validate_refuses_a_bad_block_size() {
        refused(|s| s.block_bytes = 0);
        refused(|s| s.block_bytes = 4_095);
        refused(|s| s.block_bytes = (1 << 20) + 1);
    }

    #[test]
    fn validate_refuses_a_bad_missing_value() {
        refused(|s| s.columns[1].missing = Some(Value::I64(1)));
        refused(|s| {
            s.columns[1].nullable = false;
            s.columns[1].missing = Some(Value::Null);
        });
        refused(|s| {
            s.columns[1].ty = ColumnType::Decimal {
                precision: 2,
                scale: 0,
            };
            s.columns[1].missing = Some(Value::Decimal(100));
        });
    }

    #[test]
    fn accepts_checks_type_and_size() {
        assert!(ColumnType::I16.accepts(&Value::I16(1)));
        assert!(!ColumnType::I16.accepts(&Value::I32(1)));
        assert!(ColumnType::I16.accepts(&Value::Null));
        assert!(!ColumnType::Timestamp.accepts(&Value::TimestampTz(1)));
        let decimal = ColumnType::Decimal {
            precision: 3,
            scale: 1,
        };
        assert!(decimal.accepts(&Value::Decimal(999)));
        assert!(decimal.accepts(&Value::Decimal(-999)));
        assert!(!decimal.accepts(&Value::Decimal(1_000)));
        assert!(!decimal.accepts(&Value::Decimal(i128::MIN)));
        let vector = ColumnType::Vector { dims: 2 };
        assert!(vector.accepts(&Value::Vector(Box::new([1.0, 2.0]))));
        assert!(!vector.accepts(&Value::Vector(Box::new([1.0]))));
        let bits = ColumnType::BitVector { bits: 9 };
        assert!(bits.accepts(&Value::BitVector(Box::new([0, 0]))));
        assert!(!bits.accepts(&Value::BitVector(Box::new([0]))));
    }

    #[test]
    fn same_bits_tells_apart_what_equality_does_not() {
        assert!(!Value::F64(0.0).same_bits(&Value::F64(-0.0)));
        assert!(!Value::F32(0.0).same_bits(&Value::F32(-0.0)));
        assert!(Value::F64(f64::NAN).same_bits(&Value::F64(f64::NAN)));
        let other_nan = f64::from_bits(f64::NAN.to_bits() ^ 1);
        assert!(!Value::F64(f64::NAN).same_bits(&Value::F64(other_nan)));
        let nans = Value::Vector(Box::new([f32::NAN, -0.0]));
        assert!(nans.same_bits(&nans.clone()));
        assert!(!nans.same_bits(&Value::Vector(Box::new([f32::NAN, 0.0]))));
        assert!(!Value::I32(1).same_bits(&Value::I64(1)));
        assert!(Value::Null.same_bits(&Value::Null));
    }
}
