//! The group `block_decode`: opening blocks of 64 KB, checksum included, and decoding every batch
//! of their columns. The throughput is in bytes of the values that are decoded: the width of a
//! value of fixed width, the length of a text, nothing for a NULL.
//!
//! `hot/mixed` and `cold/mixed` decode all columns of a table of 8 columns. `hot/<column>`
//! decodes one of them, from blocks of a table of a key and that column alone. The internal
//! columns are in every block and are not decoded.

use base::{
    BATCH_ROWS, Batch, ColumnDef, ColumnId, ColumnType, ColumnVector, MAIN, Seq, TableId,
    TableSchema, Value,
};
use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use format::block::INTERNAL_COLUMNS;
use format::encoding::by_id;
use format::{BlockReader, BlockSpec, BlockWriter, RowBatch, RowMeta, RowOp, Temperature};
use std::hint::black_box;
use std::sync::Arc;
use std::time::Duration;
use testkit::TestRng;

const TARGET: u32 = 64 << 10;
const BLOCKS: usize = 16;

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

/// The mixed table: a name, a type and made-up values for each column.
const COLUMNS: [(&str, ColumnType, Maker); 8] = [
    ("counter", ColumnType::I64, |row, _| Value::I64(row)),
    ("time", ColumnType::TimestampTz, |row, rng| {
        let jitter = rng.below(1_000_000) as i64;
        Value::TimestampTz(800_000_000_000_000 + row * 1_000_000 + jitter)
    }),
    ("quantity", ColumnType::I32, |_, rng| {
        if rng.chance(0.05) {
            Value::Null
        } else {
            Value::I32(1 + rng.below(40) as i32)
        }
    }),
    ("price", ColumnType::F64, |_, rng| {
        Value::F64(rng.below(100_000) as f64 / 100.0)
    }),
    ("flag", ColumnType::Bool, |_, rng| {
        Value::Bool(rng.chance(0.3))
    }),
    ("status", ColumnType::Text, |_, rng| {
        const STATES: [&str; 5] = ["new", "paid", "shipped", "delivered", "returned"];
        Value::Text((*rng.pick(&STATES)).into())
    }),
    ("note", ColumnType::Text, |_, rng| {
        if rng.chance(0.1) {
            return Value::Null;
        }
        let words: Vec<&str> = (0..2 + rng.below(9)).map(|_| *rng.pick(&WORDS)).collect();
        Value::Text(words.join(" ").into())
    }),
    ("uuid", ColumnType::Uuid, |_, rng| {
        let mut id = [0; 16];
        id[..8].copy_from_slice(&rng.next_u64().to_le_bytes());
        id[8..].copy_from_slice(&rng.next_u64().to_le_bytes());
        Value::Uuid(id)
    }),
];

/// The bytes of a value that a decode gives.
fn width(value: &Value) -> u64 {
    match value {
        Value::Null => 0,
        Value::Bool(_) => 1,
        Value::I32(_) => 4,
        Value::I64(_) | Value::TimestampTz(_) | Value::F64(_) => 8,
        Value::Uuid(_) => 16,
        Value::Text(text) => text.len() as u64,
        other => unimplemented!("M03-S10 measures no {other:?}"),
    }
}

/// A table of `columns`, the first of them its key.
fn schema(columns: &[(&str, ColumnType, Maker)]) -> TableSchema {
    TableSchema {
        table: TableId(1),
        version: 1,
        columns: (1..)
            .zip(columns)
            .map(|(id, &(_, ty, _))| ColumnDef {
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

/// Blocks of one table, the columns to decode, and the bytes of their values.
struct Case {
    /// The encoding of each decoded column in the first block.
    encodings: Vec<&'static str>,
    blocks: Vec<Vec<u8>>,
    decoded: Vec<(ColumnId, ColumnType)>,
    bytes: u64,
}

/// `BLOCKS` blocks of rows of `columns`. The values of the columns from `decoded_from` on are
/// decoded and counted.
fn case(
    columns: &[(&str, ColumnType, Maker)],
    decoded_from: usize,
    temperature: Temperature,
) -> Case {
    let schema = Arc::new(schema(columns));
    let spec = BlockSpec {
        target_bytes: TARGET,
        temperature,
        long_value_limit: 8_192,
    };
    let mut writer = BlockWriter::new(schema.clone(), spec);
    let mut rng = TestRng::new(1);
    let (mut blocks, mut widths, mut row, mut rows) = (Vec::new(), Vec::new(), 0, 0);
    let mut encodings = Vec::new();
    while blocks.len() < BLOCKS {
        if writer.is_full() {
            let block = writer.finish(None).unwrap();
            if blocks.is_empty() {
                let columns = block.stats.columns.iter();
                encodings = columns
                    .skip(INTERNAL_COLUMNS + decoded_from)
                    .map(|column| by_id(column.encoding).unwrap().name())
                    .collect();
            }
            rows += block.stats.rows as usize;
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
            let mut decoded = 0;
            for (at, (values, &(_, _, make))) in values.iter_mut().zip(columns).enumerate() {
                let value = make(row, &mut rng);
                if at >= decoded_from {
                    decoded += width(&value);
                }
                values.push(&value).unwrap();
            }
            widths.push(decoded);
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
    Case {
        encodings,
        blocks,
        decoded: schema.columns[decoded_from..]
            .iter()
            .map(|def| (def.id, def.ty))
            .collect(),
        bytes: widths[..rows].iter().sum(),
    }
}

/// `count-touched`, which `cargo xtask bench` turns on, keeps every slice a view hands out.
fn forget_touched() {
    #[cfg(feature = "count-touched")]
    format::encoding::column::touched::reset();
}

fn decode(case: &Case, out: &mut [ColumnVector]) {
    let mut scratch = Vec::new();
    for block in &case.blocks {
        forget_touched();
        let reader = BlockReader::open(black_box(block), None, &mut scratch).unwrap();
        for batch in 0..reader.header().batches() {
            for (&(column, _), out) in case.decoded.iter().zip(&mut *out) {
                reader.read_batch(column, batch, out).unwrap();
                black_box(&*out);
            }
        }
    }
}

fn block_decode(c: &mut Criterion) {
    let mut group = c.benchmark_group("block_decode");
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));

    let mut cases = vec![
        ("hot/mixed".to_string(), case(&COLUMNS, 0, Temperature::Hot)),
        (
            "cold/mixed".to_string(),
            case(&COLUMNS, 0, Temperature::Cold),
        ),
    ];
    for column in COLUMNS {
        let name = format!("hot/{}", column.0);
        cases.push((name, case(&[COLUMNS[0], column], 1, Temperature::Hot)));
    }
    for (name, case) in cases {
        let size: usize = case.blocks.iter().map(Vec::len).sum();
        println!(
            "{name}: {BLOCKS} blocks, {size} bytes, {} bytes of values, the first as {:?}",
            case.bytes, case.encodings
        );
        let mut out: Vec<ColumnVector> = case
            .decoded
            .iter()
            .map(|&(_, ty)| ColumnVector::new(ty))
            .collect();
        group.throughput(Throughput::Bytes(case.bytes));
        group.bench_function(name, |b| b.iter(|| decode(&case, &mut out)));
    }
    group.finish();
}

criterion_group!(benches, block_decode);
criterion_main!(benches);
