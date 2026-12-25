//! Properties of real datasets, shaped from rows held in memory.

use base::keyenc::encode_key;
use base::{
    BATCH_ROWS, Batch, ColumnDef, ColumnId, ColumnType, ColumnVector, Error, Result, TableId,
    TableSchema, Value,
};
use datagen::real::{RawSource, RealDataset, RealKey};
use datagen::{Dataset, Kind, RowIter, Scale, raw_bytes};
use std::sync::Arc;
use testkit::{TestRng, for_each_seed};

const SEEDS: u64 = 25;
/// The key of the source's columns: the text, then the number.
const KEY: [u32; 2] = [1, 2];

type Row = Vec<Value>;

/// Rows in memory, cut into batches of the sizes a seed gives, some with a selection.
struct Memory {
    rows: Vec<Row>,
    seed: u64,
    /// Fails in place of this batch, from 0.
    fails_at: Option<usize>,
}

impl RawSource for Memory {
    fn rows(&self) -> Result<RowIter<'_>> {
        let mut rng = TestRng::new(self.seed);
        let mut batches = Vec::new();
        let mut at = 0;
        while at < self.rows.len() {
            let rows = (1 + rng.below(1_024) as usize).min(self.rows.len() - at);
            // Every second batch also holds rows that its selection leaves out.
            let padded = rng.chance(0.5) && rows <= 512;
            let mut columns: Vec<_> = types().map(ColumnVector::new).into();
            let mut selection = Vec::new();
            for row in &self.rows[at..at + rows] {
                if padded {
                    for (column, value) in columns.iter_mut().zip(row) {
                        column.push(value)?;
                    }
                }
                selection.push(columns[0].len() as u16);
                for (column, value) in columns.iter_mut().zip(row) {
                    column.push(value)?;
                }
            }
            batches.push(Ok(Batch {
                rows: columns[0].len(),
                columns,
                selection: padded.then_some(selection),
            }));
            at += rows;
        }
        if let Some(fails_at) = self.fails_at {
            batches.truncate(fails_at);
            batches.push(Err(Error::NotFound { what: "a row" }));
        }
        Ok(Box::new(batches.into_iter()))
    }
}

fn types() -> [ColumnType; 3] {
    [ColumnType::Text, ColumnType::I64, ColumnType::Text]
}

fn schema() -> Arc<TableSchema> {
    let columns = (1..).zip(types()).map(|(id, ty)| ColumnDef {
        id: ColumnId(id),
        ty,
        nullable: id == 3,
        missing: None,
    });
    Arc::new(TableSchema {
        table: TableId(1_000),
        version: 1,
        columns: columns.collect(),
        key: KEY.map(ColumnId).into(),
        key_desc: Vec::new(),
        domain_column: None,
        block_bytes: base::DEFAULT_BLOCK_BYTES,
    })
}

/// Rows of different keys: a short text, a number and a text or null of `length` bytes.
fn rows(rng: &mut TestRng, count: usize, length: usize) -> Vec<Row> {
    let row = |at: usize| {
        let text = format!("tree {}", rng.below(20));
        let number = (at as i64 - count as i64 / 2) * 3;
        let body = if rng.chance(0.1) {
            Value::Null
        } else {
            Value::Text(format!("{at:0length$}").into())
        };
        vec![Value::Text(text.into()), Value::I64(number), body]
    };
    let mut rows: Vec<Row> = (0..count).map(row).collect();
    shuffle(rng, &mut rows);
    rows
}

fn shuffle(rng: &mut TestRng, rows: &mut [Row]) {
    for at in (1..rows.len()).rev() {
        rows.swap(at, rng.below(at as u64 + 1) as usize);
    }
}

fn dataset(key: RealKey, rows: Vec<Row>, seed: u64) -> RealDataset {
    let source = Memory {
        rows,
        seed,
        fails_at: None,
    };
    RealDataset::new("small", Kind::Text, schema(), key, None, Arc::new(source))
}

/// The rows of a dataset. Every batch but the last must be full, and none empty.
fn read(dataset: &dyn Dataset, scale: Scale) -> Vec<Row> {
    let mut all = Vec::new();
    let mut short = false;
    for batch in dataset.rows(1, scale).unwrap() {
        let batch = batch.unwrap();
        assert!(!short, "only the last batch may be short");
        assert!(batch.rows > 0 && batch.rows <= BATCH_ROWS && batch.selection.is_none());
        short = batch.rows < BATCH_ROWS;
        for row in 0..batch.rows {
            all.push(batch.columns.iter().map(|c| c.get(row).unwrap()).collect());
        }
    }
    all
}

/// A row's key as bytes, from the text and the number.
fn key_of(row: &[Value]) -> Vec<u8> {
    let mut key = Vec::new();
    encode_key(&row[..2], &[], &mut key).unwrap();
    key
}

fn sorted(mut rows: Vec<Row>) -> Vec<Row> {
    rows.sort_by_cached_key(|row| key_of(row));
    rows
}

#[test]
fn random_row_orders_give_the_same_sorted_output() {
    for_each_seed(SEEDS, |seed| {
        let mut rng = TestRng::new(seed);
        let count = rng.below(4_000) as usize;
        let mut given = rows(&mut rng, count, 8);
        let want = sorted(given.clone());
        for order in 0..3 {
            let dataset = dataset(RealKey::Columns, given.clone(), seed + order);
            assert_eq!(read(&dataset, Scale(0)), want);
            shuffle(&mut rng, &mut given);
        }
    });
}

