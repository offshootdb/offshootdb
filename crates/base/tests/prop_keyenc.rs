//! Byte order equals value order (contracts B1). The order of values is written here, apart from
//! the encoder: PostgreSQL's, with nulls last, NaN above infinity, -0 equal to 0, a month as 30
//! days and numbers compared as strings of digits.
//!
//! `TEST_SEED=<n>` picks the random cases, 1 unless set. A failure prints the command that
//! replays it.

use base::keyenc::{decode_key, encode_key, shortest_separator};
use base::numeric::{self, NumericParts, NumericSign};
use base::{ColumnType, Value};
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;
use proptest::test_runner::{RngSeed, TestCaseError, TestRunner};
use std::cmp::Ordering;

const KEY_TYPES: [ColumnType; 16] = [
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
];

/// Runs `test` on `cases` random inputs.
fn check<S: Strategy>(
    name: &str,
    cases: u32,
    strategy: S,
    test: impl Fn(S::Value) -> Result<(), TestCaseError>,
) {
    let seed = std::env::var("TEST_SEED").map_or(1, |seed| {
        seed.parse()
            .unwrap_or_else(|_| panic!("TEST_SEED must be a number"))
    });
    let config = ProptestConfig {
        cases,
        rng_seed: RngSeed::Fixed(seed),
        // The seed replays a failure, so nothing is written beside the tests.
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    if let Err(error) = TestRunner::new(config).run(&strategy, test) {
        panic!(
            "{error}\nreplay with: TEST_SEED={seed} cargo test -p base --all-features \
             --test prop_keyenc {name}"
        );
    }
}

/// A value as the test knows it. A number stays in parts, so that the order of the test never
/// goes through the bytes it checks.
#[derive(Clone, Debug)]
enum Cell {
    Plain(Value),
    Number(NumericParts),
}

const NULL: Cell = Cell::Plain(Value::Null);

impl Cell {
    fn value(&self) -> Value {
        match self {
            Cell::Plain(value) => value.clone(),
            Cell::Number(parts) => Value::Numeric(numeric::encode(parts).unwrap().into()),
        }
    }

    fn read(value: Value) -> Cell {
        match value {
            Value::Numeric(bytes) => Cell::Number(numeric::decode(&bytes).unwrap()),
            other => Cell::Plain(other),
        }
    }
}

/// The ascending order of two values of one column.
fn compare(a: &Cell, b: &Cell) -> Ordering {
    match (a, b) {
        (Cell::Plain(Value::Null), Cell::Plain(Value::Null)) => Ordering::Equal,
        (Cell::Plain(Value::Null), _) => Ordering::Greater,
        (_, Cell::Plain(Value::Null)) => Ordering::Less,
        (Cell::Number(a), Cell::Number(b)) => digit_strings(a).cmp_with(&digit_strings(b)),
        (Cell::Plain(a), Cell::Plain(b)) => compare_plain(a, b),
        _ => panic!("two types in one column: {a:?} {b:?}"),
    }
}

fn compare_plain(a: &Value, b: &Value) -> Ordering {
    use Value::{Bool, Bytes, Date, Decimal, F32, F64, I16, I32, I64, Interval, Text, Time};
    use Value::{Timestamp, TimestampTz, Uuid};
    match (a, b) {
        (Bool(a), Bool(b)) => a.cmp(b),
        (I16(a), I16(b)) => a.cmp(b),
        (I32(a), I32(b)) | (Date(a), Date(b)) => a.cmp(b),
        (I64(a), I64(b))
        | (Time(a), Time(b))
        | (Timestamp(a), Timestamp(b))
        | (TimestampTz(a), TimestampTz(b)) => a.cmp(b),
        (Decimal(a), Decimal(b)) => a.cmp(b),
        (F32(a), F32(b)) => compare_floats(f64::from(*a), f64::from(*b)),
        (F64(a), F64(b)) => compare_floats(*a, *b),
        (Uuid(a), Uuid(b)) => a.cmp(b),
        (Text(a), Text(b)) => a.as_bytes().cmp(b.as_bytes()),
        (Bytes(a), Bytes(b)) => a.cmp(b),
        (Interval { .. }, Interval { .. }) => span(a).cmp(&span(b)),
        _ => panic!("two types in one column: {a:?} {b:?}"),
    }
}

fn compare_floats(a: f64, b: f64) -> Ordering {
    match (a.is_nan(), b.is_nan()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => a.partial_cmp(&b).unwrap(),
    }
}

/// An interval in microseconds, a month as 30 days.
fn span(value: &Value) -> i128 {
    let Value::Interval {
        months,
        days,
        micros,
    } = value
    else {
        panic!("not an interval: {value:?}");
    };
    let days = i128::from(*months) * 30 + i128::from(*days);
    days * 24 * 60 * 60 * 1_000_000 + i128::from(*micros)
}

/// A number written out: its place among the kinds of numbers, and for a finite one the decimal
/// digits before and after the point without needless zeros.
struct DigitStrings {
    kind: u8,
    whole: String,
    fraction: String,
}

impl DigitStrings {
    fn cmp_with(&self, other: &DigitStrings) -> Ordering {
        // A longer whole part is larger. Fractions compare from the left.
        let size = (self.whole.len(), &self.whole, &self.fraction).cmp(&(
            other.whole.len(),
            &other.whole,
            &other.fraction,
        ));
        self.kind.cmp(&other.kind).then(match self.kind {
            1 => size.reverse(),
            3 => size,
            _ => Ordering::Equal,
        })
    }
}

fn digit_strings(parts: &NumericParts) -> DigitStrings {
    let mut whole = String::new();
    let mut fraction = String::new();
    let weight = i64::from(parts.weight);
    // Zeros between the point and a first digit far behind it.
    for _ in 0..(-weight - 1).max(0) {
        fraction.push_str("0000");
    }
    let mut power = weight;
    for &digit in &parts.digits {
        let side = if power >= 0 {
            &mut whole
        } else {
            &mut fraction
        };
        side.push_str(&format!("{digit:04}"));
        power -= 1;
    }
    // Zeros the digits leave out before the point.
    while power >= 0 {
        whole.push_str("0000");
        power -= 1;
    }
    let whole = whole.trim_start_matches('0').to_owned();
    fraction.truncate(fraction.trim_end_matches('0').len());
    let zero = whole.is_empty() && fraction.is_empty();
    let kind = match parts.sign {
        NumericSign::MinusInfinity => 0,
        NumericSign::Negative if !zero => 1,
        NumericSign::Positive if !zero => 3,
        NumericSign::Negative | NumericSign::Positive => 2,
        NumericSign::PlusInfinity => 4,
        NumericSign::NaN => 5,
    };
    DigitStrings {
        kind,
        whole,
        fraction,
    }
}

// What the random values are made of: every value of a type, its edges, and small values that
// meet each other often.

fn signed64() -> impl Strategy<Value = i64> {
    prop_oneof![
        any::<i64>(),
        select(vec![
            i64::MIN,
            i64::MIN + 1,
            -1,
            0,
            1,
            i64::MAX - 1,
            i64::MAX
        ]),
        -300i64..300,
    ]
}

fn signed32() -> impl Strategy<Value = i32> {
    prop_oneof![
        any::<i32>(),
        select(vec![
            i32::MIN,
            i32::MIN + 1,
            -1,
            0,
            1,
            i32::MAX - 1,
            i32::MAX
        ]),
        -300i32..300,
    ]
}

fn floats64() -> impl Strategy<Value = f64> {
    prop_oneof![
        any::<u64>().prop_map(f64::from_bits),
        select(vec![
            0.0,
            -0.0,
            1.0,
            -1.0,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
            -f64::NAN,
            f64::MAX,
            f64::MIN,
            f64::MIN_POSITIVE,
            5e-324,
            -5e-324,
        ]),
        (-20i32..20).prop_map(|n| f64::from(n) / 4.0),
    ]
}

fn floats32() -> impl Strategy<Value = f32> {
    prop_oneof![
        any::<u32>().prop_map(f32::from_bits),
        select(vec![
            0.0,
            -0.0,
            1.0,
            -1.0,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NAN,
            -f32::NAN,
            f32::MAX,
            f32::MIN,
            f32::MIN_POSITIVE,
            1e-45,
            -1e-45,
        ]),
        (-20i16..20).prop_map(|n| f32::from(n) / 4.0),
    ]
}

fn texts() -> impl Strategy<Value = String> {
    let few = select(vec!['\0', '\u{1}', 'a', 'b', 'é', '\u{ff}', '\u{10ffff}']);
    prop_oneof![
        vec(few, 0..6).prop_map(|chars| chars.into_iter().collect()),
        vec(any::<char>(), 0..6).prop_map(|chars| chars.into_iter().collect()),
    ]
}

fn byte_strings() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        vec(select(vec![0u8, 1, 2, b'a', 0xFE, 0xFF]), 0..6),
        vec(any::<u8>(), 0..24),
    ]
}

