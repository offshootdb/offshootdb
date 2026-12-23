//! The generators: every schema validates, every batch fits its schema, a seed gives the same
//! bytes again, and the edge values do come up.

use base::keyenc::encode_key;
use base::{
    Batch, ColumnType, ColumnVector, Error, MAX_KEY_BYTES, TableId, TableSchema, Value, numeric,
};
use proptest::prelude::*;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::mem::discriminant;
use testkit::generate::{SchemaOptions, batch, column_type, schema, value};
use testkit::{TestRng, for_each_seed, run_prop};

/// The schema and the batch of a seed.
fn made(seed: u64, rows: usize) -> (TableSchema, Batch) {
    let mut rng = TestRng::new(seed);
    let schema = schema(&mut rng, &SchemaOptions::default());
    let batch = batch(&mut rng, &schema, rows);
    (schema, batch)
}

/// Numeric bytes are what `base` itself writes. Its decoder comes with M01-S3; until that has
/// merged it says so, and there is nothing to compare with.
fn check_numeric(value: &Value) {
    let Value::Numeric(bytes) = value else {
        return;
    };
    match numeric::decode(bytes) {
        Err(Error::NotSupported("M01-S3")) => {}
        decoded => {
            let parts = decoded.unwrap_or_else(|e| panic!("{bytes:02x?}: {e}"));
            assert_eq!(numeric::encode(&parts).unwrap(), **bytes, "{bytes:02x?}");
        }
    }
}

/// Every row of the key encodes, within the limit. As above, from M01-S3 on.
fn check_keys(schema: &TableSchema, batch: &Batch) {
    let key: Vec<&ColumnVector> = schema
        .key
        .iter()
        .map(|id| {
            let position = schema.columns.iter().position(|c| c.id == *id);
            &batch.columns[position.unwrap()]
        })
        .collect();
    let mut out = Vec::new();
    for row in 0..batch.rows {
        let values: Vec<Value> = key.iter().map(|c| c.get(row).unwrap()).collect();
        out.clear();
        match encode_key(&values, &schema.key_desc, &mut out) {
            Err(Error::NotSupported("M01-S3")) => return,
            encoded => {
                assert_eq!(encoded, Ok(()), "{values:?}");
                assert!(out.len() <= MAX_KEY_BYTES);
            }
        }
    }
}

#[track_caller]
fn check_fits(schema: &TableSchema, batch: &Batch, rows: usize) {
    assert_eq!(batch.rows, rows);
    assert_eq!(batch.selection, None);
    assert_eq!(batch.columns.len(), schema.columns.len());
    for (def, column) in schema.columns.iter().zip(&batch.columns) {
        assert_eq!(column.len(), rows);
        let empty = ColumnVector::new(def.ty);
        assert_eq!(discriminant(&column.data), discriminant(&empty.data));
        for row in 0..rows {
            let value = column.get(row).unwrap();
            assert!(def.ty.accepts(&value), "{:?} took {value:?}", def.ty);
            assert!(def.nullable || value != Value::Null, "null in {:?}", def.id);
            check_numeric(&value);
        }
    }
    check_keys(schema, batch);
}

#[test]
fn every_schema_validates() {
    for_each_seed(1_000, |seed| {
        let schema = schema(&mut TestRng::new(seed), &SchemaOptions::default());
        assert_eq!(schema.validate(), Ok(()), "{schema:?}");
        assert!(schema.columns.len() <= 8 && schema.key.len() <= 3);
        assert!(schema.table >= TableId(1_000));
        for column in &schema.columns {
            assert!(!schema.key.contains(&column.id) || !column.nullable);
        }
    });
}

#[test]
fn half_of_the_keys_are_mixed() {
    let mut mixed = 0;
    let mut plain = BTreeSet::new();
    for seed in 1..=2_000 {
        let schema = schema(&mut TestRng::new(seed), &SchemaOptions::default());
        let desc = &schema.key_desc;
        if desc.contains(&true) && desc.contains(&false) {
            mixed += 1;
        } else {
            plain.insert((desc.is_empty(), desc.contains(&true)));
        }
    }
    assert!((900..1_100).contains(&mixed), "{mixed} of 2,000");
    // Empty, all ascending and all descending.
    assert_eq!(plain.len(), 3);
}

