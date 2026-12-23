//! Random schemas, values and batches.
//!
//! [`schema`] and [`batch`] draw from a [`TestRng`], so a seed gives the same ones again.
//! [`column_type`] and [`value`] are proptest strategies, so a failure shrinks. Edge values come
//! up far more often than chance would give them.

use crate::seeds::TestRng;
use base::{
    BATCH_ROWS, Batch, ColumnDef, ColumnId, ColumnType, ColumnVector, DEFAULT_BLOCK_BYTES,
    MAX_BLOCK_BYTES, MAX_DECIMAL_PRECISION, MIN_BLOCK_BYTES, TableId, TableSchema, Value,
};
use proptest::arbitrary::any;
use proptest::collection::vec;
use proptest::prop_oneof;
use proptest::sample::select;
use proptest::strategy::{BoxedStrategy, Just, Strategy};
use std::cmp::Ordering;

/// Zeros, infinities, the ends, the smallest numbers and NaN with odd payloads, as bits.
const F32_EDGES: [u32; 12] = [
    0x0000_0000,
    0x8000_0000,
    0x7F80_0000,
    0xFF80_0000,
    0x7F7F_FFFF,
    0xFF7F_FFFF,
    0x0000_0001,
    0x0080_0000,
    0x7FC0_0000,
    0x7FC0_1234,
    0xFFC0_0001,
    0x7F80_0001,
];
const F64_EDGES: [u64; 12] = [
    0x0000_0000_0000_0000,
    0x8000_0000_0000_0000,
    0x7FF0_0000_0000_0000,
    0xFFF0_0000_0000_0000,
    0x7FEF_FFFF_FFFF_FFFF,
    0xFFEF_FFFF_FFFF_FFFF,
    0x0000_0000_0000_0001,
    0x0010_0000_0000_0000,
    0x7FF8_0000_0000_0000,
    0x7FF8_0000_0000_BEEF,
    0xFFF8_0000_0000_0001,
    0x7FF0_0000_0000_0001,
];
/// The same for 16-bit floats.
const HALF_EDGES: [u16; 8] = [
    0x0000, 0x8000, 0x7C00, 0xFC00, 0x7BFF, 0x0001, 0x7E01, 0xFFFF,
];
const TEXT_EDGES: [&str; 6] = ["", "a\0b", "𝄞", "😀𝄞", "\u{10FFFF}", "é€\"'\\"];
const BYTES_EDGES: [&[u8]; 6] = [&[], &[0], &[0xFF], &[0, 0], &[0xFF, 0xFF], &[0, 1, 0xFF]];
const JSON_EDGES: [&str; 6] = ["null", "{}", "[]", "\"\"", "\"𝄞\\u0000\"", "-0"];
/// What random text is made of: one to four bytes each, a NUL among them.
const CHARS: [char; 16] = [
    'a', 'b', 'c', 'z', 'A', '0', '9', ' ', '_', '"', '\0', 'é', '€', '中', '𝄞', '😀',
];
const DAY_MICROS: i64 = 86_400_000_000;
/// The size of the rare large value, and the chance that a batch has one.
const HUGE_BYTES: usize = 1 << 20;
const HUGE_CHANCE: f64 = 1.0 / 32.0;

/// The limits of [`schema`].
#[derive(Clone, Copy, Debug)]
pub struct SchemaOptions {
    /// At least 1.
    pub max_columns: usize,
    /// At least 1.
    pub max_key_columns: usize,
}

impl Default for SchemaOptions {
    fn default() -> SchemaOptions {
        SchemaOptions {
            max_columns: 8,
            max_key_columns: 3,
        }
    }
}

