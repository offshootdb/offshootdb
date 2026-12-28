//! Properties of the encodings of variable bytes and of the dictionary (`docs/format.md` 7):
//! they round-trip, one value read alone equals the one of its batch, equal input gives equal
//! bytes, and cut or changed bytes give an error or a column, never a panic.

use base::{Bitmap, ColumnData, ColumnType, ColumnVector, Error, Value, VarBytes};
use format::block::EncodingId;
use format::encoding::column::{
    ColumnView, StorageClass, as_bytes, push_value_bytes, storage_value, value_bytes,
};
use format::encoding::fsst::{compress_one, expand_one};
use format::encoding::packed::{Packed, SLOTS};
use format::encoding::{Encoding, by_id, cold_only};
use std::collections::BTreeSet;
use testkit::{TestRng, for_each_seed};

const PLAIN: EncodingId = EncodingId::PLAIN;
const DICTIONARY: EncodingId = EncodingId::DICTIONARY;
const FSST: EncodingId = EncodingId::FSST;
const ZSTD: EncodingId = EncodingId::ZSTD;
const ZSTD_DICT: EncodingId = EncodingId::ZSTD_DICT;
const SQUEEZED: EncodingId = EncodingId::SQUEEZED;
const SQUEEZED_DICT: EncodingId = EncodingId::SQUEEZED_DICT;
const SQUEEZED_TEXT: EncodingId = EncodingId::SQUEEZED_TEXT;

/// The encodings of variable bytes that this file tests.
const STRINGS: [EncodingId; 7] = [
    PLAIN,
    DICTIONARY,
    FSST,
    ZSTD,
    ZSTD_DICT,
    SQUEEZED_DICT,
    SQUEEZED_TEXT,
];
const ROWS: [usize; 5] = [1, 1_023, 1_024, 1_025, 5_000];
/// The most distinct values of a dictionary.
const ENTRIES: usize = 4_096;
/// The bytes of values beyond which an estimate compresses only a part.
const ESTIMATED: usize = 256 * 1024;

#[derive(Clone, Copy, Debug)]
enum Shape {
    /// The edge values and some others, at most a few hundred distinct.
    Pool,
    /// `Pool` with one value of 32 KB.
    Long,
    /// Every value random bytes of its own.
    Random,
    Empty,
    Nulls,
}

const SHAPES: [Shape; 5] = [
    Shape::Pool,
    Shape::Long,
    Shape::Random,
    Shape::Empty,
    Shape::Nulls,
];

fn encoding(id: EncodingId) -> &'static dyn Encoding {
    by_id(id).unwrap()
}

/// Empty values, values with 0x00 and 0xFF, all 256 byte values and random words.
fn pool(rng: &mut TestRng) -> Vec<Vec<u8>> {
    let mut pool = vec![
        Vec::new(),
        vec![0],
        vec![0xFF],
        vec![0, 0],
        vec![0xFF; 9],
        vec![0, 1, 0xFF, 0],
        (0..=255).collect(),
        b"the quick brown fox jumps over the lazy dog".to_vec(),
        b"the quick brown fox".to_vec(),
    ];
    for _ in 0..rng.range(1, 100) {
        let len = rng.below(60) as usize;
        pool.push(if rng.chance(0.3) {
            rng.bytes(len)
        } else {
            (0..len).map(|_| *rng.pick(b"etaoin shrdlu=;")).collect()
        });
    }
    pool
}

/// The values of a column, `None` for a null row.
fn values(rng: &mut TestRng, rows: usize, shape: Shape) -> Vec<Option<Vec<u8>>> {
    let pool = pool(rng);
    let nulls = *rng.pick(&[0.0, 0.0, 0.1, 0.9]);
    let mut values: Vec<Option<Vec<u8>>> = (0..rows)
        .map(|_| {
            let value = match shape {
                Shape::Nulls => return None,
                Shape::Empty => Vec::new(),
                Shape::Pool | Shape::Long => rng.pick(&pool).clone(),
                Shape::Random => {
                    let len = rng.below(40) as usize;
                    rng.bytes(len)
                }
            };
            (!rng.chance(nulls)).then_some(value)
        })
        .collect();
    if let Shape::Long = shape {
        let mut long = rng.bytes(16 * 1024);
        long.extend(b"a long value of repeating words ".repeat(512));
        assert_eq!(long.len(), 32 * 1024);
        let at = rng.below(rows as u64) as usize;
        values[at] = Some(long);
    }
    values
}

