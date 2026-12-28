//! The open header, the body header and the column entries (`docs/format.md` 3 and 4), and
//! putting a block together and opening it.
//!
//! Every number is checked before it is used, in arithmetic that cannot overflow (11.2). The
//! offset of a [`base::Error::Corrupt`] counts from the start of the block, taken as not sealed:
//! the body starts at 64.

use crate::block::{
    BATCH_ROWS, BODY_HEADER_BYTES, BRANCH_COLUMN, COLUMN_ENTRY_BYTES, EncodingId, FLAG_COLD,
    FLAG_SEALED, FORMAT_VERSION, INTERNAL_COLUMNS, KIND_DATA, KIND_LONG_VALUE, MAGIC,
    MAX_BLOCK_COLUMNS, MAX_FIXED_VALUE_BYTES, MAX_KEY_BYTES, MAX_KEY_COLUMNS, MAX_ROWS,
    MAX_STORED_BYTES, OPEN_HEADER_BYTES, OPERATION_COLUMN, Opener, SEQ_COLUMN, Sealer, TAG_BYTES,
    Temperature, corrupt, round8,
};
use crate::encoding::column::StorageClass;
use crate::encoding::{is_listed, takes};
use crate::longvalue::{LongRef, long_table_len, read_long_table, write_long_table};
use crate::stats::{Bound, ColumnStats};
use base::{
    ColumnId, ColumnType, DomainId, Error, KeyId, MAX_DECIMAL_PRECISION, Result, Seq, TableId,
    VarBytes,
};
use kernels::crc::crc32c;

// The places of the fields of the open header (3).
const VERSION_AT: usize = 8;
const KIND_AT: usize = 10;
const FLAGS_AT: usize = 11;
const HEADER_LEN_AT: usize = 12;
const STORED_LEN_AT: usize = 16;
const CHECKSUM_AT: usize = 20;
const DOMAIN_AT: usize = 24;
const KEY_ID_AT: usize = 28;
const NONCE_AT: usize = 32;
const RESERVED_AT: usize = 44;

// The flags of `stat_flags` (4.2).
const HAS_MIN: u8 = 1;
const HAS_MAX: u8 = 2;
const MIN_EXACT: u8 = 4;
const MAX_EXACT: u8 = 8;
const HAS_NAN: u8 = 16;
/// The flag of `key_flags`.
const DESCENDING: u8 = 1;

/// The longest lookup key, which no batch key passes: branch, key and inverted seq (4.5).
const MAX_LOOKUP_KEY_BYTES: u32 = 4 + MAX_KEY_BYTES as u32 + 8;
/// The most bits of a BitVector, whose value takes at most 8 MiB.
const MAX_BITS: u32 = 8 * MAX_FIXED_VALUE_BYTES as u32;

/// The id and type of each internal column, in the order they stand in (4.4).
const INTERNAL: [(ColumnId, ColumnType); INTERNAL_COLUMNS] = [
    (BRANCH_COLUMN, ColumnType::I32),
    (SEQ_COLUMN, ColumnType::I64),
    (OPERATION_COLUMN, ColumnType::I16),
];

/// The open header of a block, which is never secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenHeader {
    pub format_version: u16,
    pub kind: u8,
    /// Bit 0 sealed, bit 1 cold.
    pub flags: u8,
    /// The size of the body header.
    pub header_len: u32,
    /// The whole block: open header, body and tag.
    pub stored_len: u32,
    pub checksum: u32,
    pub domain: DomainId,
    pub key_id: KeyId,
    pub nonce: [u8; 12],
}

impl OpenHeader {
    pub fn is_sealed(&self) -> bool {
        self.flags & FLAG_SEALED != 0
    }

    pub fn temperature(&self) -> Temperature {
        if self.flags & FLAG_COLD == 0 {
            Temperature::Hot
        } else {
            Temperature::Cold
        }
    }
}

/// A block that has been checked and, when it was sealed, opened.
#[derive(Clone, Copy, Debug)]
pub struct OpenBlock<'a> {
    pub header: OpenHeader,
    /// The body in plain bytes: borrowed from the block, or from the scratch buffer when it was
    /// sealed.
    pub body: &'a [u8],
}

/// The `N` bytes at `at`, for a structure whose length the caller has checked; zeros past its
/// end.
pub(crate) fn array_at<const N: usize>(bytes: &[u8], at: usize) -> [u8; N] {
    bytes
        .get(at..)
        .and_then(<[u8]>::first_chunk)
        .copied()
        .unwrap_or([0; N])
}

pub(crate) fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(array_at(bytes, at))
}

pub(crate) fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(array_at(bytes, at))
}

pub(crate) fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(array_at(bytes, at))
}

/// Writes `value` over the bytes at `at`, which the caller has made room for.
fn put(out: &mut [u8], at: usize, value: &[u8]) {
    if let Some(place) = out.get_mut(at..at + value.len()) {
        place.copy_from_slice(value);
    }
}

/// The CRC32C of the bytes of a block with its checksum taken as zero.
fn checksum_of(block: &[u8]) -> u32 {
    let before = block.get(..CHECKSUM_AT).unwrap_or(block);
    let after = block.get(CHECKSUM_AT + 4..).unwrap_or_default();
    crc32c(crc32c(crc32c(0, before), &[0; 4]), after)
}

/// What a sealer and an opener authenticate besides the body: the open header with `stored_len`
/// and `checksum` as zero (10).
fn additional_data(header: &[u8; OPEN_HEADER_BYTES]) -> [u8; OPEN_HEADER_BYTES] {
    let mut aad = *header;
    put(&mut aad, STORED_LEN_AT, &[0; 8]);
    aad
}

/// Checks the block at the start of `bytes` in the order of `docs/format.md` 11.1 and gives its
/// header and body. Bytes behind `stored_len` are not looked at.
///
/// It accepts the two kinds of this format, data and long value. A body that was sealed is
/// copied into `scratch`, at most 16 MiB, which the caller's reservation covers.
pub fn open_block<'a>(
    bytes: &'a [u8],
    opener: Option<&dyn Opener>,
    scratch: &'a mut Vec<u8>,
) -> Result<OpenBlock<'a>> {
    let head: &[u8; OPEN_HEADER_BYTES] = bytes.first_chunk().ok_or_else(|| {
        corrupt(
            "a block that ends inside its open header",
            bytes.len() as u64,
        )
    })?;
    if !head.starts_with(&MAGIC) {
        return Err(corrupt("a block without its magic bytes", 0));
    }
    let stored_len = u32_at(head, STORED_LEN_AT);
    let block = usize::try_from(stored_len)
        .ok()
        .filter(|len| (OPEN_HEADER_BYTES..=MAX_STORED_BYTES).contains(len))
        .and_then(|len| bytes.get(..len))
        .ok_or_else(|| corrupt("a stored length out of range", STORED_LEN_AT as u64))?;
    let checksum = u32_at(head, CHECKSUM_AT);
    if checksum_of(block) != checksum {
        return Err(corrupt(
            "a block whose checksum does not match",
            CHECKSUM_AT as u64,
        ));
    }
    let format_version = u16_at(head, VERSION_AT);
    if format_version == 0 {
        return Err(corrupt("a block of format version 0", VERSION_AT as u64));
    }
    if format_version > FORMAT_VERSION {
        return Err(Error::VersionTooNew {
            what: "block",
            found: format_version,
            max: FORMAT_VERSION,
        });
    }
    let kind = head[KIND_AT];
    if !matches!(kind, KIND_DATA | KIND_LONG_VALUE) {
        return Err(Error::NotSupported("an unknown block kind"));
    }
    let flags = head[FLAGS_AT];
    if flags & !(FLAG_SEALED | FLAG_COLD) != 0 {
        return Err(Error::NotSupported("an unknown flag of a block"));
    }
    if head.iter().skip(RESERVED_AT).any(|&byte| byte != 0) {
        return Err(Error::NotSupported("a reserved byte of the open header"));
    }
    let header = OpenHeader {
        format_version,
        kind,
        flags,
        header_len: u32_at(head, HEADER_LEN_AT),
        stored_len,
        checksum,
        domain: DomainId(u32_at(head, DOMAIN_AT)),
        key_id: KeyId(u32_at(head, KEY_ID_AT)),
        nonce: array_at(head, NONCE_AT),
    };

    let stored = block.get(OPEN_HEADER_BYTES..).unwrap_or_default();
    if !header.is_sealed() {
        if header.domain != DomainId(0) || header.key_id != KeyId(0) || header.nonce != [0; 12] {
            return Err(corrupt(
                "a block that is not sealed but names a key",
                DOMAIN_AT as u64,
            ));
        }
        return Ok(OpenBlock {
            header,
            body: stored,
        });
    }
    let Some(plain_len) = stored.len().checked_sub(TAG_BYTES) else {
        return Err(corrupt(
            "a sealed block without room for its tag",
            STORED_LEN_AT as u64,
        ));
    };
    let opener = opener
        .ok_or_else(|| Error::InvalidArgument("a sealed block needs an opener".to_owned()))?;
    scratch.clear();
    scratch.extend_from_slice(stored);
    opener.open(
        header.domain,
        header.key_id,
        &header.nonce,
        &additional_data(head),
        scratch,
    )?;
    if scratch.len() != plain_len {
        return Err(corrupt(
            "an opened body of another length than the sealed one",
            OPEN_HEADER_BYTES as u64,
        ));
    }
    Ok(OpenBlock {
        header,
        body: scratch,
    })
}

