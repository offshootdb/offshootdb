//! The fuzz targets of the format (contracts A4): `fuzz/fuzz_targets/` calls them, and
//! `tests/fuzz_quick.rs` runs each on 20,000 inputs. No input may make one panic.
//!
//! Random bytes rarely pass a frame or a checksum, so each target also runs its input in a shape
//! that does: a column frame around it, or a block header with a good checksum.

use crate::block::{
    EncodingId, FORMAT_VERSION, KIND_DATA, KIND_LONG_VALUE, MAGIC, OPEN_HEADER_BYTES,
};
use crate::encoding::column::{ColumnBuilder, ColumnView, StorageClass};
use crate::encoding::{Encoding, by_id, takes};
use crate::header::{BlockHeader, open_block};
use crate::longvalue::{LongRef, decode_long, read_long_table};
use crate::reader::BlockReader;
use base::{BATCH_ROWS, Bitmap, ColumnId, ColumnType, ColumnVector, MAIN, Seq, TableId, Value};

/// The decoders of one target: its encodings and the column types that they fill.
struct Family {
    encodings: &'static [EncodingId],
    types: &'static [ColumnType],
}

const INTS: Family = Family {
    encodings: &[
        EncodingId::CONSTANT,
        EncodingId::BITPACKED,
        EncodingId::FRAME,
        EncodingId::DELTA,
        EncodingId::RUN_LENGTH,
        EncodingId::BOOLEAN,
        EncodingId::DICTIONARY,
        EncodingId::RAW,
        EncodingId::SQUEEZED,
        EncodingId::SQUEEZED_DICT,
    ],
    types: &[
        ColumnType::Bool,
        ColumnType::I16,
        ColumnType::I32,
        ColumnType::I64,
    ],
};

const STRINGS: Family = Family {
    encodings: &[
        EncodingId::PLAIN,
        EncodingId::CONSTANT,
        EncodingId::DICTIONARY,
        EncodingId::FSST,
        EncodingId::ZSTD,
        EncodingId::ZSTD_DICT,
        EncodingId::SQUEEZED,
        EncodingId::SQUEEZED_DICT,
        EncodingId::SQUEEZED_TEXT,
    ],
    types: &[
        ColumnType::Text,
        ColumnType::Bytes,
        ColumnType::Uuid,
        ColumnType::BitVector { bits: 20 },
    ],
};

const FLOATS: Family = Family {
    encodings: &[
        EncodingId::CONSTANT,
        EncodingId::FRAME,
        EncodingId::RUN_LENGTH,
        EncodingId::DICTIONARY,
        EncodingId::ALP,
        EncodingId::ALP_RD,
        EncodingId::RAW,
        EncodingId::SQUEEZED,
        EncodingId::SQUEEZED_DICT,
    ],
    types: &[
        ColumnType::F32,
        ColumnType::F64,
        ColumnType::Decimal {
            precision: 38,
            scale: 4,
        },
    ],
};

/// Encodings of integers and booleans: the first byte picks one, the second a column type that it
/// takes, and the rest is column data.
pub fn decode_ints(data: &[u8]) {
    decode(data, &INTS);
}

/// [`decode_ints`] for variable bytes and the dictionary.
pub fn decode_strings(data: &[u8]) {
    decode(data, &STRINGS);
}

/// [`decode_ints`] for floats and decimals.
pub fn decode_floats(data: &[u8]) {
    decode(data, &FLOATS);
}

/// Item `index` of a list that may be picked from by any byte.
fn pick<T: Copy>(items: &[T], byte: u8) -> Option<T> {
    let index = usize::from(byte).checked_rem(items.len())?;
    items.get(index).copied()
}

fn decode(data: &[u8], family: &Family) {
    let [which, class, rest @ ..] = data else {
        return;
    };
    let Some(id) = pick(family.encodings, *which) else {
        return;
    };
    let fitting: Vec<ColumnType> = family
        .types
        .iter()
        .copied()
        .filter(|&ty| StorageClass::of_type(ty).is_ok_and(|class| takes(id, class)))
        .collect();
    let (Some(ty), Ok(encoding)) = (pick(&fitting, *class), by_id(id)) else {
        return;
    };
    run(encoding, rest, ty);
    run(encoding, &agreeing(rest, id, ty), ty);
    if let Some(framed) = framed(rest, id, ty) {
        run(encoding, &framed, ty);
    }
}

