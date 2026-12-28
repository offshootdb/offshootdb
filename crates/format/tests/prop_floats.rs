//! Properties of ALP, ALP-RD, squeezed floats and both forms of decimals: every value comes back with
//! the same bits, one value reads as its batch does, damaged bytes are refused without a panic,
//! and equal input gives equal bytes.

use base::{Bitmap, ColumnData, ColumnType, ColumnVector, Error, Result, Value};
use format::block::EncodingId;
use format::encoding::column::{ColumnView, PRELUDE_BYTES};
use format::encoding::{Encoding, by_id, decimal};
use testkit::{TestRng, for_each_seed};

const ROWS: [usize; 5] = [1, 1_023, 1_024, 1_025, 5_000];
const FLOATS: [ColumnType; 2] = [ColumnType::F32, ColumnType::F64];
const DECIMAL: ColumnType = ColumnType::Decimal {
    precision: 38,
    scale: 0,
};

#[derive(Clone, Copy, Debug)]
enum Nulls {
    None,
    Some,
    All,
}

const NULLS: [Nulls; 3] = [Nulls::None, Nulls::Some, Nulls::All];

/// Where the floats of a column come from.
#[derive(Clone, Copy, Debug)]
enum Kind {
    /// The float nearest to a decimal with this many places.
    Places(u32),
    /// Any bit pattern, with the edges of the floats far more often than chance would give them.
    Bits,
    /// Prices of two places, one value in a hundred of any bit pattern.
    Outliers,
    /// One value in every row.
    Constant,
    /// Integers above 2^53.
    Integers,
}

/// Zeros, infinities, ends, subnormals, NaN with odd payloads and the limits of exact integers.
const F64_EDGES: [u64; 16] = [
    0x0000_0000_0000_0000,
    0x8000_0000_0000_0000,
    0x7FF0_0000_0000_0000,
    0xFFF0_0000_0000_0000,
    0x7FEF_FFFF_FFFF_FFFF,
    0xFFEF_FFFF_FFFF_FFFF,
    0x0000_0000_0000_0001,
    0x800F_FFFF_FFFF_FFFF,
    0x0010_0000_0000_0000,
    0x7FF8_0000_0000_0000,
    0x7FF8_0000_0000_BEEF,
    0xFFF8_0000_0000_0001,
    0x7FF0_0000_0000_0001,
    0x4340_0000_0000_0000,
    0x4340_0000_0000_0001,
    0xC340_0000_0000_0000,
];
const F32_EDGES: [u64; 16] = [
    0x0000_0000,
    0x8000_0000,
    0x7F80_0000,
    0xFF80_0000,
    0x7F7F_FFFF,
    0xFF7F_FFFF,
    0x0000_0001,
    0x807F_FFFF,
    0x0080_0000,
    0x7FC0_0000,
    0x7FC0_1234,
    0xFFC0_0001,
    0x7F80_0001,
    0x4B80_0000,
    0x4B80_0001,
    0xCB80_0000,
];

/// The decimal form of encoding 4 behind the trait, as `frame.rs` calls it.
struct Decimals;

impl Encoding for Decimals {
    fn id(&self) -> EncodingId {
        EncodingId::FRAME
    }
    fn name(&self) -> &'static str {
        "decimal"
    }
    fn estimate(&self, sample: &ColumnVector) -> Option<usize> {
        decimal::estimate(sample)
    }
    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
        decimal::encode(column, out)
    }
    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
        decimal::decode_batch(data, batch, out)
    }
    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
        decimal::decode_one(data, row)
    }
}

fn alp() -> &'static dyn Encoding {
    by_id(EncodingId::ALP).unwrap()
}

fn alprd() -> &'static dyn Encoding {
    by_id(EncodingId::ALP_RD).unwrap()
}

fn squeezed() -> &'static dyn Encoding {
    by_id(EncodingId::SQUEEZED).unwrap()
}

/// The float of the column type nearest to `n / 10^places`, for `n` below 2^24 and at most 10
/// places, where both parts are exact and so is the rounding of one division.
fn decimal_bits(ty: ColumnType, n: i64, places: u32) -> u64 {
    if ty == ColumnType::F32 {
        let power = (0..places).fold(1.0f32, |p, _| p * 10.0);
        u64::from((n as f32 / power).to_bits())
    } else {
        let power = (0..places).fold(1.0f64, |p, _| p * 10.0);
        (n as f64 / power).to_bits()
    }
}

