//! One group per kernel, every version that this machine can run. A version is measured under its
//! own name, so a run compares it with the plain loop of the same run, and `--save before` of
//! `cargo xtask bench` compares it with an earlier run.
//!
//! `kernel_unpack` and `kernel_delta` count bytes of output, `kernel_filter` values compared and
//! `kernel_keycmp` bytes compared, or pairs for the mixed one. `kernel_fsst` codes,
//! `kernel_utf8` bytes, and `kernel_lookup` and `kernel_widen` rows.

use criterion::measurement::WallTime;
use criterion::{
    BenchmarkGroup, BenchmarkId, Criterion, Throughput, criterion_group, criterion_main,
};
use kernels::filter::{self, CmpOp, Comparable, WORDS};
use kernels::unpack::{self, Lane, VALUES};
use kernels::{delta, fsst, keycmp, lookup, utf8, widen};
use std::hint::black_box;
use std::time::Duration;
use testkit::TestRng;

/// The same input for every version and every run.
const SEED: u64 = 1;
/// The widths measured, each where the lane holds it.
const WIDTHS: [u8; 9] = [1, 3, 7, 8, 13, 16, 21, 33, 64];

fn unpack_lane<L: Lane>(group: &mut BenchmarkGroup<'_, WallTime>, lane: &str) {
    let mut rng = TestRng::new(SEED);
    group.throughput(Throughput::Bytes(VALUES as u64 * u64::from(L::BITS / 8)));
    for width in WIDTHS.into_iter().filter(|&width| width <= L::BITS) {
        let packed = rng.bytes(unpack::packed_bytes(width));
        let reference = L::from_u64(rng.next_u64());
        for version in unpack::versions() {
            let id = BenchmarkId::new(format!("{}/{lane}", version.name()), width);
            group.bench_function(id, |b| {
                let mut out = [L::default(); VALUES];
                b.iter(|| {
                    let packed = black_box(packed.as_slice());
                    version
                        .unpack(black_box(width), reference, packed, &mut out)
                        .unwrap();
                    black_box(&out);
                });
            });
        }
    }
}

fn kernel_unpack(c: &mut Criterion) {
    let mut group = c.benchmark_group("kernel_unpack");
    unpack_lane::<u16>(&mut group, "u16");
    unpack_lane::<u32>(&mut group, "u32");
    unpack_lane::<u64>(&mut group, "u64");
    group.finish();
}

fn delta_lane<L: Lane>(group: &mut BenchmarkGroup<'_, WallTime>, lane: &str) {
    let mut rng = TestRng::new(SEED);
    let bases: Vec<L> = (0..VALUES / usize::from(L::BITS))
        .map(|_| L::from_u64(rng.next_u64()))
        .collect();
    let deltas: [L; VALUES] = std::array::from_fn(|_| L::from_u64(rng.next_u64()));
    group.throughput(Throughput::Bytes(VALUES as u64 * u64::from(L::BITS / 8)));
    for version in delta::versions() {
        group.bench_function(BenchmarkId::new(version.name(), lane), |b| {
            let mut out = [L::default(); VALUES];
            b.iter(|| {
                let bases = black_box(bases.as_slice());
                version
                    .undelta(bases, black_box(&deltas), &mut out)
                    .unwrap();
                black_box(&out);
            });
        });
    }
}

fn kernel_delta(c: &mut Criterion) {
    let mut group = c.benchmark_group("kernel_delta");
    delta_lane::<u16>(&mut group, "u16");
    delta_lane::<u32>(&mut group, "u32");
    delta_lane::<u64>(&mut group, "u64");
    group.finish();
}

/// `values` around `with`, so that each operator holds for some and not for others.
fn filter_type<V: Comparable>(
    group: &mut BenchmarkGroup<'_, WallTime>,
    name: &str,
    values: &[V],
    with: V,
) {
    group.throughput(Throughput::Elements(values.len() as u64));
    for op in [CmpOp::Eq, CmpOp::Lt, CmpOp::Ge] {
        for version in filter::versions() {
            let id = BenchmarkId::new(format!("{}/{name}", version.name()), format!("{op:?}"));
            group.bench_function(id, |b| {
                let mut out = [0; WORDS];
                b.iter(|| {
                    let values = black_box(values);
                    version
                        .compare(black_box(op), values, black_box(with), &mut out)
                        .unwrap();
                    black_box(&out);
                });
            });
        }
    }
}

