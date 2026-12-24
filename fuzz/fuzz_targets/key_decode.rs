#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| base::fuzz::key_decode(data));
