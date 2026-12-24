//! Seeded dataset generators and the shaping of real datasets (M04).
//!
//! A [`Dataset`] is a name, a schema and rows in key order. A generator gives the same rows for
//! the same seed and scale on every platform: [`rng`] says what that asks of the code here. This
//! crate reads no files.

pub mod chat;
pub mod embeddings;
pub mod events;
pub mod fingerprint;
pub mod orders;
pub mod real;
pub mod rng;
pub mod toolcalls;
pub mod words;

use base::{Batch, ColumnData, ColumnId, ColumnVector, Result, TableSchema};
use std::sync::Arc;

/// What a dataset mostly holds. It decides which measurements of Gate 1 apply to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Table,
    Vectors,
}

/// About this many MiB of raw data, as [`raw_bytes`] counts it. `Scale(0)` is no rows for a
/// generator, and every row for a real dataset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scale(pub u64);

/// When the rows were written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WriteClock {
    /// A column of type timestamp or timestamptz.
    pub column: ColumnId,
    /// Microseconds since 2000-01-01, as the column holds them.
    pub start_micros: i64,
    /// A span in which about 10 rows are written. At least 1.
    pub tick_micros: i64,
}

/// The rows of a dataset, a batch at a time.
pub type RowIter<'a> = Box<dyn Iterator<Item = Result<Batch>> + Send + 'a>;

pub trait Dataset: Send + Sync {
    /// The name in result records and on the command line.
    fn name(&self) -> &str;
    fn kind(&self) -> Kind;
    /// Data from the world, not made by us.
    fn is_real(&self) -> bool;
    fn schema(&self) -> Arc<TableSchema>;
    /// `None` when no column says when a row was written.
    fn clock(&self, scale: Scale) -> Option<WriteClock>;
    /// The rows in the order of the schema's key, each key once. Every batch but the last has
    /// [`base::BATCH_ROWS`] rows, none is empty, and none has a selection. The columns are those
    /// of [`Dataset::schema`], in its order.
    fn rows(&self, seed: u64, scale: Scale) -> Result<RowIter<'_>>;
}

/// The five generators of spec section 12, in its order.
pub fn synthetic() -> Vec<Box<dyn Dataset>> {
    vec![
        Box::new(chat::Chat),
        Box::new(toolcalls::ToolCalls),
        Box::new(orders::Orders),
        Box::new(events::Events),
        Box::new(embeddings::Embeddings),
    ]
}

/// The size of a batch's rows before any encoding: a value of a fixed type at its width, a value
/// of variable length (text, bytes, json, numeric) as its length plus 4, a null as 0.
///
/// Without a selection it looks at no row one by one, so that a measured decode may call it.
pub fn raw_bytes(batch: &Batch) -> u64 {
    let columns = batch.columns.iter();
    columns
        .map(|column| column_bytes(column, batch.rows, batch.selection.as_deref()))
        .sum()
}