/// A schema that [`TableSchema::validate`] accepts.
///
/// Half of them have a key with both directions, when the options allow two key columns. Key
/// columns are never null. No schema has a domain column. A `missing` value is never NaN, which
/// would make the schema unequal to itself.
pub fn schema(rng: &mut TestRng, options: &SchemaOptions) -> TableSchema {
    let most_keys = options.max_key_columns.min(options.max_columns);
    assert!(most_keys > 0, "a table needs a key column");
    let mixed = most_keys >= 2 && rng.chance(0.5);
    let keys = if mixed {
        2 + rng.index(most_keys - 1)
    } else {
        1 + rng.index(most_keys)
    };
    let count = keys + rng.index(options.max_columns - keys + 1);

    // Which columns form the key, in key order: the start of a shuffle.
    let mut positions: Vec<usize> = (0..count).collect();
    for i in 0..keys {
        let other = i + rng.index(count - i);
        positions.swap(i, other);
    }
    positions.truncate(keys);

    let mut columns = Vec::with_capacity(count);
    let mut id = 0;
    for position in 0..count {
        // Ids have gaps, as after dropped columns.
        id += 1 + if rng.chance(0.2) { rng.below(5) } else { 0 };
        let is_key = positions.contains(&position);
        let ty = loop {
            let ty = any_type(rng);
            if !is_key || ty.can_be_key() {
                break ty;
            }
        };
        let nullable = !is_key && rng.chance(0.7);
        let missing = (!is_key && rng.chance(0.2)).then(|| missing_value(rng, ty, nullable));
        columns.push(ColumnDef {
            id: ColumnId(id as u32),
            ty,
            nullable,
            missing,
        });
    }
    let key = positions.iter().map(|&p| columns[p].id).collect();
    let key_desc = if mixed {
        loop {
            let desc: Vec<bool> = (0..keys).map(|_| rng.chance(0.5)).collect();
            if desc.contains(&true) && desc.contains(&false) {
                break desc;
            }
        }
    } else {
        match rng.below(3) {
            0 => Vec::new(),
            1 => vec![false; keys],
            _ => vec![true; keys],
        }
    };
    TableSchema {
        table: TableId(1_000 + rng.below(1_000) as u32),
        version: 1 + rng.below(3) as u32,
        columns,
        key,
        key_desc,
        domain_column: None,
        block_bytes: *rng.pick(&[
            DEFAULT_BLOCK_BYTES,
            DEFAULT_BLOCK_BYTES,
            MIN_BLOCK_BYTES,
            16_384,
            MAX_BLOCK_BYTES,
        ]),
    }
}

/// A batch of `rows` rows (at most [`BATCH_ROWS`]) for a schema, neither sorted by key nor free
/// of duplicates.
///
/// Each column is constant, sorted, of few distinct values, of runs or random, with 0%, 10% or
/// 100% nulls where it allows them. Rarely one value outside the key is 1 MB.
pub fn batch(rng: &mut TestRng, schema: &TableSchema, rows: usize) -> Batch {
    assert!(
        rows <= BATCH_ROWS,
        "a batch holds at most {BATCH_ROWS} rows"
    );
    let is_key = |column: &ColumnDef| schema.key.contains(&column.id);
    let can_be_huge: Vec<usize> = (0..schema.columns.len())
        .filter(|&i| {
            let column = &schema.columns[i];
            let ty = column.ty;
            matches!(ty, ColumnType::Text | ColumnType::Bytes | ColumnType::Json) && !is_key(column)
        })
        .collect();
    let huge =
        (!can_be_huge.is_empty() && rng.chance(HUGE_CHANCE)).then(|| *rng.pick(&can_be_huge));
    let columns = schema
        .columns
        .iter()
        .enumerate()
        .map(|(i, def)| column(rng, def, is_key(def), huge == Some(i), rows))
        .collect();
    Batch {
        rows,
        columns,
        selection: None,
    }
}

fn column(
    rng: &mut TestRng,
    def: &ColumnDef,
    is_key: bool,
    huge: bool,
    rows: usize,
) -> ColumnVector {
    // Key values stay short, so that a whole key stays far below `MAX_KEY_BYTES`.
    let draw = |rng: &mut TestRng| any_value(rng, def.ty, !is_key);
    let mut values: Vec<Value> = match rng.below(5) {
        // Constant.
        0 => vec![draw(rng); rows],
        // Sorted.
        1 => {
            let mut values: Vec<Value> = (0..rows).map(|_| draw(rng)).collect();
            values.sort_by(order);
            values
        }
        // Few distinct.
        2 => {
            let few: Vec<Value> = (0..2 + rng.index(7)).map(|_| draw(rng)).collect();
            (0..rows).map(|_| rng.pick(&few).clone()).collect()
        }
        // Runs.
        3 => {
            let mut values = Vec::with_capacity(rows);
            while values.len() < rows {
                let run = (1 + rng.index(64)).min(rows - values.len());
                let value = draw(rng);
                values.resize(values.len() + run, value);
            }
            values
        }
        // Random.
        _ => (0..rows).map(|_| draw(rng)).collect(),
    };
    let nulls = if def.nullable {
        *rng.pick(&[0.0, 0.1, 1.0])
    } else {
        0.0
    };
    for value in &mut values {
        if rng.chance(nulls) {
            *value = Value::Null;
        }
    }
    if huge {
        let present: Vec<usize> = (0..rows).filter(|&i| values[i] != Value::Null).collect();
        if !present.is_empty() {
            values[*rng.pick(&present)] = huge_value(rng, def.ty);
        }
    }
    let mut column = ColumnVector::new(def.ty);
    for value in &values {
        column
            .push(value)
            .expect("a generated value fits its column");
    }
    column
}