fn small(rng: &mut TestRng) -> i64 {
    rng.below(2_000_001) as i64 - 1_000_000
}

fn any_bits(rng: &mut TestRng, ty: ColumnType) -> u64 {
    let (edges, mask) = if ty == ColumnType::F32 {
        (&F32_EDGES, u64::from(u32::MAX))
    } else {
        (&F64_EDGES, u64::MAX)
    };
    if rng.chance(0.2) {
        *rng.pick(edges)
    } else {
        rng.next_u64() & mask
    }
}

/// The bits of one value of a kind other than a constant.
fn one_value(rng: &mut TestRng, ty: ColumnType, kind: Kind) -> u64 {
    match kind {
        Kind::Places(places) => decimal_bits(ty, small(rng), places),
        Kind::Bits => any_bits(rng, ty),
        Kind::Outliers if rng.chance(0.01) => any_bits(rng, ty),
        Kind::Outliers => decimal_bits(ty, small(rng), 2),
        Kind::Integers => {
            let above = (1i64 << 53) + 1 + rng.below(1 << 62) as i64;
            let n = if rng.chance(0.5) { above } else { -above };
            if ty == ColumnType::F32 {
                u64::from((n as f32).to_bits())
            } else {
                (n as f64).to_bits()
            }
        }
        Kind::Constant => {
            let kind = *rng.pick(&[Kind::Places(2), Kind::Bits, Kind::Integers]);
            one_value(rng, ty, kind)
        }
    }
}

fn validity(rng: &mut TestRng, rows: usize, nulls: Nulls) -> Option<Bitmap> {
    match nulls {
        Nulls::None => None,
        Nulls::All => Some(Bitmap::filled(rows, false)),
        Nulls::Some => {
            let share = *rng.pick(&[0.01, 0.5, 0.99]);
            let mut present = Bitmap::new();
            for _ in 0..rows {
                present.push(!rng.chance(share));
            }
            Some(present)
        }
    }
}

/// A column of floats. A null row keeps a value of its own, which must not be seen again.
fn floats(
    rng: &mut TestRng,
    ty: ColumnType,
    kind: Kind,
    rows: usize,
    nulls: Nulls,
) -> ColumnVector {
    let constant = one_value(rng, ty, kind);
    let bits: Vec<u64> = (0..rows)
        .map(|_| match kind {
            Kind::Constant => constant,
            _ => one_value(rng, ty, kind),
        })
        .collect();
    let data = if ty == ColumnType::F32 {
        ColumnData::F32(bits.iter().map(|&b| f32::from_bits(b as u32)).collect())
    } else {
        ColumnData::F64(bits.iter().map(|&b| f64::from_bits(b)).collect())
    };
    ColumnVector {
        data,
        validity: validity(rng, rows, nulls),
    }
}

fn encoded(encoding: &dyn Encoding, column: &ColumnVector) -> Vec<u8> {
    let mut bytes = Vec::new();
    encoding.encode(column, &mut bytes).unwrap();
    bytes
}

/// Row `row` reads alone as it went in.
fn reads_one(encoding: &dyn Encoding, bytes: &[u8], input: &ColumnVector, row: usize) {
    let got = encoding.decode_one(bytes, row as u32).unwrap();
    let want = input.get(row).unwrap();
    assert!(
        got.same_bits(&want),
        "{} row {row} of {}: {got:?}, not {want:?}",
        encoding.name(),
        input.len()
    );
}

/// Encodes a column, reads every batch and some single values back, and returns the bytes.
fn round_trip(
    rng: &mut TestRng,
    encoding: &dyn Encoding,
    input: &ColumnVector,
    ty: ColumnType,
) -> Vec<u8> {
    let (name, rows) = (encoding.name(), input.len());
    let bytes = encoded(encoding, input);
    let view = ColumnView::parse(&bytes).unwrap();
    assert_eq!((view.rows(), view.encoding()), (rows, encoding.id()));
    let mut out = ColumnVector::new(ty);
    for batch in (0..view.batches()).rev() {
        encoding.decode_batch(&bytes, batch, &mut out).unwrap();
        let range = view.batch_rows(batch);
        assert_eq!(out.len(), range.len(), "{name} {ty:?} batch {batch}");
        for (i, row) in range.enumerate() {
            let got = out.get(i).unwrap();
            let want = input.get(row).unwrap();
            assert!(
                got.same_bits(&want),
                "{name} {ty:?} row {row} of {rows}: {got:?}, not {want:?}"
            );
        }
    }
    let ends = [0, 1, 1_023, 1_024, rows - 1];
    let random = (0..24).map(|_| rng.below(rows as u64) as usize);
    for row in ends.into_iter().chain(random).filter(|&row| row < rows) {
        reads_one(encoding, &bytes, input, row);
    }
    assert!(encoding.decode_one(&bytes, rows as u32).is_err());
    assert!(
        encoding
            .decode_batch(&bytes, view.batches(), &mut out)
            .is_err()
    );
    assert!(out.is_empty());
    bytes
}