#[test]
fn the_options_limit_the_columns() {
    let one = SchemaOptions {
        max_columns: 1,
        max_key_columns: 4,
    };
    let wide = SchemaOptions {
        max_columns: 40,
        max_key_columns: 8,
    };
    let (mut most_columns, mut most_keys) = (0, 0);
    for seed in 1..=500 {
        let small = schema(&mut TestRng::new(seed), &one);
        assert_eq!((small.columns.len(), small.key.len()), (1, 1));
        assert_eq!(small.validate(), Ok(()));
        let large = schema(&mut TestRng::new(seed), &wide);
        assert_eq!(large.validate(), Ok(()));
        most_columns = most_columns.max(large.columns.len());
        most_keys = most_keys.max(large.key.len());
    }
    assert_eq!((most_columns, most_keys), (40, 8));
}

#[test]
fn every_batch_fits_its_schema() {
    for_each_seed(300, |seed| {
        let rows = match seed % 8 {
            0 => 0,
            1 => 1,
            2 => 1_024,
            _ => (seed * 37 % 200) as usize,
        };
        let (schema, batch) = made(seed, rows);
        check_fits(&schema, &batch, rows);
    });
}

#[test]
#[should_panic(expected = "at most 1024 rows")]
fn a_batch_holds_at_most_1024_rows() {
    made(1, 1_025);
}

/// Everything of a schema and a batch, floats by their bits.
fn image(schema: &TableSchema, batch: &Batch) -> Vec<u8> {
    let mut out = format!("{schema:?}").into_bytes();
    for column in &batch.columns {
        for row in 0..batch.rows {
            match column.get(row).unwrap() {
                Value::F32(v) => out.extend(v.to_bits().to_le_bytes()),
                Value::F64(v) => out.extend(v.to_bits().to_le_bytes()),
                Value::Vector(v) => out.extend(v.iter().flat_map(|x| x.to_bits().to_le_bytes())),
                other => out.extend(format!("{other:?}").into_bytes()),
            }
            out.push(0);
        }
    }
    out
}

#[test]
fn the_same_seed_gives_the_same_bytes() {
    for_each_seed(100, |seed| {
        let (schema, batch) = made(seed, 100);
        let (again_schema, again_batch) = made(seed, 100);
        assert_eq!(image(&schema, &batch), image(&again_schema, &again_batch));
        let (other_schema, other_batch) = made(seed.wrapping_add(1), 100);
        assert_ne!(image(&schema, &batch), image(&other_schema, &other_batch));
    });
}

/// What a value is an example of.
fn kinds(value: &Value) -> Vec<&'static str> {
    let float = |v: f64| {
        let mut found = Vec::new();
        if v.is_nan() && v.to_bits() != f64::NAN.to_bits() {
            found.push("odd NaN");
        }
        if v == 0.0 && v.is_sign_negative() {
            found.push("-0");
        }
        if v.is_infinite() {
            found.push("infinity");
        }
        found
    };
    match value {
        Value::F32(v) => float(f64::from(*v)),
        Value::F64(v) => float(*v),
        Value::I16(i16::MIN) | Value::I32(i32::MIN) | Value::I64(i64::MIN) => vec!["minimum"],
        Value::I16(i16::MAX) | Value::I32(i32::MAX) | Value::I64(i64::MAX) => vec!["maximum"],
        Value::Text(t) => {
            let mut found = Vec::new();
            if t.is_empty() {
                found.push("empty text");
            }
            if t.chars().any(|c| c.len_utf8() == 4) {
                found.push("4-byte character");
            }
            if t.len() == 1 << 20 {
                found.push("1 MB");
            }
            found
        }
        Value::Bytes(b) => {
            let mut found = Vec::new();
            if b.contains(&0) {
                found.push("byte 0x00");
            }
            if b.contains(&0xFF) {
                found.push("byte 0xFF");
            }
            if b.len() == 1 << 20 {
                found.push("1 MB");
            }
            found
        }
        Value::Json(j) if j.len() > 1 << 20 => vec!["1 MB"],
        _ => Vec::new(),
    }
}

