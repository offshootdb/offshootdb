//! Round trips through the writer and the reader (contracts A4): tables and rows of
//! `testkit::generate` with every column type, hot and cold, sealed and not, at three block
//! targets. Every value must come back with the same bits.

#[path = "support/seal.rs"]
mod seal;

use base::keyenc::encode_key;
use base::{
    BATCH_ROWS, Batch, BranchId, ColumnDef, ColumnId, ColumnType, ColumnVector, Error, Result, Seq,
    TableId, TableSchema, Value,
};
use format::block::INTERNAL_COLUMNS;
use format::encoding::all;
use format::longvalue::decode_long;
use format::{
    BlockReader, BlockSpec, BlockWriter, EncodedBlock, LongRef, LongValues, RowBatch, RowMeta,
    RowOp, Sealer, Temperature,
};
use seal::TestSealer;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::process::Command;
use std::sync::Arc;
use testkit::generate::{self, SchemaOptions};
use testkit::{TestRng, for_each_seed};

/// The seeds of one run, and so its tables.
const SEEDS: u64 = 25;
const TARGETS: [u32; 3] = [16 << 10, 64 << 10, 256 << 10];
/// Rows looked up and read one value at a time.
const LOOKUPS: usize = 200;
/// Every column type. Seed `s` adds a column of type `s % 20` to its table.
const TYPES: [ColumnType; 20] = [
    ColumnType::Bool,
    ColumnType::I16,
    ColumnType::I32,
    ColumnType::I64,
    ColumnType::F32,
    ColumnType::F64,
    ColumnType::Decimal {
        precision: 38,
        scale: 6,
    },
    ColumnType::Numeric,
    ColumnType::Date,
    ColumnType::Time,
    ColumnType::Timestamp,
    ColumnType::TimestampTz,
    ColumnType::Interval,
    ColumnType::Uuid,
    ColumnType::Text,
    ColumnType::Bytes,
    ColumnType::Json,
    ColumnType::Vector { dims: 6 },
    ColumnType::HalfVector { dims: 7 },
    ColumnType::BitVector { bits: 19 },
];

/// A row as the test knows it, its values in the order of the schema.
#[derive(Clone)]
struct Row {
    meta: RowMeta,
    values: Vec<Value>,
}

struct Case {
    schema: TableSchema,
    /// In the order of their lookup keys.
    rows: Vec<Row>,
    temperature: Temperature,
    sealed: bool,
    target: u32,
    long_value_limit: u32,
}

/// Where the columns of the key stand in the schema, in the order of the key.
fn key_at(schema: &TableSchema) -> Vec<usize> {
    let place = |id| schema.columns.iter().position(|c| c.id == id).unwrap();
    schema.key.iter().map(|&id| place(id)).collect()
}

fn key_of(schema: &TableSchema, row: &Row) -> Vec<Value> {
    key_at(schema)
        .into_iter()
        .map(|at| row.values[at].clone())
        .collect()
}

fn lookup_key(schema: &TableSchema, row: &Row) -> Vec<u8> {
    let mut key = row.meta.branch.0.to_be_bytes().to_vec();
    encode_key(&key_of(schema, row), &schema.key_desc, &mut key).unwrap();
    key.extend_from_slice(&(!row.meta.seq.0).to_be_bytes());
    key
}

/// `count` generated rows over three branches, sorted. A tenth are deletes, which keep nothing
/// but their key. Every row has its own sequence number.
fn rows(rng: &mut TestRng, schema: &TableSchema, count: usize) -> Vec<Row> {
    let key = key_at(schema);
    let mut rows = Vec::with_capacity(count);
    while rows.len() < count {
        let batch = generate::batch(rng, schema, (count - rows.len()).min(BATCH_ROWS));
        for at in 0..batch.rows {
            let delete = rng.chance(0.1);
            let meta = RowMeta {
                branch: BranchId(*rng.pick(&[1, 2, 9])),
                seq: Seq(1 + rows.len() as u64 * 8 + rng.below(8)),
                op: if delete { RowOp::Delete } else { RowOp::Put },
            };
            let values = batch
                .columns
                .iter()
                .enumerate()
                .map(|(column, values)| {
                    if delete && !key.contains(&column) {
                        Value::Null
                    } else {
                        values.get(at).unwrap()
                    }
                })
                .collect();
            rows.push(Row { meta, values });
        }
    }
    rows.sort_by_cached_key(|row| lookup_key(schema, row));
    rows
}