/// The exceptions of every batch of ALP column data.
fn alp_exceptions(bytes: &[u8]) -> usize {
    let view = ColumnView::parse(bytes).unwrap();
    (0..view.batches())
        .map(|batch| {
            let batch = view.batch(batch).unwrap();
            usize::from(u16::from_le_bytes([batch[4], batch[5]]))
        })
        .sum()
}

/// The float encodings on one kind of values: both types, every row count, no, some and only
/// nulls. The estimate of a column is its exact length, and ALP has none when more than half of
/// the values are exceptions.
fn kind_comes_back(rng: &mut TestRng, kind: impl Fn(&mut TestRng) -> Kind) {
    for ty in FLOATS {
        for rows in ROWS {
            for nulls in NULLS {
                let kind = kind(rng);
                let input = floats(rng, ty, kind, rows, nulls);

                let bytes = round_trip(rng, alp(), &input, ty);
                let fits = 2 * alp_exceptions(&bytes) <= rows;
                let estimate = alp().estimate(&input);
                assert_eq!(estimate, fits.then_some(bytes.len()), "{ty:?} {kind:?}");

                let bytes = round_trip(rng, alprd(), &input, ty);
                let estimate = alprd().estimate(&input);
                assert_eq!(estimate, Some(bytes.len()), "{ty:?} {kind:?}");

                let bytes = round_trip(rng, squeezed(), &input, ty);
                let estimate = squeezed().estimate(&input);
                assert_eq!(estimate, Some(bytes.len()), "{ty:?} {kind:?}");
            }
        }
    }
}

#[test]
fn decimals_of_0_to_10_places_come_back() {
    for_each_seed(2, |seed| {
        let mut rng = TestRng::new(seed);
        kind_comes_back(&mut rng, |rng| Kind::Places(rng.below(11) as u32));
        for places in 0..=10 {
            for ty in FLOATS {
                let input = floats(&mut rng, ty, Kind::Places(places), 1_025, Nulls::None);
                round_trip(&mut rng, alp(), &input, ty);
                round_trip(&mut rng, alprd(), &input, ty);
                // Six digits and up to ten places: far less than the 8 bytes of raw f64.
                if ty == ColumnType::F64 {
                    let bytes = encoded(alp(), &input).len();
                    assert!(bytes < 1_025 * 5, "{places} places: {bytes} bytes");
                }
            }
        }
    });
}

#[test]
fn random_bit_patterns_come_back() {
    for_each_seed(2, |seed| {
        kind_comes_back(&mut TestRng::new(seed), |_| Kind::Bits);
    });
}

#[test]
fn prices_with_outliers_come_back() {
    for_each_seed(2, |seed| {
        kind_comes_back(&mut TestRng::new(seed), |_| Kind::Outliers);
    });
}

#[test]
fn constants_come_back() {
    for_each_seed(2, |seed| {
        kind_comes_back(&mut TestRng::new(seed), |_| Kind::Constant);
    });
}

#[test]
fn integers_above_2_to_the_53_come_back() {
    for_each_seed(2, |seed| {
        kind_comes_back(&mut TestRng::new(seed), |_| Kind::Integers);
    });
}

#[test]
fn every_edge_comes_back_beside_prices() {
    for_each_seed(2, |seed| {
        let mut rng = TestRng::new(seed);
        for (ty, edges) in [(ColumnType::F32, F32_EDGES), (ColumnType::F64, F64_EDGES)] {
            let mut input = floats(&mut rng, ty, Kind::Places(2), 1_500, Nulls::None);
            for edge in edges {
                let row = rng.below(1_500) as usize;
                match &mut input.data {
                    ColumnData::F32(v) => v[row] = f32::from_bits(edge as u32),
                    ColumnData::F64(v) => v[row] = f64::from_bits(edge),
                    other => panic!("not floats: {other:?}"),
                }
            }
            for encoding in [alp(), alprd(), squeezed()] {
                let bytes = round_trip(&mut rng, encoding, &input, ty);
                for row in 0..1_500 {
                    reads_one(encoding, &bytes, &input, row);
                }
            }
        }
    });
}

