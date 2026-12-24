//! Reading one block: a batch of a column, one value, or the newest visible version of a key.
//! M03-S9 writes it.

use crate::block::{Opener, RowMeta};
use crate::header::BlockHeader;
use crate::longvalue::{LongRef, LongValues};
use base::{BranchId, ColumnId, ColumnVector, Error, Result, Seq, Value};

/// A data block that has been checked.
pub struct BlockReader<'a> {
    header: BlockHeader,
    _long_values: Option<&'a dyn LongValues>,
}

impl<'a> BlockReader<'a> {
    /// Checks the block at the start of `bytes` and reads its header; it decodes no column.
    /// `scratch` holds the body of a sealed block.
    pub fn open(
        _bytes: &'a [u8],
        _opener: Option<&dyn Opener>,
        _scratch: &'a mut Vec<u8>,
    ) -> Result<BlockReader<'a>> {
        Err(Error::NotSupported("M03-S9"))
    }

    pub fn header(&self) -> &BlockHeader {
        &self.header
    }

    /// The internal columns of one batch.
    pub fn read_meta(&self, _batch: usize, out: &mut Vec<RowMeta>) -> Result<()> {
        out.clear();
        Err(Error::NotSupported("M03-S9"))
    }

    /// One batch of one column. On an error `out` is left empty.
    pub fn read_batch(
        &self,
        _column: ColumnId,
        _batch: usize,
        out: &mut ColumnVector,
    ) -> Result<()> {
        out.clear();
        Err(Error::NotSupported("M03-S9"))
    }

    /// One value, as the column's type.
    pub fn read_value(&self, _column: ColumnId, _row: u32) -> Result<Value> {
        Err(Error::NotSupported("M03-S9"))
    }

    /// The row of the newest version of the key that is not above `max_seq`, delete or not.
    pub fn find(&self, _branch: BranchId, _key: &[Value], _max_seq: Seq) -> Result<Option<u32>> {
        Err(Error::NotSupported("M03-S9"))
    }

    /// Where long values come from. Without it, reading one is an error, never an empty value.
    pub fn with_long_values(self, source: &'a dyn LongValues) -> BlockReader<'a> {
        BlockReader {
            _long_values: Some(source),
            ..self
        }
    }

    /// Where the long value of a row lies, or `None` when the row holds it in the block.
    pub fn long_ref(&self, _column: ColumnId, _row: u32) -> Result<Option<LongRef>> {
        Err(Error::NotSupported("M03-S9"))
    }

    /// The memory that [`BlockReader::read_batch`] will need, from lengths and headers alone.
    pub fn decoded_bytes(&self, _column: ColumnId, _batch: usize) -> Result<usize> {
        Err(Error::NotSupported("M03-S9"))
    }
}