/// Now and then one value of more than a chunk of 1 MiB, which the generator does not make.
fn two_chunks(rng: &mut TestRng, schema: &TableSchema, rows: &mut [Row]) {
    let key = key_at(schema);
    let found = (0..schema.columns.len()).find(|at| {
        let ty = schema.columns[*at].ty;
        matches!(ty, ColumnType::Text | ColumnType::Bytes) && !key.contains(at)
    });
    let Some(column) = found else {
        return;
    };
    let Some(row) = rows.iter_mut().find(|row| row.meta.op == RowOp::Put) else {
        return;
    };
    let len = (1 << 20) + 1 + rng.below(5_000) as usize;
    let letters: String = (0..len)
        .map(|_| char::from(b'a' + rng.below(8) as u8))
        .collect();
    row.values[column] = match schema.columns[column].ty {
        ColumnType::Text => Value::Text(letters.into()),
        _ => Value::Bytes(letters.into_bytes().into()),
    };
}

fn case(seed: u64) -> Case {
    let mut rng = TestRng::new(seed);
    let options = SchemaOptions {
        max_columns: 8,
        max_key_columns: 3,
    };
    let mut schema = generate::schema(&mut rng, &options);
    let last = schema.columns.iter().map(|c| c.id.0).max().unwrap();
    schema.columns.push(ColumnDef {
        id: ColumnId(last + 1),
        ty: TYPES[seed as usize % TYPES.len()],
        nullable: true,
        missing: None,
    });
    let count = match seed % 8 {
        0 => 1,
        1 => 20_000,
        _ => {
            let most = *rng.pick(&[100, 1_000, 5_000, 20_000]);
            1 + rng.below(most) as usize
        }
    };
    let mut rows = rows(&mut rng, &schema, count);
    if seed % 5 == 2 {
        two_chunks(&mut rng, &schema, &mut rows);
    }
    Case {
        schema,
        rows,
        temperature: if seed.is_multiple_of(2) {
            Temperature::Cold
        } else {
            Temperature::Hot
        },
        sealed: seed / 2 % 2 == 1,
        target: TARGETS[seed as usize % 3],
        long_value_limit: *rng.pick(&[256, 8_192]),
    }
}

fn row_batch(schema: &TableSchema, rows: &[Row]) -> RowBatch {
    let columns = schema
        .columns
        .iter()
        .enumerate()
        .map(|(at, def)| {
            let mut column = ColumnVector::new(def.ty);
            for row in rows {
                column.push(&row.values[at]).unwrap();
            }
            column
        })
        .collect();
    RowBatch {
        meta: rows.iter().map(|row| row.meta).collect(),
        batch: Batch {
            rows: rows.len(),
            columns,
            selection: None,
        },
    }
}

fn write(case: &Case) -> Vec<EncodedBlock> {
    let sealer = TestSealer::default();
    let sealer = case.sealed.then_some(&sealer as &dyn Sealer);
    let spec = BlockSpec {
        target_bytes: case.target,
        temperature: case.temperature,
        long_value_limit: case.long_value_limit,
    };
    let mut writer = BlockWriter::new(Arc::new(case.schema.clone()), spec);
    let mut blocks = Vec::new();
    for rows in case.rows.chunks(BATCH_ROWS) {
        writer.push(&row_batch(&case.schema, rows)).unwrap();
        while writer.is_full() {
            blocks.push(writer.finish(sealer).unwrap());
        }
    }
    while writer.pending_rows() > 0 {
        blocks.push(writer.finish(sealer).unwrap());
    }
    blocks
}

/// The long value blocks of one block, from `EncodedBlock.bytes`.
struct Behind<'a>(&'a [u8]);