#[test]
fn decode_one_equals_decode_batch_for_every_row() {
    for_each_seed(1, |seed| {
        let mut rng = TestRng::new(seed);
        for kind in [Kind::Places(3), Kind::Bits, Kind::Outliers] {
            for ty in FLOATS {
                let input = floats(&mut rng, ty, kind, 1_100, Nulls::Some);
                for encoding in [alp(), alprd(), squeezed()] {
                    let bytes = encoded(encoding, &input);
                    let mut out = ColumnVector::new(ty);
                    for row in 0..input.len() {
                        if row % 1_024 == 0 {
                            encoding
                                .decode_batch(&bytes, row / 1_024, &mut out)
                                .unwrap();
                        }
                        let one = encoding.decode_one(&bytes, row as u32).unwrap();
                        let batch = out.get(row % 1_024).unwrap();
                        assert!(one.same_bits(&batch), "{ty:?} {kind:?} row {row}");
                    }
                }
            }
        }
    });
}

/// A number from `-limit` to `limit`, `limit` below 2^127.
fn within(rng: &mut TestRng, limit: i128) -> i128 {
    let random = u128::from(rng.next_u64()) << 64 | u128::from(rng.next_u64());
    // Subtracted before the cast: the number below `2 * limit + 1` need not fit an i128.
    (random % (2 * limit as u128 + 1)).wrapping_sub(limit as u128) as i128
}

/// Decimals of a precision that stay around one value, so that no batch spans 2^64. The first row
/// is never null: it would be filled with zero, which counts in the span of its batch.
fn decimals(rng: &mut TestRng, precision: u32, rows: usize, nulls: Nulls) -> ColumnVector {
    let limit = 10i128.pow(precision) - 1;
    let center = within(rng, limit);
    let reach = *rng.pick(&[0, 1, 1_000, i128::from(u64::MAX / 2)]);
    let values = (0..rows)
        .map(|_| {
            let offset = within(rng, reach);
            center.saturating_add(offset).clamp(-limit, limit)
        })
        .collect();
    let mut validity = validity(rng, rows, nulls);
    if let (Nulls::Some, Some(present)) = (nulls, &mut validity) {
        present.set(0, true).unwrap();
    }
    ColumnVector {
        data: ColumnData::Decimal(values),
        validity,
    }
}

fn decimal_comes_back(rng: &mut TestRng, input: &ColumnVector) -> Vec<u8> {
    let bytes = round_trip(rng, &Decimals, input, DECIMAL);
    assert_eq!(decimal::estimate(input), Some(bytes.len()));
    let small = round_trip(rng, squeezed(), input, DECIMAL);
    assert_eq!(squeezed().estimate(input), Some(small.len()));
    bytes
}

#[test]
fn decimals_of_every_precision_come_back() {
    for_each_seed(2, |seed| {
        let mut rng = TestRng::new(seed);
        for precision in 1..=38 {
            for nulls in NULLS {
                let rows = *rng.pick(&ROWS);
                let input = decimals(&mut rng, precision, rows, nulls);
                decimal_comes_back(&mut rng, &input);
            }
        }
        for rows in ROWS {
            for nulls in NULLS {
                let input = decimals(&mut rng, 38, rows, nulls);
                decimal_comes_back(&mut rng, &input);
            }
        }
    });
}

#[test]
fn both_ends_of_i128_in_different_batches_come_back() {
    for_each_seed(3, |seed| {
        let mut rng = TestRng::new(seed);
        let near = |rng: &mut TestRng| i128::from(rng.next_u64() >> rng.below(64));
        let mut values: Vec<i128> = (0..1_024).map(|_| i128::MIN + near(&mut rng)).collect();
        values.extend((0..1_024).map(|_| i128::MAX - near(&mut rng)));
        values.extend((0..100).map(|_| near(&mut rng)));
        values[5] = i128::MIN;
        values[1_030] = i128::MAX;
        let mut input = ColumnVector {
            data: ColumnData::Decimal(values),
            validity: None,
        };
        decimal_comes_back(&mut rng, &input);
        // Nulls anywhere but at the start of a batch, where the value of another batch would be
        // repeated.
        let mut present = Bitmap::new();
        for row in 0..input.len() {
            present.push(row % 1_024 == 0 || row == 5 || rng.chance(0.5));
        }
        input.validity = Some(present);
        decimal_comes_back(&mut rng, &input);
    });
}