/// A column of one of the types whose class is variable bytes.
fn column(rng: &mut TestRng, values: &[Option<Vec<u8>>]) -> (ColumnType, ColumnVector) {
    let mut bytes = VarBytes::new();
    let mut present = Bitmap::new();
    for value in values {
        bytes.push(value.as_deref().unwrap_or_default()).unwrap();
        present.push(value.is_some());
    }
    let ty = *rng.pick(&[
        ColumnType::Bytes,
        ColumnType::Text,
        ColumnType::Json,
        ColumnType::Numeric,
    ]);
    let data = match ty {
        ColumnType::Text => ColumnData::Text(bytes),
        ColumnType::Json => ColumnData::Json(bytes),
        ColumnType::Numeric => ColumnData::Numeric(bytes),
        _ => ColumnData::Bytes(bytes),
    };
    let validity = values.iter().any(Option::is_none).then_some(present);
    (ty, ColumnVector { data, validity })
}

fn distinct(values: &[Option<Vec<u8>>]) -> usize {
    values.iter().flatten().collect::<BTreeSet<_>>().len()
}

/// The rows to read one at a time: every one of a short column, else the ends of the batches and
/// some others. A value of a cold encoding takes its whole batch, so few of those are read.
fn single_rows(rng: &mut TestRng, id: EncodingId, rows: usize) -> Vec<usize> {
    let whole_batch = cold_only(id);
    if rows <= 1_100 && !whole_batch {
        return (0..rows).collect();
    }
    let ends = [0, 1_023, 1_024, rows - 1];
    let others = if whole_batch { 8 } else { 200 };
    let random: Vec<usize> = (0..others)
        .map(|_| rng.below(rows as u64) as usize)
        .collect();
    ends.into_iter()
        .filter(|&row| row < rows)
        .chain(random)
        .collect()
}

/// Encodes the column, reads every batch and some single values back, and checks the estimate.
fn round_trip(rng: &mut TestRng, id: EncodingId, rows: usize, shape: Shape) {
    let at = format!("encoding {}, {rows} rows of {shape:?}", id.0);
    let values = values(rng, rows, shape);
    let (ty, input) = column(rng, &values);
    let mut bytes = vec![0xEE];
    let result = encoding(id).encode(&input, &mut bytes);
    // What an encoding refuses.
    let too_few = id == ZSTD_DICT && rows <= SLOTS;
    let dictionary = id == DICTIONARY || id == SQUEEZED_DICT;
    let too_many = dictionary && distinct(&values) > ENTRIES;
    if too_few || too_many {
        assert!(
            matches!(result, Err(Error::InvalidArgument(_))),
            "{at}: {result:?}"
        );
        assert_eq!(bytes, [0xEE], "{at}");
        return;
    }
    result.unwrap();
    // What was in `out` stays, and the same input gives the same bytes.
    assert_eq!(bytes.remove(0), 0xEE);
    let mut again = Vec::new();
    encoding(id).encode(&input, &mut again).unwrap();
    assert!(again == bytes, "{at}: other bytes the second time");

    let total: usize = values.iter().flatten().map(Vec::len).sum();
    let estimate = encoding(id).estimate(&input);
    match id {
        DICTIONARY | SQUEEZED_DICT => {
            let applies = 2 * distinct(&values) <= rows;
            assert_eq!(estimate, applies.then_some(bytes.len()), "{at}");
        }
        ZSTD_DICT => assert!(estimate.is_some(), "{at}"),
        _ if total <= ESTIMATED => assert_eq!(estimate, Some(bytes.len()), "{at}"),
        _ => assert!(estimate.is_some(), "{at}"),
    }

    let view = ColumnView::parse_as(&bytes, id).unwrap();
    assert_eq!(
        (view.rows(), view.class()),
        (rows, StorageClass::Bytes),
        "{at}"
    );
    let mut out = ColumnVector::new(ty);
    for batch in (0..view.batches()).rev() {
        encoding(id).decode_batch(&bytes, batch, &mut out).unwrap();
        let range = view.batch_rows(batch);
        assert_eq!(out.len(), range.len(), "{at}, batch {batch}");
        let got = as_bytes(&out.data).unwrap();
        for (i, row) in range.enumerate() {
            assert_eq!(out.is_null(i), values[row].is_none(), "{at}, row {row}");
            let expected = values[row].as_deref().unwrap_or_default();
            assert!(got.get(i) == Some(expected), "{at}, row {row}");
        }
    }
    for row in single_rows(rng, id, rows) {
        let value = encoding(id).decode_one(&bytes, row as u32).unwrap();
        let expected = match &values[row] {
            None => Value::Null,
            Some(bytes) => Value::Bytes(bytes.as_slice().into()),
        };
        assert!(value == expected, "{at}, row {row}");
    }
    assert!(encoding(id).decode_one(&bytes, rows as u32).is_err());
    let past = encoding(id).decode_batch(&bytes, view.batches(), &mut out);
    assert!(past.is_err() && out.is_empty(), "{at}");
}

