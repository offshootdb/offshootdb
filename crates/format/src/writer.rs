//! Turning sorted row versions into blocks. M03-S8 writes it.

use crate::block::{BlockSpec, EncodedBlock, RowBatch, Sealer};
use base::{Error, Result, TableSchema};
use std::sync::Arc;

/// Collects the rows of one table and schema version and cuts them into blocks.
///
/// Before a table, an encryption domain or the input ends, the caller calls
/// [`BlockWriter::finish`] until [`BlockWriter::pending_rows`] is 0.
pub struct BlockWriter {
    _schema: Arc<TableSchema>,
    _spec: BlockSpec,
}

impl BlockWriter {
    pub fn new(schema: Arc<TableSchema>, spec: BlockSpec) -> BlockWriter {
        BlockWriter {
            _schema: schema,
            _spec: spec,
        }
    }

    /// Adds rows that sort after every row before them. A batch that is refused changes nothing.
    pub fn push(&mut self, _rows: &RowBatch) -> Result<()> {
        Err(Error::NotSupported("M03-S8"))
    }

    /// Whether the pending rows fill a block.
    pub fn is_full(&self) -> bool {
        false
    }

    /// Rows that no block holds yet.
    pub fn pending_rows(&self) -> usize {
        0
    }

    /// An upper bound of what the writer holds and what `finish` will need, for the caller's
    /// memory reservation.
    pub fn memory_bytes(&self) -> usize {
        0
    }

    /// Makes a block of the first pending rows.
    pub fn finish(&mut self, _sealer: Option<&dyn Sealer>) -> Result<EncodedBlock> {
        Err(Error::NotSupported("M03-S8"))
    }
}