impl LongValues for Behind<'_> {
    fn read(&self, at: &LongRef, out: &mut Vec<u8>) -> Result<()> {
        let blocks = self
            .0
            .get(at.offset as usize..)
            .and_then(|rest| rest.get(..at.stored_len as usize))
            .ok_or(Error::NotFound { what: "long value" })?;
        decode_long(blocks, Some(&TestSealer::default()), at, out)
    }
}

/// Whether two values have the same bits.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::F32(a), Value::F32(b)) => a.to_bits() == b.to_bits(),
        (Value::F64(a), Value::F64(b)) => a.to_bits() == b.to_bits(),
        (Value::Vector(a), Value::Vector(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits())
        }
        _ => a == b,
    }
}

/// Reads every block back: all rows by batch, then some rows by their key, one value at a time.
/// `each` gets every value of every batch.
fn check(case: &Case, blocks: &[EncodedBlock], rng: &mut TestRng, mut each: impl FnMut(&Value)) {
    let mut picked: Vec<usize> = if case.rows.len() <= LOOKUPS {
        (0..case.rows.len()).collect()
    } else {
        (0..LOOKUPS)
            .map(|_| rng.below(case.rows.len() as u64) as usize)
            .collect()
    };
    picked.sort_unstable();
    let sealer = TestSealer::default();
    let mut first = 0;
    for block in blocks {
        let source = Behind(&block.bytes[block.stats.block_len as usize..]);
        let mut scratch = Vec::new();
        let reader = BlockReader::open(&block.bytes, Some(&sealer), &mut scratch)
            .unwrap()
            .with_long_values(&source);
        let header = reader.header();
        assert_eq!(header.rows, block.stats.rows);
        assert_eq!(header.table, case.schema.table);
        assert_eq!(
            header.columns.len(),
            INTERNAL_COLUMNS + case.schema.columns.len()
        );
        let rows = &case.rows[first..first + header.rows as usize];
        let columns = &header.columns[INTERNAL_COLUMNS..];

        let mut meta = Vec::new();
        for (batch, rows) in rows.chunks(BATCH_ROWS).enumerate() {
            reader.read_meta(batch, &mut meta).unwrap();
            let expected: Vec<RowMeta> = rows.iter().map(|row| row.meta).collect();
            assert!(meta == expected, "batch {batch} from row {first}: meta");
            for (at, (column, def)) in columns.iter().zip(&case.schema.columns).enumerate() {
                assert_eq!((column.id, column.ty), (def.id, def.ty));
                let mut out = ColumnVector::new(def.ty);
                reader.read_batch(def.id, batch, &mut out).unwrap();
                assert_eq!(out.len(), rows.len());
                for (row, expected) in rows.iter().enumerate() {
                    let value = out.get(row).unwrap();
                    assert!(
                        same(&value, &expected.values[at]),
                        "{:?} {:?}, batch {batch} row {row} from row {first}",
                        def.id,
                        def.ty
                    );
                    each(&value);
                }
            }
        }

        let here = picked
            .iter()
            .filter(|&&row| (first..first + rows.len()).contains(&row));
        for &row in here {
            let expected = &case.rows[row];
            let key = key_of(&case.schema, expected);
            let found = reader
                .find(expected.meta.branch, &key, expected.meta.seq)
                .unwrap();
            assert_eq!(found, Some((row - first) as u32), "row {row}");
            let absent = reader.find(BranchId(5), &key, expected.meta.seq).unwrap();
            assert_eq!(absent, None, "row {row}: a branch without rows");
            for (column, value) in columns.iter().zip(&expected.values) {
                let read = reader.read_value(column.id, (row - first) as u32).unwrap();
                assert!(same(&read, value), "{:?} of row {row}", column.id);
            }
        }
        first += rows.len();
    }
    assert_eq!(first, case.rows.len());
}

