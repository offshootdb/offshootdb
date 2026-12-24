//! The bytes of version 1 keys, fixed in `golden/v1/keys.txt`. They are on disk: a line there is
//! never changed or removed.

use base::keyenc::{decode_key, encode_key};
use base::numeric::{self, NumericParts, NumericSign};
use base::{ColumnType, DATE_INFINITY, DATE_MINUS_INFINITY, Value};
use base::{TIMESTAMP_INFINITY, TIMESTAMP_MINUS_INFINITY};
use std::collections::BTreeMap;

const GOLDEN: &str = include_str!("../golden/v1/keys.txt");

struct Case<'a> {
    line: usize,
    name: &'a str,
    text: &'a str,
    ty: ColumnType,
    value: Value,
    desc: bool,
    key: Vec<u8>,
}

fn cases() -> Vec<Case<'static>> {
    GOLDEN
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.is_empty() && !line.starts_with('#'))
        .map(|(index, line)| {
            let fields: Vec<&str> = line.split('\t').collect();
            let [name, text, direction, key] = fields[..] else {
                panic!("line {}: not four fields", index + 1);
            };
            let ty = column_type(name);
            Case {
                line: index + 1,
                name,
                text,
                ty,
                value: value(ty, text),
                desc: match direction {
                    "asc" => false,
                    "desc" => true,
                    other => panic!("direction {other}"),
                },
                key: hex(key),
            }
        })
        .collect()
}

fn column_type(name: &str) -> ColumnType {
    match name {
        "bool" => ColumnType::Bool,
        "i16" => ColumnType::I16,
        "i32" => ColumnType::I32,
        "i64" => ColumnType::I64,
        "f32" => ColumnType::F32,
        "f64" => ColumnType::F64,
        "decimal" => ColumnType::Decimal {
            precision: 38,
            scale: 0,
        },
        "numeric" => ColumnType::Numeric,
        "date" => ColumnType::Date,
        "time" => ColumnType::Time,
        "timestamp" => ColumnType::Timestamp,
        "timestamptz" => ColumnType::TimestampTz,
        "interval" => ColumnType::Interval,
        "uuid" => ColumnType::Uuid,
        "text" => ColumnType::Text,
        "bytes" => ColumnType::Bytes,
        other => panic!("type {other}"),
    }
}

fn value(ty: ColumnType, text: &str) -> Value {
    if text == "null" {
        return Value::Null;
    }
    let days = || match text {
        "inf" => DATE_INFINITY,
        "-inf" => DATE_MINUS_INFINITY,
        _ => text.parse().unwrap(),
    };
    let micros = || match text {
        "inf" => TIMESTAMP_INFINITY,
        "-inf" => TIMESTAMP_MINUS_INFINITY,
        _ => text.parse().unwrap(),
    };
    match ty {
        ColumnType::Bool => Value::Bool(text.parse().unwrap()),
        ColumnType::I16 => Value::I16(text.parse().unwrap()),
        ColumnType::I32 => Value::I32(text.parse().unwrap()),
        ColumnType::I64 => Value::I64(text.parse().unwrap()),
        ColumnType::F32 => Value::F32(text.parse().unwrap()),
        ColumnType::F64 => Value::F64(text.parse().unwrap()),
        ColumnType::Decimal { .. } => Value::Decimal(text.parse().unwrap()),
        ColumnType::Numeric => numeric_value(&number(text)),
        ColumnType::Date => Value::Date(days()),
        ColumnType::Time => Value::Time(micros()),
        ColumnType::Timestamp => Value::Timestamp(micros()),
        ColumnType::TimestampTz => Value::TimestampTz(micros()),
        ColumnType::Interval => {
            let parts: Vec<&str> = text.split(',').collect();
            let [months, days, micros] = parts[..] else {
                panic!("interval {text}");
            };
            Value::Interval {
                months: months.parse().unwrap(),
                days: days.parse().unwrap(),
                micros: micros.parse().unwrap(),
            }
        }
        ColumnType::Uuid => Value::Uuid(hex(text).try_into().unwrap()),
        ColumnType::Text => {
            let quoted = text.strip_prefix('"').and_then(|t| t.strip_suffix('"'));
            Value::Text(quoted.unwrap().replace("\\0", "\0").into())
        }
        ColumnType::Bytes => Value::Bytes(hex(text.strip_prefix("0x").unwrap()).into()),
        other => panic!("{other:?} is not a key type"),
    }
}