fn kernel_filter(c: &mut Criterion) {
    let mut group = c.benchmark_group("kernel_filter");
    let mut rng = TestRng::new(SEED);
    // Whole numbers from -4 to 3, and among the floats a few NaN and negative zeros.
    let small: Vec<i16> = (0..filter::MAX_VALUES)
        .map(|_| rng.below(8) as i16 - 4)
        .collect();
    let floats: Vec<f64> = small
        .iter()
        .map(|&v| match rng.below(64) {
            0 => f64::NAN,
            1 => -0.0,
            _ => f64::from(v),
        })
        .collect();
    let i32s: Vec<i32> = small.iter().map(|&v| i32::from(v)).collect();
    let i64s: Vec<i64> = small.iter().map(|&v| i64::from(v)).collect();
    let f32s: Vec<f32> = floats.iter().map(|&v| v as f32).collect();
    filter_type(&mut group, "i16", &small, 0);
    filter_type(&mut group, "i32", &i32s, 0);
    filter_type(&mut group, "i64", &i64s, 0);
    filter_type(&mut group, "f32", &f32s, 0.0);
    filter_type(&mut group, "f64", &floats, 0.0);
    group.finish();
}

/// Two strings of `len` bytes that differ first at `at`.
fn pair(rng: &mut TestRng, len: usize, at: usize) -> (Vec<u8>, Vec<u8>) {
    let a = rng.bytes(len);
    let mut b = a.clone();
    b[at] = !b[at];
    (a, b)
}

fn kernel_keycmp(c: &mut Criterion) {
    let mut group = c.benchmark_group("kernel_keycmp");
    let mut rng = TestRng::new(SEED);
    // The difference in the last byte, then one near the start of a long string.
    for (len, at) in [
        (8, 7),
        (15, 14),
        (32, 31),
        (64, 63),
        (256, 255),
        (2048, 2047),
        (64, 3),
    ] {
        let (a, b) = pair(&mut rng, len, at);
        group.throughput(Throughput::Bytes(at as u64 + 1));
        for version in keycmp::versions() {
            let id = BenchmarkId::new(version.name(), format!("len{len}_at{at}"));
            group.bench_function(id, |bench| {
                bench.iter(|| version.compare(black_box(a.as_slice()), black_box(b.as_slice())));
            });
        }
    }
    // Keys of 1 to 48 bytes with the difference anywhere, so that no branch is easy to guess.
    let pairs: Vec<(Vec<u8>, Vec<u8>)> = (0..256)
        .map(|_| {
            let len = rng.range(1, 49);
            let at = rng.below(len);
            pair(&mut rng, len as usize, at as usize)
        })
        .collect();
    group.throughput(Throughput::Elements(pairs.len() as u64));
    for version in keycmp::versions() {
        group.bench_function(BenchmarkId::new(version.name(), "mixed_1_to_48"), |bench| {
            bench.iter(|| {
                for (a, b) in &pairs {
                    black_box(version.compare(black_box(a), black_box(b)));
                }
            });
        });
    }
    group.finish();
}