fn every_shape_and_row_count(id: EncodingId) {
    for_each_seed(1, |seed| {
        let mut rng = TestRng::new(seed);
        for shape in SHAPES {
            for rows in ROWS {
                round_trip(&mut rng, id, rows, shape);
            }
        }
    });
}

#[test]
fn plain_round_trips() {
    every_shape_and_row_count(PLAIN);
}

#[test]
fn the_dictionary_round_trips_bytes() {
    every_shape_and_row_count(DICTIONARY);
}

#[test]
fn fsst_round_trips() {
    every_shape_and_row_count(FSST);
}

#[test]
fn zstd_round_trips() {
    every_shape_and_row_count(ZSTD);
}

#[test]
fn zstd_with_a_dictionary_round_trips() {
    every_shape_and_row_count(ZSTD_DICT);
}

#[test]
fn the_squeezed_dictionary_round_trips_bytes() {
    every_shape_and_row_count(SQUEEZED_DICT);
}

#[test]
fn squeezed_text_round_trips() {
    every_shape_and_row_count(SQUEEZED_TEXT);
}

/// Why the writer no longer tries encoding 10: its lengths can only be shorter by the few bytes that
/// a squeezed batch says of itself.
#[test]
fn squeezed_text_is_never_much_larger_than_zstd() {
    for_each_seed(12, |seed| {
        let mut rng = TestRng::new(seed);
        for shape in SHAPES {
            for rows in ROWS {
                let values = values(&mut rng, rows, shape);
                let (_, input) = column(&mut rng, &values);
                let [zstd, squeezed] = [ZSTD, SQUEEZED_TEXT].map(|id| {
                    let mut bytes = Vec::new();
                    encoding(id).encode(&input, &mut bytes).unwrap();
                    bytes.len()
                });
                let batches = rows.div_ceil(SLOTS);
                assert!(squeezed <= zstd + 32 * batches, "{rows} rows of {shape:?}");
            }
        }
    });
}

/// The other classes of the dictionary, among them every width of a fixed value that has a type.
const FIXED: [ColumnType; 8] = [
    ColumnType::I16,
    ColumnType::I32,
    ColumnType::I64,
    ColumnType::Decimal {
        precision: 38,
        scale: 0,
    },
    ColumnType::F32,
    ColumnType::F64,
    ColumnType::Uuid,
    ColumnType::HalfVector { dims: 3 },
];

