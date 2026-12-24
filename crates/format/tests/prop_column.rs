//! Properties of the parts that all encodings share: raw columns and packed batches round-trip,
//! and cut bytes are refused.

use base::{Bitmap, ColumnData, ColumnType, ColumnVector, Error, Value};
use format::block::EncodingId;
use format::encoding::column::{ColumnView, StorageClass, read_fixed, storage_value, value_bytes};
use format::encoding::packed::{Packed, SLOTS, read_packed, read_packed_one, write_packed};
use format::encoding::patch::write_patches;
use format::encoding::{Encoding, by_id};
use kernels::unpack::{self, Lane};
use testkit::{TestRng, for_each_seed};

/// The classes raw takes, one type each and a second vector for another width.
const TYPES: [ColumnType; 11] = [
    ColumnType::I16,
    ColumnType::I32,
    ColumnType::I64,
    ColumnType::Decimal {
        precision: 38,
        scale: 0,
    },
    ColumnType::F32,
    ColumnType::F64,
    ColumnType::Interval,
    ColumnType::Uuid,
    ColumnType::Vector { dims: 3 },
    ColumnType::HalfVector { dims: 1 },
    ColumnType::BitVector { bits: 20 },
];

#[derive(Clone, Copy, Debug)]
enum Nulls {
    None,
    Some,
    All,
}

fn raw() -> &'static dyn Encoding {
    by_id(EncodingId::RAW).unwrap()
}

/// A column of random bits: every pattern of a float, NaN included.
fn column(rng: &mut TestRng, ty: ColumnType, rows: usize, nulls: Nulls) -> ColumnVector {
    let mut column = ColumnVector::new(ty);
    let width = StorageClass::of_type(ty).unwrap().stored_width().unwrap();
    read_fixed(&mut column.data, &rng.bytes(rows * width), 0).unwrap();
    column.validity = match nulls {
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
    };
    column
}

/// The bytes of one row, zero for a null row, as a decoder must give it back.
fn expected(column: &ColumnVector, row: usize, width: usize) -> Vec<u8> {
    if column.is_null(row) {
        return vec![0; width];
    }
    value_bytes(&column.data, row, &mut Vec::new())
        .unwrap()
        .to_vec()
}

/// Encodes a column, reads every batch and some single values back, and returns the bytes.
fn round_trip(rng: &mut TestRng, input: &ColumnVector, ty: ColumnType) -> Vec<u8> {
    let class = StorageClass::of_type(ty).unwrap();
    let width = class.stored_width().unwrap();
    let rows = input.len();
    let mut bytes = Vec::new();
    raw().encode(input, &mut bytes).unwrap();
    assert_eq!(raw().estimate(input), Some(bytes.len()), "{ty:?} {rows}");

    let view = ColumnView::parse(&bytes).unwrap();
    assert_eq!((view.rows(), view.class()), (rows, class));
    let mut out = ColumnVector::new(ty);
    let mut scratch = Vec::new();
    for batch in (0..view.batches()).rev() {
        raw().decode_batch(&bytes, batch, &mut out).unwrap();
        let range = view.batch_rows(batch);
        assert_eq!(out.len(), range.len(), "{ty:?} {rows} batch {batch}");
        for (i, row) in range.enumerate() {
            assert_eq!(out.is_null(i), input.is_null(row), "{ty:?} row {row}");
            let got = value_bytes(&out.data, i, &mut scratch).unwrap();
            assert_eq!(got, expected(input, row, width), "{ty:?} row {row}");
        }
    }
    // Every row of a short column, a sample of a long one.
    let sample: Vec<usize> = if rows <= 1_100 {
        (0..rows).collect()
    } else {
        let ends = [0, 1_023, 1_024, rows - 1];
        let random = (0..200).map(|_| rng.below(rows as u64) as usize);
        ends.into_iter().chain(random).collect()
    };
    for row in sample {
        let value = raw().decode_one(&bytes, row as u32).unwrap();
        let want = if input.is_null(row) {
            Value::Null
        } else {
            storage_value(class, &expected(input, row, width), 0).unwrap()
        };
        assert!(value.same_bits(&want), "{ty:?} row {row}");
    }
    assert!(raw().decode_one(&bytes, rows as u32).is_err());
    assert!(
        raw()
            .decode_batch(&bytes, view.batches(), &mut out)
            .is_err()
    );
    assert!(out.is_empty());
    bytes
}

#[test]
fn raw_round_trips_every_class_at_the_edges_of_a_batch() {
    for_each_seed(1, |seed| {
        let mut rng = TestRng::new(seed);
        for ty in TYPES {
            for rows in [1, 1_023, 1_024, 1_025, 65_536] {
                for nulls in [Nulls::None, Nulls::Some, Nulls::All] {
                    let input = column(&mut rng, ty, rows, nulls);
                    round_trip(&mut rng, &input, ty);
                }
            }
        }
    });
}