fn intervals() -> impl Strategy<Value = Value> {
    const DAY: i64 = 86_400_000_000;
    let near = (
        -2i32..3,
        -61i32..62,
        select(vec![-30 * DAY, -DAY, -1, 0, 1, DAY, 30 * DAY]),
    );
    prop_oneof![near, (signed32(), signed32(), signed64())].prop_map(|(months, days, micros)| {
        Value::Interval {
            months,
            days,
            micros,
        }
    })
}

fn numbers() -> impl Strategy<Value = NumericParts> {
    let sign = prop_oneof![
        4 => Just(NumericSign::Positive),
        4 => Just(NumericSign::Negative),
        1 => Just(NumericSign::NaN),
        1 => Just(NumericSign::PlusInfinity),
        1 => Just(NumericSign::MinusInfinity),
    ];
    let weight = prop_oneof![
        6 => -3i16..4,
        2 => select(vec![i16::MIN, i16::MIN + 1, i16::MAX - 1, i16::MAX]),
        1 => any::<i16>(),
    ];
    let digit = prop_oneof![
        select(vec![0u16, 1, 2, 9, 10, 100, 1_000, 5_000, 9_998, 9_999]),
        0u16..10_000,
    ];
    let dscale = prop_oneof![0u16..8, Just(16_383u16)];
    (sign, weight, dscale, vec(digit, 0..4))
        .prop_map(|(sign, weight, dscale, digits)| NumericParts {
            sign,
            weight,
            dscale,
            digits,
        })
        .prop_filter("the first digit is below the lowest weight", |parts| {
            let zeros = parts.digits.iter().position(|&digit| digit != 0);
            let zeros = zeros.map_or(0, |count| count as i64);
            i64::from(parts.weight) - zeros >= i64::from(i16::MIN)
        })
}

