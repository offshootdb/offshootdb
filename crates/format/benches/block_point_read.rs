//! The group `block_point_read`: one row of one of 1,000 blocks of 64 KB, which are in memory
//! and too many for the CPU's inner caches. The rows asked for are random and exist.
//!
//! `<hot|cold>/8_columns` opens the block, checksum included, finds the key and reads the 8
//! columns of the row one value at a time. `2_columns` reads two of them, `open` only opens, and
//! `find` only finds, in readers that are open already.

use base::{
    BATCH_ROWS, Batch, ColumnDef, ColumnId, ColumnType, ColumnVector, MAIN, Seq, TableId,
    TableSchema, Value,
};
use criterion::{Criterion, criterion_group, criterion_main};
use format::block::INTERNAL_COLUMNS;
use format::encoding::by_id;
use format::{
    BlockReader, BlockSpec, BlockWriter, EncodedBlock, RowBatch, RowMeta, RowOp, Temperature,
};
use std::hint::black_box;
use std::sync::Arc;
use std::time::Duration;
use testkit::TestRng;

const TARGET: u32 = 64 << 10;
const BLOCKS: usize = 1_000;
/// Lookups made up before the measurement, more than the caches hold the data of.
const PICKS: usize = 1 << 16;
/// The two columns of the narrow read: a float and a text of its own in every row.
const TWO: [u32; 2] = [4, 7];

type Maker = fn(i64, &mut TestRng) -> Value;

const WORDS: [&str; 12] = [
    "order",
    "parcel",
    "left",
    "with",
    "the",
    "neighbour",
    "at",
    "door",
    "please",
    "ring",
    "before",
    "noon",
];

/// The table of `block_decode`: a type and made-up values for each column. The first is the key.
const COLUMNS: [(ColumnType, Maker); 8] = [
    (ColumnType::I64, |row, _| Value::I64(row)),
    (ColumnType::TimestampTz, |row, rng| {
        let jitter = rng.below(1_000_000) as i64;
        Value::TimestampTz(800_000_000_000_000 + row * 1_000_000 + jitter)
    }),
    (ColumnType::I32, |_, rng| {
        if rng.chance(0.05) {
            Value::Null
        } else {
            Value::I32(1 + rng.below(40) as i32)
        }
    }),
    (ColumnType::F64, |_, rng| {
        Value::F64(rng.below(100_000) as f64 / 100.0)
    }),
    (ColumnType::Bool, |_, rng| Value::Bool(rng.chance(0.3))),
    (ColumnType::Text, |_, rng| {
        const STATES: [&str; 5] = ["new", "paid", "shipped", "delivered", "returned"];
        Value::Text((*rng.pick(&STATES)).into())
    }),
    (ColumnType::Text, |_, rng| {
        if rng.chance(0.1) {
            return Value::Null;
        }
        let words: Vec<&str> = (0..2 + rng.below(9)).map(|_| *rng.pick(&WORDS)).collect();
        Value::Text(words.join(" ").into())
    }),
    (ColumnType::Uuid, |_, rng| {
        let mut id = [0; 16];
        id[..8].copy_from_slice(&rng.next_u64().to_le_bytes());
        id[8..].copy_from_slice(&rng.next_u64().to_le_bytes());
        Value::Uuid(id)
    }),
];

fn schema() -> TableSchema {
    TableSchema {
        table: TableId(1),
        version: 1,
        columns: (1..)
            .zip(COLUMNS)
            .map(|(id, (ty, _))| ColumnDef {
                id: ColumnId(id),
                ty,
                nullable: id > 1,
                missing: None,
            })
            .collect(),
        key: vec![ColumnId(1)],
        key_desc: Vec::new(),
        domain_column: None,
        block_bytes: TARGET,
    }
}

/// One row to read: its block, its key and its place in the block.
struct Pick {
    block: usize,
    key: [Value; 1],
    row: u32,
}

/// The encoding of each column of a block, the internal ones left out.
fn names(block: &EncodedBlock) -> Vec<&'static str> {
    let columns = block.stats.columns.iter().skip(INTERNAL_COLUMNS);
    columns
        .map(|column| by_id(column.encoding).unwrap().name())
        .collect()
}

