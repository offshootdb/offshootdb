//! One number for the values of a dataset, to see that they never change.
//!
//! It is a 64-bit FNV-1a over the rows in order, and in a row over the columns in order. A value
//! is its type's tag, then 1 when it is null, else 0 and its bytes, little-endian, with the length
//! first where the length can differ. Where the batches are cut does not show.

use base::{Batch, ColumnData, ColumnVector, Error, Result};

const START: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

fn fold(hash: u64, bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(hash, |hash, &b| (hash ^ u64::from(b)).wrapping_mul(PRIME))
}

/// FNV-1a of some bytes.
pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    fold(START, bytes)
}

/// The fingerprint of the rows added so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fingerprint(u64);

impl Default for Fingerprint {
    fn default() -> Fingerprint {
        Fingerprint(START)
    }
}

impl Fingerprint {
    pub fn new() -> Fingerprint {
        Fingerprint::default()
    }

    pub fn finish(self) -> u64 {
        self.0
    }

    /// Adds the rows of a batch, those of its selection when it has one. A batch whose columns
    /// are shorter than it says is `InvalidArgument`.
    pub fn add_batch(&mut self, batch: &Batch) -> Result<()> {
        match &batch.selection {
            Some(rows) => self.add_rows(batch, rows.iter().map(|&row| usize::from(row))),
            None => self.add_rows(batch, 0..batch.rows),
        }
    }

    fn add_rows(&mut self, batch: &Batch, rows: impl Iterator<Item = usize>) -> Result<()> {
        for row in rows {
            for column in &batch.columns {
                self.add_value(column, row)?;
            }
        }
        Ok(())
    }

    fn add(&mut self, bytes: &[u8]) {
        self.0 = fold(self.0, bytes);
    }

    fn add_value(&mut self, column: &ColumnVector, row: usize) -> Result<()> {
        if row >= column.len() {
            return Err(Error::InvalidArgument(format!(
                "a batch has no row {row} in a column of {} rows",
                column.len()
            )));
        }
        let tag = match &column.data {
            ColumnData::Bool(_) => 1,
            ColumnData::I16(_) => 2,
            ColumnData::I32(_) => 3,
            ColumnData::I64(_) => 4,
            ColumnData::F32(_) => 5,
            ColumnData::F64(_) => 6,
            ColumnData::Decimal(_) => 7,
            ColumnData::Numeric(_) => 8,
            ColumnData::Date(_) => 9,
            ColumnData::Time(_) => 10,
            ColumnData::Timestamp(_) => 11,
            ColumnData::TimestampTz(_) => 12,
            ColumnData::Interval(_) => 13,
            ColumnData::Uuid(_) => 14,
            ColumnData::Text(_) => 15,
            ColumnData::Bytes(_) => 16,
            ColumnData::Json(_) => 17,
            ColumnData::Vector { .. } => 18,
            ColumnData::HalfVector { .. } => 19,
            ColumnData::BitVector { .. } => 20,
        };
        if column.is_null(row) {
            self.add(&[tag, 1]);
            return Ok(());
        }
        self.add(&[tag, 0]);
        match &column.data {
            ColumnData::Bool(v) => self.add(&[u8::from(v[row])]),
            ColumnData::I16(v) => self.add(&v[row].to_le_bytes()),
            ColumnData::I32(v) | ColumnData::Date(v) => self.add(&v[row].to_le_bytes()),
            ColumnData::I64(v)
            | ColumnData::Time(v)
            | ColumnData::Timestamp(v)
            | ColumnData::TimestampTz(v) => self.add(&v[row].to_le_bytes()),
            ColumnData::F32(v) => self.add(&v[row].to_bits().to_le_bytes()),
            ColumnData::F64(v) => self.add(&v[row].to_bits().to_le_bytes()),
            ColumnData::Decimal(v) => self.add(&v[row].to_le_bytes()),
            ColumnData::Interval(v) => {
                self.add(&v[row].months.to_le_bytes());
                self.add(&v[row].days.to_le_bytes());
                self.add(&v[row].micros.to_le_bytes());
            }
            ColumnData::Uuid(v) => self.add(&v[row]),
            ColumnData::Numeric(v)
            | ColumnData::Text(v)
            | ColumnData::Bytes(v)
            | ColumnData::Json(v) => {
                let value = v.get(row).ok_or_else(|| {
                    Error::InvalidArgument(format!("the offsets of row {row} fit no value"))
                })?;
                self.add(&(value.len() as u64).to_le_bytes());
                self.add(value);
            }
            ColumnData::Vector { dims, values } => {
                let width = usize::from(*dims);
                self.add(&u32::from(*dims).to_le_bytes());
                for value in &values[row * width..(row + 1) * width] {
                    self.add(&value.to_bits().to_le_bytes());
                }
            }
            ColumnData::HalfVector { dims, values } => {
                let width = usize::from(*dims);
                self.add(&u32::from(*dims).to_le_bytes());
                for value in &values[row * width..(row + 1) * width] {
                    self.add(&value.to_le_bytes());
                }
            }
            ColumnData::BitVector { bits, bytes } => {
                let width = bits.div_ceil(8) as usize;
                self.add(&bits.to_le_bytes());
                self.add(&bytes[row * width..(row + 1) * width]);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{ColumnType, Value};

    #[test]
    fn fnv1a_gives_the_published_values() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a(b"foobar"), 0x8594_4171_f739_67e8);
    }

    fn batch(rows: &[[Value; 2]]) -> Batch {
        let mut columns = vec![
            ColumnVector::new(ColumnType::I64),
            ColumnVector::new(ColumnType::Text),
        ];
        for row in rows {
            for (column, value) in columns.iter_mut().zip(row) {
                column.push(value).unwrap();
            }
        }
        Batch {
            rows: rows.len(),
            columns,
            selection: None,
        }
    }

    fn of(batches: &[Batch]) -> u64 {
        let mut fingerprint = Fingerprint::new();
        for batch in batches {
            fingerprint.add_batch(batch).unwrap();
        }
        fingerprint.finish()
    }

    #[test]
    fn batch_boundaries_do_not_show_but_values_and_nulls_do() {
        let text = |t: &str| Value::Text(t.into());
        let rows = [
            [Value::I64(1), text("a")],
            [Value::I64(2), Value::Null],
            [Value::I64(3), text("bc")],
        ];
        let whole = of(&[batch(&rows)]);
        assert_eq!(whole, of(&[batch(&rows[..1]), batch(&rows[1..])]));
        let empty = [
            [Value::I64(1), text("a")],
            [Value::I64(2), text("")],
            [Value::I64(3), text("bc")],
        ];
        assert_ne!(whole, of(&[batch(&empty)]), "a null is not an empty text");
        assert_ne!(whole, of(&[batch(&rows[..2])]));
    }

    #[test]
    fn a_batch_longer_than_its_columns_is_refused() {
        let mut short = batch(&[[Value::I64(1), Value::Null]]);
        short.rows = 2;
        let result = Fingerprint::new().add_batch(&short);
        assert!(
            matches!(result, Err(Error::InvalidArgument(_))),
            "{result:?}"
        );
    }
}