/// Text-like codes: symbols of mostly 1 to 3 bytes, and one code in `every` an escape.
fn kernel_fsst(c: &mut Criterion) {
    let mut group = c.benchmark_group("kernel_fsst");
    let mut rng = TestRng::new(SEED);
    let (mut words, mut lens) = ([0; 256], [0; 256]);
    for (word, len) in words.iter_mut().zip(&mut lens) {
        *word = rng.next_u64();
        *len = [1, 1, 2, 2, 2, 2, 3, 4][rng.below(8) as usize];
    }
    let symbols = fsst::Symbols::new(&words, &lens).unwrap();
    for (name, every, len) in [
        ("escapes_1_in_7", 7, 200),
        ("escapes_1_in_30", 30, 200),
        ("short_values", 30, 10),
    ] {
        let (mut codes, mut lengths) = (Vec::new(), Vec::new());
        while codes.len() < 32 << 10 {
            let start = codes.len();
            while codes.len() - start < len {
                if rng.below(every) == 0 {
                    codes.push(fsst::ESCAPE);
                }
                codes.push(rng.below(255) as u8);
            }
            lengths.push((codes.len() - start) as u32);
        }
        group.throughput(Throughput::Elements(codes.len() as u64));
        for version in fsst::versions() {
            group.bench_function(BenchmarkId::new(version.name(), name), |bench| {
                let (mut bytes, mut ends) = (Vec::new(), Vec::new());
                bench.iter(|| {
                    bytes.clear();
                    ends.clear();
                    let codes = black_box(codes.as_slice());
                    version
                        .expand(&symbols, codes, &lengths, 1 << 20, &mut bytes, &mut ends)
                        .unwrap();
                    black_box((&bytes, &ends));
                });
            });
        }
    }
    group.finish();
}

/// Dictionaries that fit one, two and four registers of 512 bits, and one that fits none.
fn kernel_lookup(c: &mut Criterion) {
    let mut group = c.benchmark_group("kernel_lookup");
    group.throughput(Throughput::Elements(VALUES as u64));
    for entries in [6, 14, 30, 260] {
        let mut rng = TestRng::new(SEED);
        let words: Vec<[u8; 8]> = (0..entries).map(|_| rng.next_u64().to_le_bytes()).collect();
        let codes: Vec<u16> = (0..VALUES).map(|_| rng.below(entries) as u16).collect();
        for version in lookup::versions() {
            group.bench_function(BenchmarkId::new(version.name(), entries), |b| {
                let mut out: Vec<f64> = Vec::with_capacity(VALUES);
                b.iter(|| {
                    out.clear();
                    version
                        .append(black_box(&words), black_box(&codes), &mut out)
                        .unwrap();
                    black_box(&out);
                });
            });
        }
    }
    group.finish();
}

fn kernel_widen(c: &mut Criterion) {
    let mut group = c.benchmark_group("kernel_widen");
    group.throughput(Throughput::Elements(VALUES as u64));
    let mut rng = TestRng::new(SEED);
    let differences: Vec<u64> = (0..VALUES).map(|_| rng.below(1 << 20)).collect();
    for version in widen::versions() {
        group.bench_function(version.name(), |b| {
            let mut out = Vec::with_capacity(VALUES);
            b.iter(|| {
                out.clear();
                version.append(black_box(-500), black_box(&differences), &mut out);
                black_box(&out);
            });
        });
    }
    group.finish();
}

/// 32 KB of text: one letter in `every` has two or three bytes.
fn kernel_utf8(c: &mut Criterion) {
    let mut group = c.benchmark_group("kernel_utf8");
    let mut rng = TestRng::new(SEED);
    for (name, every) in [
        ("ascii", u64::MAX),
        ("1_in_50", 50),
        ("1_in_5", 5),
        ("all", 1),
    ] {
        let mut text = String::new();
        while text.len() < 32 << 10 {
            text.push(match rng.below(every) {
                0 => *rng.pick(&['\u{E9}', '\u{44F}', '\u{20AC}', '\u{8A9E}']),
                _ => *rng.pick(&['a', 'e', ' ', 't', 'n']),
            });
        }
        group.throughput(Throughput::Bytes(text.len() as u64));
        for version in utf8::versions() {
            group.bench_function(BenchmarkId::new(version.name(), name), |bench| {
                bench.iter(|| version.is_utf8(black_box(text.as_bytes())));
            });
        }
    }
    group.finish();
}

criterion_group! {
    name = benches;
    // A kernel runs in under ten microseconds, so two seconds hold hundreds of thousands of runs.
    config = Criterion::default()
        .warm_up_time(Duration::from_millis(500))
        .measurement_time(Duration::from_secs(2));
    targets = kernel_unpack, kernel_delta, kernel_filter, kernel_keycmp, kernel_fsst, kernel_utf8,
        kernel_lookup, kernel_widen
}
criterion_main!(benches);