fn huge_value(rng: &mut TestRng, ty: ColumnType) -> Value {
    let mut bytes = rng.bytes(HUGE_BYTES);
    if ty == ColumnType::Bytes {
        return Value::Bytes(bytes.into());
    }
    // Letters, so that text and JSON stay valid.
    for byte in &mut bytes {
        *byte = b'a' + *byte % 26;
    }
    let text: String = bytes.into_iter().map(char::from).collect();
    if ty == ColumnType::Json {
        Value::Json(format!("\"{text}\"").into())
    } else {
        Value::Text(text.into())
    }
}

fn any_type(rng: &mut TestRng) -> ColumnType {
    // Mostly small vectors, sometimes a size that embeddings have.
    let dims = |rng: &mut TestRng| {
        if rng.chance(0.05) {
            384
        } else {
            1 + rng.below(16) as u16
        }
    };
    match rng.below(20) {
        0 => ColumnType::Bool,
        1 => ColumnType::I16,
        2 => ColumnType::I32,
        3 => ColumnType::I64,
        4 => ColumnType::F32,
        5 => ColumnType::F64,
        6 => {
            let precision = 1 + rng.below(u64::from(MAX_DECIMAL_PRECISION)) as u8;
            let scale = rng.below(u64::from(precision) + 1) as u8;
            ColumnType::Decimal { precision, scale }
        }
        7 => ColumnType::Numeric,
        8 => ColumnType::Date,
        9 => ColumnType::Time,
        10 => ColumnType::Timestamp,
        11 => ColumnType::TimestampTz,
        12 => ColumnType::Interval,
        13 => ColumnType::Uuid,
        14 => ColumnType::Text,
        15 => ColumnType::Bytes,
        16 => ColumnType::Json,
        17 => ColumnType::Vector { dims: dims(rng) },
        18 => ColumnType::HalfVector { dims: dims(rng) },
        _ => ColumnType::BitVector {
            bits: 1 + rng.below(128) as u32,
        },
    }
}

fn missing_value(rng: &mut TestRng, ty: ColumnType, nullable: bool) -> Value {
    if nullable && rng.chance(0.2) {
        return Value::Null;
    }
    match any_value(rng, ty, false) {
        Value::F32(v) if v.is_nan() => Value::F32(0.0),
        Value::F64(v) if v.is_nan() => Value::F64(0.0),
        Value::Vector(v) => Value::Vector(
            v.iter()
                .map(|&x| if x.is_nan() { 0.0 } else { x })
                .collect(),
        ),
        value => value,
    }
}