/// NaN with several payloads, both zeros, the infinities, the ends of the integers.
const F64_EDGES: [u64; 9] = [
    0x0000_0000_0000_0000,
    0x8000_0000_0000_0000,
    0x7FF0_0000_0000_0000,
    0xFFF0_0000_0000_0000,
    0x7FF8_0000_0000_0000,
    0x7FF8_0000_0000_BEEF,
    0xFFF8_0000_0000_0001,
    0x7FF0_0000_0000_0001,
    0x3FF8_0000_0000_0000,
];

/// Some distinct values of a fixed type, as their bytes.
fn fixed_pool(rng: &mut TestRng, ty: ColumnType) -> Vec<Vec<u8>> {
    let width = StorageClass::of_type(ty).unwrap().stored_width().unwrap();
    let mut pool = vec![vec![0; width], vec![0xFF; width]];
    // The smallest and the largest integer of this width.
    for (rest, high) in [(0x00, 0x80), (0xFF, 0x7F)] {
        let mut end = vec![rest; width];
        end[width - 1] = high;
        pool.push(end);
    }
    if ty == ColumnType::F64 {
        pool.extend(F64_EDGES.map(|bits| bits.to_le_bytes().to_vec()));
    }
    for _ in 0..rng.below(60) {
        pool.push(rng.bytes(width));
    }
    pool
}

/// A column of values from the pool, a null row zero, with the bytes of each row.
fn fixed_column(rng: &mut TestRng, ty: ColumnType, rows: usize) -> (ColumnVector, Vec<Vec<u8>>) {
    let pool = fixed_pool(rng, ty);
    let width = pool[0].len();
    let nulls = *rng.pick(&[0.0, 0.0, 0.1, 0.9, 1.0]);
    let mut column = ColumnVector::new(ty);
    let mut present = Bitmap::new();
    let mut expected = Vec::new();
    for _ in 0..rows {
        let null = rng.chance(nulls);
        let value = if null {
            vec![0; width]
        } else {
            rng.pick(&pool).clone()
        };
        push_value_bytes(&mut column.data, &value, 0).unwrap();
        present.push(!null);
        expected.push(value);
    }
    column.validity = (present.count_present() < rows).then_some(present);
    (column, expected)
}

fn fixed_classes_come_back_bit_for_bit(id: EncodingId) {
    for_each_seed(2, |seed| {
        let mut rng = TestRng::new(seed);
        for ty in FIXED {
            let class = StorageClass::of_type(ty).unwrap();
            for rows in ROWS {
                let (input, expected) = fixed_column(&mut rng, ty, rows);
                let at = format!("{ty:?}, {rows} rows");
                let mut bytes = Vec::new();
                encoding(id).encode(&input, &mut bytes).unwrap();
                let mut again = Vec::new();
                encoding(id).encode(&input, &mut again).unwrap();
                assert_eq!(again, bytes, "{at}");
                if let Some(estimate) = encoding(id).estimate(&input) {
                    assert_eq!(estimate, bytes.len(), "{at}");
                }

                let view = ColumnView::parse_as(&bytes, id).unwrap();
                let mut out = ColumnVector::new(ty);
                let mut scratch = Vec::new();
                for batch in 0..view.batches() {
                    encoding(id).decode_batch(&bytes, batch, &mut out).unwrap();
                    for (i, row) in view.batch_rows(batch).enumerate() {
                        assert_eq!(out.is_null(i), input.is_null(row), "{at}, row {row}");
                        let got = value_bytes(&out.data, i, &mut scratch).unwrap();
                        assert_eq!(got, expected[row], "{at}, row {row}");
                    }
                }
                for row in single_rows(&mut rng, id, rows) {
                    let value = encoding(id).decode_one(&bytes, row as u32).unwrap();
                    let want = if input.is_null(row) {
                        Value::Null
                    } else {
                        storage_value(class, &expected[row], 0).unwrap()
                    };
                    assert!(value.same_bits(&want), "{at}, row {row}");
                }
            }
        }
    });
}

#[test]
fn the_dictionary_round_trips_fixed_classes_bit_for_bit() {
    fixed_classes_come_back_bit_for_bit(DICTIONARY);
}

