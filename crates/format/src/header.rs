//! The open header, the body header and the column entries (`docs/format.md` 3 and 4), and
//! putting a block together and opening it. M03-S7 writes the bodies.

use crate::block::{EncodingId, FLAG_COLD, FLAG_SEALED, Opener, Sealer, Temperature};
use crate::longvalue::LongRef;
use crate::stats::ColumnStats;
use base::{
    BATCH_ROWS, ColumnId, ColumnType, DomainId, Error, KeyId, Result, Seq, TableId, VarBytes,
};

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

/// Checks the block at the start of `bytes` in the order of `docs/format.md` 11.1 and gives its
/// header and body. Bytes behind `stored_len` are not looked at.
pub fn open_block<'a>(
    _bytes: &'a [u8],
    _opener: Option<&dyn Opener>,
    _scratch: &'a mut Vec<u8>,
) -> Result<OpenBlock<'a>> {
    Err(Error::NotSupported("M03-S7"))
}

/// A block of any kind around `body`: the open header, the body, sealed when there is a sealer,
/// and the checksum.
pub fn frame_block(
    _kind: u8,
    _temperature: Temperature,
    _header_len: u32,
    _body: &[u8],
    _sealer: Option<&dyn Sealer>,
) -> Result<Vec<u8>> {
    Err(Error::NotSupported("M03-S7"))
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

impl BlockHeader {
    /// Reads and checks the body header, the column entries and the batch keys at the start of
    /// the body of a data block. `header_len` is that of the open header.
    pub fn parse(_body: &[u8], _header_len: u32) -> Result<BlockHeader> {
        Err(Error::NotSupported("M03-S7"))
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

/// Lays the parts out as a data block, fills in the offsets and lengths, and frames it.
pub fn assemble(_parts: &BlockParts, _sealer: Option<&dyn Sealer>) -> Result<Vec<u8>> {
    Err(Error::NotSupported("M03-S7"))
}
