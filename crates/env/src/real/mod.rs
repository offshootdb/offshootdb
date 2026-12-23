//! The real machine. Built in M01-S4.

// This folder is where the calls of contracts A3 live, `unsafe` ones included.
#![allow(unsafe_code, clippy::disallowed_methods, clippy::disallowed_types)]

mod clock;
mod disk_pread;
#[cfg(target_os = "linux")]
mod disk_uring;
mod open;
mod rng;
mod tasks;

pub use open::{RealInfo, RealOptions, real_with};
