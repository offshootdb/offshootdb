//! What a reader allocates for data that claims far more than it holds (`docs/format.md` 12):
//! a zstd frame that declares 1 GiB, lengths that add up to 1 GiB, a dictionary of 60,000
//! entries. Each is refused with a peak under 1 MiB. zstd allocates its contexts itself, which
//! the counter does not see; every case here is refused before zstd is asked.
//!
//! One test: the counter is of the whole process.

use base::{ColumnType, ColumnVector, Error, Result, Value};
use format::block::EncodingId;
use format::encoding::by_id;
use format::encoding::column::ColumnBuilder;
use format::encoding::fsst::expand_one;
use format::encoding::packed::write_packed;
use format::encoding::zstd::expand_frame;
use testkit::alloc::{CountingAlloc, measure};

#[global_allocator]
static ALLOCATOR: CountingAlloc = CountingAlloc;

const MIB: usize = 1 << 20;
const GIB: usize = 1 << 30;
const PEAK: usize = MIB;

/// Runs `f`, which must give `Corrupt` with a peak under 1 MiB.
fn refused<T: std::fmt::Debug>(case: &str, f: impl FnOnce() -> Result<T>) {
    let (result, report) = measure(f);
    assert!(
        matches!(result, Err(Error::Corrupt { .. })),
        "{case}: {result:?}"
    );
    assert!(
        report.peak < PEAK,
        "{case}: a peak of {} bytes",
        report.peak
    );
}

/// Refuses a whole batch.
fn batch_refused(case: &str, id: EncodingId, ty: ColumnType, data: &[u8]) {
    let encoding = by_id(id).unwrap();
    let mut out = ColumnVector::new(ty);
    refused(case, || encoding.decode_batch(data, 0, &mut out));
    assert!(out.is_empty(), "{case}");
}

/// Refuses a whole batch and its first value alone.
fn both_refused(case: &str, id: EncodingId, ty: ColumnType, data: &[u8]) {
    batch_refused(case, id, ty, data);
    refused(case, || by_id(id).unwrap().decode_one(data, 0));
}

/// Column data of `rows` rows with this shared part, every batch being `batch`.
fn column_data(
    id: EncodingId,
    ty: ColumnType,
    rows: usize,
    shared: &[u8],
    batch: &[u8],
) -> Vec<u8> {
    let mut column = ColumnVector::new(ty);
    let value = match ty {
        ColumnType::I32 => Value::I32(0),
        _ => Value::Bytes([].into()),
    };
    for _ in 0..rows {
        column.push(&value).unwrap();
    }
    let mut out = Vec::new();
    let mut builder = ColumnBuilder::new(&mut out, id, &column).unwrap();
    builder.set_shared(shared).unwrap();
    for _ in 0..builder.batches() {
        builder.batch().extend_from_slice(batch);
    }
    builder.finish().unwrap();
    out
}

/// The packed lengths of a batch, padded as a batch stores them. Places past the last length
/// repeat it.
fn lengths(of: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    write_packed(of, false, &mut out).unwrap();
    out.resize(out.len().next_multiple_of(8), 0);
    out
}

/// A squeezed batch of `count` zeros in this many planes, each stored as it is
/// (`docs/format.md` 6.4).
fn squeezed(planes: u8, count: u16) -> Vec<u8> {
    let mut out = vec![planes, 0];
    for _ in 0..planes {
        out.extend(count.to_le_bytes());
    }
    out.resize(out.len() + usize::from(planes) * usize::from(count), 0);
    out
}

fn codes(of: &[u16]) -> Vec<u8> {
    let mut out = Vec::new();
    write_packed(of, false, &mut out).unwrap();
    out
}

/// A zstd frame of one raw block of 5 bytes, with a descriptor, a window byte if any and a
/// content size of 4 bytes (RFC 8878 3.1.1).
fn frame(descriptor: u8, window: Option<u8>, content_size: usize) -> Vec<u8> {
    let mut frame = vec![0x28, 0xB5, 0x2F, 0xFD, descriptor];
    frame.extend(window);
    frame.extend((content_size as u32).to_le_bytes());
    frame.extend([1 | 5 << 3, 0, 0]);
    frame.extend(b"hello");
    frame
}

/// A batch of zstd: lengths, the raw length and a frame.
fn zstd_batch(of: &[u32], raw_len: usize, frame: &[u8]) -> Vec<u8> {
    let mut batch = lengths(of);
    batch.extend((raw_len as u32).to_le_bytes());
    batch.extend_from_slice(frame);
    batch
}

