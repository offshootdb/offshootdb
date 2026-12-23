//! Fuzz targets: untrusted bytes give an error, never a panic (contracts A4). Called by
//! `fuzz/fuzz_targets/` and, on stable Rust, by `testkit::fuzzrun`.

use crate::branding::ENV_PREFIX;
use crate::keyenc::{decode_key, encode_key};
use crate::settings::{DEFS, SettingKind, SettingValue, Settings};
use crate::types::{ColumnType, MAX_KEY_BYTES};

const TYPES: [ColumnType; 20] = [
    ColumnType::Bool,
    ColumnType::I16,
    ColumnType::I32,
    ColumnType::I64,
    ColumnType::F32,
    ColumnType::F64,
    ColumnType::Decimal {
        precision: 38,
        scale: 0,
    },
    ColumnType::Numeric,
    ColumnType::Date,
    ColumnType::Time,
    ColumnType::Timestamp,
    ColumnType::TimestampTz,
    ColumnType::Interval,
    ColumnType::Uuid,
    ColumnType::Text,
    ColumnType::Bytes,
    ColumnType::Json,
    ColumnType::Vector { dims: 1 },
    ColumnType::HalfVector { dims: 1 },
    ColumnType::BitVector { bits: 8 },
];

/// The first byte gives the number of key columns, one byte each gives the type (and in the top
/// bit the direction), and the rest is the key. A key that decodes must encode to the same bytes.
pub fn key_decode(data: &[u8]) {
    let Some((&first, rest)) = data.split_first() else {
        return;
    };
    let columns = usize::from(first % 4) + 1;
    let Some((chosen, key)) = rest.split_at_checked(columns) else {
        return;
    };
    let types: Vec<ColumnType> = chosen
        .iter()
        .filter_map(|b| TYPES.get(usize::from(b & 0x7F) % TYPES.len()).copied())
        .collect();
    let mut desc: Vec<bool> = chosen.iter().map(|b| b & 0x80 != 0).collect();
    if !desc.contains(&true) {
        desc.clear();
    }
    let Ok(values) = decode_key(key, &types, &desc) else {
        return;
    };
    // A key over the limit is never written; refusing it is for the unit tests to show.
    if key.len() <= MAX_KEY_BYTES {
        let mut again = Vec::new();
        let encoded = encode_key(&values, &desc, &mut again);
        assert!(
            encoded.is_ok(),
            "a decoded key does not encode: {encoded:?}"
        );
        assert_eq!(again, key, "a key decoded that would not be written so");
    }
}

/// UTF-8 input is read as `config.toml`, and its `name=value` lines also as environment
/// variables with the branding prefix. Settings that load hold only values in range.
pub fn settings_parse(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let vars: Vec<(String, String)> = text
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(name, value)| (format!("{ENV_PREFIX}{name}"), value.to_owned()))
        .collect();
    for (file, vars) in [(Some(text), &[][..]), (None, &vars[..])] {
        if let Ok(settings) = Settings::from_sources(file, vars) {
            check_ranges(&settings);
        }
    }
}

fn check_ranges(settings: &Settings) {
    for def in DEFS.iter().flat_map(|area| area.iter()) {
        let value = (def.get)(settings);
        let fits = match (def.kind, &value) {
            (SettingKind::Bool, SettingValue::Bool(_)) => true,
            (SettingKind::Int { min, max }, SettingValue::Int(v)) => (min..=max).contains(v),
            (SettingKind::Float { min, max }, SettingValue::Float(v)) => (min..=max).contains(v),
            (SettingKind::Bytes { min, max }, SettingValue::Bytes(v)) => (min..=max).contains(v),
            (SettingKind::Text { max_len }, SettingValue::Text(v)) => v.len() <= max_len,
            (SettingKind::Choice(all), SettingValue::Text(v)) => all.contains(&v.as_str()),
            _ => false,
        };
        assert!(fits, "{} loaded out of range", def.key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_made_inputs_do_not_panic() {
        let inputs: [&[u8]; 8] = [
            b"",
            b"\x00",
            b"\x00\x02",
            b"\x03\x00\x01",
            b"\x00\x0e\x01a\x00\x01",
            b"\x01\x82\x90\xfe\xff\xff",
            b"[memory]\ntotal_bytes = \"1 GB\"\n",
            b"MEMORY_TOTAL_BYTES=64MB\nnot a line\n=\n",
        ];
        for input in inputs {
            key_decode(input);
            settings_parse(input);
        }
        settings_parse(&[0xFF, 0xFE]);
        check_ranges(&Settings::default());
    }
}