#[test]
fn the_squeezed_dictionary_round_trips_fixed_classes_bit_for_bit() {
    fixed_classes_come_back_bit_for_bit(SQUEEZED_DICT);
}

/// The entries of dictionary column data, each as its bytes, and their encoding.
fn entries(bytes: &[u8], ty: ColumnType) -> (Vec<Vec<u8>>, EncodingId) {
    let shared = ColumnView::parse(bytes).unwrap().shared();
    let view = ColumnView::parse(shared).unwrap();
    assert_eq!(view.nulls(), 0);
    let mut out = ColumnVector::new(ty);
    let mut entries = Vec::new();
    let mut scratch = Vec::new();
    for batch in 0..view.batches() {
        encoding(view.encoding())
            .decode_batch(shared, batch, &mut out)
            .unwrap();
        for i in 0..out.len() {
            entries.push(value_bytes(&out.data, i, &mut scratch).unwrap().to_vec());
        }
    }
    (entries, view.encoding())
}

#[test]
fn dictionary_entries_rise_and_fixed_ones_are_raw() {
    for_each_seed(3, |seed| {
        let mut rng = TestRng::new(seed);
        for ty in FIXED {
            let (input, _) = fixed_column(&mut rng, ty, 3_000);
            let mut bytes = Vec::new();
            encoding(DICTIONARY).encode(&input, &mut bytes).unwrap();
            let (entries, nested) = entries(&bytes, ty);
            assert_eq!(nested, EncodingId::RAW);
            let number = |entry: &[u8]| {
                let mut wide = [if entry[entry.len() - 1] >= 0x80 {
                    0xFF
                } else {
                    0
                }; 16];
                wide[..entry.len()].copy_from_slice(entry);
                i128::from_le_bytes(wide)
            };
            for pair in entries.windows(2) {
                let (a, b) = (&pair[0][..], &pair[1][..]);
                let rises = match ty {
                    ColumnType::Uuid | ColumnType::HalfVector { .. } => a < b,
                    ColumnType::F32 => {
                        let float = |v: &[u8]| f32::from_le_bytes(v.try_into().unwrap());
                        float(a).total_cmp(&float(b)).is_lt()
                    }
                    ColumnType::F64 => {
                        let float = |v: &[u8]| f64::from_le_bytes(v.try_into().unwrap());
                        float(a).total_cmp(&float(b)).is_lt()
                    }
                    _ => number(a) < number(b),
                };
                assert!(rises, "{ty:?}: {a:?} then {b:?}");
            }
        }
    });
}

#[test]
fn entries_of_bytes_take_the_smaller_of_plain_and_fsst() {
    for_each_seed(4, |seed| {
        let mut rng = TestRng::new(seed);
        let mut chosen = BTreeSet::new();
        // More random values than a table has symbols for, which FSST makes longer, and values
        // made of few words.
        let random: Vec<Vec<u8>> = (0..600).map(|_| rng.bytes(40)).collect();
        let words: Vec<Vec<u8>> = (0..300)
            .map(|i| format!("status=active;owner=team-{i};region=north;").into_bytes())
            .collect();
        for pool in [random, words] {
            let values: Vec<Option<Vec<u8>>> =
                (0..2_000).map(|_| Some(rng.pick(&pool).clone())).collect();
            let (_, input) = column(&mut rng, &values);
            let mut bytes = Vec::new();
            encoding(DICTIONARY).encode(&input, &mut bytes).unwrap();
            let (entries, nested) = entries(&bytes, ColumnType::Bytes);
            assert!(entries.windows(2).all(|pair| pair[0] < pair[1]));

            let mut sorted = ColumnVector::new(ColumnType::Bytes);
            for entry in &entries {
                sorted.push(&Value::Bytes(entry.as_slice().into())).unwrap();
            }
            let size = |id| {
                let mut out = Vec::new();
                encoding(id).encode(&sorted, &mut out).unwrap();
                out.len()
            };
            let (plain, fsst) = (size(PLAIN), size(FSST));
            let shared = ColumnView::parse(&bytes).unwrap().shared();
            assert_eq!(shared.len(), plain.min(fsst));
            assert_eq!(nested == FSST, fsst < plain);
            chosen.insert(nested);
        }
        assert_eq!(chosen, BTreeSet::from([PLAIN, FSST]));
    });
}