fn hex(text: &str) -> Vec<u8> {
    assert!(text.len().is_multiple_of(2), "half a byte: {text}");
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

/// A decimal string as base 10,000 digits.
fn number(text: &str) -> NumericParts {
    let special = |sign| NumericParts {
        sign,
        weight: 0,
        dscale: 0,
        digits: vec![],
    };
    match text {
        "nan" => return special(NumericSign::NaN),
        "inf" => return special(NumericSign::PlusInfinity),
        "-inf" => return special(NumericSign::MinusInfinity),
        _ => {}
    }
    let (sign, unsigned) = match text.strip_prefix('-') {
        Some(rest) => (NumericSign::Negative, rest),
        None => (NumericSign::Positive, text),
    };
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let whole_digits = whole.len().div_ceil(4);
    let all = format!(
        "{whole:0>before$}{fraction:0<after$}",
        before = whole_digits * 4,
        after = fraction.len().div_ceil(4) * 4
    );
    NumericParts {
        sign,
        weight: i16::try_from(whole_digits).unwrap() - 1,
        dscale: u16::try_from(fraction.len()).unwrap(),
        digits: (0..all.len())
            .step_by(4)
            .map(|at| all[at..at + 4].parse().unwrap())
            .collect(),
    }
}

fn numeric_value(parts: &NumericParts) -> Value {
    Value::Numeric(numeric::encode(parts).unwrap().into())
}

/// What a golden value reads back as: one zero, one NaN, an interval split again and a numeric
/// without trailing zeros.
fn read_back(case: &Case) -> Value {
    match &case.value {
        Value::F32(v) if v.is_nan() => Value::F32(f32::from_bits(0x7FC0_0000)),
        Value::F64(v) if v.is_nan() => Value::F64(f64::from_bits(0x7FF8_0000_0000_0000)),
        Value::F32(v) if *v == 0.0 => Value::F32(0.0),
        Value::F64(v) if *v == 0.0 => Value::F64(0.0),
        Value::Interval {
            months: 0,
            days: 30,
            micros: 0,
        } => Value::Interval {
            months: 1,
            days: 0,
            micros: 0,
        },
        Value::Numeric(_) => {
            let text = if case.text.contains('.') {
                case.text.trim_end_matches('0').trim_end_matches('.')
            } else {
                case.text
            };
            numeric_value(&number(text))
        }
        other => other.clone(),
    }
}

#[test]
fn every_golden_value_encodes_to_its_key() {
    for case in cases() {
        let values = [case.value.clone()];
        // Ascending is an empty desc as much as one `false`.
        let spellings: &[&[bool]] = if case.desc {
            &[&[true]]
        } else {
            &[&[], &[false]]
        };
        for desc in spellings {
            let mut key = Vec::new();
            encode_key(&values, desc, &mut key).unwrap();
            assert_eq!(key, case.key, "line {}: {}", case.line, case.text);
        }
    }
}

#[test]
fn every_golden_key_decodes_to_its_value() {
    for case in cases() {
        let values = decode_key(&case.key, &[case.ty], &[case.desc]).unwrap();
        let expected = read_back(&case);
        assert!(
            values.len() == 1 && values[0].same_bits(&expected),
            "line {}: {values:?} is not {expected:?}",
            case.line
        );
    }
}

#[test]
fn the_golden_file_covers_what_it_must() {
    let cases = cases();
    let mut per_type = BTreeMap::new();
    for case in &cases {
        *per_type.entry(case.name).or_insert(0) += 1;
    }
    assert_eq!(per_type.len(), 16, "a key type is missing: {per_type:?}");
    assert!(per_type.values().all(|&count| count >= 2), "{per_type:?}");
    for (name, text) in [
        ("bool", "null"),
        ("f32", "nan"),
        ("f64", "nan"),
        ("numeric", "nan"),
        ("f32", "-0"),
        ("f64", "-0"),
        ("f32", "inf"),
        ("f32", "-inf"),
        ("f64", "inf"),
        ("f64", "-inf"),
        ("numeric", "inf"),
        ("numeric", "-inf"),
        ("date", "inf"),
        ("date", "-inf"),
        ("timestamp", "inf"),
        ("timestamp", "-inf"),
        ("text", "\"a\\0b\""),
        ("interval", "1,0,0"),
        ("numeric", "-1.50"),
        ("numeric", "0.00"),
    ] {
        assert!(
            cases.iter().any(|c| c.name == name && c.text == text),
            "no case {name} {text}"
        );
    }
    assert!(cases.iter().any(|c| c.desc) && cases.iter().any(|c| !c.desc));
}