/// A present value. `long` allows text, bytes and numbers of a few hundred bytes.
fn any_value(rng: &mut TestRng, ty: ColumnType, long: bool) -> Value {
    match ty {
        ColumnType::Bool => Value::Bool(rng.chance(0.5)),
        ColumnType::I16 => Value::I16(integer(rng, 16) as i16),
        ColumnType::I32 => Value::I32(integer(rng, 32) as i32),
        ColumnType::I64 => Value::I64(integer(rng, 64)),
        ColumnType::F32 => Value::F32(float32(rng)),
        ColumnType::F64 => Value::F64(float64(rng)),
        ColumnType::Decimal { precision, .. } => Value::Decimal(decimal(rng, precision)),
        ColumnType::Numeric => Value::Numeric(numeric(rng, long)),
        // The ends of the integers are minus and plus infinity.
        ColumnType::Date => Value::Date(match rng.below(8) {
            0 => *rng.pick(&[i32::MIN, -1, 0, 1, i32::MAX]),
            _ => rng.below(200_001) as i32 - 100_000,
        }),
        ColumnType::Time => Value::Time(match rng.below(8) {
            0 => *rng.pick(&[0, DAY_MICROS - 1, DAY_MICROS]),
            _ => rng.below(DAY_MICROS as u64) as i64,
        }),
        ColumnType::Timestamp => Value::Timestamp(timestamp(rng)),
        ColumnType::TimestampTz => Value::TimestampTz(timestamp(rng)),
        ColumnType::Interval => interval(rng),
        ColumnType::Uuid => {
            let mut id = [0; 16];
            match rng.below(8) {
                0 => id = [*rng.pick(&[0, 0xFF]); 16],
                _ => id.copy_from_slice(&rng.bytes(16)),
            }
            Value::Uuid(id)
        }
        ColumnType::Text => Value::Text(text(rng, long).into()),
        ColumnType::Bytes => Value::Bytes(bytes(rng, long).into()),
        ColumnType::Json => Value::Json(json(rng, long).into()),
        ColumnType::Vector { dims } => Value::Vector(
            (0..dims)
                .map(|_| {
                    if rng.chance(1.0 / 16.0) {
                        f32::from_bits(*rng.pick(&F32_EDGES))
                    } else {
                        (rng.below(2_001) as f32 - 1_000.0) / 1_000.0
                    }
                })
                .collect(),
        ),
        ColumnType::HalfVector { dims } => Value::HalfVector(
            (0..dims)
                .map(|_| {
                    if rng.chance(1.0 / 16.0) {
                        *rng.pick(&HALF_EDGES)
                    } else {
                        rng.next_u64() as u16
                    }
                })
                .collect(),
        ),
        ColumnType::BitVector { bits } => {
            let len = bits.div_ceil(8) as usize;
            let mut bytes = match rng.below(8) {
                0 => vec![*rng.pick(&[0, 0xFF]); len],
                _ => rng.bytes(len),
            };
            clear_padding(&mut bytes, bits);
            Value::BitVector(bytes.into())
        }
    }
}

/// An edge, a small number or any number of `bits` bits.
fn integer(rng: &mut TestRng, bits: u32) -> i64 {
    let max = i64::MAX >> (64 - bits);
    match rng.below(8) {
        0 => *rng.pick(&[-max - 1, -1, 0, 1, max]),
        1..=4 => rng.below(201) as i64 - 100,
        _ => (rng.next_u64() as i64) >> (64 - bits),
    }
}

/// An edge, a whole number, a number with two decimals or any bits.
fn float64(rng: &mut TestRng) -> f64 {
    match rng.below(8) {
        0 => f64::from_bits(*rng.pick(&F64_EDGES)),
        1 | 2 => integer(rng, 16) as f64,
        3..=5 => integer(rng, 32) as f64 / 100.0,
        _ => f64::from_bits(rng.next_u64()),
    }
}

fn float32(rng: &mut TestRng) -> f32 {
    match rng.below(8) {
        0 => f32::from_bits(*rng.pick(&F32_EDGES)),
        1 | 2 => integer(rng, 16) as f32,
        3..=5 => integer(rng, 16) as f32 / 100.0,
        _ => f32::from_bits(rng.next_u64() as u32),
    }
}

fn decimal(rng: &mut TestRng, precision: u8) -> i128 {
    let limit = 10i128.pow(u32::from(precision)) - 1;
    match rng.below(8) {
        0 => *rng.pick(&[-limit, -1, 0, 1, limit]),
        1..=4 => (i128::from(rng.below(2_001)) - 1_000).clamp(-limit, limit),
        _ => {
            let wide = (u128::from(rng.next_u64()) << 64) | u128::from(rng.next_u64());
            // 0 to 2 * limit, moved down by limit. The wrap undoes itself in `i128`.
            let offset = wide % (2 * limit.unsigned_abs() + 1);
            offset.wrapping_sub(limit.unsigned_abs()) as i128
        }
    }
}