/// A squeezed dictionary keeps the smallest form of its entries that it may have, and is not larger
/// than the packed one but for the few bytes that a squeezed batch says of itself.
#[test]
fn entries_of_a_squeezed_dictionary_are_squeezed_when_that_is_smaller() {
    for_each_seed(11, |seed| {
        let mut rng = TestRng::new(seed);
        let roles: Vec<Option<Vec<u8>>> = (0..1_200)
            .map(|_| Some(rng.pick(&[&b"assistant"[..], b"user", b"tool"]).to_vec()))
            .collect();
        let (_, texts) = column(&mut rng, &roles);
        let mut numbers = ColumnVector::new(ColumnType::I64);
        for _ in 0..3_000 {
            let day = 700_000_000_000_000 + 86_400_000_000 * rng.below(900) as i64;
            numbers.push(&Value::I64(day)).unwrap();
        }
        for (input, ty, nested) in [
            (texts, ColumnType::Bytes, SQUEEZED_TEXT),
            (numbers, ColumnType::I64, SQUEEZED),
        ] {
            let (mut packed, mut small) = (Vec::new(), Vec::new());
            encoding(DICTIONARY).encode(&input, &mut packed).unwrap();
            encoding(SQUEEZED_DICT).encode(&input, &mut small).unwrap();
            assert!(small.len() < packed.len(), "{ty:?}");
            let (squeezed, found) = entries(&small, ty);
            assert_eq!(found, nested, "{ty:?}");
            assert_eq!(squeezed, entries(&packed, ty).0, "{ty:?}");
        }
    });
}

#[test]
fn a_null_row_takes_the_code_before_it_and_a_column_of_nulls_has_one_entry() {
    let codes = |input: &ColumnVector| {
        let mut bytes = Vec::new();
        encoding(DICTIONARY).encode(input, &mut bytes).unwrap();
        let view = ColumnView::parse(&bytes).unwrap();
        let batch = view.batch(0).unwrap();
        let packed = Packed::<u16>::parse(batch, false).unwrap();
        let codes: Vec<u16> = (0..input.len()).map(|i| packed.get(i).unwrap()).collect();
        (entries(&bytes, ColumnType::Bytes).0, codes)
    };
    let mut column = ColumnVector::new(ColumnType::Bytes);
    for value in [None, Some(&b"b"[..]), Some(b"a"), None, Some(b"b")] {
        let value = value.map_or(Value::Null, |v| Value::Bytes(v.into()));
        column.push(&value).unwrap();
    }
    let (found, numbers) = codes(&column);
    assert_eq!(found, [b"a", b"b"]);
    assert_eq!(numbers, [0, 1, 0, 0, 1]);

    let mut nulls = ColumnVector::new(ColumnType::Bytes);
    for _ in 0..3 {
        nulls.push(&Value::Null).unwrap();
    }
    let (found, numbers) = codes(&nulls);
    assert_eq!(found, [b""]);
    assert_eq!(numbers, [0, 0, 0]);
}

#[test]
fn a_dictionary_takes_4096_distinct_values_and_no_more() {
    let mut column = ColumnVector::new(ColumnType::I32);
    for i in 0..ENTRIES as i32 {
        column.push(&Value::I32(i)).unwrap();
        column.push(&Value::I32(i)).unwrap();
    }
    let mut bytes = Vec::new();
    encoding(DICTIONARY).encode(&column, &mut bytes).unwrap();
    assert_eq!(encoding(DICTIONARY).estimate(&column), Some(bytes.len()));
    assert_eq!(
        encoding(DICTIONARY).decode_one(&bytes, 2 * ENTRIES as u32 - 1),
        Ok(Value::I32(ENTRIES as i32 - 1))
    );

    column.push(&Value::I32(-1)).unwrap();
    let mut out = Vec::new();
    let refused = encoding(DICTIONARY).encode(&column, &mut out);
    assert!(matches!(refused, Err(Error::InvalidArgument(_))));
    assert_eq!(out, []);
    assert_eq!(encoding(DICTIONARY).estimate(&column), None);
}

