//! Real datasets, shaped into our tables. This crate reads no files, so the rows come from a
//! [`RawSource`] that the caller gives.
//!
//! A dataset with a key of its own is collected, sorted by that key and checked for keys that
//! come twice. One without is numbered in the order of its files and streamed. `Scale(n)` stops
//! reading once about `n` MiB of rows, as [`crate::raw_bytes`] counts them, have been taken, so a
//! sorted dataset at a scale holds the first rows of the files, not the first keys of all. The
//! seed is ignored.

use crate::{Dataset, Kind, RowIter, Scale, WriteClock, column_bytes};
use base::keyenc::encode_key;
use base::{
    BATCH_ROWS, Batch, ColumnDef, ColumnId, ColumnType, ColumnVector, Error, Result, TableSchema,
    Value,
};
use std::ops::Range;
use std::sync::Arc;

/// A dataset with a key of its own is refused when it has more raw data than this, as all of it is
/// sorted in memory.
const MAX_SORTED_BYTES: u64 = 8 << 30;

/// The rows of a real dataset as its files hold them.
pub trait RawSource: Send + Sync {
    /// Every row, in the order of the files, with the columns of the dataset's schema.
    fn rows(&self) -> Result<RowIter<'_>>;
}

/// What the rows of a real dataset are ordered by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RealKey {
    /// The key columns of the schema.
    Columns,
    /// The number of the row in the files: the dataset gets a first column `row` for it.
    RowNumber,
}

/// A real dataset.
pub struct RealDataset {
    name: String,
    kind: Kind,
    /// The schema of the dataset: with [`RealKey::RowNumber`], the source's with `row` in front.
    schema: Arc<TableSchema>,
    key: RealKey,
    clock: Option<WriteClock>,
    source: Arc<dyn RawSource>,
}

impl RealDataset {
    /// `schema` has the columns that `source` gives. With [`RealKey::RowNumber`] its key is
    /// replaced by the column `row`, whose id is one above the highest of the others.
    pub fn new(
        name: &str,
        kind: Kind,
        schema: Arc<TableSchema>,
        key: RealKey,
        clock: Option<WriteClock>,
        source: Arc<dyn RawSource>,
    ) -> RealDataset {
        let schema = match key {
            RealKey::Columns => schema,
            RealKey::RowNumber => Arc::new(numbered(&schema)),
        };
        RealDataset {
            name: name.to_owned(),
            kind,
            schema,
            key,
            clock,
            source,
        }
    }

    /// The first rows of the source, up to `wanted` raw bytes, in key order. More than `most`
    /// raw bytes are refused.
    fn sorted(&self, wanted: Option<u64>, most: u64) -> Result<RowIter<'_>> {
        let name = &self.name;
        let columns = &self.schema.columns;
        let in_key = self.schema.key.iter().map(|id| {
            let at = columns.iter().position(|column| column.id == *id);
            at.ok_or_else(|| {
                Error::InvalidArgument(format!("dataset {name}: the key names no column"))
            })
        });
        let in_key = in_key.collect::<Result<Vec<_>>>()?;

        let mut batches = Vec::new();
        // The keys one after the other, and where each row and its key are.
        let mut keys = Vec::new();
        let mut rows: Vec<(Range<usize>, usize, usize)> = Vec::new();
        let mut values = Vec::with_capacity(in_key.len());
        let mut bytes = 0;
        let mut source = Source::new(self.source.rows()?, columns.len());
        while wanted.is_none_or(|wanted| bytes < wanted) {
            let Some((batch, row)) = source.next_row()? else {
                break;
            };
            bytes += row_bytes(&batch.columns, row);
            if bytes > most {
                return Err(Error::InvalidArgument(format!(
                    "dataset {name}: more than {most} bytes of raw data, too much to sort in memory"
                )));
            }
            values.clear();
            for &at in &in_key {
                let column = batch.columns.get(at).ok_or_else(|| columns_differ(name))?;
                values.push(column.get(row)?);
            }
            let start = keys.len();
            encode_key(&values, &self.schema.key_desc, &mut keys).map_err(|error| {
                Error::InvalidArgument(format!("dataset {name}: row {}: {error}", rows.len()))
            })?;
            // A batch is kept once, when its first row is taken.
            if source.at == 1 {
                batches.push(Arc::clone(&batch));
            }
            rows.push((start..keys.len(), batches.len() - 1, row));
        }