/// A value of one of the key types, never null.
fn present(ty: ColumnType) -> BoxedStrategy<Cell> {
    let plain = match ty {
        ColumnType::Bool => any::<bool>().prop_map(Value::Bool).boxed(),
        ColumnType::I16 => prop_oneof![any::<i16>(), -3i16..4]
            .prop_map(Value::I16)
            .boxed(),
        ColumnType::I32 => signed32().prop_map(Value::I32).boxed(),
        ColumnType::I64 => signed64().prop_map(Value::I64).boxed(),
        ColumnType::F32 => floats32().prop_map(Value::F32).boxed(),
        ColumnType::F64 => floats64().prop_map(Value::F64).boxed(),
        ColumnType::Decimal { .. } => prop_oneof![
            any::<i128>(),
            select(vec![i128::MIN, -1, 0, 1, i128::MAX]),
            -300i128..300,
        ]
        .prop_map(Value::Decimal)
        .boxed(),
        ColumnType::Numeric => return numbers().prop_map(Cell::Number).boxed(),
        ColumnType::Date => signed32().prop_map(Value::Date).boxed(),
        ColumnType::Time => signed64().prop_map(Value::Time).boxed(),
        ColumnType::Timestamp => signed64().prop_map(Value::Timestamp).boxed(),
        ColumnType::TimestampTz => signed64().prop_map(Value::TimestampTz).boxed(),
        ColumnType::Interval => intervals().boxed(),
        ColumnType::Uuid => prop_oneof![
            any::<[u8; 16]>(),
            (0u8..4).prop_map(|last| {
                let mut uuid = [0; 16];
                uuid[15] = last;
                uuid
            }),
        ]
        .prop_map(Value::Uuid)
        .boxed(),
        ColumnType::Text => texts().prop_map(|t| Value::Text(t.into())).boxed(),
        ColumnType::Bytes => byte_strings().prop_map(|b| Value::Bytes(b.into())).boxed(),
        other => panic!("{other:?} is not a key type"),
    };
    plain.prop_map(Cell::Plain).boxed()
}

fn cells(ty: ColumnType) -> BoxedStrategy<Cell> {
    prop_oneof![1 => Just(NULL), 9 => present(ty)].boxed()
}

/// The same value written another way, where there is one.
fn respelled(cell: &Cell) -> Cell {
    match cell {
        Cell::Plain(Value::F32(v)) if *v == 0.0 => Cell::Plain(Value::F32(-v)),
        Cell::Plain(Value::F64(v)) if *v == 0.0 => Cell::Plain(Value::F64(-v)),
        Cell::Plain(Value::F32(v)) if v.is_nan() => {
            Cell::Plain(Value::F32(f32::from_bits(v.to_bits() ^ 0x8000_0001)))
        }
        Cell::Plain(Value::F64(v)) if v.is_nan() => Cell::Plain(Value::F64(f64::from_bits(
            v.to_bits() ^ 0x8000_0000_0000_0001,
        ))),
        &Cell::Plain(Value::Interval {
            months,
            days,
            micros,
        }) => match (months.checked_sub(1), days.checked_add(30)) {
            (Some(months), Some(days)) => Cell::Plain(Value::Interval {
                months,
                days,
                micros,
            }),
            _ => cell.clone(),
        },
        Cell::Number(parts) => {
            let mut parts = parts.clone();
            parts.dscale = if parts.dscale < 16_383 {
                parts.dscale + 1
            } else {
                0
            };
            parts.digits.push(0);
            if let Some(weight) = parts.weight.checked_add(1) {
                parts.weight = weight;
                parts.digits.insert(0, 0);
            }
            Cell::Number(parts)
        }
        other => other.clone(),
    }
}

