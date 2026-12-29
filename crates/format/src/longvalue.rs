//! Values that lie in blocks of their own behind their data block (`docs/format.md` 8), and the
//! table that points to them.
//!
//! What a reference and a chunk say is untrusted. No memory is taken for `value_len`: a value
//! grows as its chunks are read, each at most 1 MiB.

use crate::block::{
    CHUNK_HEADER_BYTES, KIND_LONG_VALUE, LONG_CHUNK_BYTES, LONG_REF_BYTES, MAX_ROWS,
    MAX_VALUE_BYTES, OPEN_HEADER_BYTES, Opener, Sealer, Temperature, corrupt, offset_by, round8,
};
use crate::encoding::{fsst, zstd};
use crate::header::{array_at, frame_block, open_block, u16_at, u32_at, u64_at};
use base::{ColumnId, Error, Result, TableId};

/// The fewest bytes of a chunk block: its two headers and one byte of the value.
const MIN_CHUNK_BLOCK_BYTES: u64 = (OPEN_HEADER_BYTES + CHUNK_HEADER_BYTES + 1) as u64;

/// Where a long value lies, and what its chunk blocks must say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LongRef {
    /// From the end of the data block to the value's first chunk block.
    pub offset: u64,
    /// The bytes of all its chunk blocks.
    pub stored_len: u32,
    pub value_len: u32,
    pub chunks: u16,
    pub column: ColumnId,
    pub table: TableId,
}

/// Where a reader of blocks gets long values from.
pub trait LongValues {
    /// Puts the whole value into `out`, replacing what it held.
    fn read(&self, at: &LongRef, out: &mut Vec<u8>) -> Result<()>;

    /// Appends the whole value to `out`. On an error `out` may hold a part of it.
    ///
    /// A batch puts its long values together with this. A source that has the chunk blocks in
    /// memory saves a copy with [`append_long`].
    fn append(&self, at: &LongRef, out: &mut Vec<u8>) -> Result<()> {
        let mut value = Vec::new();
        self.read(at, &mut value)?;
        out.extend_from_slice(&value);
        Ok(())
    }
}

/// The bytes of the long value table of a column with `count` long values.
pub const fn long_table_len(count: usize) -> usize {
    round8(4 * count) + LONG_REF_BYTES * count
}

/// How the data of a chunk is stored (8.2). The number is the `codec` field.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Raw = 0,
    Zstd = 1,
    Fsst = 2,
}

/// Appends the chunk blocks of `value` to `out`, which holds the long value blocks that follow
/// the data block, so that the offset of the reference is the length `out` had. On an error `out`
/// is as it was.
///
/// Cold chunks use zstd and hot ones FSST; a chunk that this would shrink by less than 5% is
/// stored raw. Besides what `out` grows by, it takes about 3 MiB.
pub fn encode_long(
    value: &[u8],
    column: ColumnId,
    table: TableId,
    temperature: Temperature,
    sealer: Option<&dyn Sealer>,
    out: &mut Vec<u8>,
) -> Result<LongRef> {
    let codec = match temperature {
        Temperature::Hot => Codec::Fsst,
        Temperature::Cold => Codec::Zstd,
    };
    encode_long_with(codec, value, column, table, temperature, sealer, out)
}

/// [`encode_long`] with the codec to try. For tests.
#[doc(hidden)]
pub fn encode_long_with(
    codec: Codec,
    value: &[u8],
    column: ColumnId,
    table: TableId,
    temperature: Temperature,
    sealer: Option<&dyn Sealer>,
    out: &mut Vec<u8>,
) -> Result<LongRef> {
    if value.is_empty() || value.len() > MAX_VALUE_BYTES {
        return Err(Error::InvalidArgument(format!(
            "a long value holds 1 to {MAX_VALUE_BYTES} bytes, not {}",
            value.len()
        )));
    }
    let start = out.len();
    let at = LongRef {
        offset: start as u64,
        stored_len: 0,
        value_len: value.len() as u32,
        chunks: value.len().div_ceil(LONG_CHUNK_BYTES) as u16,
        column,
        table,
    };
    if let Err(error) = write_chunks(codec, value, &at, temperature, sealer, out) {
        out.truncate(start);
        return Err(error);
    }
    Ok(LongRef {
        // At most 1,024 chunks of little more than 1 MiB.
        stored_len: (out.len() - start) as u32,
        ..at
    })
}

