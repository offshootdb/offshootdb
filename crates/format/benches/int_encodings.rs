//! The group `int_encodings`: encodings 2 to 7 read a column of 64 batches, batch by batch and
//! one row at a time. The throughput is in bytes of the values that are decoded.
//!
//! `<encoding>_<type>/<shape>` decodes all 64 batches, `..._one/<shape>` reads 1,024 random rows
//! with `decode_one`. Constant holds none of the three shapes and has a shape of its own, and
//! booleans are a column of their own.

use base::{ColumnData, ColumnType, ColumnVector};
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use format::block::EncodingId;
use format::encoding::by_id;
use std::hint::black_box;
use std::time::Duration;
use testkit::TestRng;

const BATCHES: usize = 64;
const ROWS: usize = BATCHES * 1_024;
const SINGLES: usize = 1_024;

/// Numbers from 0 to 999.
fn small(rng: &mut TestRng) -> Vec<i64> {
    (0..ROWS).map(|_| rng.below(1_000) as i64).collect()
}

/// Timestamps in order, each moved by up to three of its steps.
fn timestamps(rng: &mut TestRng, start: i64, step: i64) -> Vec<i64> {
    (0..ROWS as i64)
        .map(|row| start + row * step + rng.below(3 * step as u64) as i64)
        .collect()
}

/// Runs of 1 to 64 rows of numbers from 0 to 999.
fn runs(rng: &mut TestRng) -> Vec<i64> {
    let mut values = Vec::with_capacity(ROWS);
    while values.len() < ROWS {
        let value = rng.below(1_000) as i64;
        let length = 1 + rng.below(64) as usize;
        values.resize(ROWS.min(values.len() + length), value);
    }
    values
}

fn column(ty: ColumnType, data: ColumnData) -> ColumnVector {
    let mut column = ColumnVector::new(ty);
    column.data = data;
    column
}

/// The integer columns of one type: the three shapes, and one value for constant.
fn integers(ty: ColumnType) -> [(&'static str, ColumnVector); 4] {
    let mut rng = TestRng::new(1);
    // Both starts leave room for 65,536 steps below the top of the type.
    let (start, step) = match ty {
        ColumnType::I32 => (1_700_000_000, 10),
        _ => (800_000_000_000_000, 1_000_000),
    };
    let shapes = [
        ("small", small(&mut rng)),
        ("timestamps", timestamps(&mut rng, start, step)),
        ("runs", runs(&mut rng)),
        ("constant", vec![start; ROWS]),
    ];
    shapes.map(|(shape, values)| {
        let data = match ty {
            ColumnType::I32 => ColumnData::I32(values.iter().map(|&v| v as i32).collect()),
            _ => ColumnData::I64(values),
        };
        (shape, column(ty, data))
    })
}

fn booleans() -> [(&'static str, ColumnVector); 2] {
    let mut rng = TestRng::new(1);
    let random = (0..ROWS).map(|_| rng.chance(0.5)).collect();
    let runs = runs(&mut rng).iter().map(|v| v % 2 == 0).collect();
    [("random", random), ("runs", runs)]
        .map(|(shape, values)| (shape, column(ColumnType::Bool, ColumnData::Bool(values))))
}

/// `count-touched`, which `cargo xtask bench` turns on, keeps every slice a view hands out.
fn forget_touched() {
    #[cfg(feature = "count-touched")]
    format::encoding::column::touched::reset();
}

/// The two benchmarks of one encoding on one column.
fn bench(
    c: &mut Criterion,
    id: EncodingId,
    type_name: &str,
    width: usize,
    (shape, column): &(&str, ColumnVector),
) {
    let encoding = by_id(id).unwrap();
    let mut bytes = Vec::new();
    encoding.encode(column, &mut bytes).unwrap();
    let mut rng = TestRng::new(2);
    let rows: Vec<u32> = (0..SINGLES)
        .map(|_| rng.below(ROWS as u64) as u32)
        .collect();
    let mut out = column.clone();

    let mut group = c.benchmark_group("int_encodings");
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));

    let name = format!("{}_{type_name}", encoding.name());
    group.throughput(Throughput::Bytes((ROWS * width) as u64));
    group.bench_function(BenchmarkId::new(&name, shape), |b| {
        b.iter(|| {
            for batch in 0..BATCHES {
                encoding
                    .decode_batch(black_box(&bytes), batch, &mut out)
                    .unwrap();
                black_box(&out);
            }
            forget_touched();
        });
    });
    group.throughput(Throughput::Bytes((SINGLES * width) as u64));
    group.bench_function(BenchmarkId::new(format!("{name}_one"), shape), |b| {
        b.iter(|| {
            for &row in &rows {
                black_box(encoding.decode_one(black_box(&bytes), row).unwrap());
            }
            forget_touched();
        });
    });
    group.finish();
}

fn int_encodings(c: &mut Criterion) {
    for (ty, type_name, width) in [(ColumnType::I32, "i32", 4), (ColumnType::I64, "i64", 8)] {
        let [small, timestamps, runs, constant] = integers(ty);
        bench(c, EncodingId::CONSTANT, type_name, width, &constant);
        for id in [
            EncodingId::BITPACKED,
            EncodingId::FRAME,
            EncodingId::DELTA,
            EncodingId::RUN_LENGTH,
            EncodingId::SQUEEZED,
        ] {
            for data in [&small, &timestamps, &runs] {
                bench(c, id, type_name, width, data);
            }
        }
    }
    for data in &booleans() {
        bench(c, EncodingId::BOOLEAN, "bool", 1, data);
    }
}

criterion_group!(benches, int_encodings);
criterion_main!(benches);