/// A block of any kind around `body`: the open header, the body, sealed when there is a sealer,
/// and the checksum. A block over 16 MiB is `InvalidArgument`.
///
/// It takes `stored_len` bytes of memory, and as many again while it seals.
pub fn frame_block(
    kind: u8,
    temperature: Temperature,
    header_len: u32,
    body: &[u8],
    sealer: Option<&dyn Sealer>,
) -> Result<Vec<u8>> {
    let tag_len = if sealer.is_some() { TAG_BYTES } else { 0 };
    // Checked before a nonce or memory is taken.
    let stored_len = body
        .len()
        .checked_add(OPEN_HEADER_BYTES + tag_len)
        .filter(|&len| len <= MAX_STORED_BYTES)
        .ok_or_else(|| {
            Error::InvalidArgument(format!(
                "a body of {} bytes makes a block over {MAX_STORED_BYTES}",
                body.len()
            ))
        })?;

    let mut flags = match temperature {
        Temperature::Hot => 0,
        Temperature::Cold => FLAG_COLD,
    };
    let mut header = [0; OPEN_HEADER_BYTES];
    put(&mut header, 0, &MAGIC);
    put(&mut header, VERSION_AT, &FORMAT_VERSION.to_le_bytes());
    put(&mut header, HEADER_LEN_AT, &header_len.to_le_bytes());
    let mut nonce = [0; 12];
    if let Some(sealer) = sealer {
        nonce = sealer.next_nonce()?;
        flags |= FLAG_SEALED;
        put(&mut header, DOMAIN_AT, &sealer.domain().0.to_le_bytes());
        put(&mut header, KEY_ID_AT, &sealer.key_id().0.to_le_bytes());
        put(&mut header, NONCE_AT, &nonce);
    }
    put(&mut header, KIND_AT, &[kind, flags]);

    let mut block = Vec::with_capacity(stored_len);
    block.extend_from_slice(&header);
    match sealer {
        None => block.extend_from_slice(body),
        Some(sealer) => {
            let mut sealed = Vec::with_capacity(body.len() + TAG_BYTES);
            sealed.extend_from_slice(body);
            // `stored_len` and `checksum` are still zero here.
            sealer.seal(&nonce, &header, &mut sealed)?;
            if sealed.len() != body.len() + TAG_BYTES {
                return Err(Error::InvalidArgument(
                    "the sealer did not leave the body and a tag of 16 bytes".to_owned(),
                ));
            }
            block.extend_from_slice(&sealed);
        }
    }
    put(
        &mut block,
        STORED_LEN_AT,
        &(stored_len as u32).to_le_bytes(),
    );
    let checksum = checksum_of(&block);
    put(&mut block, CHECKSUM_AT, &checksum.to_le_bytes());
    Ok(block)
}

/// One column entry of a data block (`docs/format.md` 4.2).
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnDesc {
    pub id: ColumnId,
    pub ty: ColumnType,
    /// 0 for a column outside the key, else its place in it, from 1.
    pub key_position: u8,
    pub descending: bool,
    pub encoding: EncodingId,
    /// Where the column data starts, from the start of the body.
    pub offset: u32,
    /// The length of the column data; the long value table is not counted.
    pub length: u32,
    /// Rows stored as long values.
    pub long_values: u32,
    /// Min, max and the null count.
    pub stats: ColumnStats,
}

/// The body header of a data block with its column entries and batch keys.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockHeader {
    pub rows: u32,
    pub table: TableId,
    pub schema_version: u32,
    pub min_seq: Seq,
    pub max_seq: Seq,
    pub key_columns: u16,
    /// Rows whose operation is a delete.
    pub deletes: u32,
    pub body_len: u32,
    /// The three internal columns first.
    pub columns: Vec<ColumnDesc>,
    /// One entry per batch, the first empty (`docs/format.md` 4.5).
    pub batch_keys: VarBytes,
}

/// A wrong value at `at` of the body.
fn bad(what: &'static str, at: usize) -> Error {
    corrupt(what, (OPEN_HEADER_BYTES + at) as u64)
}

/// The type of a tag and parameter (4.3).
fn column_type(tag: u8, param: u32) -> Option<ColumnType> {
    use ColumnType as T;
    let ty = match tag {
        1 => T::Bool,
        2 => T::I16,
        3 => T::I32,
        4 => T::I64,
        5 => T::F32,
        6 => T::F64,
        7 => {
            let [precision, scale, high, higher] = param.to_le_bytes();
            let fits = (1..=MAX_DECIMAL_PRECISION).contains(&precision)
                && scale <= precision
                && (high, higher) == (0, 0);
            return fits.then_some(T::Decimal { precision, scale });
        }
        8 => T::Numeric,
        9 => T::Date,
        10 => T::Time,
        11 => T::Timestamp,
        12 => T::TimestampTz,
        13 => T::Interval,
        14 => T::Uuid,
        15 => T::Text,
        16 => T::Bytes,
        17 => T::Json,
        18 | 19 => {
            let dims = u16::try_from(param).ok().filter(|&dims| dims > 0)?;
            return Some(if tag == 18 {
                T::Vector { dims }
            } else {
                T::HalfVector { dims }
            });
        }
        20 => {
            return (1..=MAX_BITS)
                .contains(&param)
                .then_some(T::BitVector { bits: param });
        }
        _ => return None,
    };
    (param == 0).then_some(ty)
}

/// The tag and parameter of a type.
fn type_tag(ty: ColumnType) -> (u8, u32) {
    use ColumnType as T;
    match ty {
        T::Bool => (1, 0),
        T::I16 => (2, 0),
        T::I32 => (3, 0),
        T::I64 => (4, 0),
        T::F32 => (5, 0),
        T::F64 => (6, 0),
        T::Decimal { precision, scale } => (7, u32::from(precision) + 256 * u32::from(scale)),
        T::Numeric => (8, 0),
        T::Date => (9, 0),
        T::Time => (10, 0),
        T::Timestamp => (11, 0),
        T::TimestampTz => (12, 0),
        T::Interval => (13, 0),
        T::Uuid => (14, 0),
        T::Text => (15, 0),
        T::Bytes => (16, 0),
        T::Json => (17, 0),
        T::Vector { dims } => (18, u32::from(dims)),
        T::HalfVector { dims } => (19, u32::from(dims)),
        T::BitVector { bits } => (20, bits),
    }
}

