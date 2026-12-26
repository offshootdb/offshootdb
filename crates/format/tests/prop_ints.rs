//! Properties of encodings 2 to 7 and of squeezed numbers, 15: every column comes back bit for bit, by batch and by row, and
//! broken bytes are refused without a panic. The 128-bit forms of encodings 4
//! and 15 are in `prop_floats.rs`.

use base::{Bitmap, ColumnData, ColumnType, ColumnVector, Error, Value, VarBytes};
use format::block::EncodingId;
use format::encoding::column::{
    ColumnBuilder, ColumnView, StorageClass, as_bytes, as_bytes_mut, read_fixed, storage_value,
    write_fixed,
};
use format::encoding::packed::write_packed;
use format::encoding::{Encoding, by_id, cold_only, takes};
use testkit::{TestRng, for_each_seed};

const TYPES: [ColumnType; 18] = [
    ColumnType::Bool,
    ColumnType::I16,
    ColumnType::I32,
    ColumnType::I64,
    ColumnType::Date,
    ColumnType::Timestamp,
    ColumnType::Decimal {
        precision: 38,
        scale: 4,
    },
    ColumnType::F32,
    ColumnType::F64,
    ColumnType::Text,
    ColumnType::Bytes,
    ColumnType::Uuid,
    ColumnType::Interval,
    ColumnType::Time,
    ColumnType::Vector { dims: 3 },
    ColumnType::Vector { dims: 8 },
    ColumnType::HalfVector { dims: 1 },
    ColumnType::BitVector { bits: 20 },
];

const ENCODINGS: [EncodingId; 7] = [
    EncodingId::CONSTANT,
    EncodingId::BITPACKED,
    EncodingId::FRAME,
    EncodingId::DELTA,
    EncodingId::RUN_LENGTH,
    EncodingId::BOOLEAN,
    EncodingId::SQUEEZED,
];

#[derive(Clone, Copy, Debug)]
enum Shape {
    Random,
    Outliers,
    Sorted,
    Gap,
    Runs,
    Constant,
    Alternating,
}

const SHAPES: [Shape; 7] = [
    Shape::Random,
    Shape::Outliers,
    Shape::Sorted,
    Shape::Gap,
    Shape::Runs,
    Shape::Constant,
    Shape::Alternating,
];

#[derive(Clone, Copy, Debug)]
enum Nulls {
    None,
    Some,
    All,
}

const NULLS: [Nulls; 3] = [Nulls::None, Nulls::Some, Nulls::All];

const ROWS: [usize; 7] = [1, 2, 1_023, 1_024, 1_025, 5_000, 65_536];

/// Which rows of a column are read one at a time, besides the batches.
#[derive(Clone, Copy, PartialEq)]
enum Singles {
    Every,
    /// The borders of the first batch, the last row and 300 others.
    Sample,
}

/// The seeds of a plain run, as many as `cargo xtask check` gives every test. Each long list of
/// cases is shared among them, so that all the seeds together cover it once.
const SEEDS: u64 = 25;

/// The cases of one seed: every 25th of the list, from the seed's place in it.
fn share<T>(cases: Vec<T>, seed: u64) -> impl Iterator<Item = T> {
    cases
        .into_iter()
        .skip((seed % SEEDS) as usize)
        .step_by(SEEDS as usize)
}

/// Every encoding of `ids` with every type it takes.
fn pairs(ids: &[EncodingId]) -> Vec<(EncodingId, ColumnType)> {
    ids.iter()
        .flat_map(|&id| types_of(id).into_iter().map(move |ty| (id, ty)))
        .collect()
}

/// The types an encoding takes, without the decimals of encodings 4 and 15.
fn types_of(id: EncodingId) -> Vec<ColumnType> {
    TYPES
        .into_iter()
        .filter(|&ty| takes(id, StorageClass::of_type(ty).unwrap()))
        .filter(|&ty| {
            !matches!(id, EncodingId::FRAME | EncodingId::SQUEEZED)
                || StorageClass::of_type(ty) != Ok(StorageClass::I128)
        })
        .collect()
}