/// A value next to this one.
fn neighbour(cell: &Cell, up: bool) -> Cell {
    let step = if up { 1 } else { -1 };
    let grow = |mut bytes: Vec<u8>| {
        if up {
            bytes.push(0);
        } else {
            bytes.pop();
        }
        bytes
    };
    let value = match cell {
        Cell::Number(parts) => {
            let mut parts = parts.clone();
            if up {
                parts.digits.push(1);
            } else if let Some(last) = parts.digits.last_mut() {
                *last = last.saturating_sub(1);
            }
            // A new digit must not fall below the lowest weight.
            if parts.weight == i16::MIN && parts.digits.first() == Some(&0) {
                parts.digits[0] = 1;
            }
            return Cell::Number(parts);
        }
        Cell::Plain(value) => value,
    };
    Cell::Plain(match value {
        Value::Null => Value::Null,
        Value::Bool(v) => Value::Bool(!v),
        Value::I16(v) => Value::I16(v.wrapping_add(step)),
        Value::I32(v) => Value::I32(v.wrapping_add(step.into())),
        Value::I64(v) => Value::I64(v.wrapping_add(step.into())),
        Value::F32(v) => Value::F32(f32::from_bits(v.to_bits().wrapping_add_signed(step.into()))),
        Value::F64(v) => Value::F64(f64::from_bits(v.to_bits().wrapping_add_signed(step.into()))),
        Value::Decimal(v) => Value::Decimal(v.wrapping_add(step.into())),
        Value::Date(v) => Value::Date(v.wrapping_add(step.into())),
        Value::Time(v) => Value::Time(v.wrapping_add(step.into())),
        Value::Timestamp(v) => Value::Timestamp(v.wrapping_add(step.into())),
        Value::TimestampTz(v) => Value::TimestampTz(v.wrapping_add(step.into())),
        &Value::Interval {
            months,
            days,
            micros,
        } => Value::Interval {
            months,
            days,
            micros: micros.wrapping_add(step.into()),
        },
        &Value::Uuid(mut v) => {
            v[15] = v[15].wrapping_add(u8::from(up));
            v[0] = v[0].wrapping_sub(u8::from(!up));
            Value::Uuid(v)
        }
        Value::Text(v) => {
            let mut text = v.to_string();
            if up {
                text.push('\0');
            } else {
                text.pop();
            }
            Value::Text(text.into())
        }
        Value::Bytes(v) => Value::Bytes(grow(v.to_vec()).into()),
        other => panic!("{other:?} is not a key value"),
    })
}

/// One key column of two rows.
#[derive(Clone, Debug)]
struct Column {
    ty: ColumnType,
    desc: bool,
    a: Cell,
    b: Cell,
}

/// The second value is the first one, the first written another way, a neighbour or any other.
fn column() -> impl Strategy<Value = Column> {
    (select(KEY_TYPES.to_vec()), any::<bool>()).prop_flat_map(|(ty, desc)| {
        (cells(ty), cells(ty), 0..10u8).prop_map(move |(a, fresh, choice)| {
            let b = match choice {
                0 | 1 => a.clone(),
                2 | 3 => respelled(&a),
                4 => neighbour(&a, true),
                5 => neighbour(&a, false),
                _ => fresh,
            };
            Column { ty, desc, a, b }
        })
    })
}

/// `desc` as callers give it: one flag per column, or nothing when every column ascends.
fn desc_of(flags: impl Iterator<Item = bool>, leave_out: bool) -> Vec<bool> {
    let desc: Vec<bool> = flags.collect();
    if leave_out && !desc.contains(&true) {
        Vec::new()
    } else {
        desc
    }
}

fn key_of(cells: &[Cell], desc: &[bool]) -> Vec<u8> {
    let values: Vec<Value> = cells.iter().map(Cell::value).collect();
    let mut key = Vec::new();
    encode_key(&values, desc, &mut key).unwrap();
    key
}

fn compare_rows(a: &[Cell], b: &[Cell], desc: &[bool]) -> Ordering {
    a.iter()
        .zip(b)
        .enumerate()
        .map(|(column, (a, b))| {
            if desc.get(column) == Some(&true) {
                compare(a, b).reverse()
            } else {
                compare(a, b)
            }
        })
        .find(|order| order.is_ne())
        .unwrap_or(Ordering::Equal)
}

/// The key decodes to an equal row of the same types that has the same key.
fn decodes_to_an_equal_row(
    row: &[Cell],
    types: &[ColumnType],
    desc: &[bool],
) -> Result<(), TestCaseError> {
    let key = key_of(row, desc);
    let decoded = decode_key(&key, types, desc).map_err(|e| TestCaseError::fail(e.to_string()))?;
    prop_assert_eq!(decoded.len(), row.len());
    let decoded: Vec<Cell> = decoded.into_iter().map(Cell::read).collect();
    for (before, after) in row.iter().zip(&decoded) {
        prop_assert_eq!(
            std::mem::discriminant(&before.value()),
            std::mem::discriminant(&after.value())
        );
        prop_assert_eq!(compare(before, after), Ordering::Equal, "{:?}", after);
    }
    prop_assert_eq!(key_of(&decoded, desc), key);
    Ok(())
}