/// Every batch, one past the last, and a few single values.
fn run(encoding: &dyn Encoding, data: &[u8], ty: ColumnType) {
    let rows = ColumnView::parse(data).map_or(1, |view| view.rows());
    let mut out = ColumnVector::new(ty);
    for batch in 0..=rows.div_ceil(BATCH_ROWS) {
        if encoding.decode_batch(data, batch, &mut out).is_err() {
            assert!(out.is_empty(), "half a batch after an error");
        }
    }
    for row in [0, 1, rows / 2, rows.saturating_sub(1), rows] {
        let _ = encoding.decode_one(data, u32::try_from(row).unwrap_or(u32::MAX));
    }
    let _ = encoding.decode_one(data, u32::MAX);
}

/// The input with its encoding, class and width as the decoder expects them, so that a change of
/// the fuzzer elsewhere in the input gets past them.
fn agreeing(data: &[u8], id: EncodingId, ty: ColumnType) -> Vec<u8> {
    let mut agreed = data.to_vec();
    if let (Some(prelude), Ok(class)) = (agreed.first_chunk_mut::<8>(), StorageClass::of_type(ty)) {
        let [e0, e1] = id.0.to_le_bytes();
        let [w0, w1, w2, w3] = class.value_width().to_le_bytes();
        let [_, _, _, flags, ..] = *prelude;
        *prelude = [e0, e1, class.tag(), flags & 1, w0, w1, w2, w3];
    }
    agreed
}

/// A well-formed column of this encoding and class whose shared part and batches are the input.
fn framed(data: &[u8], id: EncodingId, ty: ColumnType) -> Option<Vec<u8>> {
    let (&[r0, r1, nulls, s0, s1], rest) = data.split_first_chunk::<5>()?;
    let rows = 1 + usize::from(u16::from_le_bytes([r0, r1])) % 3_000;
    let mut column = ColumnVector::new(ty);
    for _ in 0..rows {
        column.push(&Value::Null).ok()?;
    }
    // Every `nulls`-th row is null, when `nulls` is above 1.
    column.validity = (nulls > 1).then(|| {
        let mut present = Bitmap::new();
        for row in 0..rows {
            present.push(row % usize::from(nulls) != 0);
        }
        present
    });
    let shared_len = usize::from(u16::from_le_bytes([s0, s1])).min(rest.len());
    let (shared, batches) = rest.split_at_checked(shared_len)?;

    let mut out = Vec::new();
    let mut builder = ColumnBuilder::new(&mut out, id, &column).ok()?;
    builder.set_shared(shared).ok()?;
    let each = batches.len().div_ceil(builder.batches()).max(1);
    let mut pieces = batches.chunks(each);
    for _ in 0..builder.batches() {
        builder
            .batch()
            .extend_from_slice(pieces.next().unwrap_or_default());
    }
    builder.finish().ok()?;
    Some(out)
}

/// The body header and column entries, and the open header in front of them.
pub fn block_header(data: &[u8]) {
    let mut scratch = Vec::new();
    let _ = open_block(data, None, &mut scratch);
    let _ = BlockHeader::parse(data, u32::try_from(data.len()).unwrap_or(u32::MAX));
    if let Some((header_len, body)) = data.split_first_chunk::<4>() {
        let _ = BlockHeader::parse(body, u32::from_le_bytes(*header_len));
    }
}

/// A whole block, as given, with `stored_len` and the checksum repaired, and behind a good open
/// header.
pub fn block_open(data: &[u8]) {
    read_block(data);
    if let Some(repaired) = repaired(data) {
        read_block(&repaired);
    }
    if let Some((header_len, body)) = data.split_first_chunk::<4>() {
        read_block(&framed_block(
            KIND_DATA,
            u32::from_le_bytes(*header_len),
            body,
        ));
    }
}

/// The block with its `stored_len` set to the bytes at hand and its checksum made good.
fn repaired(data: &[u8]) -> Option<Vec<u8>> {
    let mut block = data.to_vec();
    let stored_len = u32::try_from(block.len()).ok()?;
    block
        .get_mut(16..)?
        .first_chunk_mut::<4>()?
        .copy_from_slice(&stored_len.to_le_bytes());
    block.get_mut(20..)?.first_chunk_mut::<4>()?.fill(0);
    let checksum = kernels::crc::crc32c(0, &block);
    block
        .get_mut(20..)?
        .first_chunk_mut::<4>()?
        .copy_from_slice(&checksum.to_le_bytes());
    Some(block)
}

/// An open header, not sealed, around `body`.
fn framed_block(kind: u8, header_len: u32, body: &[u8]) -> Vec<u8> {
    let mut block = Vec::with_capacity(OPEN_HEADER_BYTES + body.len());
    block.extend_from_slice(&MAGIC);
    block.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    block.extend_from_slice(&[kind, 0]);
    block.extend_from_slice(&header_len.to_le_bytes());
    block.resize(OPEN_HEADER_BYTES, 0);
    block.extend_from_slice(body);
    repaired(&block).unwrap_or(block)
}