fn column_bytes(column: &ColumnVector, rows: usize, selection: Option<&[u16]>) -> u64 {
    let present = |row: &u16| !column.is_null(usize::from(*row));
    let count = match (selection, &column.validity) {
        (Some(selected), _) => selected.iter().filter(|&row| present(row)).count(),
        (None, Some(validity)) => validity.count_present(),
        (None, None) => rows,
    } as u64;
    let width = match &column.data {
        ColumnData::Numeric(values)
        | ColumnData::Text(values)
        | ColumnData::Bytes(values)
        | ColumnData::Json(values) => {
            // A null row holds an empty value (`base::ColumnData`).
            let lengths = match selection {
                None => values.bytes.len() as u64,
                Some(selected) => {
                    let rows = selected.iter().filter(|&row| present(row));
                    let values = rows.filter_map(|&row| values.get(usize::from(row)));
                    values.map(|value| value.len() as u64).sum()
                }
            };
            return lengths + 4 * count;
        }
        ColumnData::Bool(_) => 1,
        ColumnData::I16(_) => 2,
        ColumnData::I32(_) | ColumnData::Date(_) | ColumnData::F32(_) => 4,
        ColumnData::I64(_)
        | ColumnData::F64(_)
        | ColumnData::Time(_)
        | ColumnData::Timestamp(_)
        | ColumnData::TimestampTz(_) => 8,
        ColumnData::Decimal(_) | ColumnData::Interval(_) | ColumnData::Uuid(_) => 16,
        ColumnData::Vector { dims, .. } => u64::from(*dims) * 4,
        ColumnData::HalfVector { dims, .. } => u64::from(*dims) * 2,
        ColumnData::BitVector { bits, .. } => u64::from(bits.div_ceil(8)),
    };
    count * width
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{ColumnType, Value};

    /// The raw bytes of one column that holds `value`, a null and `value` again.
    fn of(ty: ColumnType, value: Value) -> u64 {
        let mut column = ColumnVector::new(ty);
        for value in [&value, &Value::Null, &value] {
            column.push(value).unwrap();
        }
        raw_bytes(&Batch {
            rows: 3,
            columns: vec![column],
            selection: None,
        })
    }

    #[test]
    fn raw_bytes_of_each_type() {
        use ColumnType as T;
        use Value as V;
        let decimal = T::Decimal {
            precision: 12,
            scale: 2,
        };
        let interval = V::Interval {
            months: 1,
            days: 2,
            micros: 3,
        };
        let cases = [
            (T::Bool, V::Bool(true), 1),
            (T::I16, V::I16(1), 2),
            (T::I32, V::I32(1), 4),
            (T::I64, V::I64(1), 8),
            (T::F32, V::F32(1.0), 4),
            (T::F64, V::F64(1.0), 8),
            (decimal, V::Decimal(1), 16),
            (T::Numeric, V::Numeric([1, 2, 3].into()), 7),
            (T::Date, V::Date(1), 4),
            (T::Time, V::Time(1), 8),
            (T::Timestamp, V::Timestamp(1), 8),
            (T::TimestampTz, V::TimestampTz(1), 8),
            (T::Interval, interval, 16),
            (T::Uuid, V::Uuid([7; 16]), 16),
            // Five bytes: `é` takes two.
            (T::Text, V::Text("abé!".into()), 9),
            (T::Text, V::Text("".into()), 4),
            (T::Bytes, V::Bytes([1, 2].into()), 6),
            (T::Json, V::Json("{}".into()), 6),
            (T::Vector { dims: 3 }, V::Vector([1.0; 3].into()), 12),
            (T::HalfVector { dims: 3 }, V::HalfVector([1; 3].into()), 6),
            (T::BitVector { bits: 9 }, V::BitVector([1, 1].into()), 2),
        ];
        for (ty, value, one) in cases {
            assert_eq!(of(ty, value), 2 * one, "{ty:?}");
        }
    }

    #[test]
    fn raw_bytes_adds_the_columns_and_follows_the_selection() {
        let mut numbers = ColumnVector::new(ColumnType::I32);
        let mut texts = ColumnVector::new(ColumnType::Text);
        for text in ["a", "bb", "ccc"] {
            numbers.push(&Value::I32(1)).unwrap();
            texts.push(&Value::Text(text.into())).unwrap();
        }
        let mut batch = Batch {
            rows: 3,
            columns: vec![numbers, texts],
            selection: None,
        };
        assert_eq!(raw_bytes(&batch), 3 * 4 + (5 + 6 + 7));
        batch.selection = Some(vec![0, 2]);
        assert_eq!(raw_bytes(&batch), 2 * 4 + (5 + 7));
        // A selected row that is null in both columns counts nothing.
        for column in &mut batch.columns {
            column.push(&Value::Null).unwrap();
        }
        batch.rows = 4;
        batch.selection = Some(vec![0, 3]);
        assert_eq!(raw_bytes(&batch), 4 + 5);
        batch.selection = None;
        assert_eq!(raw_bytes(&batch), 3 * 4 + (5 + 6 + 7));
    }

    #[test]
    fn the_five_generators_are_listed() {
        let listed: Vec<_> = synthetic()
            .iter()
            .map(|d| (d.name().to_owned(), d.kind(), d.is_real()))
            .collect();
        let want = [
            ("chat", Kind::Text),
            ("toolcalls", Kind::Text),
            ("orders", Kind::Table),
            ("events", Kind::Table),
            ("embeddings", Kind::Vectors),
        ];
        assert_eq!(listed, want.map(|(n, k)| (n.to_owned(), k, false)));
    }
}