#[test]
fn byte_order_is_value_order() {
    let rows = (vec(column(), 1..=4), any::<bool>());
    check(
        "byte_order_is_value_order",
        30_000,
        rows,
        |(columns, leave_out)| {
            let desc = desc_of(columns.iter().map(|c| c.desc), leave_out);
            let types: Vec<ColumnType> = columns.iter().map(|c| c.ty).collect();
            let a: Vec<Cell> = columns.iter().map(|c| c.a.clone()).collect();
            let b: Vec<Cell> = columns.iter().map(|c| c.b.clone()).collect();
            prop_assert_eq!(
                key_of(&a, &desc).cmp(&key_of(&b, &desc)),
                compare_rows(&a, &b, &desc)
            );
            decodes_to_an_equal_row(&a, &types, &desc)?;
            decodes_to_an_equal_row(&b, &types, &desc)
        },
    );
}

/// Few values of the types whose length varies, so that three rows often share a start and are
/// told apart by a later column.
fn small_cells(ty: ColumnType) -> BoxedStrategy<Cell> {
    let number = |sign, weight, digits: &[u16]| {
        Cell::Number(NumericParts {
            sign,
            weight,
            dscale: 0,
            digits: digits.to_vec(),
        })
    };
    let text = |t: &str| Cell::Plain(Value::Text(t.into()));
    let bytes = |b: &[u8]| Cell::Plain(Value::Bytes(b.into()));
    let small = |v| Cell::Plain(Value::I16(v));
    use NumericSign::{NaN, Negative, PlusInfinity, Positive};
    let values = match ty {
        ColumnType::Text => vec![
            text(""),
            text("\0"),
            text("a"),
            text("a\0"),
            text("a\0\0"),
            text("a\u{1}"),
            text("ab"),
        ],
        ColumnType::Bytes => vec![
            bytes(&[]),
            bytes(&[0]),
            bytes(&[0, 0]),
            bytes(&[0, 1]),
            bytes(&[0, 0xFF]),
            bytes(&[1]),
            bytes(&[0xFF]),
        ],
        ColumnType::Numeric => vec![
            number(Positive, 0, &[]),
            number(Positive, 0, &[1]),
            number(Positive, 0, &[1, 5_000]),
            number(Positive, 0, &[1, 5_000, 1]),
            number(Positive, 1, &[1]),
            number(Negative, 0, &[1]),
            number(Negative, 0, &[1, 5_000]),
            number(Negative, 0, &[1, 5_000, 1]),
            number(NaN, 0, &[]),
            number(PlusInfinity, 0, &[]),
        ],
        ColumnType::I16 => vec![small(i16::MIN), small(-1), small(0), small(1), small(2)],
        other => panic!("{other:?} has no small values"),
    };
    let mut values = values;
    values.push(NULL);
    select(values).boxed()
}

#[test]
fn order_holds_across_column_borders() {
    let types = select(vec![
        ColumnType::Text,
        ColumnType::Bytes,
        ColumnType::Numeric,
        ColumnType::I16,
    ]);
    let rows = vec((types, any::<bool>()), 2..=4).prop_flat_map(|columns| {
        let row: Vec<BoxedStrategy<Cell>> =
            columns.iter().map(|&(ty, _)| small_cells(ty)).collect();
        (Just(columns), [row.clone(), row.clone(), row])
    });
    check(
        "order_holds_across_column_borders",
        20_000,
        rows,
        |(columns, rows)| {
            let desc: Vec<bool> = columns.iter().map(|&(_, desc)| desc).collect();
            let mut rows = rows.to_vec();
            rows.sort_by(|a, b| compare_rows(a, b, &desc));
            let keys: Vec<Vec<u8>> = rows.iter().map(|row| key_of(row, &desc)).collect();
            for (i, j) in [(0, 1), (1, 2), (0, 2)] {
                prop_assert_eq!(
                    keys[i].cmp(&keys[j]),
                    compare_rows(&rows[i], &rows[j], &desc),
                    "rows {} and {} of {:?}",
                    i,
                    j,
                    rows
                );
            }
            Ok(())
        },
    );
}