/// Mostly within three centuries of 2000. The ends of the integers are the infinities.
fn timestamp(rng: &mut TestRng) -> i64 {
    match rng.below(8) {
        0 => *rng.pick(&[i64::MIN, -1, 0, 1, i64::MAX]),
        _ => rng.below(20_000_000_000_000_000) as i64 - 10_000_000_000_000_000,
    }
}

fn interval(rng: &mut TestRng) -> Value {
    if rng.chance(1.0 / 8.0) {
        return Value::Interval {
            months: *rng.pick(&[i32::MIN, 0, i32::MAX]),
            days: *rng.pick(&[i32::MIN, 0, i32::MAX]),
            micros: *rng.pick(&[i64::MIN, 0, i64::MAX]),
        };
    }
    Value::Interval {
        months: rng.below(49) as i32 - 24,
        days: rng.below(121) as i32 - 60,
        micros: rng.below(2 * DAY_MICROS as u64) as i64 - DAY_MICROS,
    }
}

/// The number of characters or bytes of a random value.
fn length(rng: &mut TestRng, long: bool) -> usize {
    if long && rng.chance(1.0 / 16.0) {
        rng.index(301)
    } else {
        rng.index(9)
    }
}

fn text(rng: &mut TestRng, long: bool) -> String {
    if rng.chance(1.0 / 6.0) {
        return (*rng.pick(&TEXT_EDGES)).to_owned();
    }
    (0..length(rng, long)).map(|_| *rng.pick(&CHARS)).collect()
}

fn bytes(rng: &mut TestRng, long: bool) -> Vec<u8> {
    if rng.chance(1.0 / 6.0) {
        return rng.pick(&BYTES_EDGES).to_vec();
    }
    let len = length(rng, long);
    let mut bytes = rng.bytes(len);
    for byte in &mut bytes {
        if rng.chance(0.25) {
            *byte = *rng.pick(&[0, 0xFF]);
        }
    }
    bytes
}

fn json(rng: &mut TestRng, long: bool) -> String {
    match rng.below(5) {
        0 => (*rng.pick(&JSON_EDGES)).to_owned(),
        1 => integer(rng, 64).to_string(),
        2 => json_string(&text(rng, long)),
        3 => format!("[{},{}]", integer(rng, 16), json_string(&text(rng, false))),
        _ => format!(
            "{{{}:{}}}",
            json_string(&text(rng, false)),
            integer(rng, 32)
        ),
    }
}

fn json_string(text: &str) -> String {
    let mut json = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => json.extend(['\\', c]),
            c if c < ' ' => json.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => json.push(c),
        }
    }
    json.push('"');
    json
}

/// Zeroes the bits of the last byte that no element uses, the low ones: PostgreSQL's bit strings
/// start at the top of each byte.
fn clear_padding(bytes: &mut [u8], bits: u32) {
    let used = bits % 8;
    if used != 0
        && let Some(last) = bytes.last_mut()
    {
        *last &= 0xFF << (8 - used);
    }
}

// The bytes of `Value::Numeric`, laid out as the M01-S3 prompt fixes them: a class byte; for a
// negative or positive number the weight plus 32,768, each base-10,000 digit plus 1 and two zero
// bytes, all inverted when negative; then the display scale. All big-endian.
const MINUS_INFINITY: u8 = 0x10;
const NEGATIVE: u8 = 0x20;
const ZERO: u8 = 0x30;
const POSITIVE: u8 = 0x40;
const PLUS_INFINITY: u8 = 0x50;
const NAN: u8 = 0x60;

/// `digits` is empty but for a negative or positive number, whose first and last are not zero.
fn numeric_bytes(class: u8, weight: i16, digits: &[u16], scale: u16) -> Box<[u8]> {
    let mut bytes = vec![class];
    if class == NEGATIVE || class == POSITIVE {
        let invert = if class == NEGATIVE { 0xFF } else { 0 };
        let weight = (i32::from(weight) + 32_768) as u16;
        let digits = digits.iter().map(|digit| digit + 1);
        let words = [weight].into_iter().chain(digits).chain([0]);
        bytes.extend(words.flat_map(u16::to_be_bytes).map(|b| b ^ invert));
    }
    bytes.extend(scale.to_be_bytes());
    bytes.into()
}

