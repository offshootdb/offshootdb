//! What every part of a block shares: ids, rows, settings, sealing, errors, and the numbers of
//! `docs/format.md`.

use crate::stats::BlockStats;
use base::{Batch, BranchId, ColumnId, DomainId, Error, KeyId, Result, Seq};

pub use base::{BATCH_ROWS, MAX_KEY_BYTES};

/// The first bytes of every block.
pub const MAGIC: [u8; 8] = [0x89, 0x42, 0x4C, 0x4B, 0x0D, 0x0A, 0x1A, 0x0A];
/// The format version this crate writes and the only one it reads.
pub const FORMAT_VERSION: u16 = 1;
/// The block kind of a data block.
pub const KIND_DATA: u8 = 1;
/// The block kind of a chunk of a long value.
pub const KIND_LONG_VALUE: u8 = 2;
/// The flag of the open header that says the body is sealed.
pub const FLAG_SEALED: u8 = 1;
/// The flag of the open header that says the block is cold.
pub const FLAG_COLD: u8 = 2;

/// The bytes of the open header.
pub const OPEN_HEADER_BYTES: usize = 64;
/// The bytes of the body header of a data block.
pub const BODY_HEADER_BYTES: usize = 64;
/// The bytes of one column entry.
pub const COLUMN_ENTRY_BYTES: usize = 64;
/// The bytes of the body header of a long value block.
pub const CHUNK_HEADER_BYTES: usize = 32;
/// The bytes of one reference in a long value table.
pub const LONG_REF_BYTES: usize = 24;
/// The bytes of the tag behind a sealed body.
pub const TAG_BYTES: usize = 16;

/// The id of the internal column that holds each row's branch.
pub const BRANCH_COLUMN: ColumnId = ColumnId(0xFFFF_FFF0);
/// The id of the internal column that holds each row's sequence number.
pub const SEQ_COLUMN: ColumnId = ColumnId(0xFFFF_FFF1);
/// The id of the internal column that holds each row's operation: 0 put, 1 delete.
pub const OPERATION_COLUMN: ColumnId = ColumnId(0xFFFF_FFF2);
/// The internal columns in front of every data block's own.
pub const INTERNAL_COLUMNS: usize = 3;

// The limits of `docs/format.md` 12. `MAX_KEY_BYTES` and `BATCH_ROWS` are those of `base`.

/// The most columns of a block: 1,600 of a table and the internal ones.
pub const MAX_BLOCK_COLUMNS: usize = base::MAX_COLUMNS + INTERNAL_COLUMNS;
/// The most rows of a block.
pub const MAX_ROWS: usize = 65_536;
/// The most bytes of one block, its open header and tag included.
pub const MAX_STORED_BYTES: usize = 16 << 20;
/// The most bytes one batch of one column takes once decoded.
pub const MAX_BATCH_BYTES: usize = 8 << 20;
/// The most key columns of a block.
pub const MAX_KEY_COLUMNS: usize = 255;
/// The most bytes of one value, which only a long value reaches.
pub const MAX_VALUE_BYTES: usize = 1 << 30;
/// The most bytes of one value of fixed width.
pub const MAX_FIXED_VALUE_BYTES: usize = 8 << 20;
/// The most entries of a dictionary.
pub const MAX_DICT_ENTRIES: usize = 4096;
/// The most symbols of an FSST table.
pub const MAX_FSST_SYMBOLS: usize = 255;
/// The most bytes of an FSST symbol.
pub const MAX_SYMBOL_BYTES: usize = 8;
/// The most left parts of an ALP-RD column.
pub const MAX_ALPRD_LEFT_PARTS: usize = 8;
/// The most bytes of a long value that one chunk holds.
pub const LONG_CHUNK_BYTES: usize = 1 << 20;

/// The id of an encoding, as a column entry and the column data carry it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EncodingId(pub u16);

impl EncodingId {
    pub const PLAIN: EncodingId = EncodingId(1);
    pub const CONSTANT: EncodingId = EncodingId(2);
    pub const BITPACKED: EncodingId = EncodingId(3);
    pub const FRAME: EncodingId = EncodingId(4);
    pub const DELTA: EncodingId = EncodingId(5);
    pub const RUN_LENGTH: EncodingId = EncodingId(6);
    pub const BOOLEAN: EncodingId = EncodingId(7);
    pub const DICTIONARY: EncodingId = EncodingId(8);
    pub const FSST: EncodingId = EncodingId(9);
    pub const ZSTD: EncodingId = EncodingId(10);
    pub const ZSTD_DICT: EncodingId = EncodingId(11);
    pub const ALP: EncodingId = EncodingId(12);
    pub const ALP_RD: EncodingId = EncodingId(13);
    pub const RAW: EncodingId = EncodingId(14);
    pub const SQUEEZED: EncodingId = EncodingId(15);
    pub const SQUEEZED_DICT: EncodingId = EncodingId(16);
    pub const SQUEEZED_TEXT: EncodingId = EncodingId(17);
}