/// What the min and max of a type look like (9).
enum Bounds {
    /// The type has none.
    None,
    /// The value's own bytes, this many.
    Value(u8),
    /// At most 16 bytes of it.
    Cut,
}

fn bounds_of(ty: ColumnType) -> Bounds {
    use ColumnType as T;
    match ty {
        T::Bool => Bounds::Value(1),
        T::I16 => Bounds::Value(2),
        T::I32 | T::F32 | T::Date => Bounds::Value(4),
        T::I64 | T::F64 | T::Time | T::Timestamp | T::TimestampTz => Bounds::Value(8),
        T::Decimal { .. } | T::Uuid => Bounds::Value(16),
        T::Text | T::Bytes => Bounds::Cut,
        T::Numeric
        | T::Json
        | T::Interval
        | T::Vector { .. }
        | T::HalfVector { .. }
        | T::BitVector { .. } => Bounds::None,
    }
}

/// Whether the flags and lengths of an entry can be those of a column of this type with `nulls`
/// of its `rows` null.
fn stats_hold(entry: &[u8; COLUMN_ENTRY_BYTES], ty: ColumnType, nulls: u32, rows: u32) -> bool {
    let flags = entry[28];
    let sides = [
        (flags & HAS_MIN != 0, flags & MIN_EXACT != 0, entry[29]),
        (flags & HAS_MAX != 0, flags & MAX_EXACT != 0, entry[30]),
    ];
    // A column with no value has nothing to say about its values.
    if nulls == rows && flags != 0 {
        return false;
    }
    if flags & HAS_NAN != 0 && !matches!(ty, ColumnType::F32 | ColumnType::F64) {
        return false;
    }
    let bounds = bounds_of(ty);
    sides.iter().all(|&(present, exact, len)| {
        if !present {
            return len == 0 && !exact;
        }
        match bounds {
            Bounds::None => false,
            Bounds::Value(width) => len == width,
            Bounds::Cut => len <= 16,
        }
    })
}

/// The bound at `at` of an entry, the bytes past its length zero.
fn read_bound(entry: &[u8; COLUMN_ENTRY_BYTES], at: usize, len: u8, exact: bool) -> Bound {
    let stored: [u8; 16] = array_at(entry, at);
    let mut bytes = [0; 16];
    for (to, from) in bytes.iter_mut().zip(stored).take(usize::from(len)) {
        *to = from;
    }
    Bound { bytes, len, exact }
}

/// What the entries are checked against.
struct Counts {
    rows: u32,
    deletes: u32,
    key_columns: usize,
}

/// One column entry, which starts at `at` of the body, checked for all that needs no other
/// column.
fn read_entry(
    entry: &[u8; COLUMN_ENTRY_BYTES],
    index: usize,
    at: usize,
    counts: &Counts,
) -> Result<ColumnDesc> {
    let encoding = EncodingId(u16_at(entry, 6));
    if !is_listed(encoding) {
        return Err(Error::NotSupported("an unknown encoding id"));
    }
    let stat_flags = entry[28];
    if stat_flags & !(HAS_MIN | HAS_MAX | MIN_EXACT | MAX_EXACT | HAS_NAN) != 0 {
        return Err(Error::NotSupported(
            "an unknown flag of a column's min and max",
        ));
    }
    let key_flags = entry[31];
    if key_flags & !DESCENDING != 0 {
        return Err(Error::NotSupported("an unknown flag of a key column"));
    }
    let id = ColumnId(u32_at(entry, 0));
    let ty = column_type(entry[4], u32_at(entry, 8))
        .ok_or_else(|| bad("an unknown column type or parameter", at + 4))?;
    let key_position = entry[5];
    let descending = key_flags & DESCENDING != 0;
    let nulls = u32_at(entry, 20);
    let long_values = u32_at(entry, 24);

    match INTERNAL.get(index) {
        Some(&fixed) => {
            if (id, ty) != fixed
                || key_position != 0
                || descending
                || nulls != 0
                || long_values != 0
            {
                return Err(bad("an internal column that is not what it must be", at));
            }
        }
        None => {
            if id >= BRANCH_COLUMN {
                return Err(bad("a column with a reserved id", at));
            }
        }
    }
    if usize::from(key_position) > counts.key_columns {
        return Err(bad("a key position past the key", at + 5));
    }
    if key_position > 0 && !ty.can_be_key() {
        return Err(bad(
            "a key column of a type that cannot be in a key",
            at + 4,
        ));
    }
    if descending && key_position == 0 {
        return Err(bad("a descending column outside the key", at + 31));
    }
    let class = StorageClass::of_type(ty)
        .map_err(|_| bad("an unknown column type or parameter", at + 4))?;
    if !takes(encoding, class) {
        return Err(bad(
            "an encoding that does not take the column's type",
            at + 6,
        ));
    }
    if nulls > counts.rows {
        return Err(bad("more nulls than rows", at + 20));
    }
    // A delete is null in every column outside the key (4.4).
    if index >= INTERNAL_COLUMNS && key_position == 0 && nulls < counts.deletes {
        return Err(bad("fewer nulls than deletes outside the key", at + 20));
    }
    if long_values > counts.rows - nulls
        || (long_values > 0 && (class != StorageClass::Bytes || key_position != 0))
    {
        return Err(bad(
            "a column that cannot have so many long values",
            at + 24,
        ));
    }
    if entry[29] > 16 || entry[30] > 16 || !stats_hold(entry, ty, nulls, counts.rows) {
        return Err(bad("a min or max that the column cannot have", at + 28));
    }

    Ok(ColumnDesc {
        id,
        ty,
        key_position,
        descending,
        encoding,
        offset: u32_at(entry, 12),
        length: u32_at(entry, 16),
        long_values,
        stats: ColumnStats {
            min: (stat_flags & HAS_MIN != 0)
                .then(|| read_bound(entry, 32, entry[29], stat_flags & MIN_EXACT != 0)),
            max: (stat_flags & HAS_MAX != 0)
                .then(|| read_bound(entry, 48, entry[30], stat_flags & MAX_EXACT != 0)),
            has_nan: stat_flags & HAS_NAN != 0,
            nulls,
        },
    })
}

/// The batch keys (4.5), whose offsets start at `start` of the body with `key_bytes` bytes
/// behind them. The caller has checked that the body holds them.
fn read_batch_keys(body: &[u8], start: usize, batches: usize, key_bytes: u32) -> Result<VarBytes> {
    let keys_start = start + 4 * (batches + 1);
    let short = || bad("batch keys that pass the body", start);
    let table = body.get(start..keys_start).ok_or_else(short)?;
    let mut offsets = Vec::with_capacity(batches + 1);
    let mut before = 0;
    for (index, &word) in table.as_chunks::<4>().0.iter().enumerate() {
        let offset = u32::from_le_bytes(word);
        let at = start + 4 * index;
        // Entry 0 is empty, so the first two offsets are 0.
        if (index < 2 && offset != 0) || offset < before {
            return Err(bad(
                "batch key offsets that do not start with two zeros or that fall",
                at,
            ));
        }
        if offset - before > MAX_LOOKUP_KEY_BYTES {
            return Err(bad("a batch key longer than any lookup key", at));
        }
        before = offset;
        offsets.push(offset);
    }
    if before != key_bytes {
        return Err(bad(
            "batch key offsets that do not end with the key bytes",
            start + 4 * batches,
        ));
    }
    let bytes = body
        .get(keys_start..)
        .and_then(|rest| rest.get(..key_bytes as usize))
        .ok_or_else(short)?;
    Ok(VarBytes {
        offsets,
        bytes: bytes.to_vec(),
    })
}