fn frames_that_declare_1_gib() {
    // Single segment: the window is the content.
    let huge = frame(0xA0, None, GIB);
    for raw_len in [GIB, 5] {
        refused("a frame of 1 GiB", || {
            expand_frame(&huge, raw_len, &[], &mut Vec::new())
        });
    }
    // A window byte of exponent 20 is a window of 1 GiB.
    let wide = frame(0x80, Some(20 << 3), 1024);
    refused("a window of 1 GiB", || {
        expand_frame(&wide, 1024, &[], &mut Vec::new())
    });
    for id in [EncodingId::ZSTD, EncodingId::ZSTD_DICT] {
        for (case, batch) in [
            ("a frame of 1 GiB", zstd_batch(&[1; 1024], 1024, &huge)),
            ("a window of 1 GiB", zstd_batch(&[1; 1024], 1024, &wide)),
            ("a raw length of 1 GiB", zstd_batch(&[1; 1024], GIB, &huge)),
        ] {
            let data = column_data(id, ColumnType::Bytes, 1024, &[], &batch);
            both_refused(case, id, ColumnType::Bytes, &data);
        }
    }
}

/// A frame inside a squeezed batch, there without its magic number, that declares far more than its
/// part may hold.
fn parts_that_declare_1_gib() {
    let huge = frame(0xA0, None, GIB).split_off(4);
    for (id, head) in [
        (EncodingId::SQUEEZED, &[0, 255, 255, 0, 0, 0, 0, 0][..]),
        (EncodingId::SQUEEZED_DICT, &[]),
    ] {
        let mut batch = head.to_vec();
        if id == EncodingId::SQUEEZED {
            batch.extend(0i64.to_le_bytes());
        }
        batch.extend([1, 0]);
        batch.extend((huge.len() as u16).to_le_bytes());
        batch.extend_from_slice(&huge);
        let two = column_data(EncodingId::RAW, ColumnType::I32, 2, &[], &[0; 8]);
        let shared = if id == EncodingId::SQUEEZED {
            &[][..]
        } else {
            &two
        };
        let data = column_data(id, ColumnType::I32, 1024, shared, &batch);
        both_refused("a part of 1 GiB", id, ColumnType::I32, &data);
    }
}

fn lengths_that_add_up_to_1_gib() {
    let each = [MIB as u32; 1024];
    let mut plain = lengths(&each);
    plain.extend([0; 64]);
    let zstd = zstd_batch(&each, GIB, &frame(0xA0, None, GIB));
    let empty_table = [0];
    for (id, shared, batch) in [
        (EncodingId::PLAIN, &[][..], &plain),
        (EncodingId::FSST, &empty_table[..], &plain),
        (EncodingId::ZSTD, &[][..], &zstd),
        (EncodingId::ZSTD_DICT, &[][..], &zstd),
    ] {
        let data = column_data(id, ColumnType::Bytes, 1024, shared, batch);
        both_refused("lengths of 1 GiB", id, ColumnType::Bytes, &data);
    }

    // Squeezed lengths of 1 MiB and of nearly 2^64 each, in planes that are stored as they are.
    for (planes, high) in [(3, 0x10), (8, 0xFF)] {
        let mut batch = squeezed(planes, 1024);
        let last = batch.len() - 1024;
        batch[last..].fill(high);
        batch.extend(frame(0xA0, None, GIB));
        let id = EncodingId::SQUEEZED_TEXT;
        let data = column_data(id, ColumnType::Bytes, 1024, &[], &batch);
        both_refused("squeezed lengths of 1 GiB", id, ColumnType::Bytes, &data);
    }

    // FSST: the codes are all there, 2 MiB of them, and decode to 16 MiB.
    let table = b"\x01\x08abcdefgh";
    let mut batch = lengths(&[2 * 1024; 1024]);
    batch.resize(batch.len() + 2 * MIB, 0);
    let data = column_data(EncodingId::FSST, ColumnType::Bytes, 1024, table, &batch);
    batch_refused(
        "codes of 16 MiB",
        EncodingId::FSST,
        ColumnType::Bytes,
        &data,
    );
    // The same in one value.
    let mut batch = lengths(&[2 * MIB as u32]);
    batch.resize(batch.len() + 2 * MIB, 0);
    let data = column_data(EncodingId::FSST, ColumnType::Bytes, 1, table, &batch);
    both_refused(
        "a value of 16 MiB",
        EncodingId::FSST,
        ColumnType::Bytes,
        &data,
    );

    let mut long = table.to_vec();
    long.resize(long.len() + 2 * MIB, 0);
    for raw_len in [GIB, 16 * MIB, 5] {
        refused("a long value", || {
            expand_one(&long, raw_len, &mut Vec::new())
        });
    }
}

/// The column data of a dictionary of 1,024 rows whose entries are `entries` and whose codes are
/// all `code`.
fn dictionary(ty: ColumnType, entries: &[u8], code: u16) -> Vec<u8> {
    column_data(
        EncodingId::DICTIONARY,
        ty,
        1024,
        entries,
        &codes(&[code; 1024]),
    )
}

