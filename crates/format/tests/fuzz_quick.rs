//! Each fuzz target on its corpus and on 20,000 inputs (contracts A4).

#![cfg(feature = "fuzzing")]

use format::fuzz;
use testkit::fuzzrun::quick;

#[test]
fn decode_ints() {
    quick("decode_ints", fuzz::decode_ints);
}

#[test]
fn decode_strings() {
    quick("decode_strings", fuzz::decode_strings);
}

#[test]
fn decode_floats() {
    quick("decode_floats", fuzz::decode_floats);
}

#[test]
fn block_header() {
    quick("block_header", fuzz::block_header);
}

#[test]
fn block_open() {
    quick("block_open", fuzz::block_open);
}

#[test]
fn long_value() {
    quick("long_value", fuzz::long_value);
}