impl BlockHeader {
    /// Reads and checks the body header, the column entries and the batch keys at the start of
    /// the body of a data block. `header_len` is that of the open header.
    ///
    /// A value that cannot be is `Corrupt`; an unknown encoding or flag, or a reserved byte that
    /// is not zero, is `NotSupported`. Column data and long value tables are placed here and
    /// checked when they are read.
    ///
    /// The header owns what it holds: at most about 300 KB, for 1,603 columns and 64 batch keys
    /// of the longest kind, which the caller's reservation covers.
    pub fn parse(body: &[u8], header_len: u32) -> Result<BlockHeader> {
        let head: &[u8; BODY_HEADER_BYTES] = body
            .first_chunk()
            .ok_or_else(|| bad("a body that ends inside its header", body.len()))?;
        if u16_at(head, 34) != 0 {
            return Err(Error::NotSupported("an unknown flag of a body header"));
        }
        if head.iter().skip(48).any(|&byte| byte != 0) {
            return Err(Error::NotSupported("a reserved byte of a body header"));
        }
        let rows = u32_at(head, 0);
        if !(1..=MAX_ROWS).contains(&(rows as usize)) {
            return Err(bad("a row count out of range", 0));
        }
        let columns = usize::from(u16_at(head, 4));
        if !(INTERNAL_COLUMNS + 1..=MAX_BLOCK_COLUMNS).contains(&columns) {
            return Err(bad("a column count out of range", 4));
        }
        let batches = (rows as usize).div_ceil(BATCH_ROWS);
        if usize::from(u16_at(head, 6)) != batches {
            return Err(bad("a batch count that does not match the rows", 6));
        }
        let (min_seq, max_seq) = (u64_at(head, 16), u64_at(head, 24));
        if min_seq > max_seq {
            return Err(bad("a lowest sequence number above the highest", 16));
        }
        if max_seq > i64::MAX as u64 {
            return Err(bad("a sequence number past the last one", 24));
        }
        let key_columns = u16_at(head, 32);
        if !(1..=MAX_KEY_COLUMNS.min(columns - INTERNAL_COLUMNS))
            .contains(&usize::from(key_columns))
        {
            return Err(bad("a key column count out of range", 32));
        }
        let deletes = u32_at(head, 36);
        if deletes > rows {
            return Err(bad("more deletes than rows", 36));
        }
        let body_len = u32_at(head, 44);
        if body_len as usize != body.len() {
            return Err(bad("a body length that is not the body's", 44));
        }
        let key_bytes = u32_at(head, 40);
        let entries_end = BODY_HEADER_BYTES + COLUMN_ENTRY_BYTES * columns;
        let expected = (entries_end + 4 * (batches + 1)) as u64 + u64::from(key_bytes);
        if u64::from(header_len) != expected || expected > body.len() as u64 {
            return Err(corrupt(
                "a header length that does not match the header",
                HEADER_LEN_AT as u64,
            ));
        }
        let batch_keys = read_batch_keys(body, entries_end, batches, key_bytes)?;

        let counts = Counts {
            rows,
            deletes,
            key_columns: usize::from(key_columns),
        };
        let entries = body
            .get(BODY_HEADER_BYTES..entries_end)
            .ok_or_else(|| bad("column entries that pass the body", BODY_HEADER_BYTES))?;
        let mut places = vec![false; usize::from(key_columns)];
        let mut ids = Vec::with_capacity(columns);
        let mut descs = Vec::with_capacity(columns);
        // Where the part before ends.
        let mut end = expected;
        for (index, entry) in entries.as_chunks().0.iter().enumerate() {
            let at = BODY_HEADER_BYTES + COLUMN_ENTRY_BYTES * index;
            let desc = read_entry(entry, index, at, &counts)?;
            if let Some(place) = usize::from(desc.key_position).checked_sub(1)
                && let Some(taken) = places.get_mut(place)
                && std::mem::replace(taken, true)
            {
                return Err(bad("two key columns in one place of the key", at + 5));
            }
            // Each part starts at the next multiple of 8 after the one before (4.1).
            if u64::from(desc.offset) != end.next_multiple_of(8) {
                return Err(bad(
                    "column data that does not follow the part before it",
                    at + 12,
                ));
            }
            end = u64::from(desc.offset) + u64::from(desc.length);
            if end > body.len() as u64 {
                return Err(bad("column data that passes the body", at + 16));
            }
            if desc.long_values > 0 {
                end = end.next_multiple_of(8) + long_table_len(desc.long_values as usize) as u64;
                if end > body.len() as u64 {
                    return Err(bad("a long value table that passes the body", at + 24));
                }
            }
            ids.push((desc.id, at));
            descs.push(desc);
        }
        if end != body.len() as u64 {
            return Err(bad("a body that does not end with its last part", 44));
        }
        if places.contains(&false) {
            return Err(bad("a place of the key without a column", 32));
        }
        ids.sort_unstable();
        for pair in ids.windows(2) {
            if let [(first, _), (second, at)] = *pair
                && first == second
            {
                return Err(bad("a column id that stands twice", at));
            }
        }

        Ok(BlockHeader {
            rows,
            table: TableId(u32_at(head, 8)),
            schema_version: u32_at(head, 12),
            min_seq: Seq(min_seq),
            max_seq: Seq(max_seq),
            key_columns,
            deletes,
            body_len,
            columns: descs,
            batch_keys,
        })
    }

    pub fn batches(&self) -> usize {
        (self.rows as usize).div_ceil(BATCH_ROWS)
    }

    /// The entry of a column, when the block has it.
    pub fn column(&self, id: ColumnId) -> Option<&ColumnDesc> {
        self.columns.iter().find(|column| column.id == id)
    }
}

/// One encoded column of a block to be put together.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnPart {
    pub id: ColumnId,
    pub ty: ColumnType,
    /// As in [`ColumnDesc`].
    pub key_position: u8,
    pub descending: bool,
    pub encoding: EncodingId,
    pub stats: ColumnStats,
    /// The column data, frame and all.
    pub data: Vec<u8>,
    /// The row and reference of each long value, the rows rising.
    pub long_values: Vec<(u32, LongRef)>,
}

/// What a data block is made of. The columns stand in the order they are given, the internal
/// ones first.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockParts {
    pub table: TableId,
    pub schema_version: u32,
    pub temperature: Temperature,
    pub key_columns: u16,
    pub rows: u32,
    pub min_seq: Seq,
    pub max_seq: Seq,
    pub deletes: u32,
    /// One entry per batch, the first empty (`docs/format.md` 4.5).
    pub batch_keys: VarBytes,
    pub columns: Vec<ColumnPart>,
}

/// Parts that do not make a block.
fn refused(what: impl std::fmt::Display) -> Error {
    Error::InvalidArgument(format!("the parts make no block: {what}"))
}

/// The 16 bytes of a min or max field and how many of them count.
fn bound_field(bound: Option<Bound>) -> (u8, [u8; 16]) {
    let mut field = [0; 16];
    let Some(bound) = bound else {
        return (0, field);
    };
    for (to, &from) in field.iter_mut().zip(bound.as_bytes()) {
        *to = from;
    }
    (bound.len, field)
}