/// The values of each key type in the order PostgreSQL gives them, written by hand.
fn ascending() -> Vec<Vec<Cell>> {
    use NumericSign::{MinusInfinity, NaN, Negative, PlusInfinity, Positive};
    let number = |sign, weight, digits: &[u16]| {
        Cell::Number(NumericParts {
            sign,
            weight,
            dscale: 0,
            digits: digits.to_vec(),
        })
    };
    let interval = |months, days, micros| Value::Interval {
        months,
        days,
        micros,
    };
    let text = |t: &str| Value::Text(t.into());
    let bytes = |b: &[u8]| Value::Bytes(b.into());
    let uuid = |first, last| {
        let mut uuid = [0; 16];
        (uuid[0], uuid[15]) = (first, last);
        Value::Uuid(uuid)
    };
    let plain: [Vec<Value>; 15] = [
        [false, true].map(Value::Bool).to_vec(),
        [i16::MIN, -256, -1, 0, 1, 256, i16::MAX]
            .map(Value::I16)
            .to_vec(),
        [i32::MIN, -65_536, -1, 0, 1, 65_536, i32::MAX]
            .map(Value::I32)
            .to_vec(),
        [i64::MIN, -(1 << 32), -1, 0, 1, 1 << 32, i64::MAX]
            .map(Value::I64)
            .to_vec(),
        [
            f32::NEG_INFINITY,
            f32::MIN,
            -1.5,
            -1.0,
            -1e-45,
            0.0,
            1e-45,
            1.0,
            f32::MAX,
            f32::INFINITY,
            f32::NAN,
        ]
        .map(Value::F32)
        .to_vec(),
        [
            f64::NEG_INFINITY,
            f64::MIN,
            -1.5,
            -1.0,
            -5e-324,
            0.0,
            5e-324,
            1.0,
            f64::MAX,
            f64::INFINITY,
            f64::NAN,
        ]
        .map(Value::F64)
        .to_vec(),
        [i128::MIN, -(1 << 64), -1, 0, 1, 1 << 64, i128::MAX]
            .map(Value::Decimal)
            .to_vec(),
        [i32::MIN, -1, 0, 1, i32::MAX].map(Value::Date).to_vec(),
        [0, 1, 86_400_000_000].map(Value::Time).to_vec(),
        [i64::MIN, -1, 0, 1, i64::MAX]
            .map(Value::Timestamp)
            .to_vec(),
        [i64::MIN, -1, 0, 1, i64::MAX]
            .map(Value::TimestampTz)
            .to_vec(),
        vec![
            interval(i32::MIN, i32::MIN, i64::MIN),
            interval(-1, 0, 0),
            interval(0, -29, 0),
            interval(0, 0, -1),
            interval(0, 0, 0),
            interval(0, 0, 1),
            interval(0, 29, 86_399_999_999),
            interval(1, 0, 0),
            interval(0, 31, 0),
            interval(i32::MAX, i32::MAX, i64::MAX),
        ],
        vec![uuid(0, 0), uuid(0, 1), uuid(1, 0), uuid(0xFF, 0)],
        [
            "", "\0", "A", "a", "a\0", "a\0\0", "a\u{1}", "aa", "ab", "b", "é",
        ]
        .map(text)
        .to_vec(),
        [
            &[][..],
            &[0],
            &[0, 0],
            &[0, 1],
            &[0, 0xFF],
            &[1],
            &[0xFF],
            &[0xFF, 0],
        ]
        .map(bytes)
        .to_vec(),
    ];
    let numbers = vec![
        number(MinusInfinity, 0, &[]),
        number(Negative, 1, &[1]),
        number(Negative, 0, &[2]),
        number(Negative, 0, &[1, 5_000]),
        number(Negative, 0, &[1]),
        number(Negative, -1, &[1]),
        number(Positive, 0, &[]),
        number(Positive, -1, &[1]),
        number(Positive, 0, &[1]),
        number(Positive, 0, &[1, 5_000]),
        number(Positive, 0, &[2]),
        number(Positive, 1, &[1]),
        number(PlusInfinity, 0, &[]),
        number(NaN, 0, &[]),
    ];
    let mut all: Vec<Vec<Cell>> = plain
        .into_iter()
        .map(|values| values.into_iter().map(Cell::Plain).collect())
        .collect();
    all.push(numbers);
    for values in &mut all {
        values.push(NULL);
    }
    all
}

#[test]
fn each_key_type_sorts_both_ways() {
    let all = ascending();
    assert_eq!(all.len(), KEY_TYPES.len());
    for values in &all {
        for pair in values.windows(2) {
            let (low, high) = (&pair[..1], &pair[1..]);
            assert_eq!(compare(&low[0], &high[0]), Ordering::Less, "{pair:?}");
            assert!(key_of(low, &[]) < key_of(high, &[]), "{pair:?}");
            assert!(key_of(low, &[true]) > key_of(high, &[true]), "{pair:?}");
        }
    }
}