#[test]
fn the_estimate_of_large_entries_comes_from_a_part_of_them() {
    for_each_seed(10, |seed| {
        let mut rng = TestRng::new(seed);
        // 600 KB of entries, each in two rows.
        let pool: Vec<Vec<u8>> = (0..600).map(|_| rng.bytes(1_000)).collect();
        let values: Vec<Option<Vec<u8>>> = pool.iter().chain(&pool).cloned().map(Some).collect();
        let (_, input) = column(&mut rng, &values);
        let mut bytes = Vec::new();
        encoding(DICTIONARY).encode(&input, &mut bytes).unwrap();
        let estimate = encoding(DICTIONARY).estimate(&input).unwrap();
        assert!(
            estimate.abs_diff(bytes.len()) <= bytes.len() / 20,
            "{estimate} for {} bytes",
            bytes.len()
        );
    });
}

/// The bytes of the symbol table at the start of `bytes` (`docs/format.md` 7.9).
fn table_len(bytes: &[u8]) -> usize {
    let count = usize::from(bytes[0]);
    1 + count
        + bytes[1..=count]
            .iter()
            .map(|&len| usize::from(len))
            .sum::<usize>()
}

#[test]
fn fsst_of_random_bytes_is_at_most_twice_as_long_and_the_same_every_time() {
    for_each_seed(5, |seed| {
        let mut rng = TestRng::new(seed);
        let random = rng.below(70_000) as usize;
        for len in [0, 1, 2, 7, 8, 9, 100, 1_000, 20_000, random] {
            // Any byte, and a few letters, which make long symbols.
            let narrow: Vec<u8> = (0..len).map(|_| *rng.pick(b"abcd")).collect();
            for value in [rng.bytes(len), narrow] {
                let mut bytes = Vec::new();
                compress_one(&value, &mut bytes).unwrap();
                let most = 2 * len + table_len(&bytes);
                assert!(bytes.len() <= most, "{} bytes for {len}", bytes.len());
                let mut again = Vec::new();
                compress_one(&value, &mut again).unwrap();
                assert!(again == bytes, "other bytes the second time for {len}");
                let mut out = Vec::new();
                expand_one(&bytes, len, &mut out).unwrap();
                assert!(out == value, "{len} bytes");
            }
        }
        // A column: the codes of every batch are at most twice its values.
        let values = values(&mut rng, 3_000, Shape::Random);
        let (_, input) = column(&mut rng, &values);
        let mut bytes = Vec::new();
        encoding(FSST).encode(&input, &mut bytes).unwrap();
        let view = ColumnView::parse(&bytes).unwrap();
        for batch in 0..view.batches() {
            let stored = view.batch(batch).unwrap();
            let lengths = Packed::<u32>::parse(stored, false).unwrap().encoded_len();
            let codes = stored.len() - lengths.next_multiple_of(8);
            let raw: usize = values[view.batch_rows(batch)]
                .iter()
                .flatten()
                .map(Vec::len)
                .sum();
            assert!(codes <= 2 * raw, "{codes} codes for {raw} bytes");
        }
    });
}

/// Column data of a short column, or of two batches for the encoding that needs them.
fn small_column(rng: &mut TestRng, id: EncodingId) -> Vec<u8> {
    let rows = if id == ZSTD_DICT {
        1_100
    } else {
        1 + rng.below(90) as usize
    };
    let shape = *rng.pick(&[Shape::Pool, Shape::Random]);
    let values = values(rng, rows, shape);
    let (_, input) = column(rng, &values);
    let mut bytes = Vec::new();
    encoding(id).encode(&input, &mut bytes).unwrap();
    bytes
}

