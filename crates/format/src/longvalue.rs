//! Values that lie in blocks of their own behind their data block (`docs/format.md` 8), and the
//! table that points to them. M03-S7 writes the bodies.

use crate::block::{LONG_REF_BYTES, Opener, Sealer, Temperature, round8};
use base::{ColumnId, Error, Result, TableId};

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
}

/// The bytes of the long value table of a column with `count` long values.
pub const fn long_table_len(count: usize) -> usize {
    round8(4 * count) + LONG_REF_BYTES * count
}

/// Appends the chunk blocks of `value` to `out`, which holds the long value blocks that follow
/// the data block, so that the offset of the reference is the length `out` had.
pub fn encode_long(
    _value: &[u8],
    _column: ColumnId,
    _table: TableId,
    _temperature: Temperature,
    _sealer: Option<&dyn Sealer>,
    _out: &mut Vec<u8>,
) -> Result<LongRef> {
    Err(Error::NotSupported("M03-S7"))
}

/// Puts the value of `stored`, the chunk blocks that `at` names, into `out`, checking every
/// chunk against `at`.
pub fn decode_long(
    _stored: &[u8],
    _opener: Option<&dyn Opener>,
    _at: &LongRef,
    _out: &mut Vec<u8>,
) -> Result<()> {
    Err(Error::NotSupported("M03-S7"))
}

/// Appends the long value table of one column: the rows, which rise, and their references.
pub fn write_long_table(_values: &[(u32, LongRef)], _out: &mut Vec<u8>) -> Result<()> {
    Err(Error::NotSupported("M03-S7"))
}

/// Reads the table of a column with `count` long values, in a block of `rows` rows. The column
/// and the table go into each reference.
pub fn read_long_table(
    _bytes: &[u8],
    _count: u32,
    _rows: u32,
    _column: ColumnId,
    _table: TableId,
) -> Result<Vec<(u32, LongRef)>> {
    Err(Error::NotSupported("M03-S7"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_is_rows_to_a_multiple_of_8_and_references() {
        assert_eq!(long_table_len(0), 0);
        assert_eq!(long_table_len(1), 8 + 24);
        assert_eq!(long_table_len(2), 8 + 48);
        assert_eq!(long_table_len(3), 16 + 72);
    }
}