#[test]
fn a_shorter_text_sorts_first_before_any_next_column() {
    let row = |text: &str, number: i32| {
        [
            Cell::Plain(Value::Text(text.into())),
            Cell::Plain(Value::I32(number)),
        ]
    };
    for (first, second) in [("a", "ab"), ("a", "a\0"), ("", "\0"), ("a\0", "a\u{1}")] {
        for next in [false, true] {
            // The next column would put them the other way round.
            let (low, high) = if next { (1, 2) } else { (2, 1) };
            let (low, high) = (row(first, low), row(second, high));
            assert!(key_of(&low, &[false, next]) < key_of(&high, &[false, next]));
            assert!(key_of(&low, &[true, next]) > key_of(&high, &[true, next]));
        }
    }
}

/// A changed key is refused, or is exactly the key of what it decodes to.
fn changed_key_is_refused_or_canonical(
    key: &mut [u8],
    types: &[ColumnType],
    desc: &[bool],
    at: usize,
    byte: u8,
) -> Result<(), TestCaseError> {
    let before = std::mem::replace(&mut key[at], byte);
    match decode_key(key, types, desc) {
        Ok(values) => {
            let mut again = Vec::new();
            let encoded = encode_key(&values, desc, &mut again);
            prop_assert!(encoded.is_ok(), "{:02x?}: {:?}", key, encoded);
            prop_assert_eq!(&again[..], &key[..]);
        }
        Err(error) => prop_assert!(
            matches!(error, base::Error::Corrupt { what: "key", .. }),
            "{:02x?}: {:?}",
            key,
            error
        ),
    }
    key[at] = before;
    Ok(())
}

#[test]
fn a_changed_byte_is_refused_or_canonical() {
    let input = (vec(column(), 1..=4), any::<u8>());
    check(
        "a_changed_byte_is_refused_or_canonical",
        3_000,
        input,
        |(columns, any)| {
            let desc = desc_of(columns.iter().map(|c| c.desc), false);
            let types: Vec<ColumnType> = columns.iter().map(|c| c.ty).collect();
            let row: Vec<Cell> = columns.iter().map(|c| c.a.clone()).collect();
            let mut key = key_of(&row, &desc);
            for at in 0..key.len() {
                let old = key[at];
                let near = [
                    old ^ 1,
                    old ^ 0x80,
                    old.wrapping_add(1),
                    old.wrapping_sub(1),
                ];
                for byte in [0x00, 0x01, 0x02, 0xFD, 0xFE, 0xFF, any]
                    .into_iter()
                    .chain(near)
                {
                    changed_key_is_refused_or_canonical(&mut key, &types, &desc, at, byte)?;
                }
            }
            Ok(())
        },
    );
}

#[test]
fn every_changed_byte_of_each_type_is_refused_or_canonical() {
    let number = Cell::Number(NumericParts {
        sign: NumericSign::Negative,
        weight: 0,
        dscale: 2,
        digits: vec![1, 5_000],
    });
    let plain = [
        Value::Null,
        Value::Bool(true),
        Value::I16(-2),
        Value::I32(3),
        Value::I64(-4),
        Value::F32(-1.5),
        Value::F64(f64::NAN),
        Value::Decimal(150),
        Value::Date(8_766),
        Value::Time(1),
        Value::Timestamp(-1),
        Value::TimestampTz(1),
        Value::Interval {
            months: 1,
            days: -2,
            micros: 3,
        },
        Value::Uuid([7; 16]),
        Value::Text("a\0é".into()),
        Value::Bytes([0, 0xFF, 0].into()),
    ];
    let types = [
        ColumnType::Bool,
        ColumnType::Bool,
        ColumnType::I16,
        ColumnType::I32,
        ColumnType::I64,
        ColumnType::F32,
        ColumnType::F64,
        KEY_TYPES[6],
        ColumnType::Date,
        ColumnType::Time,
        ColumnType::Timestamp,
        ColumnType::TimestampTz,
        ColumnType::Interval,
        ColumnType::Uuid,
        ColumnType::Text,
        ColumnType::Bytes,
    ];
    let mut columns: Vec<(ColumnType, Cell)> = types
        .into_iter()
        .zip(plain.into_iter().map(Cell::Plain))
        .collect();
    columns.push((ColumnType::Numeric, number));
    for desc in [false, true] {
        for (ty, cell) in &columns {
            let mut key = key_of(std::slice::from_ref(cell), &[desc]);
            for at in 0..key.len() {
                for byte in 0..=u8::MAX {
                    changed_key_is_refused_or_canonical(&mut key, &[*ty], &[desc], at, byte)
                        .unwrap();
                }
            }
        }
    }
}