#[test]
fn duplicate_keys_are_refused_with_their_count() {
    for_each_seed(SEEDS, |seed| {
        let mut rng = TestRng::new(seed);
        let count = 1 + rng.below(3_000) as usize;
        let mut given = rows(&mut rng, count, 8);
        let repeats = 1 + rng.below(9) as usize;
        for _ in 0..repeats {
            // The same key with another body.
            let mut again = rng.pick(&given).clone();
            again[2] = Value::Text("a secret".into());
            given.push(again);
        }
        shuffle(&mut rng, &mut given);
        let refused = dataset(RealKey::Columns, given, seed)
            .rows(1, Scale(0))
            .map(Iterator::count);
        let Err(Error::InvalidArgument(why)) = refused else {
            panic!("{refused:?}");
        };
        let want = format!("dataset small: {repeats} rows have the key of another row");
        assert_eq!(why, want);
    });
}

#[test]
fn row_numbers_have_no_gaps_and_the_order_is_the_source_s() {
    for_each_seed(SEEDS, |seed| {
        let mut rng = TestRng::new(seed);
        let count = rng.below(5_000) as usize;
        let mut given = rows(&mut rng, count, 8);
        // Keys may come twice: the number of the row is the key.
        given.extend(given.first().cloned());
        let dataset = dataset(RealKey::RowNumber, given.clone(), seed);
        let schema = dataset.schema();
        assert_eq!(schema.key, [ColumnId(4)]);
        assert_eq!(schema.columns[0].id, ColumnId(4));
        assert_eq!(schema.validate(), Ok(()));
        let found = read(&dataset, Scale(0));
        assert_eq!(found.len(), given.len());
        for (number, (found, given)) in (0..).zip(found.iter().zip(&given)) {
            assert_eq!(found[0], Value::I64(number));
            assert_eq!(found[1..], given[..]);
        }
    });
}

#[test]
fn no_rows_work() {
    for key in [RealKey::Columns, RealKey::RowNumber] {
        let dataset = dataset(key, Vec::new(), 1);
        for scale in [Scale(0), Scale(1)] {
            assert_eq!(dataset.rows(1, scale).unwrap().count(), 0, "{key:?}");
        }
    }
}

/// The raw bytes of rows as a dataset gives them.
fn size(dataset: &dyn Dataset, scale: Scale) -> u64 {
    let batches = dataset.rows(1, scale).unwrap();
    batches.map(|batch| raw_bytes(&batch.unwrap())).sum()
}

#[test]
fn a_scale_stops_after_about_that_many_mib_of_the_first_rows() {
    for_each_seed(SEEDS / 5, |seed| {
        let mut rng = TestRng::new(seed);
        // About 3 MiB, in rows of about 1 KB.
        let given = rows(&mut rng, 3_000, 1_000);
        for key in [RealKey::Columns, RealKey::RowNumber] {
            let dataset = dataset(key, given.clone(), seed);
            for mib in [1, 2] {
                let bytes = size(&dataset, Scale(mib));
                let wanted = mib << 20;
                // The row that reaches the size is the last one.
                assert!(
                    (wanted..wanted + 1_100).contains(&bytes),
                    "{key:?}: {bytes}"
                );
            }
            assert_eq!(read(&dataset, Scale(100)).len(), 3_000);

            let found = read(&dataset, Scale(1));
            let first = given[..found.len()].to_vec();
            match key {
                RealKey::Columns => assert_eq!(found, sorted(first)),
                RealKey::RowNumber => {
                    let found: Vec<_> = found.iter().map(|row| row[1..].to_vec()).collect();
                    assert_eq!(found, first);
                }
            }
        }
    });
}

#[test]
fn the_seed_of_rows_changes_nothing() {
    let mut rng = TestRng::new(1);
    let given = rows(&mut rng, 100, 8);
    for key in [RealKey::Columns, RealKey::RowNumber] {
        let dataset = dataset(key, given.clone(), 1);
        let batches = |seed| {
            let rows = dataset.rows(seed, Scale(0)).unwrap();
            rows.collect::<Result<Vec<_>>>().unwrap()
        };
        assert_eq!(batches(1), batches(2));
    }
}

#[test]
fn an_error_of_the_source_is_passed_on_and_ends_the_rows() {
    let mut rng = TestRng::new(1);
    let source = Arc::new(Memory {
        rows: rows(&mut rng, 5_000, 8),
        seed: 1,
        fails_at: Some(3),
    });
    let error = Error::NotFound { what: "a row" };
    let dataset = |key| {
        let source = Arc::clone(&source) as Arc<dyn RawSource>;
        RealDataset::new("small", Kind::Text, schema(), key, None, source)
    };
    let columns = dataset(RealKey::Columns);
    assert_eq!(columns.rows(1, Scale(0)).err(), Some(error.clone()));

    let numbered = dataset(RealKey::RowNumber);
    let mut batches = numbered.rows(1, Scale(0)).unwrap();
    let failed = batches.by_ref().find_map(Result::err);
    assert_eq!(failed, Some(error));
    assert!(batches.next().is_none());
}
