//! The simulator: the same seed gives the same run, and a crash leaves the disk as a power cut
//! could (contracts A3). Built in M01-S5.

// Each simulated task runs on a thread of its own.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

mod core;
mod disk;
mod faults;
mod tasks;

pub use self::core::Sim;
pub use faults::Faults;