/// The decimal places that the digits of a number need after the point.
fn places(weight: i16, digits: &[u16]) -> u16 {
    let after = digits.len() as i32 - 1 - i32::from(weight);
    let Some(&last) = digits.last().filter(|_| after > 0) else {
        return 0;
    };
    let zeros = [10, 100, 1_000].iter().filter(|&&p| last % p == 0).count();
    (after * 4 - zeros as i32) as u16
}

fn numeric(rng: &mut TestRng, long: bool) -> Box<[u8]> {
    if rng.chance(1.0 / 8.0) {
        let class = *rng.pick(&[MINUS_INFINITY, ZERO, PLUS_INFINITY, NAN]);
        let scale = if class == ZERO { rng.below(5) } else { 0 };
        return numeric_bytes(class, 0, &[], scale as u16);
    }
    let class = *rng.pick(&[NEGATIVE, POSITIVE]);
    let most = if long && rng.chance(1.0 / 32.0) {
        64
    } else {
        6
    };
    let count = 1 + rng.index(most);
    let mut digits: Vec<u16> = (0..count)
        .map(|_| {
            if rng.chance(1.0 / 8.0) {
                *rng.pick(&[0, 1, 9_999])
            } else {
                rng.below(10_000) as u16
            }
        })
        .collect();
    digits[0] = digits[0].max(1);
    digits[count - 1] = digits[count - 1].max(1);
    let weight = if rng.chance(1.0 / 16.0) {
        rng.below(2_001) as i16 - 1_000
    } else {
        rng.below(8) as i16 - 4
    };
    let scale = places(weight, &digits) + rng.below(3) as u16;
    numeric_bytes(class, weight, &digits, scale)
}

/// The order of two values of one column, as a sorted column has them: NaN is the largest float
/// and -0 equals 0, as in PostgreSQL.
fn order(a: &Value, b: &Value) -> Ordering {
    let float = |a: f64, b: f64| a.partial_cmp(&b).unwrap_or(a.is_nan().cmp(&b.is_nan()));
    let span = |months: i32, days: i32, micros: i64| {
        let days = i128::from(months) * 30 + i128::from(days);
        days * i128::from(DAY_MICROS) + i128::from(micros)
    };
    match (a, b) {
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        (Value::I16(a), Value::I16(b)) => a.cmp(b),
        (Value::I32(a), Value::I32(b)) | (Value::Date(a), Value::Date(b)) => a.cmp(b),
        (Value::I64(a), Value::I64(b))
        | (Value::Time(a), Value::Time(b))
        | (Value::Timestamp(a), Value::Timestamp(b))
        | (Value::TimestampTz(a), Value::TimestampTz(b)) => a.cmp(b),
        (Value::F32(a), Value::F32(b)) => float(f64::from(*a), f64::from(*b)),
        (Value::F64(a), Value::F64(b)) => float(*a, *b),
        (Value::Decimal(a), Value::Decimal(b)) => a.cmp(b),
        // All but the display scale sorts like the number.
        (Value::Numeric(a), Value::Numeric(b)) => a[..a.len() - 2].cmp(&b[..b.len() - 2]),
        (
            &Value::Interval {
                months,
                days,
                micros,
            },
            &Value::Interval {
                months: other_months,
                days: other_days,
                micros: other_micros,
            },
        ) => span(months, days, micros).cmp(&span(other_months, other_days, other_micros)),
        (Value::Uuid(a), Value::Uuid(b)) => a.cmp(b),
        (Value::Text(a), Value::Text(b)) | (Value::Json(a), Value::Json(b)) => a.cmp(b),
        (Value::Bytes(a), Value::Bytes(b)) | (Value::BitVector(a), Value::BitVector(b)) => a.cmp(b),
        (Value::Vector(a), Value::Vector(b)) => a
            .iter()
            .zip(b)
            .map(|(a, b)| float(f64::from(*a), f64::from(*b)))
            .find(|order| order.is_ne())
            .unwrap_or(Ordering::Equal),
        (Value::HalfVector(a), Value::HalfVector(b)) => a.cmp(b),
        // Values of one column have one type.
        _ => Ordering::Equal,
    }
}