/// Appends the column entry of a part whose data starts at `offset` of the body.
fn write_entry(out: &mut Vec<u8>, part: &ColumnPart, offset: usize) {
    let (tag, param) = type_tag(part.ty);
    let stats = part.stats;
    let mut flags = 0;
    for (bound, present, exact) in [
        (stats.min, HAS_MIN, MIN_EXACT),
        (stats.max, HAS_MAX, MAX_EXACT),
    ] {
        if let Some(bound) = bound {
            flags |= present | if bound.exact { exact } else { 0 };
        }
    }
    if stats.has_nan {
        flags |= HAS_NAN;
    }
    let (min_len, min) = bound_field(stats.min);
    let (max_len, max) = bound_field(stats.max);

    out.extend_from_slice(&part.id.0.to_le_bytes());
    out.extend_from_slice(&[tag, part.key_position]);
    out.extend_from_slice(&part.encoding.0.to_le_bytes());
    out.extend_from_slice(&param.to_le_bytes());
    out.extend_from_slice(&(offset as u32).to_le_bytes());
    out.extend_from_slice(&(part.data.len() as u32).to_le_bytes());
    out.extend_from_slice(&stats.nulls.to_le_bytes());
    out.extend_from_slice(&(part.long_values.len() as u32).to_le_bytes());
    let key_flags = if part.descending { DESCENDING } else { 0 };
    out.extend_from_slice(&[flags, min_len, max_len, key_flags]);
    out.extend_from_slice(&min);
    out.extend_from_slice(&max);
}

/// The body of the data block of `parts`, which may be at most `limit` bytes, and the size of its
/// header.
fn body_of(parts: &BlockParts, limit: usize) -> Result<(u32, Vec<u8>)> {
    let columns = parts.columns.len();
    if !(INTERNAL_COLUMNS + 1..=MAX_BLOCK_COLUMNS).contains(&columns) {
        return Err(refused(format_args!("{columns} columns")));
    }
    let rows = parts.rows as usize;
    if !(1..=MAX_ROWS).contains(&rows) {
        return Err(refused(format_args!("{rows} rows")));
    }
    let batches = rows.div_ceil(BATCH_ROWS);
    if parts.batch_keys.len() != batches {
        return Err(refused(format_args!(
            "{} batch keys for {batches} batches",
            parts.batch_keys.len()
        )));
    }

    // Where each part goes and how long the body gets, before any of it is taken.
    let key_bytes = parts.batch_keys.bytes.len();
    let header_len =
        BODY_HEADER_BYTES + COLUMN_ENTRY_BYTES * columns + 4 * (batches + 1) + key_bytes;
    let mut offsets = Vec::with_capacity(columns);
    let mut end = header_len;
    for part in &parts.columns {
        let offset = round8(end.min(limit));
        offsets.push(offset);
        end = offset.saturating_add(part.data.len());
        if !part.long_values.is_empty() {
            end = round8(end.min(limit)).saturating_add(long_table_len(part.long_values.len()));
        }
        if end > limit {
            return Err(refused(format_args!("a body over {limit} bytes")));
        }
    }

    let mut body = Vec::with_capacity(end);
    body.extend_from_slice(&parts.rows.to_le_bytes());
    body.extend_from_slice(&(columns as u16).to_le_bytes());
    body.extend_from_slice(&(batches as u16).to_le_bytes());
    body.extend_from_slice(&parts.table.0.to_le_bytes());
    body.extend_from_slice(&parts.schema_version.to_le_bytes());
    body.extend_from_slice(&parts.min_seq.0.to_le_bytes());
    body.extend_from_slice(&parts.max_seq.0.to_le_bytes());
    body.extend_from_slice(&parts.key_columns.to_le_bytes());
    body.extend_from_slice(&[0; 2]);
    body.extend_from_slice(&parts.deletes.to_le_bytes());
    body.extend_from_slice(&(key_bytes as u32).to_le_bytes());
    body.extend_from_slice(&(end as u32).to_le_bytes());
    body.resize(BODY_HEADER_BYTES, 0);
    for (part, &offset) in parts.columns.iter().zip(&offsets) {
        write_entry(&mut body, part, offset);
    }
    for &offset in &parts.batch_keys.offsets {
        body.extend_from_slice(&offset.to_le_bytes());
    }
    body.extend_from_slice(&parts.batch_keys.bytes);
    for (part, &offset) in parts.columns.iter().zip(&offsets) {
        // The gaps are zero.
        body.resize(offset, 0);
        body.extend_from_slice(&part.data);
        if part.long_values.is_empty() {
            continue;
        }
        body.resize(round8(body.len()), 0);
        let table_at = body.len();
        write_long_table(&part.long_values, &mut body)?;
        // Read back, so that no table is written that a reader refuses or reads otherwise.
        let table = body.get(table_at..).unwrap_or_default();
        let count = part.long_values.len() as u32;
        let read =
            read_long_table(table, count, parts.rows, part.id, parts.table).map_err(refused)?;
        if read != part.long_values {
            return Err(refused(format_args!(
                "column {} has a long value of another column or table",
                part.id.0
            )));
        }
    }
    Ok((header_len as u32, body))
}