#[test]
fn every_row_comes_back_with_the_same_bits() {
    // Column entries by encoding id, over the whole run.
    let chosen: RefCell<BTreeMap<u16, usize>> = RefCell::default();
    for_each_seed(SEEDS, |seed| {
        let case = case(seed);
        let blocks = write(&case);
        for block in &blocks {
            for column in &block.stats.columns {
                *chosen.borrow_mut().entry(column.encoding.0).or_default() += 1;
            }
        }
        check(&case, &blocks, &mut TestRng::new(seed ^ 0x5EED), |_| {});
    });

    let chosen = chosen.into_inner();
    println!("columns of all blocks by encoding:");
    for encoding in all() {
        let count = chosen.get(&encoding.id().0).copied().unwrap_or(0);
        let never = if count == 0 { "  (never chosen)" } else { "" };
        println!(
            "  {:>2} {:<9} {count}{never}",
            encoding.id().0,
            encoding.name()
        );
    }
}

// ---------------------------------------------------------------------------------------------
// The same with the scalar kernels.

/// The seed of the table whose blocks two processes compare.
const HASHED_SEED: u64 = 77;
/// Set in the child process.
const CHILD: &str = "PROP_BLOCK_CHILD";
const HASH_LINE: &str = "hash of blocks and rows: ";

/// FNV-1a, 64 bits (Fowler, Noll and Vo).
fn feed(hash: &mut u64, bytes: &[u8]) {
    for &byte in bytes {
        *hash = (*hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3);
    }
}

/// The hash of the blocks of one table of every type, written and read hot and cold, sealed and
/// not, and of every value read back.
fn hash_of_blocks_and_rows() -> u64 {
    let mut rng = TestRng::new(HASHED_SEED);
    let column = |id, ty, nullable| ColumnDef {
        id: ColumnId(id),
        ty,
        nullable,
        missing: None,
    };
    let mut columns = vec![column(1, ColumnType::I64, false)];
    columns.extend(
        (2..)
            .zip(TYPES)
            .map(|(id, ty)| column(id, ty, ty != ColumnType::Bool)),
    );
    let schema = TableSchema {
        table: TableId(7),
        version: 1,
        columns,
        key: vec![ColumnId(1)],
        key_desc: Vec::new(),
        domain_column: None,
        block_bytes: 65_536,
    };
    let rows = rows(&mut rng, &schema, 3_000);
    let mut case = Case {
        schema,
        rows,
        temperature: Temperature::Hot,
        sealed: false,
        target: 64 << 10,
        long_value_limit: 256,
    };
    let mut hash = 0xCBF2_9CE4_8422_2325;
    for (temperature, sealed) in [
        (Temperature::Hot, false),
        (Temperature::Hot, true),
        (Temperature::Cold, false),
        (Temperature::Cold, true),
    ] {
        (case.temperature, case.sealed) = (temperature, sealed);
        let blocks = write(&case);
        for block in &blocks {
            feed(&mut hash, &block.bytes);
        }
        check(&case, &blocks, &mut rng, |value| match value {
            Value::F32(v) => feed(&mut hash, &v.to_le_bytes()),
            Value::F64(v) => feed(&mut hash, &v.to_le_bytes()),
            Value::Vector(v) => v.iter().for_each(|v| feed(&mut hash, &v.to_le_bytes())),
            other => feed(&mut hash, format!("{other:?}").as_bytes()),
        });
    }
    hash
}

#[test]
fn scalar_kernels_give_the_same_blocks_and_rows() {
    let hash = format!("{:016x}", hash_of_blocks_and_rows());
    if std::env::var_os(CHILD).is_some() {
        println!("{HASH_LINE}{hash}");
        return;
    }
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "scalar_kernels_give_the_same_blocks_and_rows",
            "--nocapture",
        ])
        .env("KERNELS", "scalar")
        .env(CHILD, "1")
        .output()
        .unwrap();
    let printed = String::from_utf8_lossy(&child.stdout);
    assert!(
        child.status.success(),
        "the child process failed:\n{printed}{}",
        String::from_utf8_lossy(&child.stderr)
    );
    let theirs = printed
        .lines()
        .find_map(|line| line.split_once(HASH_LINE))
        .unwrap_or_else(|| panic!("the child printed no hash:\n{printed}"));
    assert_eq!(theirs.1.trim(), hash, "KERNELS=scalar, seed {HASHED_SEED}");
}