#[test]
fn numbers_sort_as_their_digit_strings() {
    let pair = (numbers(), numbers(), any::<bool>());
    check(
        "numbers_sort_as_their_digit_strings",
        3_000,
        pair,
        |(a, b, same)| {
            let b = if same {
                match respelled(&Cell::Number(a.clone())) {
                    Cell::Number(parts) => parts,
                    Cell::Plain(value) => panic!("{value:?}"),
                }
            } else {
                b
            };
            let order = |parts| {
                numeric::encode(parts).map(|bytes| numeric::order_part(&bytes).map(<[u8]>::to_vec))
            };
            let (left, right) = (order(&a), order(&b));
            let (Ok(Ok(left)), Ok(Ok(right))) = (left, right) else {
                return Err(TestCaseError::fail("a number has no bytes"));
            };
            prop_assert_eq!(
                left.cmp(&right),
                digit_strings(&a).cmp_with(&digit_strings(&b))
            );
            Ok(())
        },
    );
}

#[test]
fn numbers_at_both_ends_of_the_weight_sort_as_their_digit_strings() {
    use NumericSign::{MinusInfinity, NaN, Negative, PlusInfinity, Positive};
    let number = |sign, weight, digits: &[u16]| NumericParts {
        sign,
        weight,
        dscale: 0,
        digits: digits.to_vec(),
    };
    let mut numbers = vec![number(Positive, 0, &[])];
    for sign in [MinusInfinity, PlusInfinity, NaN] {
        numbers.push(number(sign, 0, &[]));
    }
    for sign in [Positive, Negative] {
        for weight in [i16::MIN, i16::MIN + 1, -1, 0, 1, i16::MAX - 1, i16::MAX] {
            for digits in [&[1][..], &[9_999], &[1, 1], &[1, 0, 1]] {
                numbers.push(number(sign, weight, digits));
            }
        }
    }
    let written: Vec<(DigitStrings, Vec<u8>)> = numbers
        .iter()
        .map(|parts| {
            let mut key = Vec::new();
            let value = Cell::Number(parts.clone()).value();
            encode_key(&[value], &[], &mut key).unwrap();
            (digit_strings(parts), key)
        })
        .collect();
    for (a, (digits_a, key_a)) in written.iter().enumerate() {
        for (b, (digits_b, key_b)) in written.iter().enumerate() {
            assert_eq!(
                key_a.cmp(key_b),
                digits_a.cmp_with(digits_b),
                "{:?} and {:?}",
                numbers[a],
                numbers[b]
            );
        }
    }
}

/// Every string of up to `length` bytes of `alphabet`, the shorter ones first.
fn strings(alphabet: &[u8], length: usize) -> Vec<Vec<u8>> {
    let mut all = vec![Vec::new()];
    let mut from = 0;
    for _ in 0..length {
        let to = all.len();
        for start in from..to {
            for &byte in alphabet {
                let mut longer = all[start].clone();
                longer.push(byte);
                all.push(longer);
            }
        }
        from = to;
    }
    all
}

#[test]
fn the_separator_is_as_short_as_a_search_finds() {
    let keys = strings(&[0x00, 0x7F, 0xFF], 4);
    assert_eq!(keys.len(), 121);
    // Bytes between and beside the three of the keys.
    let candidates = strings(&[0x00, 0x01, 0x7E, 0x7F, 0x80, 0xFE, 0xFF], 4);
    for low in &keys {
        for high in &keys {
            let found = shortest_separator(low, high);
            if low >= high {
                assert_eq!(&found, high, "{low:?} {high:?}");
                continue;
            }
            assert!(*low < found && found <= *high, "{low:?} {high:?} {found:?}");
            let best = candidates.iter().find(|s| low < *s && *s <= high).unwrap();
            assert_eq!(found.len(), best.len(), "{low:?} {high:?} {found:?}");
        }
    }
}

#[test]
fn the_separator_of_random_keys_keeps_its_bounds() {
    let part = || vec(any::<u8>(), 0..20);
    let random = (part(), part(), part())
        .prop_map(|(start, a, b)| ([start.clone(), a].concat(), [start, b].concat()));
    let encoded = (vec(column(), 1..=4), any::<bool>()).prop_map(|(columns, leave_out)| {
        let desc = desc_of(columns.iter().map(|c| c.desc), leave_out);
        let a: Vec<Cell> = columns.iter().map(|c| c.a.clone()).collect();
        let b: Vec<Cell> = columns.iter().map(|c| c.b.clone()).collect();
        (key_of(&a, &desc), key_of(&b, &desc))
    });
    let pairs = prop_oneof![random, encoded];
    check(
        "the_separator_of_random_keys_keeps_its_bounds",
        10_000,
        pairs,
        |(a, b)| {
            for (low, high) in [(&a, &b), (&b, &a), (&a, &a)] {
                let found = shortest_separator(low, high);
                if low >= high {
                    prop_assert_eq!(&found, high);
                    continue;
                }
                prop_assert!(*low < found && found <= *high);
                prop_assert!(high.starts_with(&found));
                // One byte less would not be above `low`.
                prop_assert!(found[..found.len() - 1] <= low[..]);
            }
            Ok(())
        },
    );
}