/// Every column type: any precision and scale, small vectors.
pub fn column_type() -> BoxedStrategy<ColumnType> {
    prop_oneof![
        Just(ColumnType::Bool),
        Just(ColumnType::I16),
        Just(ColumnType::I32),
        Just(ColumnType::I64),
        Just(ColumnType::F32),
        Just(ColumnType::F64),
        (1..=MAX_DECIMAL_PRECISION)
            .prop_flat_map(|precision| (Just(precision), 0..=precision))
            .prop_map(|(precision, scale)| ColumnType::Decimal { precision, scale }),
        Just(ColumnType::Numeric),
        Just(ColumnType::Date),
        Just(ColumnType::Time),
        Just(ColumnType::Timestamp),
        Just(ColumnType::TimestampTz),
        Just(ColumnType::Interval),
        Just(ColumnType::Uuid),
        Just(ColumnType::Text),
        Just(ColumnType::Bytes),
        Just(ColumnType::Json),
        (1u16..=16).prop_map(|dims| ColumnType::Vector { dims }),
        (1u16..=16).prop_map(|dims| ColumnType::HalfVector { dims }),
        (1u32..=128).prop_map(|bits| ColumnType::BitVector { bits }),
    ]
    .boxed()
}

/// A present value of a type. Whether a column may be null is its own business.
pub fn value(ty: ColumnType) -> BoxedStrategy<Value> {
    let chars = || vec(any::<char>(), 0..16).prop_map(|c| c.into_iter().collect::<String>());
    let text = prop_oneof![select(&TEXT_EDGES[..]).prop_map(String::from), chars()];
    let timestamp = prop_oneof![
        select(&[i64::MIN, -1, 0, 1, i64::MAX][..]),
        -10_000_000_000_000_000..10_000_000_000_000_000i64,
    ];
    let float32 = || prop_oneof![select(&F32_EDGES[..]), any::<u32>()].prop_map(f32::from_bits);
    match ty {
        ColumnType::Bool => any::<bool>().prop_map(Value::Bool).boxed(),
        ColumnType::I16 => prop_oneof![select(&[i16::MIN, -1, 0, 1, i16::MAX][..]), any::<i16>()]
            .prop_map(Value::I16)
            .boxed(),
        ColumnType::I32 => prop_oneof![select(&[i32::MIN, -1, 0, 1, i32::MAX][..]), any::<i32>()]
            .prop_map(Value::I32)
            .boxed(),
        ColumnType::I64 => prop_oneof![select(&[i64::MIN, -1, 0, 1, i64::MAX][..]), any::<i64>()]
            .prop_map(Value::I64)
            .boxed(),
        ColumnType::F32 => float32().prop_map(Value::F32).boxed(),
        ColumnType::F64 => prop_oneof![select(&F64_EDGES[..]), any::<u64>()]
            .prop_map(|bits| Value::F64(f64::from_bits(bits)))
            .boxed(),
        ColumnType::Decimal { precision, .. } => {
            let limit = 10i128.pow(u32::from(precision)) - 1;
            prop_oneof![Just(-limit), Just(0), Just(limit), -limit..=limit]
                .prop_map(Value::Decimal)
                .boxed()
        }
        ColumnType::Numeric => numeric_value(),
        ColumnType::Date => prop_oneof![
            select(&[i32::MIN, -1, 0, 1, i32::MAX][..]),
            -100_000..100_000i32
        ]
        .prop_map(Value::Date)
        .boxed(),
        ColumnType::Time => (0..=DAY_MICROS).prop_map(Value::Time).boxed(),
        ColumnType::Timestamp => timestamp.prop_map(Value::Timestamp).boxed(),
        ColumnType::TimestampTz => timestamp.prop_map(Value::TimestampTz).boxed(),
        ColumnType::Interval => (
            prop_oneof![-24..=24, any::<i32>()],
            prop_oneof![-60..=60, any::<i32>()],
            any::<i64>(),
        )
            .prop_map(|(months, days, micros)| Value::Interval {
                months,
                days,
                micros,
            })
            .boxed(),
        ColumnType::Uuid => any::<[u8; 16]>().prop_map(Value::Uuid).boxed(),
        ColumnType::Text => text.prop_map(|t| Value::Text(t.into())).boxed(),
        ColumnType::Bytes => prop_oneof![
            select(&BYTES_EDGES[..]).prop_map(<[u8]>::to_vec),
            vec(prop_oneof![Just(0), Just(0xFF), any::<u8>()], 0..32),
        ]
        .prop_map(|b| Value::Bytes(b.into()))
        .boxed(),
        ColumnType::Json => prop_oneof![
            select(&JSON_EDGES[..]).prop_map(String::from),
            text.prop_map(|t| json_string(&t)),
            any::<i64>().prop_map(|n| n.to_string()),
        ]
        .prop_map(|j| Value::Json(j.into()))
        .boxed(),
        ColumnType::Vector { dims } => vec(float32(), usize::from(dims))
            .prop_map(|v| Value::Vector(v.into()))
            .boxed(),
        ColumnType::HalfVector { dims } => vec(
            prop_oneof![select(&HALF_EDGES[..]), any::<u16>()],
            usize::from(dims),
        )
        .prop_map(|v| Value::HalfVector(v.into()))
        .boxed(),
        ColumnType::BitVector { bits } => vec(any::<u8>(), bits.div_ceil(8) as usize)
            .prop_map(move |mut bytes| {
                clear_padding(&mut bytes, bits);
                Value::BitVector(bytes.into())
            })
            .boxed(),
    }
}

