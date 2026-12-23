#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| base::fuzz::settings_parse(data));