/// Everything a reader can do with a block, bounded for a fuzz run.
fn read_block(bytes: &[u8]) {
    let mut scratch = Vec::new();
    let Ok(reader) = BlockReader::open(bytes, None, &mut scratch) else {
        return;
    };
    let header = reader.header();
    let rows = header.rows;
    let mut meta = Vec::new();
    for batch in 0..=header.batches().min(64) {
        let _ = reader.read_meta(batch, &mut meta);
        for column in header.columns.iter().take(64) {
            let mut out = ColumnVector::new(column.ty);
            if reader.read_batch(column.id, batch, &mut out).is_err() {
                assert!(out.is_empty(), "half a batch after an error");
            }
            let _ = reader.decoded_bytes(column.id, batch);
        }
    }
    let mut key_columns = Vec::new();
    for column in &header.columns {
        for row in [0, rows / 2, rows.saturating_sub(1), rows] {
            let _ = reader.read_value(column.id, row);
            let _ = reader.long_ref(column.id, row);
        }
        if column.key_position > 0 {
            key_columns.push((column.key_position, column.id));
        }
    }
    // The key of the first row is found; no key and a short key are refused.
    key_columns.sort_unstable();
    let key: Result<Vec<Value>, _> = key_columns
        .iter()
        .map(|&(_, id)| reader.read_value(id, 0))
        .collect();
    if let Ok(key) = key {
        for max_seq in [Seq(0), Seq(u64::MAX >> 1)] {
            let _ = reader.find(MAIN, &key, max_seq);
        }
    }
    let _ = reader.find(MAIN, &[], Seq(0));
}

/// The chunk blocks of a long value and the table that points to them: the first 20 bytes make
/// the reference, the rest are the blocks or the table.
pub fn long_value(data: &[u8]) {
    let Some((head, stored)) = data.split_first_chunk::<20>() else {
        return;
    };
    let word = |at: usize| {
        let bytes = head.get(at..).and_then(<[u8]>::first_chunk);
        bytes.map_or(0, |&bytes| u32::from_le_bytes(bytes))
    };
    let at = LongRef {
        offset: 0,
        stored_len: u32::try_from(stored.len()).unwrap_or(u32::MAX),
        value_len: word(0),
        chunks: word(4) as u16,
        column: ColumnId(word(8)),
        table: TableId(word(12)),
    };
    let mut out = Vec::new();
    let _ = decode_long(stored, None, &at, &mut out);
    for block in [
        repaired(stored),
        Some(framed_block(KIND_LONG_VALUE, 32, stored)),
    ]
    .into_iter()
    .flatten()
    {
        let at = LongRef {
            stored_len: u32::try_from(block.len()).unwrap_or(u32::MAX),
            ..at
        };
        let _ = decode_long(&block, None, &at, &mut out);
    }
    let _ = read_long_table(stored, word(16), word(4), at.column, at.table);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::all;

    /// Without this, a fuzz run would only ever be refused at the door.
    #[test]
    fn a_framed_input_passes_the_column_frame_of_every_decoder() {
        let input: Vec<u8> = (0..=255).collect();
        let mut reached = Vec::new();
        for family in [INTS, STRINGS, FLOATS] {
            for &id in family.encodings {
                let mut fitting = 0;
                for &ty in family.types {
                    if !takes(id, StorageClass::of_type(ty).unwrap()) {
                        continue;
                    }
                    fitting += 1;
                    let framed = framed(&input, id, ty).unwrap();
                    ColumnView::parse_as(&framed, id).unwrap();
                    ColumnView::parse_as(&agreeing(&framed, id, ty), id).unwrap();
                }
                assert!(fitting > 0, "encoding {} has no column", id.0);
                reached.push(id);
            }
        }
        for encoding in all() {
            assert!(reached.contains(&encoding.id()), "{}", encoding.name());
        }
    }

    #[test]
    fn a_repaired_block_has_a_good_length_and_checksum() {
        let block = framed_block(KIND_DATA, 7, &[9; 100]);
        let mut unsummed = block.clone();
        unsummed[20..24].fill(0);
        assert_eq!(block[..8], MAGIC);
        assert_eq!(block[16..20], 164u32.to_le_bytes());
        assert_eq!(
            block[20..24],
            kernels::crc::crc32c(0, &unsummed).to_le_bytes()
        );
        assert_eq!(repaired(&block), Some(block));
        assert_eq!(repaired(&[0; 23]), None, "no room for the fields");
    }
}