fn write_chunks(
    codec: Codec,
    value: &[u8],
    at: &LongRef,
    temperature: Temperature,
    sealer: Option<&dyn Sealer>,
    out: &mut Vec<u8>,
) -> Result<()> {
    let mut packed = Vec::new();
    let mut body = Vec::new();
    for (number, raw) in value.chunks(LONG_CHUNK_BYTES).enumerate() {
        packed.clear();
        match codec {
            Codec::Raw => {}
            Codec::Zstd => zstd::compress_frame(raw, &mut packed)?,
            Codec::Fsst => fsst::compress_one(raw, &mut packed)?,
        }
        let (stored_codec, data) = if codec != Codec::Raw && saves_enough(raw.len(), packed.len()) {
            (codec, packed.as_slice())
        } else {
            (Codec::Raw, raw)
        };
        body.clear();
        body.extend_from_slice(&at.value_len.to_le_bytes());
        body.extend_from_slice(&(number as u16).to_le_bytes());
        body.extend_from_slice(&at.chunks.to_le_bytes());
        body.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        body.extend_from_slice(&(stored_codec as u32).to_le_bytes());
        body.extend_from_slice(&at.column.0.to_le_bytes());
        body.extend_from_slice(&at.table.0.to_le_bytes());
        body.resize(CHUNK_HEADER_BYTES, 0);
        body.extend_from_slice(data);
        let block = frame_block(
            KIND_LONG_VALUE,
            temperature,
            CHUNK_HEADER_BYTES as u32,
            &body,
            sealer,
        )?;
        out.extend_from_slice(&block);
    }
    Ok(())
}

/// Whether `packed` bytes in place of `raw` save at least 5%.
fn saves_enough(raw: usize, packed: usize) -> bool {
    packed.saturating_mul(20) <= raw.saturating_mul(19)
}

/// Puts the value of `stored`, the chunk blocks that `at` names, into `out`, checking every
/// chunk against `at`. On an error `out` is left empty.
///
/// The offset of a `Corrupt` counts from the start of `stored`. Besides `out` it takes a buffer
/// of about 1 MiB for sealed chunks.
pub fn decode_long(
    stored: &[u8],
    opener: Option<&dyn Opener>,
    at: &LongRef,
    out: &mut Vec<u8>,
) -> Result<()> {
    out.clear();
    append_long(stored, opener, at, out)
}

/// [`decode_long`] behind what `out` holds, which stays. On an error `out` is as it was.
pub fn append_long(
    stored: &[u8],
    opener: Option<&dyn Opener>,
    at: &LongRef,
    out: &mut Vec<u8>,
) -> Result<()> {
    let start = out.len();
    let result = read_chunks(stored, opener, at, out);
    if result.is_err() {
        out.truncate(start);
    }
    result
}

