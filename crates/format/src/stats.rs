//! Min, max and null counts of the columns, and the numbers of a finished block
//! (`docs/format.md` 9). M03-S7 writes the bodies.

use crate::block::EncodingId;
use base::{ColumnId, ColumnType, ColumnVector, Error, Result, Seq};

/// A min or a max: up to 16 bytes, which are a value of the column only when `exact`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bound {
    pub bytes: [u8; 16],
    /// How many of `bytes` count, 0 to 16.
    pub len: u8,
    pub exact: bool,
}

impl Bound {
    /// The bytes that count.
    pub fn as_bytes(&self) -> &[u8] {
        self.bytes
            .get(..usize::from(self.len))
            .unwrap_or(&self.bytes)
    }
}

/// What a column entry says about the values of its column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColumnStats {
    pub min: Option<Bound>,
    pub max: Option<Bound>,
    /// A NaN is present, which sorts above the max.
    pub has_nan: bool,
    pub nulls: u32,
}

/// The statistics of one column by the rules of the document.
pub fn column_stats(_ty: ColumnType, _column: &ColumnVector) -> Result<ColumnStats> {
    Err(Error::NotSupported("M03-S7"))
}

/// The sizes of one column of a block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColumnSize {
    pub id: ColumnId,
    pub encoding: EncodingId,
    /// Bytes in the block.
    pub stored_bytes: u64,
    /// Bytes of the values before encoding.
    pub raw_bytes: u64,
    pub nulls: u32,
}

/// The numbers of a finished block, for the index and the metrics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockStats {
    pub rows: u32,
    pub deletes: u32,
    /// The length of the data block alone, without its long value blocks.
    pub block_len: u32,
    /// The full lookup key of the first row.
    pub first_key: Vec<u8>,
    /// The full lookup key of the last row.
    pub last_key: Vec<u8>,
    pub min_seq: Seq,
    pub max_seq: Seq,
    pub raw_bytes: u64,
    /// Packed bytes that exist only because the last batch was padded.
    pub padding_bytes: u64,
    pub long_values: u32,
    pub columns: Vec<ColumnSize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bound_gives_the_bytes_that_count() {
        let mut bound = Bound {
            bytes: [7; 16],
            len: 3,
            exact: true,
        };
        assert_eq!(bound.as_bytes(), [7; 3]);
        bound.len = 16;
        assert_eq!(bound.as_bytes(), [7; 16]);
        bound.len = 0;
        assert_eq!(bound.as_bytes(), []);
    }
}