fn refused(input: &ColumnVector) {
    assert_eq!(decimal::estimate(input), None);
    let mut out = Vec::new();
    let result = decimal::encode(input, &mut out);
    assert!(
        matches!(result, Err(Error::InvalidArgument(_))),
        "{result:?}"
    );
    assert!(out.is_empty());

    assert_eq!(squeezed().estimate(input), None);
    let result = squeezed().encode(input, &mut out);
    assert!(
        matches!(result, Err(Error::InvalidArgument(_))),
        "{result:?}"
    );
    assert!(out.is_empty());
}

#[test]
fn a_batch_that_spans_2_to_the_64_is_refused_and_one_less_works() {
    for_each_seed(3, |seed| {
        let mut rng = TestRng::new(seed);
        let widest = i128::from(u64::MAX);
        let any = within(&mut rng, i128::MAX / 2);
        for smallest in [i128::MIN, -(1 << 63), 0, any, i128::MAX - widest] {
            // Three batches; the two ends of the span are in the second.
            let mut values = vec![smallest; 2_500];
            for value in &mut values {
                *value += i128::from(rng.next_u64() >> 1);
            }
            let low = 1_024 + rng.below(1_024) as usize;
            let high = 1_024 + (low + 1 - 1_024) % 1_024;
            values[low] = smallest;
            values[high] = smallest + widest;
            let mut input = ColumnVector {
                data: ColumnData::Decimal(values),
                validity: None,
            };
            decimal_comes_back(&mut rng, &input);
            if let ColumnData::Decimal(values) = &mut input.data
                && let Some(wider) = (smallest + widest).checked_add(1)
            {
                values[high] = wider;
                refused(&input);
            }
        }
        refused(&ColumnVector {
            data: ColumnData::Decimal(vec![i128::MIN, i128::MAX]),
            validity: None,
        });
    });
}

#[test]
fn a_filled_null_counts_in_the_span_of_its_batch() {
    // `docs/format.md` 5.2: a null row repeats the value before it, or zero. So a null before a
    // value of 2^64 refuses its column, and one at the start of a batch brings the value of the
    // batch before it.
    let huge = 1i128 << 100;
    for (values, null) in [
        (vec![huge, huge], 0),
        ([vec![0; 1_024], vec![huge, huge]].concat(), 1_024),
    ] {
        let mut present = Bitmap::filled(values.len(), true);
        present.set(null, false).unwrap();
        let mut input = ColumnVector {
            data: ColumnData::Decimal(values),
            validity: Some(present),
        };
        refused(&input);
        input.validity = None;
        assert!(decimal::estimate(&input).is_some());
    }
}