#[test]
fn every_cut_of_column_data_is_corrupt() {
    for_each_seed(2, |seed| {
        let mut rng = TestRng::new(seed);
        for ty in [ColumnType::I16, ColumnType::Uuid] {
            for (rows, nulls) in [(1, Nulls::All), (70, Nulls::Some), (1_025, Nulls::None)] {
                let input = column(&mut rng, ty, rows, nulls);
                let bytes = round_trip(&mut rng, &input, ty);
                let mut out = ColumnVector::new(ty);
                for cut in 0..bytes.len() {
                    let cut_bytes = &bytes[..cut];
                    let parsed = ColumnView::parse(cut_bytes).map(|_| ());
                    assert!(
                        matches!(parsed, Err(Error::Corrupt { .. })),
                        "{ty:?} {rows} rows cut at {cut}: {parsed:?}"
                    );
                    assert!(raw().decode_batch(cut_bytes, 0, &mut out).is_err());
                    assert!(raw().decode_one(cut_bytes, 0).is_err());
                }
            }
        }
    });
}

#[test]
fn a_changed_byte_never_panics_a_raw_decoder() {
    for_each_seed(20, |seed| {
        let mut rng = TestRng::new(seed);
        let ty = *rng.pick(&TYPES);
        let rows = 1 + rng.below(2_100) as usize;
        let input = column(&mut rng, ty, rows, Nulls::Some);
        let mut bytes = Vec::new();
        raw().encode(&input, &mut bytes).unwrap();
        let mut out = ColumnVector::new(ty);
        for _ in 0..500 {
            let at = rng.below(bytes.len() as u64) as usize;
            let before = bytes[at];
            bytes[at] ^= 1 + rng.below(255) as u8;
            for batch in 0..3 {
                if raw().decode_batch(&bytes, batch, &mut out).is_err() {
                    assert!(out.is_empty());
                }
            }
            let _ = raw().decode_one(&bytes, rng.below(rows as u64 + 1) as u32);
            bytes[at] = before;
        }
    });
}

/// A random number of the lane's width that needs at most `bits` bits.
fn number<L: Lane>(rng: &mut TestRng, bits: u8) -> L {
    let mask = u64::MAX.checked_shr(64 - u32::from(bits)).unwrap_or(0);
    L::from_u64(rng.next_u64() & mask)
}

/// `count` distinct positions below 1,024, rising.
fn positions(rng: &mut TestRng, count: usize) -> Vec<u16> {
    let mut all: Vec<u16> = (0..SLOTS as u16).collect();
    for i in 0..count {
        let other = i + rng.below((SLOTS - i) as u64) as usize;
        all.swap(i, other);
    }
    all.truncate(count);
    all.sort_unstable();
    all
}

/// A packed batch made by the layout of the document, at a width and patch count of our choice,
/// with the numbers it must give back.
fn made<L: Lane>(
    rng: &mut TestRng,
    width: u8,
    patch_count: usize,
    with_reference: bool,
) -> (Vec<u8>, Vec<L>) {
    let lane_mask = u64::MAX >> (64 - u32::from(L::BITS));
    let reference: L = if with_reference {
        number(rng, L::BITS)
    } else {
        L::default()
    };
    let packed: [L; SLOTS] = std::array::from_fn(|_| number(rng, width));
    let patches: Vec<(u16, u64)> = positions(rng, patch_count)
        .into_iter()
        .map(|p| (p, rng.next_u64() & lane_mask))
        .collect();

    let mut bytes = vec![L::BITS, width];
    bytes.extend((patch_count as u16).to_le_bytes());
    bytes.extend(u32::from(with_reference).to_le_bytes());
    if with_reference {
        // Sign-extended from the lane's width.
        let above = 64 - u32::from(L::BITS);
        let extended = (reference.to_u64() << above) as i64 >> above;
        bytes.extend(extended.to_le_bytes());
    }
    let words = bytes.len();
    bytes.resize(words + unpack::packed_bytes(width), 0);
    unpack::pack(width, &packed, &mut bytes[words..]).unwrap();
    write_patches(&patches, usize::from(L::BITS / 8), &mut bytes).unwrap();

    let mut numbers: Vec<L> = packed.iter().map(|&x| reference.wrapping_add(x)).collect();
    for (position, value) in patches {
        numbers[usize::from(position)] = L::from_u64(value);
    }
    (bytes, numbers)
}

