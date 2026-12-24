//! Test helpers only: seeds, models, golden files, a counting allocator and generators. Never a
//! normal dependency (contracts A1).
//!
//! `base` and `env` use it only from their `tests/` folders. A unit test inside `base` would see
//! two copies of `base`, and their types would not match.

// Testkit is exempt from the ban of contracts A3: tests read files, variables and the clock.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

pub mod alloc;
pub mod fuzzrun;
pub mod generate;
pub mod golden;
pub mod model;
pub mod seeds;

pub use seeds::*;