fn dictionaries_that_claim_too_much() {
    // 60,000 entries that are really there.
    let numbers = {
        let mut out = Vec::new();
        let mut column = ColumnVector::new(ColumnType::I32);
        for i in 0..60_000 {
            column.push(&Value::I32(i)).unwrap();
        }
        by_id(EncodingId::RAW)
            .unwrap()
            .encode(&column, &mut out)
            .unwrap();
        out
    };
    let mut column = ColumnVector::new(ColumnType::Bytes);
    for _ in 0..60_000 {
        column.push(&Value::Bytes([7].into())).unwrap();
    }
    for (ty, entries) in [
        (ColumnType::I32, numbers.clone()),
        (ColumnType::Bytes, {
            let mut out = Vec::new();
            by_id(EncodingId::PLAIN)
                .unwrap()
                .encode(&column, &mut out)
                .unwrap();
            out
        }),
    ] {
        let data = dictionary(ty, &entries, 0);
        both_refused("60,000 entries", EncodingId::DICTIONARY, ty, &data);
        let id = EncodingId::SQUEEZED_DICT;
        let data = column_data(id, ty, 1024, &entries, &squeezed(1, 1024));
        both_refused("60,000 entries, squeezed", id, ty, &data);
    }
    // 60,000 entries that are only claimed: the rows of the prelude of a short column.
    let mut claimed = column_data(EncodingId::RAW, ColumnType::I32, 2, &[], &[0; 8]);
    claimed[8..12].copy_from_slice(&60_000u32.to_le_bytes());
    let data = dictionary(ColumnType::I32, &claimed, 0);
    both_refused(
        "a claim of 60,000 entries",
        EncodingId::DICTIONARY,
        ColumnType::I32,
        &data,
    );

    // A code past the entries, at the largest width.
    let two = column_data(EncodingId::RAW, ColumnType::I32, 2, &[], &[0; 8]);
    let data = dictionary(ColumnType::I32, &two, u16::MAX);
    both_refused(
        "a code past the entries",
        EncodingId::DICTIONARY,
        ColumnType::I32,
        &data,
    );

    // One entry of 100 KiB that 1,024 codes ask for: 100 MiB.
    let mut entry = lengths(&[100 * 1024]);
    entry.resize(entry.len() + 100 * 1024, b'x');
    let entry = column_data(EncodingId::PLAIN, ColumnType::Bytes, 1, &[], &entry);
    let data = dictionary(ColumnType::Bytes, &entry, 0);
    batch_refused(
        "codes of 100 MiB",
        EncodingId::DICTIONARY,
        ColumnType::Bytes,
        &data,
    );
}

/// Entries that no row asks for take no memory, however much they decode to.
fn entries_that_no_row_asks_for() {
    // 4,096 FSST entries: in each of the four batches the first decodes to 8 bytes and the
    // others to 7.5 MiB together.
    let mut entries = ColumnVector::new(ColumnType::Bytes);
    for _ in 0..4096 {
        entries.push(&Value::Bytes([].into())).unwrap();
    }
    let mut lens = [960; 1024];
    lens[0] = 1;
    let mut batch = lengths(&lens);
    batch.resize(batch.len() + 1 + 1023 * 960, 0);
    let mut shared = Vec::new();
    let mut builder = ColumnBuilder::new(&mut shared, EncodingId::FSST, &entries).unwrap();
    builder.set_shared(b"\x01\x08abcdefgh").unwrap();
    for _ in 0..4 {
        builder.batch().extend_from_slice(&batch);
    }
    builder.finish().unwrap();

    // The rows ask for the small entry of each batch in turn.
    let asked: Vec<u16> = (0..1024).map(|row| row % 4 * 1024).collect();
    let data = column_data(
        EncodingId::DICTIONARY,
        ColumnType::Bytes,
        1024,
        &shared,
        &codes(&asked),
    );
    let encoding = by_id(EncodingId::DICTIONARY).unwrap();
    let mut out = ColumnVector::new(ColumnType::Bytes);
    let (result, report) = measure(|| encoding.decode_batch(&data, 0, &mut out));
    result.unwrap();
    assert_eq!(out.len(), 1024);
    assert_eq!(out.get(1023), Ok(Value::Bytes(b"abcdefgh"[..].into())));
    assert!(report.peak < PEAK, "a peak of {} bytes", report.peak);
}

#[test]
fn what_claims_more_than_it_holds_is_refused_without_memory() {
    frames_that_declare_1_gib();
    parts_that_declare_1_gib();
    lengths_that_add_up_to_1_gib();
    dictionaries_that_claim_too_much();
    entries_that_no_row_asks_for();
}