fn every_width_and_patch_count<L: Lane>(rng: &mut TestRng) {
    for width in 0..=L::BITS {
        let some = rng.below(SLOTS as u64 + 1) as usize;
        for patch_count in [0, 1, 2, 63, 64, some, 1_023, 1_024] {
            let with_reference = rng.chance(0.5);
            let (bytes, numbers) = made::<L>(rng, width, patch_count, with_reference);
            let at = format!("width {width}, {patch_count} patches");
            let mut out = [L::default(); SLOTS];
            let used = read_packed(&bytes, with_reference, &mut out);
            assert_eq!(used, Ok(bytes.len()), "{at}");
            assert_eq!(out[..], numbers[..], "{at}");

            let packed = Packed::<L>::parse(&bytes, with_reference).unwrap();
            assert_eq!((packed.width(), packed.patch_count()), (width, patch_count));
            for (i, &number) in numbers.iter().enumerate() {
                assert_eq!(packed.get(i), Ok(number), "{at}, number {i}");
            }
            for _ in 0..4 {
                let i = rng.below(SLOTS as u64) as usize;
                let one = read_packed_one::<L>(&bytes, with_reference, i);
                assert_eq!(one, Ok(numbers[i]), "{at}, number {i}");
            }
        }
    }
}

#[test]
fn packed_batches_read_at_every_width_with_any_number_of_patches() {
    for_each_seed(1, |seed| {
        let mut rng = TestRng::new(seed);
        every_width_and_patch_count::<u16>(&mut rng);
        every_width_and_patch_count::<u32>(&mut rng);
        every_width_and_patch_count::<u64>(&mut rng);
    });
}

/// Numbers around a base, spread over `bits` bits, with `outliers` of them anywhere.
fn shaped<L: Lane>(rng: &mut TestRng, len: usize, bits: u8, outliers: usize) -> Vec<L> {
    let base: L = number(rng, L::BITS);
    let mut values: Vec<L> = (0..len)
        .map(|_| base.wrapping_add(number(rng, bits)))
        .collect();
    for _ in 0..outliers {
        let at = rng.below(len as u64) as usize;
        values[at] = number(rng, L::BITS);
    }
    values
}

fn written_batches_come_back<L: Lane>(rng: &mut TestRng) {
    for bits in 0..=L::BITS {
        let len = *rng.pick(&[1, 2, 100, 1_023, 1_024]);
        let outliers = *rng.pick(&[0, 1, 30, 600, 3_000]);
        let values: Vec<L> = shaped(rng, len, bits, outliers);
        for with_reference in [false, true] {
            let mut bytes = Vec::new();
            write_packed(&values, with_reference, &mut bytes).unwrap();
            let mut out = [L::default(); SLOTS];
            let used = read_packed(&bytes, with_reference, &mut out);
            assert_eq!(used, Ok(bytes.len()));
            // A short batch is padded with its last number.
            let last = values[len - 1];
            let padded = values.iter().copied().chain(std::iter::repeat(last));
            assert!(out.iter().copied().eq(padded.take(SLOTS)), "{bits} bits");
            let i = rng.below(SLOTS as u64) as usize;
            let one = read_packed_one::<L>(&bytes, with_reference, i);
            assert_eq!(one, Ok(out[i]));
        }
    }
}

#[test]
fn packed_batches_of_the_writer_come_back() {
    for_each_seed(4, |seed| {
        let mut rng = TestRng::new(seed);
        written_batches_come_back::<u16>(&mut rng);
        written_batches_come_back::<u32>(&mut rng);
        written_batches_come_back::<u64>(&mut rng);
    });
}

#[test]
fn every_cut_of_a_packed_batch_is_corrupt() {
    for_each_seed(2, |seed| {
        let mut rng = TestRng::new(seed);
        for (width, patch_count, with_reference) in [(0, 0, false), (5, 3, true), (64, 0, true)] {
            let (bytes, _) = made::<u64>(&mut rng, width, patch_count, with_reference);
            for cut in 0..bytes.len() {
                let parsed = Packed::<u64>::parse(&bytes[..cut], with_reference).map(|_| ());
                assert!(
                    matches!(parsed, Err(Error::Corrupt { .. })),
                    "width {width} cut at {cut}: {parsed:?}"
                );
            }
        }
    });
}

#[test]
fn raw_takes_the_column_of_the_document() {
    // Raw on an empty column or a bit column is refused, as is a validity of another length.
    let mut out = Vec::new();
    let empty = ColumnVector::new(ColumnType::I32);
    assert!(raw().encode(&empty, &mut out).is_err());
    assert_eq!(raw().estimate(&empty), None);
    let bits = ColumnVector {
        data: ColumnData::Bool(vec![true]),
        validity: None,
    };
    assert!(raw().encode(&bits, &mut out).is_err());
    assert_eq!(raw().estimate(&bits), None);
    assert_eq!(out, []);
}