#[test]
fn every_cut_is_an_error() {
    for_each_seed(6, |seed| {
        let mut rng = TestRng::new(seed);
        for id in STRINGS {
            let bytes = small_column(&mut rng, id);
            let mut out = ColumnVector::new(ColumnType::Bytes);
            for cut in 0..bytes.len() {
                let batch = encoding(id).decode_batch(&bytes[..cut], 0, &mut out);
                assert!(batch.is_err(), "encoding {}, cut at {cut}", id.0);
                let one = encoding(id).decode_one(&bytes[..cut], 0);
                assert!(one.is_err(), "encoding {}, cut at {cut}", id.0);
            }
        }
        let value = b"cut me anywhere, cut me anywhere".to_vec();
        let mut bytes = Vec::new();
        compress_one(&value, &mut bytes).unwrap();
        for cut in 0..bytes.len() {
            let result = expand_one(&bytes[..cut], value.len(), &mut Vec::new());
            assert!(result.is_err(), "a long value cut at {cut}");
        }
    });
}

/// Changes one byte at a time, everywhere in short column data and in places of long data, and
/// reads what is left.
fn change_bytes(rng: &mut TestRng, id: EncodingId, mut bytes: Vec<u8>, ty: ColumnType) {
    let rows = ColumnView::parse(&bytes).unwrap().rows();
    let places: Vec<usize> = if bytes.len() <= 2_000 {
        (0..bytes.len()).collect()
    } else {
        (0..300)
            .map(|_| rng.below(bytes.len() as u64) as usize)
            .collect()
    };
    let mut out = ColumnVector::new(ty);
    for at in places {
        let before = bytes[at];
        bytes[at] ^= 1 + rng.below(255) as u8;
        for batch in 0..=rows / SLOTS {
            match encoding(id).decode_batch(&bytes, batch, &mut out) {
                Ok(()) => assert!(out.len() <= SLOTS),
                Err(_) => assert!(out.is_empty(), "half a batch, byte {at}"),
            }
        }
        for row in [0, rng.below(rows as u64 + 1), rows as u64 - 1] {
            let _ = encoding(id).decode_one(&bytes, row as u32);
        }
        bytes[at] = before;
    }
}

fn changed_strings(id: EncodingId) {
    for_each_seed(7, |seed| {
        let mut rng = TestRng::new(seed);
        let bytes = small_column(&mut rng, id);
        change_bytes(&mut rng, id, bytes, ColumnType::Bytes);
    });
}

#[test]
fn a_changed_byte_never_panics_plain() {
    changed_strings(PLAIN);
}

#[test]
fn a_changed_byte_never_panics_the_dictionary() {
    changed_strings(DICTIONARY);
    for_each_seed(8, |seed| {
        let mut rng = TestRng::new(seed);
        let ty = *rng.pick(&FIXED);
        let rows = 1 + rng.below(1_200) as usize;
        let (input, _) = fixed_column(&mut rng, ty, rows);
        let mut bytes = Vec::new();
        encoding(DICTIONARY).encode(&input, &mut bytes).unwrap();
        change_bytes(&mut rng, DICTIONARY, bytes, ty);
    });
}

#[test]
fn a_changed_byte_never_panics_fsst() {
    changed_strings(FSST);
    for_each_seed(9, |seed| {
        let mut rng = TestRng::new(seed);
        let value = b"a long value, a long value, a long value".repeat(5);
        let mut bytes = Vec::new();
        compress_one(&value, &mut bytes).unwrap();
        for at in 0..bytes.len() {
            let before = bytes[at];
            bytes[at] ^= 1 + rng.below(255) as u8;
            let mut out = Vec::new();
            match expand_one(&bytes, value.len(), &mut out) {
                Ok(()) => assert_eq!(out.len(), value.len()),
                Err(_) => assert_eq!(out, [], "half a value, byte {at}"),
            }
            bytes[at] = before;
        }
    });
}

#[test]
fn a_changed_byte_never_panics_zstd() {
    changed_strings(ZSTD);
}

#[test]
fn a_changed_byte_never_panics_zstd_with_a_dictionary() {
    changed_strings(ZSTD_DICT);
}
