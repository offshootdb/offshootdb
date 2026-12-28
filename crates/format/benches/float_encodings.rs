//! The group `float_encodings`: decoding of ALP, ALP-RD and the frame of reference of decimals.
//! `decode` is a whole column of 65,536 rows, batch by batch, in bytes of raw values per second.
//! `decode_one` is one value at a random row.

use base::{ColumnData, ColumnType, ColumnVector, Result, Value};
use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use format::block::EncodingId;
use format::encoding::column::ColumnView;
use format::encoding::{Encoding, by_id, decimal};
use std::hint::black_box;
use testkit::TestRng;

const ROWS: usize = 65_536;
/// The seed of the values and of the rows that are read alone.
const SEED: u64 = 1;

enum Decoder {
    Floats(&'static dyn Encoding),
    Decimals,
}

impl Decoder {
    fn batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
        match self {
            Decoder::Floats(encoding) => encoding.decode_batch(data, batch, out),
            Decoder::Decimals => decimal::decode_batch(data, batch, out),
        }
    }

    fn one(&self, data: &[u8], row: u32) -> Result<Value> {
        match self {
            Decoder::Floats(encoding) => encoding.decode_one(data, row),
            Decoder::Decimals => decimal::decode_one(data, row),
        }
    }
}

struct Case {
    name: &'static str,
    decoder: Decoder,
    ty: ColumnType,
    /// The bytes of the values before encoding.
    raw: u64,
    data: Vec<u8>,
}

fn doubles(name: &'static str, id: EncodingId, values: Vec<f64>) -> Case {
    let encoding = by_id(id).unwrap();
    let raw = 8 * values.len() as u64;
    let column = ColumnVector {
        data: ColumnData::F64(values),
        validity: None,
    };
    let mut data = Vec::new();
    encoding.encode(&column, &mut data).unwrap();
    Case {
        name,
        decoder: Decoder::Floats(encoding),
        ty: ColumnType::F64,
        raw,
        data,
    }
}

/// Prices of 2 decimals, below 100,000.
fn prices(rng: &mut TestRng) -> Vec<f64> {
    (0..ROWS)
        .map(|_| rng.below(10_000_000) as f64 / 100.0)
        .collect()
}

/// Readings that drift from 20, each rounded to 1, 2, 3 or 4 decimals. The number of decimals is
/// drawn for every reading, so that it cannot fall in step with the batches the writer samples.
fn readings(rng: &mut TestRng) -> Vec<f64> {
    let mut units = 200_000i64;
    (0..ROWS)
        .map(|_| {
            units += rng.below(201) as i64 - 100;
            let decimals = 1 + rng.below(4) as u32;
            let rounded = units / 10i64.pow(4 - decimals);
            rounded as f64 / 10i64.pow(decimals) as f64
        })
        .collect()
}

/// Doubles below 1 that use all 53 bits.
fn random_doubles(rng: &mut TestRng) -> Vec<f64> {
    (0..ROWS)
        .map(|_| (rng.next_u64() >> 11) as f64 / 9_007_199_254_740_992.0)
        .collect()
}

/// Amounts below 10^12 in a decimal of precision 18.
fn decimals(rng: &mut TestRng) -> Case {
    let values: Vec<i128> = (0..ROWS)
        .map(|_| i128::from(rng.below(1_000_000_000_000)))
        .collect();
    let raw = 16 * values.len() as u64;
    let column = ColumnVector {
        data: ColumnData::Decimal(values),
        validity: None,
    };
    let mut data = Vec::new();
    decimal::encode(&column, &mut data).unwrap();
    Case {
        name: "decimals",
        decoder: Decoder::Decimals,
        ty: ColumnType::Decimal {
            precision: 18,
            scale: 2,
        },
        raw,
        data,
    }
}

fn float_encodings(c: &mut Criterion) {
    let mut group = c.benchmark_group("float_encodings");
    let mut rng = TestRng::new(SEED);
    let (first, second) = (prices(&mut rng), readings(&mut rng));
    let cases = [
        doubles("prices", EncodingId::ALP, first.clone()),
        doubles("readings", EncodingId::ALP, second.clone()),
        doubles("random", EncodingId::ALP_RD, random_doubles(&mut rng)),
        decimals(&mut rng),
        doubles("prices_squeezed", EncodingId::SQUEEZED, first),
        doubles("readings_squeezed", EncodingId::SQUEEZED, second),
    ];
    let rows: Vec<u32> = (0..4_096).map(|_| rng.below(ROWS as u64) as u32).collect();
    for case in &cases {
        let batches = ColumnView::parse(&case.data).unwrap().batches();
        let mut out = ColumnVector::new(case.ty);
        group.throughput(Throughput::Bytes(case.raw));
        group.bench_function(format!("decode/{}", case.name), |b| {
            b.iter(|| {
                for batch in 0..batches {
                    let data = black_box(case.data.as_slice());
                    case.decoder.batch(data, batch, &mut out).unwrap();
                    black_box(&out);
                }
            });
        });
        let mut rows = rows.iter().cycle();
        group.throughput(Throughput::Elements(1));
        group.bench_function(format!("decode_one/{}", case.name), |b| {
            b.iter(|| {
                let data = black_box(case.data.as_slice());
                case.decoder.one(data, *rows.next().unwrap()).unwrap()
            });
        });
    }
    group.finish();
}

criterion_group!(benches, float_encodings);
criterion_main!(benches);