        let key = |at: &Range<usize>| keys.get(at.clone()).unwrap_or_default();
        rows.sort_by(|a, b| key(&a.0).cmp(key(&b.0)));
        let repeated = rows.windows(2).filter(|pair| match pair {
            [a, b] => key(&a.0) == key(&b.0),
            _ => false,
        });
        let repeated = repeated.count();
        if repeated > 0 {
            return Err(Error::InvalidArgument(format!(
                "dataset {name}: {repeated} rows have the key of another row"
            )));
        }

        let types = self.types();
        let mut taken = 0;
        Ok(Box::new(std::iter::from_fn(move || {
            let next = rows.get(taken..)?;
            let next = next.get(..next.len().min(BATCH_ROWS))?;
            if next.is_empty() {
                return None;
            }
            taken += next.len();
            let mut columns: Vec<_> = types.iter().map(|&ty| ColumnVector::new(ty)).collect();
            for &(_, batch, row) in next {
                let from = batches.get(batch).map(|batch| &batch.columns[..]);
                if let Err(error) = copy_row(&mut columns, from.unwrap_or_default(), row) {
                    taken = rows.len();
                    return Some(Err(error));
                }
            }
            Some(Ok(Batch {
                rows: next.len(),
                columns,
                selection: None,
            }))
        })))
    }

    fn types(&self) -> Vec<ColumnType> {
        self.schema.columns.iter().map(|column| column.ty).collect()
    }
}

impl Dataset for RealDataset {
    fn name(&self) -> &str {
        &self.name
    }

    fn kind(&self) -> Kind {
        self.kind
    }

    fn is_real(&self) -> bool {
        true
    }

    fn schema(&self) -> Arc<TableSchema> {
        Arc::clone(&self.schema)
    }

    fn clock(&self, _scale: Scale) -> Option<WriteClock> {
        self.clock
    }

    fn rows(&self, _seed: u64, scale: Scale) -> Result<RowIter<'_>> {
        let wanted = (scale.0 > 0).then(|| scale.0.saturating_mul(1 << 20));
        match self.key {
            RealKey::Columns => self.sorted(wanted, MAX_SORTED_BYTES),
            RealKey::RowNumber => {
                let types = self.types();
                // Without the column `row`, which the source does not give.
                let width = types.len().saturating_sub(1);
                let mut numbered = Numbered {
                    source: Source::new(self.source.rows()?, width),
                    types,
                    next: 0,
                    wanted,
                    done: false,
                };
                Ok(Box::new(std::iter::from_fn(move || numbered.batch())))
            }
        }
    }
}

/// `schema` with the column `row` in front, as its key.
fn numbered(schema: &TableSchema) -> TableSchema {
    let highest = schema.columns.iter().map(|column| column.id.0).max();
    let id = ColumnId(highest.unwrap_or(0).saturating_add(1));
    let row = ColumnDef {
        id,
        ty: ColumnType::I64,
        nullable: false,
        missing: None,
    };
    let mut numbered = schema.clone();
    numbered.columns.insert(0, row);
    numbered.key = vec![id];
    numbered.key_desc = Vec::new();
    numbered
}

fn columns_differ(name: &str) -> Error {
    Error::InvalidArgument(format!(
        "dataset {name}: the source gave other columns than the schema has"
    ))
}

/// The rows of a source, one at a time, whatever its batches are.
struct Source<'a> {
    batches: RowIter<'a>,
    batch: Option<Arc<Batch>>,
    /// The rows of `batch` given so far.
    at: usize,
    /// The columns every batch must have.
    width: usize,
}

impl<'a> Source<'a> {
    fn new(batches: RowIter<'a>, width: usize) -> Source<'a> {
        Source {
            batches,
            batch: None,
            at: 0,
            width,
        }
    }

    /// The next row, as its batch and its number there.
    fn next_row(&mut self) -> Result<Option<(Arc<Batch>, usize)>> {
        loop {
            if let Some(batch) = &self.batch {
                let row = match &batch.selection {
                    Some(selected) => selected.get(self.at).map(|&row| usize::from(row)),
                    None => (self.at < batch.rows).then_some(self.at),
                };
                if let Some(row) = row {
                    self.at += 1;
                    return Ok(Some((Arc::clone(batch), row)));
                }
            }
            let Some(batch) = self.batches.next().transpose()? else {
                return Ok(None);
            };
            if batch.columns.len() != self.width {
                return Err(Error::InvalidArgument(
                    "the source gave other columns than the schema has".into(),
                ));
            }
            self.batch = Some(Arc::new(batch));
            self.at = 0;
        }
    }
}

/// The rows of a source in its order, numbered from 0, in full batches.
struct Numbered<'a> {
    source: Source<'a>,
    /// Of the column `row` and then of the source's columns.
    types: Vec<ColumnType>,
    next: i64,
    /// The raw bytes still to give, when a scale says how many.
    wanted: Option<u64>,
    done: bool,
}