fn read_chunks(
    stored: &[u8],
    opener: Option<&dyn Opener>,
    at: &LongRef,
    out: &mut Vec<u8>,
) -> Result<()> {
    if !ref_holds(at) || stored.len() as u64 != u64::from(at.stored_len) {
        return Err(corrupt(
            "a long value reference that does not fit its chunks",
            0,
        ));
    }
    let value_len = at.value_len as usize;
    let first = out.len();
    let mut scratch = Vec::new();
    // Where the next chunk block starts.
    let mut start = 0;
    for number in 0..at.chunks {
        let rest = stored.get(start..).unwrap_or_default();
        let block =
            open_block(rest, opener, &mut scratch).map_err(|error| offset_by(error, start))?;
        // A field at `field` of the chunk header.
        let wrong = |what, field: usize| corrupt(what, (start + OPEN_HEADER_BYTES + field) as u64);
        if block.header.kind != KIND_LONG_VALUE
            || block.header.header_len as usize != CHUNK_HEADER_BYTES
        {
            return Err(corrupt(
                "a block that is not a chunk of a long value",
                start as u64,
            ));
        }
        let head: &[u8; CHUNK_HEADER_BYTES] = block
            .body
            .first_chunk()
            .ok_or_else(|| wrong("a chunk that ends inside its header", 0))?;
        if head.iter().skip(24).any(|&byte| byte != 0) {
            return Err(Error::NotSupported("a reserved byte of a chunk header"));
        }
        if u32_at(head, 0) != at.value_len {
            return Err(wrong("a chunk of a value of another length", 0));
        }
        if u16_at(head, 4) != number {
            return Err(wrong("a chunk out of its place", 4));
        }
        if u16_at(head, 6) != at.chunks {
            return Err(wrong("a chunk of a value with another chunk count", 6));
        }
        let raw_len = u32_at(head, 8) as usize;
        if !(1..=LONG_CHUNK_BYTES).contains(&raw_len) || raw_len > value_len - (out.len() - first) {
            return Err(wrong("a chunk of an impossible length", 8));
        }
        if ColumnId(u32_at(head, 16)) != at.column {
            return Err(wrong("a chunk of another column", 16));
        }
        if TableId(u32_at(head, 20)) != at.table {
            return Err(wrong("a chunk of another table", 20));
        }
        let data = block.body.get(CHUNK_HEADER_BYTES..).unwrap_or_default();
        let before = out.len();
        let data_at = start + OPEN_HEADER_BYTES + CHUNK_HEADER_BYTES;
        match u32_at(head, 12) {
            0 if data.len() == raw_len => out.extend_from_slice(data),
            0 => return Err(wrong("a raw chunk of another length than it says", 8)),
            1 => zstd::expand_frame(data, raw_len, &[], out)
                .map_err(|error| offset_by(error, data_at))?,
            2 => fsst::expand_one(data, raw_len, out).map_err(|error| offset_by(error, data_at))?,
            _ => return Err(Error::NotSupported("an unknown codec of a chunk")),
        }
        if out.len() != before + raw_len {
            return Err(wrong("a chunk that expands to another length", 8));
        }
        start += block.header.stored_len as usize;
    }
    if start != stored.len() {
        return Err(corrupt("bytes behind the last chunk", start as u64));
    }
    if out.len() - first != value_len {
        return Err(corrupt(
            "chunks that do not add up to the value",
            start as u64,
        ));
    }
    Ok(())
}

/// Whether the numbers of a reference can be those of a value cut into chunks of 1 byte to 1 MiB.
fn ref_holds(at: &LongRef) -> bool {
    let value_len = at.value_len as usize;
    let chunks = usize::from(at.chunks);
    (1..=MAX_VALUE_BYTES).contains(&value_len)
        && (value_len.div_ceil(LONG_CHUNK_BYTES)..=value_len).contains(&chunks)
        && u64::from(at.stored_len) >= chunks as u64 * MIN_CHUNK_BLOCK_BYTES
        && at.offset.checked_add(u64::from(at.stored_len)).is_some()
}

/// The place in `values` of a reference that shares bytes with another.
fn overlapping(values: &[(u32, LongRef)]) -> Option<usize> {
    let mut spans: Vec<(u64, u64, usize)> = values
        .iter()
        .enumerate()
        .map(|(index, (_, at))| {
            let end = at.offset.saturating_add(u64::from(at.stored_len));
            (at.offset, end, index)
        })
        .collect();
    spans.sort_unstable();
    spans.windows(2).find_map(|pair| match *pair {
        [(_, end, _), (start, _, index)] if start < end => Some(index),
        _ => None,
    })
}

/// Appends the long value table of one column: the rows, which rise, and their references.
///
/// `InvalidArgument`, with nothing written, when the rows do not rise or a reference is one that
/// [`read_long_table`] refuses.
pub fn write_long_table(values: &[(u32, LongRef)], out: &mut Vec<u8>) -> Result<()> {
    if values.len() > MAX_ROWS
        || !values.is_sorted_by(|(first, _), (second, _)| first < second)
        || !values.iter().all(|(_, at)| ref_holds(at))
        || overlapping(values).is_some()
    {
        return Err(Error::InvalidArgument(format!(
            "{} long values that no table holds: rows must rise and references fit",
            values.len()
        )));
    }
    let start = out.len();
    for (row, _) in values {
        out.extend_from_slice(&row.to_le_bytes());
    }
    out.resize(start + round8(4 * values.len()), 0);
    for (_, at) in values {
        out.extend_from_slice(&at.offset.to_le_bytes());
        out.extend_from_slice(&at.stored_len.to_le_bytes());
        out.extend_from_slice(&at.value_len.to_le_bytes());
        out.extend_from_slice(&at.chunks.to_le_bytes());
        out.extend_from_slice(&[0; 6]);
    }
    Ok(())
}

