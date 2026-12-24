//! Encodings, the block writer and the block reader (M03). `docs/format.md` is the signed layout
//! of the bytes.
//!
//! The crate knows no memory budget. It reports sizes, such as `BlockWriter::memory_bytes` and
//! `BlockReader::decoded_bytes`, and the caller holds the reservation (contracts B2).
//!
//! The bytes it reads are untrusted. A decoder returns an error for bytes that no writer makes,
//! and never panics. An error names offsets, ids and counts, never a value or a key, and no file:
//! the engine adds the file's name and the block's place in it.
//!
//! # Example
//!
//! Rows go in sorted by branch and key, the newest version of a key first. A reader finds a key
//! and decodes only the column it is asked for.
//!
//! ```
//! use base::{BATCH_ROWS, Batch, ColumnDef, ColumnId, ColumnType, ColumnVector, MAIN, Seq};
//! use base::{TableId, TableSchema, Value};
//! use format::{BlockReader, BlockSpec, BlockWriter, RowBatch, RowMeta, RowOp};
//! use std::sync::Arc;
//!
//! # fn main() -> base::Result<()> {
//! let column = |id, ty| ColumnDef { id: ColumnId(id), ty, nullable: false, missing: None };
//! let schema = Arc::new(TableSchema {
//!     table: TableId(1),
//!     version: 1,
//!     columns: vec![column(1, ColumnType::I64), column(2, ColumnType::Text)],
//!     key: vec![ColumnId(1)],
//!     key_desc: Vec::new(),
//!     domain_column: None,
//!     block_bytes: 65_536,
//! });
//!
//! // Write 3,000 rows, in batches of at most 1,024.
//! let mut writer = BlockWriter::new(schema, BlockSpec::default());
//! let mut blocks = Vec::new();
//! for first in (0..3_000i64).step_by(BATCH_ROWS) {
//!     let rows = first..3_000.min(first + BATCH_ROWS as i64);
//!     let mut id = ColumnVector::new(ColumnType::I64);
//!     let mut name = ColumnVector::new(ColumnType::Text);
//!     for row in rows.clone() {
//!         id.push(&Value::I64(row))?;
//!         name.push(&Value::Text(format!("row {row}").into()))?;
//!     }
//!     let meta: Vec<RowMeta> = rows
//!         .map(|row| RowMeta { branch: MAIN, seq: Seq(row as u64 + 1), op: RowOp::Put })
//!         .collect();
//!     let batch = Batch { rows: meta.len(), columns: vec![id, name], selection: None };
//!     writer.push(&RowBatch { meta, batch })?;
//!     while writer.is_full() {
//!         blocks.push(writer.finish(None)?);
//!     }
//! }
//! // At the end of the input, take what is still pending.
//! while writer.pending_rows() > 0 {
//!     blocks.push(writer.finish(None)?);
//! }
//!
//! // Find one key and read one column of its row.
//! let mut found = None;
//! for block in &blocks {
//!     let mut scratch = Vec::new();
//!     let reader = BlockReader::open(&block.bytes, None, &mut scratch)?;
//!     if let Some(row) = reader.find(MAIN, &[Value::I64(1_234)], Seq(u64::MAX >> 1))? {
//!         let mut names = ColumnVector::new(ColumnType::Text);
//!         reader.read_batch(ColumnId(2), row as usize / BATCH_ROWS, &mut names)?;
//!         found = Some(names.get(row as usize % BATCH_ROWS)?);
//!     }
//! }
//! assert_eq!(found, Some(Value::Text("row 1234".into())));
//! # Ok(())
//! # }
//! ```

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

pub mod block;
pub mod encoding;
#[cfg(feature = "fuzzing")]
pub mod fuzz;
pub mod header;
pub mod longvalue;
pub mod picker;
pub mod reader;
pub mod stats;
pub mod writer;

// The public API of contracts B3. `open_kind` joins it in M05.
pub use block::{
    BlockSpec, EncodedBlock, EncodingId, Opener, RowBatch, RowMeta, RowOp, Sealer, Temperature,
};
pub use encoding::Encoding;
pub use header::{BlockHeader, ColumnDesc, OpenBlock, OpenHeader, frame_block, open_block};
pub use longvalue::{LongRef, LongValues};
pub use reader::BlockReader;
pub use stats::BlockStats;
pub use writer::BlockWriter;