/// One column of each encoding and type, with values that need every part of the layout.
fn samples(
    rng: &mut TestRng,
    rows: usize,
    nulls: Nulls,
) -> Vec<(&'static dyn Encoding, ColumnVector, ColumnType)> {
    static DECIMALS: Decimals = Decimals;
    let mut samples: Vec<(&'static dyn Encoding, ColumnVector, ColumnType)> = Vec::new();
    for ty in FLOATS {
        for encoding in [alp(), alprd(), squeezed()] {
            let kind = *rng.pick(&[Kind::Places(2), Kind::Outliers, Kind::Bits]);
            samples.push((encoding, floats(rng, ty, kind, rows, nulls), ty));
        }
    }
    samples.push((&DECIMALS, decimals(rng, 30, rows, nulls), DECIMAL));
    samples
}

#[test]
fn every_cut_of_column_data_is_an_error() {
    for_each_seed(1, |seed| {
        let mut rng = TestRng::new(seed);
        for (rows, nulls) in [(1, Nulls::None), (70, Nulls::Some), (1_025, Nulls::None)] {
            for (encoding, input, ty) in samples(&mut rng, rows, nulls) {
                let bytes = encoded(encoding, &input);
                let mut out = ColumnVector::new(ty);
                for cut in 0..bytes.len() {
                    let cut_bytes = &bytes[..cut];
                    let batch = encoding.decode_batch(cut_bytes, 0, &mut out);
                    let one = encoding.decode_one(cut_bytes, 0);
                    let name = encoding.name();
                    assert!(
                        matches!(batch, Err(Error::Corrupt { .. })),
                        "{name} {ty:?} {rows} rows cut at {cut}: {batch:?}"
                    );
                    assert!(
                        matches!(one, Err(Error::Corrupt { .. })),
                        "{name} {ty:?} {rows} rows cut at {cut}: {one:?}"
                    );
                    assert!(out.is_empty());
                }
            }
        }
    });
}

/// The frame accepts a last batch of any length once the offset table says so: the encoding
/// itself has to see that the length is not that of the content.
#[test]
fn a_batch_of_another_length_than_its_content_is_corrupt() {
    for_each_seed(1, |seed| {
        let mut rng = TestRng::new(seed);
        for (rows, nulls) in [(1, Nulls::None), (70, Nulls::Some), (1_025, Nulls::None)] {
            for (encoding, input, ty) in samples(&mut rng, rows, nulls) {
                let bytes = encoded(encoding, &input);
                let view = ColumnView::parse(&bytes).unwrap();
                let last = view.batches() - 1;
                let start = view.batch_offset(last);
                let row = view.batch_rows(last).start as u32;
                let words = if view.nulls() > 0 {
                    rows.div_ceil(64)
                } else {
                    0
                };
                // Where the offset table says that the last batch ends.
                let end_at = PRELUDE_BYTES + 8 * words + 4 + 4 * view.batches();
                let mut out = ColumnVector::new(ty);
                for end in start..bytes.len() + 17 {
                    if end == bytes.len() {
                        continue;
                    }
                    let mut changed = bytes.clone();
                    changed.resize(end, 0);
                    changed[end_at..end_at + 4].copy_from_slice(&(end as u32).to_le_bytes());
                    assert!(ColumnView::parse(&changed).is_ok());
                    let batch = encoding.decode_batch(&changed, last, &mut out);
                    let one = encoding.decode_one(&changed, row);
                    let name = encoding.name();
                    assert!(
                        matches!(batch, Err(Error::Corrupt { .. })),
                        "{name} {ty:?} {rows} rows, batch to {end}: {batch:?}"
                    );
                    // A null row is answered from the validity alone.
                    assert!(
                        matches!(one, Err(Error::Corrupt { .. }) | Ok(Value::Null)),
                        "{name} {ty:?} {rows} rows, batch to {end}: {one:?}"
                    );
                }
            }
        }
    });
}

#[test]
fn a_changed_byte_never_panics_a_decoder() {
    for_each_seed(4, |seed| {
        let mut rng = TestRng::new(seed);
        let rows = 1 + rng.below(2_100) as usize;
        let nulls = *rng.pick(&[Nulls::None, Nulls::Some]);
        for (encoding, input, ty) in samples(&mut rng, rows, nulls) {
            let mut bytes = encoded(encoding, &input);
            let view = ColumnView::parse(&bytes).unwrap();
            // Where the shared part or a batch begins, a byte says more than elsewhere.
            let mut heads: Vec<usize> = (0..view.batches()).map(|b| view.batch_offset(b)).collect();
            heads.push(view.batch_offset(0).saturating_sub(16));
            heads.push(0);
            let mut out = ColumnVector::new(ty);
            for _ in 0..150 {
                let at = if rng.chance(0.5) {
                    rng.below(bytes.len() as u64) as usize
                } else {
                    (*rng.pick(&heads) + rng.below(32) as usize).min(bytes.len() - 1)
                };
                let before = bytes[at];
                bytes[at] ^= 1 + rng.below(255) as u8;
                for batch in 0..3 {
                    if encoding.decode_batch(&bytes, batch, &mut out).is_err() {
                        assert!(out.is_empty());
                    }
                }
                let _ = encoding.decode_one(&bytes, rng.below(rows as u64 + 1) as u32);
                bytes[at] = before;
            }
        }
    });
}

#[test]
fn equal_input_gives_equal_bytes() {
    for_each_seed(3, |seed| {
        for (rows, nulls) in [
            (70, Nulls::Some),
            (5_000, Nulls::None),
            (5_000, Nulls::Some),
        ] {
            // Two columns made alike, each in memory of its own.
            let first = samples(&mut TestRng::new(seed), rows, nulls);
            let second = samples(&mut TestRng::new(seed), rows, nulls);
            for ((encoding, a, _), (_, b, _)) in first.iter().zip(&second) {
                let bytes = encoded(*encoding, a);
                // Behind bytes that are already there, the same column data comes again.
                let mut behind = vec![0xEE; 3];
                encoding.encode(b, &mut behind).unwrap();
                assert_eq!(behind[3..], bytes, "{}", encoding.name());
            }
        }
    });
}