/// The patterns a column of 64-bit integers shows.
fn patterns(column: &ColumnVector) -> Vec<&'static str> {
    let values: Vec<Value> = (0..column.len()).map(|r| column.get(r).unwrap()).collect();
    let numbers: Vec<i64> = values
        .iter()
        .filter_map(|v| match v {
            Value::I64(n) => Some(*n),
            _ => None,
        })
        .collect();
    let nulls = values.len() - numbers.len();
    let mut found = Vec::new();
    match nulls {
        0 => found.push("no nulls"),
        n if n == values.len() => found.push("all nulls"),
        n if n < values.len() / 4 => found.push("some nulls"),
        _ => {}
    }
    let distinct = numbers.iter().collect::<BTreeSet<_>>().len();
    let changes = numbers.windows(2).filter(|w| w[0] != w[1]).count();
    if distinct == 1 && numbers.len() > 100 {
        found.push("constant");
    }
    if distinct > 50 && numbers.windows(2).all(|w| w[0] <= w[1]) {
        found.push("sorted");
    }
    if (2..=8).contains(&distinct) && changes > 100 {
        found.push("few distinct");
    }
    if distinct > 4 && changes < numbers.len() / 4 && !numbers.windows(2).all(|w| w[0] <= w[1]) {
        found.push("runs");
    }
    if distinct > 100 && changes > 150 && !numbers.windows(2).all(|w| w[0] <= w[1]) {
        found.push("random");
    }
    found
}

#[test]
fn edge_values_patterns_and_types_all_come_up() {
    let mut seen = BTreeSet::new();
    let mut types = BTreeSet::new();
    for seed in 1..=600 {
        let (schema, batch) = made(seed, 256);
        for (def, column) in schema.columns.iter().zip(&batch.columns) {
            let name = format!("{:?}", def.ty);
            types.insert(name.split([' ', '{']).next().unwrap().to_owned());
            if def.ty == ColumnType::I64 && def.nullable {
                seen.extend(patterns(column));
            }
            for row in 0..batch.rows {
                let value = column.get(row).unwrap();
                if schema.key.contains(&def.id) {
                    assert!(!kinds(&value).contains(&"1 MB"), "1 MB in a key");
                }
                seen.extend(kinds(&value));
            }
        }
    }
    let expected = [
        "-0",
        "1 MB",
        "4-byte character",
        "all nulls",
        "byte 0x00",
        "byte 0xFF",
        "constant",
        "empty text",
        "few distinct",
        "infinity",
        "maximum",
        "minimum",
        "no nulls",
        "odd NaN",
        "random",
        "runs",
        "some nulls",
        "sorted",
    ];
    for kind in expected {
        assert!(seen.contains(kind), "no {kind} in 600 batches");
    }
    assert_eq!(types.len(), 20, "{types:?}");
}

#[test]
fn the_strategies_give_values_of_their_types() {
    let types = RefCell::new(BTreeSet::new());
    let pairs = column_type().prop_flat_map(|ty| (Just(ty), value(ty)));
    run_prop(5_000, pairs, |(ty, value)| {
        let name = format!("{ty:?}");
        types
            .borrow_mut()
            .insert(name.split([' ', '{']).next().unwrap().to_owned());
        prop_assert_ne!(&value, &Value::Null);
        prop_assert!(ty.accepts(&value), "{:?} took {:?}", ty, value);
        let mut column = ColumnVector::new(ty);
        prop_assert_eq!(column.push(&value), Ok(()));
        prop_assert!(column.get(0).unwrap().same_bits(&value));
        check_numeric(&value);
        Ok(())
    });
    assert_eq!(types.borrow().len(), 20);
}