/// Lays the parts out as a data block, fills in the offsets and lengths, and frames it. Parts
/// that [`BlockHeader::parse`] would refuse are `InvalidArgument`, and so is a block over 16 MiB.
///
/// Besides the parts it takes the body and the block, each about the size of the block, and a
/// third of that size while it seals.
pub fn assemble(parts: &BlockParts, sealer: Option<&dyn Sealer>) -> Result<Vec<u8>> {
    let tag_len = if sealer.is_some() { TAG_BYTES } else { 0 };
    let (header_len, body) = body_of(parts, MAX_STORED_BYTES - OPEN_HEADER_BYTES - tag_len)?;
    // No block is made that no reader takes.
    BlockHeader::parse(&body, header_len).map_err(refused)?;
    frame_block(KIND_DATA, parts.temperature, header_len, &body, sealer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::Encoding;
    use crate::encoding::raw::Raw;
    use crate::stats::column_stats;
    use base::{ColumnVector, Value};

    /// A hex dump of the document, a `*` repeating the line above it up to the next offset.
    fn dump_of(section: &str) -> Vec<u8> {
        let document = include_str!("../../../docs/format.md");
        let (_, rest) = document.split_once(section).unwrap();
        let (_, block) = rest.split_once("```\n").unwrap();
        let (dump, _) = block.split_once("```").unwrap();
        let mut bytes: Vec<u8> = Vec::new();
        let mut repeats = false;
        let mut start = None;
        for line in dump.lines() {
            if line == "*" {
                repeats = true;
                continue;
            }
            let (offset, hex) = line.split_once("  ").unwrap();
            let offset = usize::from_str_radix(offset, 16).unwrap();
            // A dump of a part starts where the part does.
            let offset = offset - *start.get_or_insert(offset);
            if repeats {
                let last = bytes[bytes.len() - 16..].to_vec();
                while bytes.len() < offset {
                    bytes.extend_from_slice(&last);
                }
                repeats = false;
            }
            assert_eq!(bytes.len(), offset, "a line of the dump is out of step");
            bytes.extend(
                hex.split_whitespace()
                    .map(|byte| u8::from_str_radix(byte, 16).unwrap()),
            );
        }
        bytes
    }

    fn column(ty: ColumnType, values: &[Value]) -> ColumnVector {
        let mut column = ColumnVector::new(ty);
        for value in values {
            column.push(value).unwrap();
        }
        column
    }

    fn part(
        id: ColumnId,
        ty: ColumnType,
        key_position: u8,
        encoding: EncodingId,
        values: &[Value],
        data: Vec<u8>,
    ) -> ColumnPart {
        ColumnPart {
            id,
            ty,
            key_position,
            descending: false,
            encoding,
            stats: column_stats(ty, &column(ty, values)).unwrap(),
            data,
            long_values: Vec::new(),
        }
    }

    fn raw(ty: ColumnType, values: &[Value]) -> Vec<u8> {
        let mut data = Vec::new();
        Raw.encode(&column(ty, values), &mut data).unwrap();
        data
    }

    /// The block of `docs/format.md` 13.1. The columns that encodings 1 and 2 wrote are taken
    /// from the dump; the raw ones are encoded here.
    fn example() -> (BlockParts, Vec<u8>) {
        use ColumnType as T;
        let dump = dump_of("### 13.1 A whole data block");
        assert_eq!(dump.len(), 950);
        let branch = [1, 1, 1].map(Value::I32);
        let seq = [5, 7, 6].map(Value::I64);
        let op = [0, 1, 0].map(Value::I16);
        let id = [1, 2, 3].map(Value::I32);
        let name = [
            Value::Text("ant".into()),
            Value::Null,
            Value::Text("bee".into()),
        ];
        let mut batch_keys = VarBytes::new();
        batch_keys.push(&[]).unwrap();
        let parts = BlockParts {
            table: TableId(1_000),
            schema_version: 1,
            temperature: Temperature::Hot,
            key_columns: 1,
            rows: 3,
            min_seq: Seq(5),
            max_seq: Seq(7),
            deletes: 1,
            batch_keys,
            columns: vec![
                part(
                    BRANCH_COLUMN,
                    T::I32,
                    0,
                    EncodingId::CONSTANT,
                    &branch,
                    dump[0x1c8..0x1c8 + 40].to_vec(),
                ),
                part(
                    SEQ_COLUMN,
                    T::I64,
                    0,
                    EncodingId::RAW,
                    &seq,
                    raw(T::I64, &seq),
                ),
                part(
                    OPERATION_COLUMN,
                    T::I16,
                    0,
                    EncodingId::RAW,
                    &op,
                    raw(T::I16, &op),
                ),
                part(
                    ColumnId(1),
                    T::I32,
                    1,
                    EncodingId::RAW,
                    &id,
                    raw(T::I32, &id),
                ),
                part(
                    ColumnId(2),
                    T::Text,
                    0,
                    EncodingId::PLAIN,
                    &name,
                    dump[0x280..].to_vec(),
                ),
            ],
        };
        (parts, dump)
    }

    #[test]
    fn the_block_of_the_document_is_written_byte_for_byte() {
        let (parts, dump) = example();
        assert_eq!(assemble(&parts, None).unwrap(), dump);
    }

    #[test]
    fn the_block_of_the_document_reads_back() {
        let (parts, dump) = example();
        let mut scratch = Vec::new();
        let block = open_block(&dump, None, &mut scratch).unwrap();
        let open = block.header;
        assert_eq!(
            (open.format_version, open.kind, open.flags, open.header_len),
            (1, KIND_DATA, 0, 392)
        );
        assert_eq!((open.stored_len, open.checksum), (950, 0xf7e4_faa3));
        assert_eq!((open.domain, open.key_id), (DomainId(0), KeyId(0)));
        assert_eq!(open.nonce, [0; 12]);
        assert!(!open.is_sealed());
        assert_eq!(open.temperature(), Temperature::Hot);
        assert_eq!(block.body, &dump[64..]);
        assert_eq!(block.body.as_ptr(), dump[64..].as_ptr(), "a copy was made");

        let header = BlockHeader::parse(block.body, open.header_len).unwrap();
        assert_eq!(
            (header.rows, header.table, header.schema_version),
            (3, TableId(1_000), 1)
        );
        assert_eq!((header.min_seq, header.max_seq), (Seq(5), Seq(7)));
        assert_eq!(
            (header.key_columns, header.deletes, header.body_len),
            (1, 1, 886)
        );
        assert_eq!(header.batches(), 1);
        assert_eq!(header.batch_keys, parts.batch_keys);
        let places: Vec<(u32, u32)> = header
            .columns
            .iter()
            .map(|column| (column.offset, column.length))
            .collect();
        assert_eq!(
            places,
            [(392, 40), (432, 56), (488, 38), (528, 44), (576, 310)]
        );
        for (desc, part) in header.columns.iter().zip(&parts.columns) {
            assert_eq!(
                (desc.id, desc.ty, desc.encoding, desc.stats),
                (part.id, part.ty, part.encoding, part.stats)
            );
        }
        assert_eq!(header.column(ColumnId(2)), header.columns.get(4));
        assert_eq!(header.column(ColumnId(3)), None);
    }

    /// Bytes 28 to 63 of a column entry, from `docs/format.md` 13.5.
    #[test]
    fn a_cut_min_and_max_stand_in_the_entry_as_the_document_shows() {
        let values = [
            Value::Text("zebra crossing at night".into()),
            Value::Text("a quiet morning by the harbour".into()),
        ];
        let part = part(
            ColumnId(1),
            ColumnType::Text,
            0,
            EncodingId::PLAIN,
            &values,
            Vec::new(),
        );
        let mut entry = Vec::new();
        write_entry(&mut entry, &part, 0);
        assert_eq!(entry.len(), COLUMN_ENTRY_BYTES);
        let dump = dump_of("### 13.5 A min and a max that are cut");
        // The dump starts at byte 28 of the entry.
        assert_eq!(entry[28..], dump);
    }

    /// The block of the document with `change` made to it and the checksum made good.
    fn changed(change: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let (_, mut block) = example();
        change(&mut block);
        let checksum = checksum_of(&block);
        put(&mut block, CHECKSUM_AT, &checksum.to_le_bytes());
        block
    }

    fn open(block: &[u8]) -> Result<()> {
        open_block(block, None, &mut Vec::new()).map(|_| ())
    }

    #[track_caller]
    fn corrupt_at(result: Result<()>, at: u64) {
        match result {
            Err(Error::Corrupt { offset, file, what }) => {
                assert_eq!((offset, file.as_str()), (at, ""), "{what}");
            }
            other => panic!("not a corruption at {at}: {other:?}"),
        }
    }

    #[track_caller]
    fn not_supported(result: Result<()>) {
        assert!(matches!(result, Err(Error::NotSupported(_))), "{result:?}");
    }

    #[test]
    fn a_block_is_checked_in_the_order_of_the_document() {
        let (_, good) = example();
        assert_eq!(open(&good), Ok(()));
        corrupt_at(open(&good[..63]), 63);
        corrupt_at(open(&[]), 0);
        corrupt_at(open(&changed(|b| b[0] ^= 1)), 0);
        for stored_len in [0, 63, 951, (MAX_STORED_BYTES + 1) as u32, u32::MAX] {
            let block = changed(|b| put(b, STORED_LEN_AT, &stored_len.to_le_bytes()));
            corrupt_at(open(&block), 16);
        }
        // Not repaired: the checksum.
        let mut wrong = good.clone();
        wrong[900] ^= 1;
        corrupt_at(open(&wrong), 20);
        // Behind stored_len nothing is looked at.
        let mut longer = good.clone();
        longer.resize(4_096, 0xAB);
        let mut scratch = Vec::new();
        let block = open_block(&longer, None, &mut scratch).unwrap();
        assert_eq!(block.body, &good[64..]);
    }

    #[test]
    fn version_2_is_too_new_behind_a_good_checksum_and_corrupt_behind_a_bad_one() {
        let newer = changed(|b| b[VERSION_AT] = 2);
        assert_eq!(
            open(&newer),
            Err(Error::VersionTooNew {
                what: "block",
                found: 2,
                max: 1
            })
        );
        let mut damaged = newer;
        damaged[CHECKSUM_AT] ^= 1;
        corrupt_at(open(&damaged), 20);
        corrupt_at(open(&changed(|b| b[VERSION_AT] = 0)), 8);
        // The version comes before the kind, which a later version may give another meaning.
        let both = changed(|b| {
            b[VERSION_AT] = 2;
            b[KIND_AT] = 9;
        });
        assert!(matches!(open(&both), Err(Error::VersionTooNew { .. })));
    }

    #[test]
    fn unknown_kinds_flags_and_reserved_bytes_are_not_supported() {
        for kind in [0, 3, 15, 16, 255] {
            not_supported(open(&changed(|b| b[KIND_AT] = kind)));
        }
        for flags in [4, 0x80] {
            not_supported(open(&changed(|b| b[FLAGS_AT] = flags)));
        }
        for at in [RESERVED_AT, OPEN_HEADER_BYTES - 1] {
            not_supported(open(&changed(|b| b[at] = 1)));
        }
        // A cold block is known.
        assert_eq!(open(&changed(|b| b[FLAGS_AT] = FLAG_COLD)), Ok(()));
    }

    #[test]
    fn a_block_that_is_not_sealed_names_no_key() {
        for at in [DOMAIN_AT, KEY_ID_AT, NONCE_AT, NONCE_AT + 11] {
            corrupt_at(open(&changed(|b| b[at] = 1)), 24);
        }
        let short = changed(|b| {
            b[FLAGS_AT] = FLAG_SEALED;
            put(b, STORED_LEN_AT, &79u32.to_le_bytes());
            b.truncate(79);
        });
        corrupt_at(open(&short), 16);
    }

    /// Adds a tag of zeros and takes it away again, or fails as it is told to. Not encryption.
    struct Stub {
        fails: Option<Error>,
        /// The bytes `seal` adds.
        tag: usize,
    }

    const STUB: Stub = Stub {
        fails: None,
        tag: TAG_BYTES,
    };

    impl Sealer for Stub {
        fn domain(&self) -> DomainId {
            DomainId(3)
        }
        fn key_id(&self) -> KeyId {
            KeyId(4)
        }
        fn next_nonce(&self) -> Result<[u8; 12]> {
            self.fails.clone().map_or(Ok([9; 12]), Err)
        }
        fn seal(&self, _nonce: &[u8; 12], _aad: &[u8], body: &mut Vec<u8>) -> Result<()> {
            body.resize(body.len() + self.tag, 0);
            Ok(())
        }
    }

    impl Opener for Stub {
        fn open(
            &self,
            domain: DomainId,
            key_id: KeyId,
            nonce: &[u8; 12],
            aad: &[u8],
            body: &mut Vec<u8>,
        ) -> Result<()> {
            assert_eq!((domain, key_id, *nonce), (DomainId(3), KeyId(4), [9; 12]));
            assert_eq!(aad.len(), OPEN_HEADER_BYTES);
            assert_eq!(aad[STORED_LEN_AT..DOMAIN_AT], [0; 8]);
            if let Some(error) = &self.fails {
                return Err(error.clone());
            }
            body.truncate(body.len() - self.tag);
            Ok(())
        }
    }

    #[test]
    fn a_sealed_block_needs_an_opener_whose_error_passes_through() {
        let (parts, _) = example();
        let block = assemble(&parts, Some(&STUB)).unwrap();
        assert_eq!(block.len(), 950 + TAG_BYTES);
        assert_eq!(block[FLAGS_AT], FLAG_SEALED);
        assert_eq!(block[DOMAIN_AT..RESERVED_AT], {
            let mut key = [9; 20];
            key[..8].copy_from_slice(&[3, 0, 0, 0, 4, 0, 0, 0]);
            key
        });
        let mut scratch = Vec::new();
        let opened = open_block(&block, Some(&STUB), &mut scratch).unwrap();
        assert!(opened.header.is_sealed());
        assert_eq!(opened.body.len(), 886);
        BlockHeader::parse(opened.body, opened.header.header_len).unwrap();

        let missing = open_block(&block, None, &mut scratch).map(|_| ());
        assert!(
            matches!(missing, Err(Error::InvalidArgument(_))),
            "{missing:?}"
        );
        let destroyed = Error::KeyDestroyed {
            domain: DomainId(3),
        };
        let opener = Stub {
            fails: Some(destroyed.clone()),
            tag: TAG_BYTES,
        };
        let refused = open_block(&block, Some(&opener), &mut scratch).map(|_| ());
        assert_eq!(refused, Err(destroyed.clone()));
        assert_eq!(assemble(&parts, Some(&opener)), Err(destroyed));
        // An opener or a sealer that leaves a body of another length is not believed.
        let lazy = Stub {
            fails: None,
            tag: 0,
        };
        corrupt_at(
            open_block(&block, Some(&lazy), &mut scratch).map(|_| ()),
            64,
        );
        let short = assemble(&parts, Some(&lazy));
        assert!(matches!(short, Err(Error::InvalidArgument(_))), "{short:?}");
    }

    #[test]
    fn a_block_over_16_mib_is_refused_before_a_nonce_is_taken() {
        let exact = vec![0; MAX_STORED_BYTES - OPEN_HEADER_BYTES];
        let block = frame_block(KIND_DATA, Temperature::Cold, 0, &exact, None).unwrap();
        assert_eq!(block.len(), MAX_STORED_BYTES);
        assert_eq!(block[FLAGS_AT], FLAG_COLD);
        assert_eq!(open(&block), Ok(()));
        // With a tag the same body no longer fits.
        let never = Stub {
            fails: Some(Error::ShuttingDown),
            tag: TAG_BYTES,
        };
        for (body, sealer) in [
            (vec![0; exact.len() + 1], None),
            (exact, Some(&never as &dyn Sealer)),
        ] {
            let refused = frame_block(KIND_DATA, Temperature::Hot, 0, &body, sealer);
            assert!(
                matches!(refused, Err(Error::InvalidArgument(_))),
                "{:?}",
                refused.map(|block| block.len())
            );
        }
    }

    /// Parses the body of the document's block after `change`.
    fn parse_changed(change: impl FnOnce(&mut Vec<u8>)) -> Result<()> {
        let (_, block) = example();
        let mut body = block[OPEN_HEADER_BYTES..].to_vec();
        change(&mut body);
        BlockHeader::parse(&body, 392).map(|_| ())
    }

    #[track_caller]
    fn wrong(at_in_body: usize, value: &[u8], offset: u64) {
        corrupt_at(parse_changed(|body| put(body, at_in_body, value)), offset);
    }

    /// Where the entry of column `index` starts in the body.
    fn entry(index: usize) -> usize {
        BODY_HEADER_BYTES + COLUMN_ENTRY_BYTES * index
    }

    #[test]
    fn a_wrong_number_in_the_body_header_is_corrupt_where_it_stands() {
        assert_eq!(parse_changed(|_| {}), Ok(()));
        wrong(0, &0u32.to_le_bytes(), 64);
        wrong(0, &65_537u32.to_le_bytes(), 64);
        wrong(4, &3u16.to_le_bytes(), 68);
        wrong(4, &1_604u16.to_le_bytes(), 68);
        wrong(6, &2u16.to_le_bytes(), 70);
        wrong(16, &8u64.to_le_bytes(), 80);
        wrong(24, &(1u64 << 63).to_le_bytes(), 88);
        wrong(32, &0u16.to_le_bytes(), 96);
        // Five columns leave two for the key.
        wrong(32, &3u16.to_le_bytes(), 96);
        wrong(36, &4u32.to_le_bytes(), 100);
        // One batch key byte more than the open header counted.
        wrong(40, &1u32.to_le_bytes(), 12);
        wrong(40, &u32::MAX.to_le_bytes(), 12);
        wrong(44, &885u32.to_le_bytes(), 108);
        not_supported(parse_changed(|b| b[34] = 1));
        not_supported(parse_changed(|b| b[48] = 1));
        not_supported(parse_changed(|b| b[63] = 1));
        // The batch keys: two offsets of zero at 384.
        wrong(384, &1u32.to_le_bytes(), 448);
        wrong(388, &1u32.to_le_bytes(), 452);
        let (_, block) = example();
        let body = &block[OPEN_HEADER_BYTES..];
        for header_len in [0, 391, 393, 887, u32::MAX] {
            corrupt_at(BlockHeader::parse(body, header_len).map(|_| ()), 12);
        }
        for len in 0..body.len() {
            let cut = BlockHeader::parse(&body[..len], 392).map(|_| ());
            assert!(matches!(cut, Err(Error::Corrupt { .. })), "{len}: {cut:?}");
        }
    }

    #[test]
    fn a_wrong_column_entry_is_corrupt_where_it_stands() {
        // The internal columns are fixed: id, type, and nothing else set.
        let branch = entry(0);
        wrong(branch, &7u32.to_le_bytes(), 128);
        wrong(branch + 4, &[4], 128);
        wrong(branch + 5, &[1], 128);
        wrong(branch + 20, &1u32.to_le_bytes(), 128);
        wrong(branch + 24, &1u32.to_le_bytes(), 128);
        wrong(branch + 31, &[1], 128);

        let id = entry(3);
        wrong(id, &BRANCH_COLUMN.0.to_le_bytes(), 320);
        // The id of the next column: the second of the two is named.
        wrong(id, &2u32.to_le_bytes(), 384);
        for tag in [0, 21, 255] {
            wrong(id + 4, &[tag], 324);
        }
        wrong(id + 8, &1u32.to_le_bytes(), 324);
        wrong(id + 5, &[2], 325);
        wrong(id + 24, &1u32.to_le_bytes(), 344);
        wrong(id + 12, &(528u32 + 8).to_le_bytes(), 332);
        wrong(id + 12, &(528u32 - 8).to_le_bytes(), 332);
        wrong(id + 28, &[0x1f], 348);
        wrong(id + 29, &[3], 348);
        // Without the key column there is no first place. A column outside the key is null in
        // every delete, so the block is left with none.
        corrupt_at(
            parse_changed(|b| {
                b[36] = 0;
                b[id + 5] = 0;
            }),
            96,
        );

        let name = entry(4);
        wrong(name + 5, &[1], 389);
        wrong(name + 31, &[1], 415);
        wrong(name + 6, &3u16.to_le_bytes(), 390);
        wrong(name + 20, &4u32.to_le_bytes(), 404);
        wrong(name + 20, &0u32.to_le_bytes(), 404);
        // Two deletes and one null.
        wrong(36, &2u32.to_le_bytes(), 404);
        wrong(name + 24, &3u32.to_le_bytes(), 408);
        // Its table would pass the body.
        wrong(name + 24, &1u32.to_le_bytes(), 408);
        wrong(name + 16, &311u32.to_le_bytes(), 400);
        wrong(name + 16, &309u32.to_le_bytes(), 108);
        wrong(name + 29, &[17], 412);
        wrong(name + 30, &[17], 412);
        // A longer seq column moves the one behind it.
        wrong(entry(1) + 16, &64u32.to_le_bytes(), 268);

        not_supported(parse_changed(|b| put(b, name + 6, &0u16.to_le_bytes())));
        not_supported(parse_changed(|b| put(b, name + 6, &18u16.to_le_bytes())));
        not_supported(parse_changed(|b| b[name + 28] |= 0x20));
        not_supported(parse_changed(|b| b[name + 31] = 2));
    }

    #[test]
    fn a_min_and_a_max_are_what_the_column_can_have() {
        let name = entry(4);
        let id = entry(3);
        // A flag without its bound, a bound without its flag.
        wrong(name + 28, &[0x0e], 412);
        wrong(name + 28, &[0x0d], 412);
        wrong(name + 28, &[0x0a], 412);
        // An empty string is a min of no bytes.
        assert_eq!(parse_changed(|b| put(b, name + 29, &[0])), Ok(()));
        // A NaN in a column of text.
        wrong(name + 28, &[0x1f], 412);
        // A value of I32 is four bytes.
        wrong(id + 30, &[2], 348);
        // All three rows null, and still a min.
        corrupt_at(
            parse_changed(|b| put(b, name + 20, &3u32.to_le_bytes())),
            412,
        );
        // Without bounds it is whole.
        assert_eq!(
            parse_changed(|b| {
                put(b, name + 20, &3u32.to_le_bytes());
                put(b, name + 28, &[0, 0, 0]);
            }),
            Ok(())
        );
        // Bytes past a bound's length are not read.
        let (_, block) = example();
        let mut body = block[OPEN_HEADER_BYTES..].to_vec();
        body[name + 32 + 15] = 0xEE;
        let header = BlockHeader::parse(&body, 392).unwrap();
        let min = header.columns[4].stats.min.unwrap();
        assert_eq!((min.as_bytes(), min.bytes[15]), (&b"ant"[..], 0));
    }

    #[test]
    fn assemble_refuses_parts_that_make_no_block() {
        let refused = |change: &dyn Fn(&mut BlockParts)| {
            let (mut parts, _) = example();
            change(&mut parts);
            let result = assemble(&parts, None);
            assert!(
                matches!(result, Err(Error::InvalidArgument(_))),
                "{:?}",
                result.map(|block| block.len())
            );
        };
        refused(&|p| p.columns.truncate(3));
        refused(&|p| p.rows = 0);
        refused(&|p| p.rows = 65_537);
        refused(&|p| p.rows = 1_025);
        refused(&|p| p.batch_keys.clear());
        refused(&|p| p.batch_keys.offsets = vec![0, 1]);
        refused(&|p| p.deletes = 4);
        refused(&|p| p.columns[3].encoding = EncodingId(99));
        refused(&|p| p.columns[3].key_position = 0);
        refused(&|p| p.columns[4].stats.min.as_mut().unwrap().len = 17);
        refused(&|p| p.columns[4].data = vec![0; MAX_STORED_BYTES]);
        // Long values: of another column, and with rows that do not rise.
        let reference = LongRef {
            offset: 0,
            stored_len: 9_096,
            value_len: 9_000,
            chunks: 1,
            column: ColumnId(2),
            table: TableId(1_000),
        };
        refused(&|p| {
            let other = LongRef {
                column: ColumnId(9),
                ..reference
            };
            p.columns[4].long_values = vec![(0, other)];
        });
        refused(&|p| {
            let second = LongRef {
                offset: 9_096,
                ..reference
            };
            p.columns[4].long_values = vec![(2, reference), (0, second)];
        });
        refused(&|p| p.columns[4].long_values = vec![(3, reference)]);
    }

    #[test]
    fn every_type_has_its_tag_and_parameter() {
        use ColumnType as T;
        let types = [
            T::Bool,
            T::I16,
            T::I32,
            T::I64,
            T::F32,
            T::F64,
            T::Decimal {
                precision: 38,
                scale: 38,
            },
            T::Numeric,
            T::Date,
            T::Time,
            T::Timestamp,
            T::TimestampTz,
            T::Interval,
            T::Uuid,
            T::Text,
            T::Bytes,
            T::Json,
            T::Vector { dims: 1 },
            T::HalfVector { dims: u16::MAX },
            T::BitVector { bits: MAX_BITS },
        ];
        for (index, ty) in types.into_iter().enumerate() {
            let (tag, param) = type_tag(ty);
            assert_eq!(usize::from(tag), index + 1, "{ty:?}");
            assert_eq!(column_type(tag, param), Some(ty));
        }
        for (tag, param) in [
            (1, 1),
            (7, 0),
            (7, 39),
            (7, 5 + 256 * 6),
            (7, 0x1_0005),
            (18, 0),
            (18, 65_536),
            (19, 0),
            (20, 0),
            (20, MAX_BITS + 1),
        ] {
            assert_eq!(column_type(tag, param), None, "{tag} {param}");
        }
    }
}