/// What a row version does to its key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowOp {
    #[default]
    Put,
    Delete,
}

/// The internal columns of one row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowMeta {
    pub branch: BranchId,
    pub seq: Seq,
    pub op: RowOp,
}

/// Rows with their internal columns: `meta[i]` belongs to row `i` of `batch`.
#[derive(Clone, Debug, PartialEq)]
pub struct RowBatch {
    pub meta: Vec<RowMeta>,
    pub batch: Batch,
}

/// Which encodings a block may use: only a cold one uses zstd.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Temperature {
    #[default]
    Hot,
    Cold,
}

/// The settings of a writer. None of them is part of the format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockSpec {
    /// The size a data block aims at.
    pub target_bytes: u32,
    pub temperature: Temperature,
    /// A value of variable length that is longer goes to long value blocks.
    pub long_value_limit: u32,
}

impl Default for BlockSpec {
    fn default() -> BlockSpec {
        BlockSpec {
            target_bytes: base::DEFAULT_BLOCK_BYTES,
            temperature: Temperature::Hot,
            long_value_limit: 8_192,
        }
    }
}

/// A finished data block.
#[derive(Clone, Debug, PartialEq)]
pub struct EncodedBlock {
    /// The data block, followed directly by its long value blocks.
    pub bytes: Vec<u8>,
    /// `stats.block_len` is the length of the data block alone.
    pub stats: BlockStats,
}

/// Encrypts the bodies of blocks (M08). The additional data is the open header with `stored_len`
/// and `checksum` as zero.
pub trait Sealer: Send + Sync {
    /// The encryption domain, which the open header carries.
    fn domain(&self) -> DomainId;
    /// The key inside the domain, which the open header carries.
    fn key_id(&self) -> KeyId;
    /// A nonce that this key has not used.
    fn next_nonce(&self) -> Result<[u8; 12]>;
    /// Replaces `body` with its ciphertext, of the same length, followed by the 16-byte tag.
    fn seal(&self, nonce: &[u8; 12], aad: &[u8], body: &mut Vec<u8>) -> Result<()>;
}

/// Decrypts the bodies of blocks.
pub trait Opener: Send + Sync {
    /// Checks the tag at the end of `body` and leaves the plaintext, 16 bytes shorter. Its error
    /// reaches the caller of the reader unchanged.
    fn open(
        &self,
        domain: DomainId,
        key_id: KeyId,
        nonce: &[u8; 12],
        aad: &[u8],
        body: &mut Vec<u8>,
    ) -> Result<()>;
}

/// [`Error::Corrupt`] with an empty file name. `offset` counts from the start of what was being
/// read; the engine adds the file's name and the block's position.
pub fn corrupt(what: &'static str, offset: u64) -> Error {
    Error::Corrupt {
        what,
        file: String::new(),
        offset,
    }
}

/// Moves the offset of a corruption from the start of a part to the start of what holds the part.
/// Other errors stay as they are.
pub(crate) fn offset_by(error: Error, start: usize) -> Error {
    match error {
        Error::Corrupt { what, file, offset } => Error::Corrupt {
            what,
            file,
            offset: offset.saturating_add(start as u64),
        },
        other => other,
    }
}

/// `n` rounded up to a multiple of 8, for lengths that are far from the end of `usize`.
pub(crate) const fn round8(n: usize) -> usize {
    n.next_multiple_of(8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_corruption_names_no_file_and_moves_with_its_part() {
        let error = corrupt("test", 3);
        assert_eq!(error.to_string(), corrupt("test", 3).to_string());
        let Error::Corrupt { what, file, offset } = offset_by(error, 40) else {
            panic!("not a corruption");
        };
        assert_eq!((what, file.as_str(), offset), ("test", "", 43));
        let other = Error::NotSupported("test");
        assert_eq!(offset_by(other, 40), Error::NotSupported("test"));
    }

    #[test]
    fn the_default_spec_is_that_of_the_plan() {
        let spec = BlockSpec::default();
        assert_eq!(
            (spec.target_bytes, spec.temperature, spec.long_value_limit),
            (65_536, Temperature::Hot, 8_192)
        );
    }
}