/// `BLOCKS` blocks of rows with keys that count up, and the lookups to make in them.
fn case(temperature: Temperature) -> (Vec<Vec<u8>>, Vec<Pick>) {
    let schema = Arc::new(schema());
    let spec = BlockSpec {
        target_bytes: TARGET,
        temperature,
        long_value_limit: 8_192,
    };
    let mut writer = BlockWriter::new(schema.clone(), spec);
    let mut rng = TestRng::new(1);
    let (mut blocks, mut held, mut row) = (Vec::new(), Vec::new(), 0);
    let mut first = 0;
    let mut encodings = Vec::new();
    while blocks.len() < BLOCKS {
        if writer.is_full() {
            let block = writer.finish(None).unwrap();
            held.push((first, block.stats.rows));
            first += i64::from(block.stats.rows);
            if blocks.is_empty() {
                encodings = names(&block);
            }
            blocks.push(block.bytes);
            continue;
        }
        let mut values: Vec<ColumnVector> = schema
            .columns
            .iter()
            .map(|def| ColumnVector::new(def.ty))
            .collect();
        let mut meta = Vec::with_capacity(BATCH_ROWS);
        for _ in 0..BATCH_ROWS {
            for (values, (_, make)) in values.iter_mut().zip(COLUMNS) {
                values.push(&make(row, &mut rng)).unwrap();
            }
            meta.push(RowMeta {
                branch: MAIN,
                seq: Seq(row as u64 + 1),
                op: RowOp::Put,
            });
            row += 1;
        }
        let batch = Batch {
            rows: BATCH_ROWS,
            columns: values,
            selection: None,
        };
        writer.push(&RowBatch { meta, batch }).unwrap();
    }
    let picks: Vec<Pick> = (0..PICKS)
        .map(|_| {
            let block = rng.below(BLOCKS as u64) as usize;
            let (first, rows) = held[block];
            let row = rng.below(u64::from(rows)) as u32;
            Pick {
                block,
                key: [Value::I64(first + i64::from(row))],
                row,
            }
        })
        .collect();
    println!(
        "{temperature:?}: {BLOCKS} blocks, {} bytes, {first} rows, the first as {encodings:?}",
        blocks.iter().map(Vec::len).sum::<usize>()
    );
    (blocks, picks)
}

/// `count-touched`, which `cargo xtask bench` turns on, keeps every slice a view hands out.
fn forget_touched() {
    #[cfg(feature = "count-touched")]
    format::encoding::column::touched::reset();
}

/// The row of a pick. A pick that is not found would make the numbers mean nothing.
fn find(reader: &BlockReader<'_>, pick: &Pick) -> u32 {
    let row = reader.find(MAIN, &pick.key, Seq(u64::MAX >> 1)).unwrap();
    assert_eq!(row, Some(pick.row));
    pick.row
}

fn point(block: &[u8], pick: &Pick, columns: &[u32], scratch: &mut Vec<u8>) {
    let reader = BlockReader::open(black_box(block), None, scratch).unwrap();
    let row = find(&reader, pick);
    for &column in columns {
        black_box(reader.read_value(ColumnId(column), row).unwrap());
    }
}

fn block_point_read(c: &mut Criterion) {
    let mut group = c.benchmark_group("block_point_read");
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));

    for (name, temperature) in [("hot", Temperature::Hot), ("cold", Temperature::Cold)] {
        let (blocks, picks) = case(temperature);
        let mut picks = picks.iter().cycle();
        let mut next = move || {
            forget_touched();
            picks.next().unwrap()
        };
        let mut scratch = Vec::new();

        let all: Vec<u32> = (1..=COLUMNS.len() as u32).collect();
        for (columns, read) in [("8_columns", &all[..]), ("2_columns", &TWO[..])] {
            group.bench_function(format!("{name}/{columns}"), |b| {
                b.iter(|| {
                    let pick = next();
                    point(&blocks[pick.block], pick, read, &mut scratch);
                });
            });
        }
        group.bench_function(format!("{name}/open"), |b| {
            b.iter(|| {
                let block = &blocks[next().block];
                let reader = BlockReader::open(black_box(block), None, &mut scratch).unwrap();
                black_box(reader.header().rows);
            });
        });

        // Blocks that are not sealed use no scratch, but every reader borrows one.
        let mut scratches = vec![Vec::new(); BLOCKS];
        let readers: Vec<BlockReader<'_>> = blocks
            .iter()
            .zip(&mut scratches)
            .map(|(block, scratch)| BlockReader::open(block, None, scratch).unwrap())
            .collect();
        group.bench_function(format!("{name}/find"), |b| {
            b.iter(|| {
                let pick = next();
                black_box(find(&readers[pick.block], pick));
            });
        });
    }
    group.finish();
}

criterion_group!(benches, block_point_read);
criterion_main!(benches);
