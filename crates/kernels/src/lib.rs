//! CPU kernels: scalar, x86_64 and aarch64 versions, chosen at run time (contracts A7).
//!
//! Each kernel is a folder. `mod.rs` checks the arguments and picks a version once per process.
//! `scalar.rs` holds the plain loops, which every other version equals bit for bit, and `x86.rs`
//! and `neon.rs` hold the wide ones. `KERNELS=scalar` forces the plain loops. The checksum has no
//! `x86.rs` or `neon.rs`, because the crate it calls uses the CPU's instruction.

pub mod crc;
pub mod delta;
pub mod filter;
pub mod fsst;
pub mod keycmp;
mod level;
pub mod lookup;
pub mod texts;
pub mod unpack;
pub mod utf8;
pub mod widen;