/// Reads the table of a column with `count` long values, in a block of `rows` rows. The column
/// and the table go into each reference. `bytes` starts with the table; the offset of a
/// `Corrupt` counts from there.
pub fn read_long_table(
    bytes: &[u8],
    count: u32,
    rows: u32,
    column: ColumnId,
    table: TableId,
) -> Result<Vec<(u32, LongRef)>> {
    if count > rows || rows as usize > MAX_ROWS {
        return Err(corrupt("more long values than rows", 0));
    }
    let count = count as usize;
    let bytes = bytes
        .get(..long_table_len(count))
        .ok_or_else(|| corrupt("a long value table that ends early", bytes.len() as u64))?;
    let refs_at = round8(4 * count);
    let (row_bytes, ref_bytes) = bytes.split_at_checked(refs_at).unwrap_or_default();
    let mut values: Vec<(u32, LongRef)> = Vec::with_capacity(count);
    for (index, (&row, entry)) in row_bytes
        .as_chunks::<4>()
        .0
        .iter()
        .zip(ref_bytes.as_chunks::<LONG_REF_BYTES>().0)
        .enumerate()
    {
        let row = u32::from_le_bytes(row);
        if row >= rows || values.last().is_some_and(|&(before, _)| row <= before) {
            return Err(corrupt(
                "a row of a long value that does not rise or is past the block",
                (4 * index) as u64,
            ));
        }
        let at = (refs_at + LONG_REF_BYTES * index) as u64;
        if array_at::<6>(entry, 18) != [0; 6] {
            return Err(Error::NotSupported(
                "a reserved byte of a long value reference",
            ));
        }
        let reference = LongRef {
            offset: u64_at(entry, 0),
            stored_len: u32_at(entry, 8),
            value_len: u32_at(entry, 12),
            chunks: u16_at(entry, 16),
            column,
            table,
        };
        if !ref_holds(&reference) {
            return Err(corrupt("an impossible long value reference", at));
        }
        values.push((row, reference));
    }
    if let Some(index) = overlapping(&values) {
        return Err(corrupt(
            "two long values that share bytes",
            (refs_at + LONG_REF_BYTES * index) as u64,
        ));
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLUMN: ColumnId = ColumnId(7);
    const TABLE: TableId = TableId(1_000);

    fn reference(offset: u64, value_len: u32) -> LongRef {
        let chunks = value_len.div_ceil(LONG_CHUNK_BYTES as u32);
        LongRef {
            offset,
            stored_len: value_len + 96 * chunks,
            value_len,
            chunks: chunks as u16,
            column: COLUMN,
            table: TABLE,
        }
    }

    #[test]
    fn a_table_is_rows_to_a_multiple_of_8_and_references() {
        assert_eq!(long_table_len(0), 0);
        assert_eq!(long_table_len(1), 8 + 24);
        assert_eq!(long_table_len(2), 8 + 48);
        assert_eq!(long_table_len(3), 16 + 72);
    }

    #[test]
    fn a_table_keeps_its_rows_and_references() {
        // References need not stand in the order of their bytes.
        let values = vec![
            (0, reference(9_000_000, 9_000)),
            (3, reference(0, 3 << 20)),
            (9, reference(4_000_000, 1)),
        ];
        let mut out = vec![0xAA; 8];
        write_long_table(&values, &mut out).unwrap();
        let table = &out[8..];
        assert_eq!(table.len(), long_table_len(3));
        assert_eq!(
            table[..16],
            [0, 0, 0, 0, 3, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(table[16..24], 9_000_000u64.to_le_bytes());
        assert_eq!(table[24..28], 9_096u32.to_le_bytes());
        assert_eq!(table[28..32], 9_000u32.to_le_bytes());
        assert_eq!(table[32..40], [1, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            read_long_table(table, 3, 10, COLUMN, TABLE),
            Ok(values.clone())
        );
        // What follows the table is not looked at.
        let mut longer = table.to_vec();
        longer.push(0xFF);
        assert_eq!(read_long_table(&longer, 3, 10, COLUMN, TABLE), Ok(values));
        assert_eq!(read_long_table(&[], 0, 1, COLUMN, TABLE), Ok(Vec::new()));
    }

    #[test]
    fn a_table_that_cannot_be_is_refused_both_ways() {
        let good = [(1, reference(0, 100)), (2, reference(1_000, 100))];
        type Change = fn(&mut [(u32, LongRef); 2]);
        let cases: [Change; 8] = [
            |v| v[1].0 = 1,
            |v| v[1].0 = 0,
            |v| v[1].1.offset = 195,
            |v| v[1].1.value_len = 0,
            |v| v[1].1.value_len = (MAX_VALUE_BYTES + 1) as u32,
            |v| v[1].1.chunks = 0,
            |v| v[1].1.chunks = 101,
            |v| v[1].1.stored_len = 96,
        ];
        let mut written = Vec::new();
        write_long_table(&good, &mut written).unwrap();
        for (case, change) in cases.iter().enumerate() {
            let mut values = good;
            change(&mut values);
            let mut out = Vec::new();
            let refused = write_long_table(&values, &mut out);
            assert!(matches!(refused, Err(Error::InvalidArgument(_))), "{case}");
            assert!(out.is_empty(), "{case}");

            // The same bytes, however they were made.
            let mut table = written.clone();
            table[4..8].copy_from_slice(&values[1].0.to_le_bytes());
            let at = 8 + LONG_REF_BYTES;
            table[at..at + 8].copy_from_slice(&values[1].1.offset.to_le_bytes());
            table[at + 8..at + 12].copy_from_slice(&values[1].1.stored_len.to_le_bytes());
            table[at + 12..at + 16].copy_from_slice(&values[1].1.value_len.to_le_bytes());
            table[at + 16..at + 18].copy_from_slice(&values[1].1.chunks.to_le_bytes());
            let read = read_long_table(&table, 2, 10, COLUMN, TABLE);
            assert!(
                matches!(read, Err(Error::Corrupt { .. })),
                "{case} {read:?}"
            );
        }

        let corrupt =
            |result: Result<Vec<(u32, LongRef)>>| matches!(result, Err(Error::Corrupt { .. }));
        // A row past the block, more long values than rows, too few bytes.
        assert!(corrupt(read_long_table(&written, 2, 2, COLUMN, TABLE)));
        assert!(corrupt(read_long_table(&written, 2, 1, COLUMN, TABLE)));
        assert!(corrupt(read_long_table(
            &written,
            u32::MAX,
            u32::MAX,
            COLUMN,
            TABLE
        )));
        assert!(corrupt(read_long_table(
            &written[..55],
            2,
            10,
            COLUMN,
            TABLE
        )));
        let mut reserved = written.clone();
        reserved[8 + 23] = 1;
        let read = read_long_table(&reserved, 2, 10, COLUMN, TABLE);
        assert!(matches!(read, Err(Error::NotSupported(_))), "{read:?}");
    }

    #[test]
    fn a_chunk_is_stored_raw_when_a_codec_saves_less_than_5_percent() {
        assert!(saves_enough(100, 95));
        assert!(!saves_enough(100, 96));
        assert!(saves_enough(1 << 20, 0));
        assert!(!saves_enough(1, 1));
        assert!(!saves_enough(1, usize::MAX));
    }

    /// A source that has only `read`, as every one had before `append` came.
    struct Reads(Vec<u8>);

    impl LongValues for Reads {
        fn read(&self, at: &LongRef, out: &mut Vec<u8>) -> Result<()> {
            decode_long(&self.0, None, at, out)
        }
    }

    #[test]
    fn a_value_is_appended_behind_what_is_there() {
        let value = b"the same words again, ".repeat(100_000);
        let mut stored = Vec::new();
        let hot = Temperature::Hot;
        let at = encode_long(&value, COLUMN, TABLE, hot, None, &mut stored).unwrap();
        assert_eq!(at.chunks, 3);
        let want = [&b"before"[..], &value].concat();

        let mut out = b"before".to_vec();
        append_long(&stored, None, &at, &mut out).unwrap();
        assert!(out == want);
        let mut out = b"before".to_vec();
        Reads(stored.clone()).append(&at, &mut out).unwrap();
        assert!(out == want);

        // Damage in the last chunk leaves nothing of the two in front of it.
        let last = stored.len() - 1;
        stored[last] ^= 1;
        let mut out = b"before".to_vec();
        assert!(append_long(&stored, None, &at, &mut out).is_err());
        assert_eq!(out, b"before");
        assert!(decode_long(&stored, None, &at, &mut out).is_err());
        assert_eq!(out, b"");
    }
}