impl Numbered<'_> {
    fn batch(&mut self) -> Option<Result<Batch>> {
        if self.done {
            return None;
        }
        let batch = self.fill();
        // Only a full batch can have more rows after it.
        self.done = !matches!(&batch, Ok(batch) if batch.rows == BATCH_ROWS);
        match batch {
            Ok(batch) if batch.rows == 0 => None,
            batch => Some(batch),
        }
    }

    fn fill(&mut self) -> Result<Batch> {
        let mut columns: Vec<_> = self.types.iter().map(|&ty| ColumnVector::new(ty)).collect();
        let mut rows = 0;
        while rows < BATCH_ROWS && self.wanted != Some(0) {
            let Some((batch, row)) = self.source.next_row()? else {
                break;
            };
            if let Some((number, rest)) = columns.split_first_mut() {
                number.push(&Value::I64(self.next))?;
                copy_row(rest, &batch.columns, row)?;
            }
            if let Some(wanted) = &mut self.wanted {
                *wanted = wanted.saturating_sub(row_bytes(&columns, rows));
            }
            self.next += 1;
            rows += 1;
        }
        Ok(Batch {
            rows,
            columns,
            selection: None,
        })
    }
}

/// Appends row `row` of each column of `from` to the column of `to` beside it.
fn copy_row(to: &mut [ColumnVector], from: &[ColumnVector], row: usize) -> Result<()> {
    for (to, from) in to.iter_mut().zip(from) {
        to.push(&from.get(row)?)?;
    }
    Ok(())
}

/// The raw bytes of one row. A row number past `u16` fits no batch.
fn row_bytes(columns: &[ColumnVector], row: usize) -> u64 {
    let selected = [row as u16];
    let columns = columns.iter();
    columns
        .map(|column| column_bytes(column, row + 1, Some(&selected)))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::TableId;

    /// Ten rows of one `i64` column, in one batch, the highest key first.
    struct Ten;

    impl RawSource for Ten {
        fn rows(&self) -> Result<RowIter<'_>> {
            let mut column = ColumnVector::new(ColumnType::I64);
            for number in (0..10).rev() {
                column.push(&Value::I64(number))?;
            }
            let batch = Batch {
                rows: 10,
                columns: vec![column],
                selection: None,
            };
            Ok(Box::new(std::iter::once(Ok(batch))))
        }
    }

    fn dataset(key: RealKey) -> RealDataset {
        let schema = Arc::new(TableSchema {
            table: TableId(1_000),
            version: 1,
            columns: vec![ColumnDef {
                id: ColumnId(1),
                ty: ColumnType::I64,
                nullable: false,
                missing: None,
            }],
            key: vec![ColumnId(1)],
            key_desc: Vec::new(),
            domain_column: None,
            block_bytes: base::DEFAULT_BLOCK_BYTES,
        });
        RealDataset::new("taxi", Kind::Table, schema, key, None, Arc::new(Ten))
    }

    #[test]
    fn a_real_dataset_says_what_it_is() {
        let dataset = dataset(RealKey::Columns);
        assert_eq!(dataset.name(), "taxi");
        assert_eq!(dataset.kind(), Kind::Table);
        assert!(dataset.is_real());
        assert_eq!(dataset.schema().key, [ColumnId(1)]);
        assert_eq!(dataset.clock(Scale(1)), None);
    }

    #[test]
    fn a_numbered_key_adds_the_column_row_in_front() {
        let schema = dataset(RealKey::RowNumber).schema();
        let ids: Vec<_> = schema.columns.iter().map(|column| column.id.0).collect();
        assert_eq!(ids, [2, 1]);
        assert_eq!(schema.key, [ColumnId(2)]);
        assert_eq!(schema.validate(), Ok(()));
    }

    #[test]
    fn more_raw_data_than_the_limit_is_not_sorted() {
        let dataset = dataset(RealKey::Columns);
        // Ten rows of 8 bytes.
        let rows = dataset.sorted(None, 80).map(Iterator::count);
        assert_eq!(rows, Ok(1));
        let refused = dataset.sorted(None, 79).map(Iterator::count);
        assert!(
            matches!(&refused, Err(Error::InvalidArgument(why)) if why.contains("79 bytes")),
            "{refused:?}"
        );
    }
}
