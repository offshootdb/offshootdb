//! The fuzz targets of this crate, run shortly on stable Rust (contracts A4).
//! `cargo xtask fuzz <target>` runs them long.
//!
//! The targets are behind the feature `fuzzing`. The replay line of a failure does not name it:
//! add `--features fuzzing`.

#![cfg(feature = "fuzzing")]

use base::fuzz;
use testkit::fuzzrun::quick;

#[test]
fn key_decode() {
    quick("key_decode", fuzz::key_decode);
}

#[test]
fn settings_parse() {
    quick("settings_parse", fuzz::settings_parse);
}