/// The numbers of a column of this shape, as signed numbers of `width` bytes, at most 16.
fn numbers(rng: &mut TestRng, shape: Shape, rows: usize, width: usize) -> Vec<i128> {
    let bits = 8 * width.min(16) as u32;
    let max = i128::MAX >> (128 - bits);
    let any = |rng: &mut TestRng| {
        let wide = u128::from(rng.next_u64()) << 64 | u128::from(rng.next_u64());
        wide as i128 >> (128 - bits)
    };
    let step: i128 = if width <= 2 { 1 } else { 1_000 };
    let start = any(rng) / 4;
    let sorted = |rng: &mut TestRng, row: usize| {
        let jitter = i128::from(rng.below(3 * step as u64 + 1));
        start.wrapping_add(row as i128 * step + jitter)
    };
    match shape {
        Shape::Random => (0..rows).map(|_| any(rng)).collect(),
        Shape::Outliers => (0..rows)
            .map(|_| {
                if rng.chance(0.01) {
                    any(rng)
                } else {
                    start.wrapping_add(i128::from(rng.below(100)))
                }
            })
            .collect(),
        Shape::Sorted => (0..rows).map(|row| sorted(rng, row)).collect(),
        Shape::Gap => {
            let gap_at = rng.below(rows as u64) as usize;
            (0..rows)
                .map(|row| {
                    let value = sorted(rng, row);
                    if row < gap_at {
                        value
                    } else {
                        value.wrapping_add(max / 2)
                    }
                })
                .collect()
        }
        Shape::Runs => {
            let longest = *rng.pick(&[3, 30, 3_000]);
            let mut values = Vec::with_capacity(rows);
            while values.len() < rows {
                let value = any(rng);
                let length = 1 + rng.below(longest) as usize;
                values.resize(rows.min(values.len() + length), value);
            }
            values
        }
        Shape::Constant => vec![any(rng); rows],
        Shape::Alternating => (0..rows)
            .map(|row| if row % 2 == 0 { -max - 1 } else { max })
            .collect(),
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

/// A column of the shape. A null row holds a number too: an encoder must not care.
fn column(
    rng: &mut TestRng,
    ty: ColumnType,
    shape: Shape,
    rows: usize,
    nulls: Nulls,
    non_negative: bool,
) -> ColumnVector {
    let class = StorageClass::of_type(ty).unwrap();
    let width = match class {
        StorageClass::Bit => 1,
        StorageClass::Bytes => 8,
        _ => class.stored_width().unwrap(),
    };
    let mut numbers = numbers(rng, shape, rows, width);
    if non_negative {
        let max = i128::MAX >> (128 - 8 * width as u32);
        for number in &mut numbers {
            *number &= max;
        }
    }
    if matches!(shape, Shape::Alternating) {
        // The two ends of a float type are not the patterns of the two ends of an integer.
        let ends = match class {
            StorageClass::F32 => Some([f32::MIN, f32::MAX].map(|v| i128::from(v.to_bits()))),
            StorageClass::F64 => Some([f64::MIN, f64::MAX].map(|v| i128::from(v.to_bits()))),
            _ => None,
        };
        if let Some(ends) = ends {
            for (row, number) in numbers.iter_mut().enumerate() {
                *number = ends[row % 2];
            }
        }
    }

    let mut column = ColumnVector::new(ty);
    match class {
        StorageClass::Bit => {
            let bytes: Vec<u8> = numbers.iter().map(|&n| (n & 1) as u8).collect();
            read_fixed(&mut column.data, &bytes, 0).unwrap();
        }
        StorageClass::Bytes => {
            let values = as_bytes_mut(&mut column.data).unwrap();
            for number in numbers {
                values.push(number.to_string().as_bytes()).unwrap();
            }
        }
        _ => {
            let mut bytes = Vec::with_capacity(rows * width);
            for number in numbers {
                let le = number.to_le_bytes();
                bytes.extend((0..width).map(|i| le[i % 16]));
            }
            read_fixed(&mut column.data, &bytes, 0).unwrap();
        }
    }
    column.validity = validity(rng, rows, nulls);
    column
}

/// The bytes of each row of a column as they are.
fn values_of(column: &ColumnVector) -> VarBytes {
    if let Ok(values) = as_bytes(&column.data) {
        return values.clone();
    }
    let rows = column.len();
    let mut bytes = Vec::new();
    write_fixed(&column.data, 0..rows, &mut bytes).unwrap();
    let width = bytes.len() / rows.max(1);
    let offsets = (0..=rows).map(|row| (row * width) as u32).collect();
    VarBytes { offsets, bytes }
}

/// The bytes of every row, zero or empty for a null row, as a decoder must give them back.
fn expected_of(column: &ColumnVector) -> VarBytes {
    let values = values_of(column);
    let variable = as_bytes(&column.data).is_ok();
    let zeros = vec![0; values.get(0).unwrap().len()];
    let mut expected = VarBytes::new();
    for row in 0..column.len() {
        let value = values.get(row).unwrap();
        let null = if variable { &[] } else { &zeros[..] };
        expected
            .push(if column.is_null(row) { null } else { value })
            .unwrap();
    }
    expected
}

/// The runs that run-length finds: a null row repeats the value before it, or zero, and no run
/// crosses a batch.
fn runs_of(column: &ColumnVector) -> usize {
    let values = values_of(column);
    let zeros = vec![0; values.get(0).unwrap().len()];
    let mut before: &[u8] = &zeros;
    let mut runs = 0;
    for row in 0..column.len() {
        let value = if column.is_null(row) {
            before
        } else {
            values.get(row).unwrap()
        };
        if row % 1_024 == 0 || value != before {
            runs += 1;
        }
        before = value;
    }
    runs
}

/// Whether the encoding can hold the column: constant takes one value, bit-packing none below 0.
fn holds(id: EncodingId, input: &ColumnVector) -> bool {
    if id != EncodingId::CONSTANT && id != EncodingId::BITPACKED {
        return true;
    }
    let values = values_of(input);
    let mut present = (0..input.len())
        .filter(|&row| !input.is_null(row))
        .map(|row| values.get(row).unwrap());
    if id == EncodingId::BITPACKED {
        return present.all(|value| value.last().unwrap() & 0x80 == 0);
    }
    let first = present.next();
    present.all(|value| Some(value) == first)
}

/// The count-touched feature keeps every slice a view hands out; a long test lets them go.
fn forget_touched() {
    #[cfg(feature = "count-touched")]
    format::encoding::column::touched::reset();
}

/// Encodes, checks the estimate, and reads the batches in a random order and single rows, each
/// of which must give what its batch gives. A column the encoding cannot hold it must refuse.
fn round_trip(
    rng: &mut TestRng,
    id: EncodingId,
    ty: ColumnType,
    input: &ColumnVector,
    singles: Singles,
) {
    forget_touched();
    let encoding: &dyn Encoding = by_id(id).unwrap();
    let rows = input.len();
    let name = format!("{} of {ty:?}, {rows} rows", encoding.name());

    let estimate = encoding.estimate(input);
    let mut bytes = Vec::new();
    if let Err(error) = encoding.encode(input, &mut bytes) {
        assert!(!holds(id, input), "{name}: {error}");
        assert!(
            matches!(error, Error::InvalidArgument(_)),
            "{name}: {error}"
        );
        assert_eq!((estimate, bytes.len()), (None, 0), "{name}");
        return;
    }
    assert!(holds(id, input), "{name}: encoded what it cannot hold");
    // Only run-length has an estimate that says no to a column it can hold.
    let worth_it = id != EncodingId::RUN_LENGTH || rows >= 3 * runs_of(input);
    assert_eq!(estimate, worth_it.then_some(bytes.len()), "{name}");

    let class = StorageClass::of_type(ty).unwrap();
    let view = ColumnView::parse(&bytes).unwrap();
    assert_eq!((view.rows(), view.class()), (rows, class), "{name}");
    let expected = expected_of(input);

    let mut order: Vec<usize> = (0..view.batches()).collect();
    for i in (1..order.len()).rev() {
        order.swap(i, rng.below(i as u64 + 1) as usize);
    }
    let mut out = ColumnVector::new(ty);
    for batch in order {
        encoding.decode_batch(&bytes, batch, &mut out).unwrap();
        let range = view.batch_rows(batch);
        assert_eq!(out.len(), range.len(), "{name}, batch {batch}");
        let got = values_of(&out);
        for (i, row) in range.enumerate() {
            assert_eq!(out.is_null(i), input.is_null(row), "{name}, row {row}");
            assert_eq!(got.get(i), expected.get(row), "{name}, row {row}");
        }
    }

    // The batches gave the expected values, so a row that does too gives what its batch gives.
    // A value of a cold encoding takes its whole batch, so few of those are read.
    let others = if cold_only(id) { 8 } else { 300 };
    let chosen: Vec<usize> = if singles == Singles::Every && !cold_only(id) {
        (0..rows).collect()
    } else {
        let ends = [0, 1_023, 1_024, rows - 1];
        let random = (0..others).map(|_| rng.below(rows as u64) as usize);
        ends.into_iter()
            .chain(random)
            .filter(|&row| row < rows)
            .collect()
    };
    for row in chosen {
        let value = encoding.decode_one(&bytes, row as u32).unwrap();
        let want = if input.is_null(row) {
            Value::Null
        } else {
            storage_value(class, expected.get(row).unwrap(), 0).unwrap()
        };
        assert!(value.same_bits(&want), "{name}, row {row}");
    }

    let past = encoding.decode_one(&bytes, rows as u32);
    assert!(matches!(past, Err(Error::InvalidArgument(_))), "{name}");
    let past = encoding.decode_batch(&bytes, view.batches(), &mut out);
    assert!(matches!(past, Err(Error::InvalidArgument(_))), "{name}");
    assert!(out.is_empty(), "{name}");
    let mut other = ColumnVector::new(if ty == ColumnType::Bool {
        ColumnType::I32
    } else {
        ColumnType::Bool
    });
    let wrong = encoding.decode_batch(&bytes, 0, &mut other);
    assert!(matches!(wrong, Err(Error::InvalidArgument(_))), "{name}");
}

/// Every shape, size and share of nulls, for every type the encoding takes. Every row is read
/// alone too up to 5,000 rows, a sample of the rows above that.
fn every_column(id: EncodingId) {
    let mut cases = Vec::new();
    for ty in types_of(id) {
        for shape in SHAPES {
            for rows in ROWS {
                cases.extend(NULLS.map(|nulls| (ty, shape, rows, nulls)));
            }
        }
    }
    for_each_seed(SEEDS, |seed| {
        let mut rng = TestRng::new(seed);
        for (ty, shape, rows, nulls) in share(cases.clone(), seed) {
            let non_negative = id == EncodingId::BITPACKED;
            let input = column(&mut rng, ty, shape, rows, nulls, non_negative);
            let singles = if rows <= 5_000 {
                Singles::Every
            } else {
                Singles::Sample
            };
            round_trip(&mut rng, id, ty, &input, singles);
        }
    });
}

/// Every one of 65,536 rows alone, for one column of each type the encoding takes.
fn every_row_of_long_columns(id: EncodingId) {
    for_each_seed(SEEDS, |seed| {
        let mut rng = TestRng::new(seed);
        for ty in share(types_of(id), seed) {
            let input = suited(&mut rng, id, ty, 65_536, Nulls::Some);
            round_trip(&mut rng, id, ty, &input, Singles::Every);
        }
    });
}

macro_rules! round_trips {
    ($($matrix:ident, $long:ident => $id:ident;)+) => {
        $(
            #[test]
            fn $matrix() {
                every_column(EncodingId::$id);
            }

            #[test]
            fn $long() {
                every_row_of_long_columns(EncodingId::$id);
            }
        )+
    };
}

round_trips! {
    constant_columns_come_back, each_row_of_long_constant_columns => CONSTANT;
    bit_packed_columns_come_back, each_row_of_long_bit_packed_columns => BITPACKED;
    frame_of_reference_columns_come_back, each_row_of_long_frame_columns => FRAME;
    delta_columns_come_back, each_row_of_long_delta_columns => DELTA;
    run_length_columns_come_back, each_row_of_long_run_length_columns => RUN_LENGTH;
    boolean_columns_come_back, each_row_of_long_boolean_columns => BOOLEAN;
    squeezed_columns_come_back, rows_of_long_squeezed_columns => SQUEEZED;
}

/// A column that the encoding holds, of a shape that suits it.
fn suited(
    rng: &mut TestRng,
    id: EncodingId,
    ty: ColumnType,
    rows: usize,
    nulls: Nulls,
) -> ColumnVector {
    let shape = match id {
        EncodingId::CONSTANT => Shape::Constant,
        EncodingId::RUN_LENGTH => Shape::Runs,
        _ => *rng.pick(&[Shape::Random, Shape::Outliers, Shape::Sorted, Shape::Runs]),
    };
    column(rng, ty, shape, rows, nulls, id == EncodingId::BITPACKED)
}

fn encoded(id: EncodingId, column: &ColumnVector) -> Vec<u8> {
    let mut bytes = Vec::new();
    by_id(id).unwrap().encode(column, &mut bytes).unwrap();
    bytes
}

#[test]
fn the_estimate_is_the_length_at_any_number_of_rows() {
    for_each_seed(SEEDS, |seed| {
        let mut rng = TestRng::new(seed);
        for id in ENCODINGS {
            let types = types_of(id);
            for _ in 0..4 {
                let ty = *rng.pick(&types);
                let rows = 1 + rng.below(5_000) as usize;
                let nulls = *rng.pick(&NULLS);
                let input = suited(&mut rng, id, ty, rows, nulls);
                let estimate = by_id(id).unwrap().estimate(&input);
                let length = encoded(id, &input).len();
                let worth_it = id != EncodingId::RUN_LENGTH || rows >= 3 * runs_of(&input);
                assert_eq!(estimate, worth_it.then_some(length), "{id:?} {ty:?} {rows}");
            }
        }
    });
}

#[test]
fn every_cut_of_the_bytes_is_an_error() {
    for_each_seed(1, |seed| {
        let mut rng = TestRng::new(seed);
        for id in ENCODINGS {
            let encoding = by_id(id).unwrap();
            for ty in types_of(id) {
                for (rows, nulls) in [(1, Nulls::All), (70, Nulls::Some), (1_025, Nulls::None)] {
                    forget_touched();
                    let input = suited(&mut rng, id, ty, rows, nulls);
                    let bytes = encoded(id, &input);
                    let mut out = ColumnVector::new(ty);
                    for cut in 0..bytes.len() {
                        let cut_bytes = &bytes[..cut];
                        let batch = encoding.decode_batch(cut_bytes, 0, &mut out);
                        assert!(
                            matches!(batch, Err(Error::Corrupt { .. })),
                            "{id:?} {ty:?} {rows} rows cut at {cut}: {batch:?}"
                        );
                        assert!(out.is_empty());
                        let one = encoding.decode_one(cut_bytes, 0);
                        assert!(
                            matches!(one, Err(Error::Corrupt { .. })),
                            "{id:?} {ty:?} {rows} rows cut at {cut}: {one:?}"
                        );
                    }
                }
            }
        }
    });
}

/// Reads all that there is to read. Whatever it gets, nothing may panic, and a failed batch
/// leaves nothing behind.
fn read_all(id: EncodingId, bytes: &[u8], out: &mut ColumnVector, rows: &[u32]) {
    forget_touched();
    let encoding = by_id(id).unwrap();
    let batches = ColumnView::parse(bytes).map_or(1, |view| view.batches());
    for batch in 0..batches {
        match encoding.decode_batch(bytes, batch, out) {
            Ok(()) => assert!(out.len() <= 1_024),
            Err(_) => assert!(out.is_empty(), "half a batch after an error"),
        }
    }
    for &row in rows {
        let _ = encoding.decode_one(bytes, row);
    }
}

#[test]
fn any_changed_byte_is_an_error_or_a_column() {
    for_each_seed(SEEDS, |seed| {
        let mut rng = TestRng::new(seed);
        for (id, ty) in share(pairs(&ENCODINGS), seed) {
            let mut out = ColumnVector::new(ty);
            // Every bit of a short column, so that every field is changed.
            let input = suited(&mut rng, id, ty, 70, Nulls::Some);
            let mut bytes = encoded(id, &input);
            for at in 0..bytes.len() {
                for bit in 0..8 {
                    bytes[at] ^= 1 << bit;
                    read_all(id, &bytes, &mut out, &[0, 35, 69]);
                    bytes[at] ^= 1 << bit;
                }
            }
            // Random bytes of a column of two batches.
            let input = suited(&mut rng, id, ty, 1_100, Nulls::None);
            let mut bytes = encoded(id, &input);
            for _ in 0..300 {
                let at = rng.below(bytes.len() as u64) as usize;
                let change = 1 + rng.below(255) as u8;
                bytes[at] ^= change;
                let row = rng.below(1_101) as u32;
                read_all(id, &bytes, &mut out, &[row, 1_099]);
                bytes[at] ^= change;
            }
        }
    });
}

/// The column data of `column` with the shared part and the batches given.
fn rebuilt(id: EncodingId, column: &ColumnVector, shared: &[u8], batches: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut builder = ColumnBuilder::new(&mut bytes, id, column).unwrap();
    builder.set_shared(shared).unwrap();
    for batch in batches {
        builder.batch().extend_from_slice(batch);
    }
    builder.finish().unwrap();
    bytes
}

/// The shared part and the batches of column data.
fn pieces(bytes: &[u8]) -> (Vec<u8>, Vec<Vec<u8>>) {
    let view = ColumnView::parse(bytes).unwrap();
    let batches = (0..view.batches())
        .map(|batch| view.batch(batch).unwrap().to_vec())
        .collect();
    (view.shared().to_vec(), batches)
}

#[test]
fn a_batch_of_another_length_is_corrupt() {
    for_each_seed(SEEDS, |seed| {
        let mut rng = TestRng::new(seed);
        for (id, ty) in share(pairs(&ENCODINGS), seed) {
            let encoding = by_id(id).unwrap();
            let mut input = suited(&mut rng, id, ty, 1_100, Nulls::Some);
            // Row 1,050 is read alone below, and a null row is answered without its batch.
            input.validity.as_mut().unwrap().set(1_050, true).unwrap();
            let (shared, batches) = pieces(&encoded(id, &input));
            let mut out = ColumnVector::new(ty);
            for change in [-8isize, -2, -1, 1, 2, 8] {
                let mut changed = batches.clone();
                let length = changed[1].len().checked_add_signed(change);
                let Some(length) = length else { continue };
                changed[1].resize(length, 0);
                let bytes = rebuilt(id, &input, &shared, &changed);
                let what = format!("{id:?} {ty:?}, {change} bytes");

                // The batch before it still reads, the changed one does not.
                encoding.decode_batch(&bytes, 0, &mut out).unwrap();
                let batch = encoding
                    .decode_batch(&bytes, 1, &mut out)
                    .map(|()| Value::Null);
                let one = encoding.decode_one(&bytes, 1_050);
                for (read, result) in [("batch", batch), ("one", one)] {
                    let Err(Error::Corrupt { offset, .. }) = result else {
                        panic!("{what}, {read}: {result:?}");
                    };
                    assert!(offset <= bytes.len() as u64, "{what}: offset {offset}");
                }
                assert!(out.is_empty(), "{what}");
            }
        }
    });
}

#[test]
fn a_shared_part_that_should_not_be_there_is_corrupt() {
    for_each_seed(1, |seed| {
        let mut rng = TestRng::new(seed);
        for id in ENCODINGS {
            if id == EncodingId::CONSTANT {
                continue;
            }
            let encoding = by_id(id).unwrap();
            let ty = types_of(id)[0];
            let input = suited(&mut rng, id, ty, 70, Nulls::None);
            let (_, batches) = pieces(&encoded(id, &input));
            let bytes = rebuilt(id, &input, &[0; 8], &batches);
            let mut out = ColumnVector::new(ty);
            let batch = encoding.decode_batch(&bytes, 0, &mut out);
            assert!(
                matches!(batch, Err(Error::Corrupt { .. })),
                "{id:?}: {batch:?}"
            );
            let one = encoding.decode_one(&bytes, 0);
            assert!(matches!(one, Err(Error::Corrupt { .. })), "{id:?}: {one:?}");
        }
    });
}

/// A batch that starts like a packed batch or a list of runs, and goes on anyhow.
fn any_batch(rng: &mut TestRng, id: EncodingId, class: StorageClass) -> Vec<u8> {
    let mut bytes = Vec::new();
    match id {
        EncodingId::BITPACKED | EncodingId::FRAME | EncodingId::DELTA => {
            if id == EncodingId::DELTA {
                bytes.extend(rng.bytes(128));
            }
            let lane = 8 * class.value_width() as u8;
            let width = rng.below(u64::from(lane) + 2) as u8;
            let patches = *rng.pick(&[0u16, 1, 2, 9, 1_025]);
            bytes.extend([lane, width]);
            bytes.extend(patches.to_le_bytes());
            let flags = u32::from(id != EncodingId::BITPACKED);
            bytes.extend(flags.to_le_bytes());
            if flags == 1 {
                // Sign-extended, as a reader wants it.
                let reference = rng.next_u64() as i64 >> (64 - u32::from(lane));
                bytes.extend(reference.to_le_bytes());
            }
            bytes.extend(rng.bytes(128 * usize::from(width)));
            // Positions that rise, or anything.
            let count = usize::from(patches.min(16));
            let mut list: Vec<u8> = (0..count)
                .flat_map(|i| (i as u16 * 60).to_le_bytes())
                .collect();
            if rng.chance(0.3) {
                list = rng.bytes(2 * count);
            }
            list.resize((2 * count).next_multiple_of(8), 0);
            list.extend(rng.bytes(count * usize::from(lane / 8)));
            bytes.extend(list);
        }
        EncodingId::RUN_LENGTH => {
            let runs = 1 + rng.below(8) as u16;
            bytes.extend(runs.to_le_bytes());
            let mut ends: Vec<u16> = (0..runs).map(|_| 1 + rng.below(70) as u16).collect();
            if rng.chance(0.8) {
                ends.sort_unstable();
                ends.dedup();
                *ends.last_mut().unwrap() = 70;
            }
            for end in ends {
                bytes.extend(end.to_le_bytes());
            }
            bytes.resize(bytes.len().next_multiple_of(8), 0);
            bytes.extend(rng.bytes(usize::from(runs) * class.stored_width().unwrap()));
        }
        _ => bytes.extend(rng.bytes(16)),
    }
    // Sometimes a little short or long.
    if rng.chance(0.2) {
        let length = bytes.len() + 4 - rng.below(8) as usize;
        bytes.resize(length, 0xA5);
    }
    bytes
}

#[test]
fn any_batch_in_a_good_frame_is_an_error_or_a_column() {
    for_each_seed(SEEDS, |seed| {
        let mut rng = TestRng::new(seed);
        let mut read = 0;
        // Constant has no batch content.
        for (id, ty) in pairs(&ENCODINGS[1..]) {
            let class = StorageClass::of_type(ty).unwrap();
            let input = suited(&mut rng, id, ty, 70, Nulls::None);
            let mut out = ColumnVector::new(ty);
            for _ in 0..8 {
                let batch = any_batch(&mut rng, id, class);
                let bytes = rebuilt(id, &input, &[], &[batch]);
                read_all(id, &bytes, &mut out, &[0, 33, 69]);
                let encoding = by_id(id).unwrap();
                read += usize::from(encoding.decode_batch(&bytes, 0, &mut out).is_ok());
            }
        }
        // The shapes are good often enough to reach past the first checks.
        assert!(read > 40, "only {read} batches could be read");
    });
}

/// `docs/format.md` 7.3 has the writer keep negative values out; a reader takes the bits.
#[test]
fn a_bit_packed_reader_takes_any_bits() {
    let mut input = ColumnVector::new(ColumnType::I16);
    input.data = ColumnData::I16(vec![1, 2, 3]);
    let mut packed = Vec::new();
    write_packed(&[-1i16 as u16, 2, i16::MIN as u16], false, &mut packed).unwrap();
    let bytes = rebuilt(EncodingId::BITPACKED, &input, &[], &[packed]);
    let encoding = by_id(EncodingId::BITPACKED).unwrap();
    let mut out = ColumnVector::new(ColumnType::I16);
    encoding.decode_batch(&bytes, 0, &mut out).unwrap();
    assert_eq!(out.data, ColumnData::I16(vec![-1, 2, i16::MIN]));
    assert_eq!(encoding.decode_one(&bytes, 0), Ok(Value::I16(-1)));
}
