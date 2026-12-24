//! Encodings, the block writer and the block reader (M03). `docs/format.md` is the signed layout
//! of the bytes.
//!
//! The crate knows no memory budget. It reports sizes, such as `BlockWriter::memory_bytes` and
//! `BlockReader::decoded_bytes`, and the caller holds the reservation (contracts B2).
//!
//! The bytes it reads are untrusted. A decoder returns an error for bytes that no writer makes,
//! and never panics. An error names offsets, ids and counts, never a value or a key, and no file:
//! the engine adds the file's name and the block's place in it.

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