fn numeric_value() -> BoxedStrategy<Value> {
    let number = (
        any::<bool>(),
        prop_oneof![-4..=4i16, -1_000..=1_000i16],
        vec(0..10_000u16, 1..8),
        0..3u16,
    )
        .prop_map(|(negative, weight, mut digits, extra)| {
            // The first and last digits are never zero.
            let last = digits.len() - 1;
            digits[0] = digits[0].max(1);
            digits[last] = digits[last].max(1);
            let class = if negative { NEGATIVE } else { POSITIVE };
            numeric_bytes(class, weight, &digits, places(weight, &digits) + extra)
        });
    let special = select(&[MINUS_INFINITY, PLUS_INFINITY, NAN][..])
        .prop_map(|class| numeric_bytes(class, 0, &[], 0));
    let zero = (0..=16_383u16).prop_map(|scale| numeric_bytes(ZERO, 0, &[], scale));
    prop_oneof![8 => number, 1 => special, 1 => zero]
        .prop_map(Value::Numeric)
        .boxed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_bytes_match_the_layout_worked_by_hand() {
        let bytes = |class, weight, digits: &[u16], scale| {
            numeric_bytes(class, weight, digits, scale).into_vec()
        };
        assert_eq!(bytes(ZERO, 0, &[], 0), [0x30, 0, 0]);
        assert_eq!(bytes(NAN, 0, &[], 0), [0x60, 0, 0]);
        assert_eq!(bytes(MINUS_INFINITY, 0, &[], 0), [0x10, 0, 0]);
        assert_eq!(bytes(PLUS_INFINITY, 0, &[], 0), [0x50, 0, 0]);
        // 1.5 is the digits 1 and 5,000 at weight 0.
        assert_eq!(
            bytes(POSITIVE, 0, &[1, 5_000], 1),
            [
                0x40, 0x80, 0x00, 0x00, 0x02, 0x13, 0x89, 0x00, 0x00, 0x00, 0x01
            ]
        );
        assert_eq!(
            bytes(NEGATIVE, 0, &[1, 5_000], 1),
            [
                0x20, 0x7F, 0xFF, 0xFF, 0xFD, 0xEC, 0x76, 0xFF, 0xFF, 0x00, 0x01
            ]
        );
    }

    #[test]
    fn places_count_the_decimals_after_the_point() {
        assert_eq!(places(0, &[1]), 0);
        assert_eq!(places(3, &[1, 5_000]), 0);
        assert_eq!(places(0, &[1, 5_000]), 1);
        assert_eq!(places(0, &[1, 5]), 4);
        assert_eq!(places(-1, &[1_200]), 2);
        assert_eq!(places(-2, &[9_999]), 8);
    }

    #[test]
    fn padding_bits_are_the_low_ones() {
        let cleared = |bits| {
            let mut bytes = [0xFF, 0xFF];
            clear_padding(&mut bytes, bits);
            bytes
        };
        assert_eq!(cleared(9), [0xFF, 0x80]);
        assert_eq!(cleared(15), [0xFF, 0xFE]);
        assert_eq!(cleared(16), [0xFF, 0xFF]);
    }
}
