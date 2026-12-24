#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| format::fuzz::long_value(data));
