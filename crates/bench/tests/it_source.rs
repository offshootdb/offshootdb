//! Real datasets opened from Parquet files that this test writes: each conversion, each refusal,
//! and nothing read of a file that changed or of a manifest that no one approved.

#![cfg(feature = "rivals")]
// Tests are exempt from the ban of contracts A3.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use arrow_array::types::{Float32Type, Float64Type, Int32Type};
use arrow_array::{
    ArrayRef, BooleanArray, Date32Array, Float32Array, Float64Array, Int8Array, Int16Array,
    Int32Array, Int64Array, ListArray, RecordBatch, StringArray, TimestampMicrosecondArray,
    TimestampMillisecondArray, TimestampNanosecondArray, TimestampSecondArray,
};
use arrow_schema::{Field, Schema};
use aws_lc_rs::digest::{SHA256, digest};
use base::{BATCH_ROWS, ColumnId, ColumnType, Error, Value};
use bench::manifest::{Column, DataFile, DatasetManifest, Kind, ROW_NUMBER};
use bench::source::{open_real, origin};
use datagen::{Dataset, Scale, WriteClock};
use parquet::arrow::ArrowWriter;
use parquet::data_type::{Int96, Int96Type};
use parquet::file::writer::SerializedFileWriter;
use parquet::schema::parser::parse_message_type;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// 2000-01-01 in days, seconds and microseconds since 1970.
const EPOCH_DAYS: i32 = 10_957;
const EPOCH_SECONDS: i64 = EPOCH_DAYS as i64 * 86_400;
const EPOCH_MICROS: i64 = EPOCH_SECONDS * 1_000_000;

/// A folder of this test, removed with it.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("bench-source-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// What a manifest says about a file as it is now.
fn listed(path: &Path) -> DataFile {
    let bytes = fs::read(path).unwrap();
    let hash = digest(&SHA256, &bytes);
    let file = path.file_name().unwrap().to_str().unwrap().to_owned();
    DataFile {
        url: format!("https://example.org/{file}"),
        file,
        sha256: hash.as_ref().iter().map(|b| format!("{b:02x}")).collect(),
        bytes: bytes.len() as u64,
    }
}

/// Writes a Parquet file of these columns.
fn parquet(dir: &Dir, name: &str, columns: Vec<(&str, ArrayRef)>) -> DataFile {
    let fields: Vec<Field> = columns
        .iter()
        .map(|(name, array)| Field::new(*name, array.data_type().clone(), true))
        .collect();
    let arrays = columns.into_iter().map(|(_, array)| array).collect();
    let schema = Arc::new(Schema::new(fields));
    let batch = RecordBatch::try_new(Arc::clone(&schema), arrays).unwrap();
    let path = dir.0.join(name);
    let file = File::create(&path).unwrap();
    let mut writer = ArrowWriter::try_new(file, schema, None).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    listed(&path)
}

fn column(source: &str, ty: ColumnType, nullable: bool) -> Column {
    Column {
        source: source.to_owned(),
        name: source.to_lowercase(),
        ty,
        nullable,
    }
}

/// An approved manifest of rows numbered as they come.
fn manifest(files: Vec<DataFile>, columns: Vec<Column>) -> DatasetManifest {
    DatasetManifest {
        name: "small".to_owned(),
        kind: Kind::Table,
        licence: "CC0".to_owned(),
        licence_url: "https://example.org/small".to_owned(),
        approved_by: "someone".to_owned(),
        approved_on: "2026-12-25".to_owned(),
        rows: 0,
        key: vec![ROW_NUMBER.to_owned()],
        files,
        columns,
    }
}

/// Every row of a dataset. Every batch but the last must be full.
fn rows(dataset: &dyn Dataset) -> Vec<Vec<Value>> {
    let mut all = Vec::new();
    let mut short = false;
    for batch in dataset.rows(1, Scale(0)).unwrap() {
        let batch = batch.unwrap();
        assert!(!short, "only the last batch may be short");
        short = batch.rows < BATCH_ROWS;
        for row in 0..batch.rows {
            all.push(batch.columns.iter().map(|c| c.get(row).unwrap()).collect());
        }
    }
    all
}

fn list<T>(lists: Vec<Option<Vec<Option<T::Native>>>>) -> ArrayRef
where
    T: arrow_array::ArrowPrimitiveType,
{
    Arc::new(ListArray::from_iter_primitive::<T, _, _>(lists))
}

fn floats(numbers: impl Fn(usize) -> f32) -> Option<Vec<Option<f32>>> {
    Some((0..1_536).map(|at| Some(numbers(at))).collect())
}

fn doubles(numbers: impl Fn(usize) -> f64) -> Option<Vec<Option<f64>>> {
    Some((0..1_536).map(|at| Some(numbers(at))).collect())
}

/// The columns of one file of the conversion test, three rows.
fn every_source(second: bool) -> Vec<(&'static str, ArrayRef)> {
    let at = |micros: i64| EPOCH_MICROS + micros;
    let strings = |three: [&str; 3]| -> ArrayRef { Arc::new(StringArray::from(three.to_vec())) };
    let bump = i64::from(second);
    vec![
        (
            "bool",
            Arc::new(BooleanArray::from(vec![Some(true), None, Some(false)])),
        ),
        ("i16", Arc::new(Int16Array::from(vec![-32_768, 0, 32_767]))),
        (
            "i16_32",
            Arc::new(Int32Array::from(vec![-32_768, 5, 32_767])),
        ),
        (
            "i16_64",
            Arc::new(Int64Array::from(vec![-32_768, 6, 32_767])),
        ),
        (
            "i32",
            Arc::new(Int32Array::from(vec![i32::MIN, 1, i32::MAX])),
        ),
        (
            "i32_64",
            Arc::new(Int64Array::from(vec![
                i64::from(i32::MIN),
                2,
                i64::from(i32::MAX),
            ])),
        ),
        (
            "i64",
            Arc::new(Int64Array::from(vec![Some(i64::MIN), None, Some(bump)])),
        ),
        (
            "f32",
            Arc::new(Float32Array::from(vec![f32::NAN, -0.0, f32::INFINITY])),
        ),
        (
            "f64",
            Arc::new(Float64Array::from(vec![f64::NAN, -0.0, 1e300])),
        ),
        ("text", strings(["", "a b", "çか"])),
        ("date", Arc::new(Date32Array::from(vec![0, EPOCH_DAYS, -1]))),
        (
            "millis",
            Arc::new(TimestampMillisecondArray::from(vec![
                0,
                EPOCH_SECONDS * 1_000 + 1,
                -1,
            ])),
        ),
        (
            "micros",
            Arc::new(TimestampMicrosecondArray::from(vec![0, at(1), -1])),
        ),
        (
            "nanos",
            Arc::new(TimestampNanosecondArray::from(vec![0, 5_000, -1_000])),
        ),
        (
            "zoned",
            Arc::new(
                TimestampMicrosecondArray::from(vec![at(0), at(7), at(-7)]).with_timezone("UTC"),
            ),
        ),
        (
            "uuid",
            strings([
                "00000000-0000-0000-0000-000000000000",
                "01234567-89AB-cdef-0123-456789abcdef",
                "ffffffff-ffff-ffff-ffff-ffffffffffff",
            ]),
        ),
        (
            "rfc3339",
            strings([
                "2000-01-01T00:00:00Z",
                "1999-12-31T23:00:00.5-01:00",
                "2024-02-29t01:30:00.123456000+01:30",
            ]),
        ),
        (
            "float_list",
            list::<Float32Type>(vec![
                floats(|i| i as f32),
                floats(|_| -0.5),
                floats(|i| 1.0 / (i + 1) as f32),
            ]),
        ),
        (
            "double_list",
            list::<Float64Type>(vec![
                doubles(|_| 0.1),
                doubles(|i| i as f64 + 1e-12),
                doubles(|_| 1e-300),
            ]),
        ),
    ]
}

/// What the rows of [`every_source`] become.
fn every_value(second: bool) -> Vec<Vec<Value>> {
    let vector = |numbers: &dyn Fn(usize) -> f32| Value::Vector((0..1_536).map(numbers).collect());
    let uuid = |hex: u128| Value::Uuid(hex.to_be_bytes());
    let text = |t: &str| Value::Text(t.into());
    let day = 86_400_000_000;
    // 2024-02-29 is 8,825 days after 2000-01-01.
    let leap_day = 8_825 * day + 123_456;
    let columns: Vec<[Value; 3]> = vec![
        [Value::Bool(true), Value::Null, Value::Bool(false)],
        [-32_768, 0, 32_767].map(Value::I16),
        [-32_768, 5, 32_767].map(Value::I16),
        [-32_768, 6, 32_767].map(Value::I16),
        [i32::MIN, 1, i32::MAX].map(Value::I32),
        [i32::MIN, 2, i32::MAX].map(Value::I32),
        [
            Value::I64(i64::MIN),
            Value::Null,
            Value::I64(i64::from(second)),
        ],
        [f32::NAN, -0.0, f32::INFINITY].map(Value::F32),
        [f64::NAN, -0.0, 1e300].map(Value::F64),
        [text(""), text("a b"), text("çか")],
        [-EPOCH_DAYS, 0, -EPOCH_DAYS - 1].map(Value::Date),
        [-EPOCH_MICROS, 1_000, -EPOCH_MICROS - 1_000].map(Value::Timestamp),
        [-EPOCH_MICROS, 1, -EPOCH_MICROS - 1].map(Value::Timestamp),
        [-EPOCH_MICROS, 5 - EPOCH_MICROS, -EPOCH_MICROS - 1].map(Value::Timestamp),
        [0, 7, -7].map(Value::TimestampTz),
        [
            uuid(0),
            uuid(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef),
            uuid(u128::MAX),
        ],
        [0, 500_000, leap_day].map(Value::TimestampTz),
        [
            vector(&|i| i as f32),
            vector(&|_| -0.5),
            vector(&|i| 1.0 / (i + 1) as f32),
        ],
        // Each 64-bit number rounded to the nearest of 32 bits.
        [
            vector(&|_| 0.1),
            vector(&|i| (i as f64 + 1e-12) as f32),
            vector(&|_| 0.0),
        ],
    ];
    (0..3)
        .map(|row| columns.iter().map(|column| column[row].clone()).collect())
        .collect()
}

#[test]
fn each_conversion_works_and_rows_are_numbered_across_the_files() {
    use ColumnType as T;
    let dir = Dir::new("convert");
    let types = [
        ("bool", T::Bool, true),
        ("i16", T::I16, false),
        ("i16_32", T::I16, false),
        ("i16_64", T::I16, false),
        ("i32", T::I32, false),
        ("i32_64", T::I32, false),
        ("i64", T::I64, true),
        ("f32", T::F32, false),
        ("f64", T::F64, false),
        ("text", T::Text, false),
        ("date", T::Date, false),
        ("millis", T::Timestamp, false),
        ("micros", T::Timestamp, false),
        ("nanos", T::Timestamp, false),
        ("zoned", T::TimestampTz, false),
        ("uuid", T::Uuid, false),
        ("rfc3339", T::TimestampTz, false),
        ("float_list", T::Vector { dims: 1_536 }, false),
        ("double_list", T::Vector { dims: 1_536 }, false),
    ];
    let files = vec![
        parquet(&dir, "a.parquet", every_source(false)),
        parquet(&dir, "b.parquet", every_source(true)),
    ];
    let columns = types.map(|(name, ty, nullable)| column(name, ty, nullable));
    let dataset = open_real(&manifest(files, columns.to_vec()), &dir.0).unwrap();

    assert_eq!((dataset.name(), dataset.is_real()), ("small", true));
    let schema = dataset.schema();
    assert_eq!(schema.validate(), Ok(()));
    assert_eq!(schema.key, [ColumnId(20)]);
    let ids: Vec<_> = schema.columns.iter().map(|c| c.id.0).collect();
    assert_eq!(ids, Vec::from_iter(std::iter::once(20).chain(1..20)));
    assert_eq!(dataset.clock(Scale(0)), None);

    let found = rows(dataset.as_ref());
    assert_eq!(found.len(), 6);
    let want = [every_value(false), every_value(true)].concat();
    for (number, (found, want)) in (0..).zip(found.iter().zip(&want)) {
        assert_eq!(found[0], Value::I64(number));
        for (at, (found, want)) in found[1..].iter().zip(want).enumerate() {
            // As text, so that a NaN equals a NaN and -0 differs from 0.
            assert_eq!(
                format!("{found:?}"),
                format!("{want:?}"),
                "row {number}, column {}",
                types[at].0
            );
        }
    }
}

#[test]
fn only_the_listed_columns_are_read_in_the_order_of_the_manifest_1024_rows_at_a_time() {
    let dir = Dir::new("listed");
    let file = |name: &str, from: i64, count: i64| {
        let numbers: Vec<_> = (from..from + count).collect();
        let texts: Vec<_> = numbers.iter().map(|n| n.to_string()).collect();
        let other: Vec<_> = numbers.iter().map(|n| *n as f64).collect();
        parquet(
            &dir,
            name,
            vec![
                ("first", Arc::new(Int64Array::from(numbers)) as ArrayRef),
                ("skipped", Arc::new(Float64Array::from(other))),
                ("last", Arc::new(StringArray::from(texts))),
            ],
        )
    };
    let files = vec![file("a.parquet", 0, 1_500), file("b.parquet", 1_500, 700)];
    let columns = vec![
        column("last", ColumnType::Text, false),
        column("first", ColumnType::I64, false),
    ];
    let dataset = open_real(&manifest(files, columns), &dir.0).unwrap();
    let found = rows(dataset.as_ref());
    assert_eq!(found.len(), 2_200);
    for (number, row) in (0..).zip(&found) {
        let text = Value::Text(number.to_string().into());
        assert_eq!(row[..], [Value::I64(number), text, Value::I64(number)]);
    }
}

/// Writes `files` of one column named `c` and returns the message that refuses them, which must be
/// about the last file.
fn refusal(name: &str, files: &[ArrayRef], ty: ColumnType) -> (String, String) {
    let dir = Dir::new(name);
    let files: Vec<_> = files
        .iter()
        .enumerate()
        .map(|(at, array)| {
            let columns = vec![("c", Arc::clone(array))];
            parquet(&dir, &format!("{at}.parquet"), columns)
        })
        .collect();
    let path = dir.0.join(&files.last().unwrap().file);
    let manifest = manifest(files, vec![column("c", ty, false)]);
    let read = open_real(&manifest, &dir.0).and_then(|dataset| {
        let mut batches = dataset.rows(1, Scale(0))?;
        batches.try_for_each(|batch| batch.map(drop))
    });
    match read {
        Err(Error::InvalidArgument(why)) => (why, path.display().to_string()),
        other => panic!("{name}: {other:?}"),
    }
}

/// The files are refused at `row` of the last one, for a reason that says `why`, in a message that
/// names file, column and row and holds no `value`.
#[track_caller]
fn refused(name: &str, files: &[ArrayRef], ty: ColumnType, row: u64, why: &str, value: &str) {
    let (message, path) = refusal(name, files, ty);
    let start = format!("{path}: column c, row {row}: ");
    let Some(reason) = message.strip_prefix(&start) else {
        panic!("{name}: {message}");
    };
    assert!(reason.contains(why), "{name}: {reason}");
    assert!(
        value.is_empty() || !reason.contains(value),
        "{name}: {reason}"
    );
}

fn strings(all: &[&str]) -> ArrayRef {
    Arc::new(StringArray::from(all.to_vec()))
}

fn longs(all: &[Option<i64>]) -> ArrayRef {
    Arc::new(Int64Array::from(all.to_vec()))
}

#[test]
fn a_null_or_a_value_that_does_not_fit_is_refused_with_its_row() {
    use ColumnType as T;
    let nulls = longs(&[Some(1), Some(2), None]);
    refused("null", &[nulls], T::I64, 2, "a null", "");

    let wide = longs(&[Some(1), Some(2), Some(1_234_567)]);
    refused("wide", &[wide], T::I16, 2, "does not fit", "1234567");
    let wide: ArrayRef = Arc::new(Int32Array::from(vec![1, -7_654_321]));
    refused("wide32", &[wide], T::I16, 1, "does not fit", "7654321");
    let wide = longs(&[Some(5_000_000_000)]);
    refused("wide64", &[wide], T::I32, 0, "does not fit", "5000000000");

    // The row is counted in its own file, over its batches.
    let mut late: Vec<_> = (0..2_000).map(Some).collect();
    late[1_500] = Some(9_999_999);
    let files = [longs(&[Some(1); 3]), longs(&late)];
    refused("late", &files, T::I16, 1_500, "does not fit", "9999999");

    // Past what our numbers for a day and a time hold.
    let day: ArrayRef = Arc::new(Date32Array::from(vec![0, i32::MIN + 1]));
    refused("day", &[day], T::Date, 1, "does not fit", "");
    let time: ArrayRef = Arc::new(TimestampMillisecondArray::from(vec![0, i64::MAX / 2]));
    refused(
        "time",
        &[time],
        T::Timestamp,
        1,
        "does not fit",
        "4611686018",
    );
}

#[test]
fn a_time_below_a_microsecond_is_refused() {
    let nanos: ArrayRef = Arc::new(TimestampNanosecondArray::from(vec![1_000, 2_000, 3_001]));
    let why = "part of a microsecond";
    refused("nanos", &[nanos], ColumnType::Timestamp, 2, why, "3001");
    let text = strings(&["2000-01-01T00:00:00Z", "2023-02-05T14:23:50.9833741Z"]);
    refused(
        "digits",
        &[text],
        ColumnType::TimestampTz,
        1,
        why,
        "9833741",
    );
}

#[test]
fn text_that_is_no_uuid_or_no_time_is_refused_without_being_quoted() {
    let good = "01234567-89ab-cdef-0123-456789abcdef";
    for (at, bad) in [
        "a secret",
        "",
        "01234567-89ab-cdef-0123-456789abcde",
        "01234567-89ab-cdef-0123-456789abcdef0",
        "0123456789abcdef0123456789abcdef0000",
        "01234567-89ab-cdef-0123-456789abcdeg",
        "01234567+89ab-cdef-0123-456789abcdef",
        "é1234567-89ab-cdef-0123-456789abcde",
    ]
    .into_iter()
    .enumerate()
    {
        let text = strings(&[good, good, bad]);
        let name = format!("uuid-{at}");
        refused(&name, &[text], ColumnType::Uuid, 2, "not a uuid", bad);
    }

    let good = "2023-02-05T14:23:50+00:00";
    for (at, bad) in [
        "a secret",
        "",
        "2023-02-05T14:23:50",
        "2023-02-05 14:23:50Z",
        "2023-02-29T00:00:00Z",
        "2023-13-01T00:00:00Z",
        "2023-00-01T00:00:00Z",
        "2023-02-05T24:00:00Z",
        "2023-02-05T14:60:00Z",
        "2016-12-31T23:59:60Z",
        "2023-02-05T14:23:50.Z",
        "2023-02-05T14:23:50+0100",
        "2023-02-05T14:23:50+24:00",
        "2023-02-05T14:23:50+01:60",
        "2023-02-05T14:23:50+01:00 ",
        "23-02-05T14:23:50Z",
        "2023-02-05T14:23Z",
        "éééééééééééé",
    ]
    .into_iter()
    .enumerate()
    {
        let text = strings(&[good, bad]);
        let name = format!("time-{at}");
        let why = "not an RFC 3339 time";
        refused(&name, &[text], ColumnType::TimestampTz, 1, why, bad);
    }
}

#[test]
fn a_list_of_another_length_or_with_a_null_or_a_number_too_large_is_refused() {
    let vector = ColumnType::Vector { dims: 1_536 };
    let short = list::<Float32Type>(vec![
        floats(|_| 1.0),
        floats(|_| 1.0),
        Some(vec![Some(7.0)]),
    ]);
    refused("short", &[short], vector, 2, "another length", "7");

    let mut holed = floats(|_| 1.0).unwrap();
    holed[100] = None;
    let holed = list::<Float32Type>(vec![floats(|_| 1.0), Some(holed)]);
    refused("holed", &[holed], vector, 1, "a null in a list", "");

    let null = list::<Float32Type>(vec![floats(|_| 1.0), None]);
    refused("null-list", &[null], vector, 1, "a null", "");

    let large = list::<Float64Type>(vec![doubles(|_| 1.0), doubles(|_| 1e300)]);
    refused("large", &[large], vector, 1, "does not fit", "1e300");
}

#[test]
fn a_column_of_another_type_is_refused_before_its_values_are_read() {
    use ColumnType as T;
    let why = "does not become";
    let decimal = T::Decimal {
        precision: 10,
        scale: 2,
    };
    let cases: Vec<(&str, ArrayRef, ColumnType)> = vec![
        (
            "double-as-float",
            Arc::new(Float64Array::from(vec![1.5])),
            T::F32,
        ),
        (
            "float-as-double",
            Arc::new(Float32Array::from(vec![1.5])),
            T::F64,
        ),
        (
            "narrow-as-wide",
            Arc::new(Int32Array::from(vec![1])),
            T::I64,
        ),
        ("byte-as-i16", Arc::new(Int8Array::from(vec![1])), T::I16),
        ("number-as-bool", longs(&[Some(1)]), T::Bool),
        ("text-as-number", strings(&["12345"]), T::I32),
        ("text-as-date", strings(&["2023-02-05"]), T::Date),
        (
            "text-as-timestamp",
            strings(&["2023-02-05T14:23:50Z"]),
            T::Timestamp,
        ),
        ("text-as-json", strings(&["{}"]), T::Json),
        ("number-as-decimal", longs(&[Some(1)]), decimal),
        (
            "naive-as-zoned",
            Arc::new(TimestampMicrosecondArray::from(vec![1])),
            T::TimestampTz,
        ),
        (
            "zoned-as-naive",
            Arc::new(TimestampMicrosecondArray::from(vec![1]).with_timezone("UTC")),
            T::Timestamp,
        ),
        (
            "seconds",
            Arc::new(TimestampSecondArray::from(vec![1])),
            T::Timestamp,
        ),
        (
            "list-of-numbers",
            list::<Int32Type>(vec![Some(vec![Some(1); 1_536])]),
            T::Vector { dims: 1_536 },
        ),
        (
            "other-dims",
            list::<Float32Type>(vec![Some(vec![Some(1.0); 3])]),
            T::Vector { dims: 3 },
        ),
    ];
    for (name, array, ty) in cases {
        refused(name, &[array], ty, 0, why, "");
    }
}

#[test]
fn a_column_that_one_file_does_not_have_or_has_twice_is_refused() {
    let dir = Dir::new("missing");
    let numbers = longs(&[Some(1)]);
    let first = parquet(&dir, "a.parquet", vec![("c", Arc::clone(&numbers))]);
    let second = parquet(&dir, "b.parquet", vec![("C", Arc::clone(&numbers))]);
    let columns = vec![column("c", ColumnType::I64, false)];
    let opened = open_real(&manifest(vec![first, second], columns.clone()), &dir.0);
    let path = dir.0.join("b.parquet").display().to_string();
    let why = format!("{path}: column c, row 0: the file has no such column");
    assert_eq!(opened.err(), Some(Error::InvalidArgument(why)));

    let twice = vec![("c", Arc::clone(&numbers)), ("c", numbers)];
    let twice = parquet(&dir, "c.parquet", twice);
    let opened = open_real(&manifest(vec![twice], columns), &dir.0);
    let path = dir.0.join("c.parquet").display().to_string();
    let why = format!("{path}: column c, row 0: the file has this column twice");
    assert_eq!(opened.err(), Some(Error::InvalidArgument(why)));
}

#[test]
fn int96_times_are_refused() {
    let dir = Dir::new("int96");
    let path = dir.0.join("a.parquet");
    let schema = parse_message_type("message m { required int96 c; }").unwrap();
    let file = File::create(&path).unwrap();
    let mut writer = SerializedFileWriter::new(file, Arc::new(schema), Default::default()).unwrap();
    let mut group = writer.next_row_group().unwrap();
    let mut values = group.next_column().unwrap().unwrap();
    let mut time = Int96::new();
    time.set_data(0, 0, 2_460_000);
    values
        .typed::<Int96Type>()
        .write_batch(&[time], None, None)
        .unwrap();
    values.close().unwrap();
    group.close().unwrap();
    writer.close().unwrap();

    let columns = vec![column("c", ColumnType::Timestamp, false)];
    let opened = open_real(&manifest(vec![listed(&path)], columns), &dir.0);
    let path = path.display();
    let why = format!("{path}: column c, row 0: INT96 times are not taken");
    assert_eq!(opened.err(), Some(Error::InvalidArgument(why)));
}

/// Changes one byte in the middle of a file, and says it changed at another time than it did.
fn change_one_byte(path: &Path) {
    let mut bytes = fs::read(path).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    fs::write(path, bytes).unwrap();
    let file = File::options().write(true).open(path).unwrap();
    // A clock that ticks slowly could give the change the time of the write before it.
    file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
}

/// Two files of one column and their manifest.
fn two_files(dir: &Dir) -> DatasetManifest {
    let file = |name| parquet(dir, name, vec![("c", longs(&[Some(1), Some(2)]))]);
    let files = vec![file("a.parquet"), file("b.parquet")];
    manifest(files, vec![column("c", ColumnType::I64, false)])
}

#[test]
fn one_changed_byte_is_refused_before_any_row_is_read() {
    let dir = Dir::new("changed");
    let manifest = two_files(&dir);
    let path = dir.0.join("b.parquet");
    change_one_byte(&path);
    let refused = open_real(&manifest, &dir.0).err();
    let want = Error::Corrupt {
        what: "SHA-256 of a dataset file",
        file: path.display().to_string(),
        offset: 0,
    };
    assert_eq!(refused, Some(want));
}

#[test]
fn a_file_that_changes_after_it_was_checked_is_not_read() {
    let dir = Dir::new("changed-later");
    let manifest = two_files(&dir);
    let dataset = open_real(&manifest, &dir.0).unwrap();
    assert_eq!(rows(dataset.as_ref()).len(), 4);
    let path = dir.0.join("b.parquet");
    change_one_byte(&path);

    let mut batches = dataset.rows(1, Scale(0)).unwrap();
    let failed = batches.by_ref().find_map(base::Result::err);
    let want = Error::Corrupt {
        what: "dataset file, which changed after it was checked",
        file: path.display().to_string(),
        offset: 0,
    };
    assert_eq!(failed, Some(want));
    assert!(batches.next().is_none());

    // And it is hashed again when the dataset is opened again.
    let refused = open_real(&manifest, &dir.0).err();
    assert!(
        matches!(refused, Some(Error::Corrupt { what, .. }) if what.starts_with("SHA-256")),
        "{refused:?}"
    );
}

#[test]
fn a_manifest_that_no_one_approved_is_refused() {
    let dir = Dir::new("unapproved");
    let approved = two_files(&dir);
    for (field, empty) in [
        ("licence", ""),
        ("licence_url", " "),
        ("approved_by", ""),
        ("approved_on", ""),
    ] {
        let mut manifest = approved.clone();
        let value = match field {
            "licence" => &mut manifest.licence,
            "licence_url" => &mut manifest.licence_url,
            "approved_by" => &mut manifest.approved_by,
            _ => &mut manifest.approved_on,
        };
        *value = empty.to_owned();
        let refused = open_real(&manifest, &dir.0).err();
        let why = "dataset small: the manifest is not approved".to_owned();
        assert_eq!(refused, Some(Error::InvalidArgument(why)), "{field}");
    }

    // The same from a file, which is how a run gets its manifests.
    let file = &approved.files[0];
    let toml = format!(
        "name = \"small\"\nkind = \"table\"\nlicence = \"CC0\"\n\
         licence_url = \"https://example.org/small\"\nrows = 2\nkey = [\"#row\"]\n\
         [[files]]\nurl = \"{}\"\nfile = \"{}\"\nsha256 = \"{}\"\nbytes = {}\n\
         [[columns]]\nsource = \"c\"\nname = \"c\"\ntype = \"i64\"\nnullable = false\n",
        file.url, file.file, file.sha256, file.bytes
    );
    fs::write(dir.0.join("small.toml"), toml).unwrap();
    let refused = DatasetManifest::load_from(&dir.0, "small");
    assert!(
        matches!(&refused, Err(Error::InvalidArgument(why)) if why.contains("not approved")),
        "{refused:?}"
    );
}

/// A dataset of messages keyed by tree, time and message, given in the order `order`.
fn messages(dir: &Dir, order: &[usize]) -> DatasetManifest {
    let all = [
        (
            "00000000-0000-0000-0000-00000000000b",
            "2023-01-02T00:00:00Z",
            1,
        ),
        (
            "00000000-0000-0000-0000-00000000000a",
            "2023-01-02T00:00:00Z",
            2,
        ),
        (
            "00000000-0000-0000-0000-00000000000a",
            "2023-01-01T00:00:00Z",
            3,
        ),
        // Later than the row above, though its text sorts before it.
        (
            "00000000-0000-0000-0000-00000000000a",
            "2022-12-31T23:30:00-01:00",
            4,
        ),
    ];
    let pick = |column: usize| -> Vec<String> {
        let row = |&at: &usize| {
            let (tree, date, id) = all[at];
            let id = format!("00000000-0000-0000-0000-{id:012}");
            [tree.to_owned(), date.to_owned(), id][column].clone()
        };
        order.iter().map(row).collect()
    };
    let columns = ["message_tree_id", "created_date", "message_id"];
    let arrays = (0..3).map(|at| Arc::new(StringArray::from(pick(at))) as ArrayRef);
    let file = parquet(dir, "a.parquet", columns.into_iter().zip(arrays).collect());
    let mut manifest = manifest(
        vec![file],
        vec![
            column(columns[0], ColumnType::Uuid, false),
            column(columns[1], ColumnType::TimestampTz, false),
            column(columns[2], ColumnType::Uuid, false),
        ],
    );
    manifest.kind = Kind::Text;
    manifest.key = columns.map(str::to_owned).into();
    manifest
}

#[test]
fn a_dataset_with_a_key_of_its_own_comes_in_its_order() {
    let dir = Dir::new("keyed");
    let dataset = open_real(&messages(&dir, &[0, 1, 2, 3]), &dir.0).unwrap();
    assert_eq!(dataset.kind(), datagen::Kind::Text);
    assert_eq!(
        dataset.schema().key,
        [ColumnId(1), ColumnId(2), ColumnId(3)]
    );
    let ids: Vec<_> = rows(dataset.as_ref())
        .iter()
        .map(|row| match row[2] {
            Value::Uuid(id) => id[15],
            _ => panic!("not a uuid"),
        })
        .collect();
    // The last byte of `00...0003` is 3: by tree, then by the instant.
    assert_eq!(ids, [3, 4, 2, 1]);

    let twice = messages(&dir, &[0, 1, 2, 1, 1]);
    let refused = open_real(&twice, &dir.0).unwrap().rows(1, Scale(0)).err();
    let why = "dataset small: 2 rows have the key of another row".to_owned();
    assert_eq!(refused, Some(Error::InvalidArgument(why)));
}

/// A dataset of one column of times that may be null, named `name`.
fn times(dir: &Dir, name: &str, micros: &[Option<i64>]) -> Box<dyn Dataset> {
    let since_1970: Vec<_> = micros.iter().map(|m| m.map(|m| m + EPOCH_MICROS)).collect();
    let array = Arc::new(TimestampMicrosecondArray::from(since_1970)) as ArrayRef;
    let file = parquet(dir, &format!("{name}.parquet"), vec![(name, array)]);
    let columns = vec![column(name, ColumnType::Timestamp, true)];
    open_real(&manifest(vec![file], columns), &dir.0).unwrap()
}

#[test]
fn the_clock_runs_from_the_1_to_the_99_percent_point_of_its_column() {
    let dir = Dir::new("clock");
    // 1,001 times a second apart, a few of them replaced by dates that cannot be.
    let mut micros: Vec<_> = (0..1_001).map(|at| Some(at * 1_000_000)).collect();
    micros[500] = Some(-600_000_000_000_000);
    micros[501] = Some(2_000_000_000_000_000);
    micros.reverse();
    // Ten of the 1,001 are cut away at each end: the start is the 11th time, the end the 991st.
    let start = 9_000_000;
    let end = 991_000_000;
    for name in ["tpep_pickup_datetime", "created_date"] {
        let dataset = times(&dir, name, &micros);
        let want = WriteClock {
            column: ColumnId(1),
            start_micros: start,
            tick_micros: (end - start) * 10 / 1_001,
        };
        assert_eq!(dataset.clock(Scale(1)), Some(want), "{name}");
        assert_eq!(rows(dataset.as_ref()).len(), 1_001);
    }

    // Nulls are not times, but their rows are rows.
    let dataset = times(&dir, "created_date", &[None, Some(10), None, Some(20)]);
    let clock = dataset.clock(Scale(0)).unwrap();
    assert_eq!((clock.start_micros, clock.tick_micros), (10, 25));
    // One time, so no span: a tick of 1.
    let dataset = times(&dir, "created_date", &[Some(10)]);
    assert_eq!(dataset.clock(Scale(0)).unwrap().tick_micros, 1);
    assert_eq!(times(&dir, "created_date", &[None]).clock(Scale(0)), None);
    assert_eq!(times(&dir, "dropoff", &[Some(1)]).clock(Scale(0)), None);
}

#[test]
fn the_record_names_the_source_and_one_hash_and_says_when_vectors_are_rounded() {
    let dir = Dir::new("origin");
    let mut manifest = two_files(&dir);
    let both = format!("{}{}", manifest.files[0].sha256, manifest.files[1].sha256);
    let hash = digest(&SHA256, both.as_bytes());
    let hash: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    let url = "https://example.org/small".to_owned();
    assert_eq!(origin(&manifest), (url.clone(), hash.clone()));

    manifest.columns[0].ty = ColumnType::Vector { dims: 1_536 };
    let (source, sha256) = origin(&manifest);
    assert!(
        source.starts_with(&url) && source.contains("32-bit floats"),
        "{source}"
    );
    assert_eq!(sha256, hash);
}

/// The folder of the dataset files, as `bench dataset verify` finds it.
fn datasets_dir(root: &Path) -> PathBuf {
    let machine = fs::read_to_string(root.join("lab/machine/this-machine.toml"));
    let listed = machine.ok().and_then(|text| {
        let machine: toml::Table = toml::from_str(&text).unwrap();
        machine.get("datasets_dir")?.as_str().map(PathBuf::from)
    });
    root.join(listed.unwrap_or_else(|| "lab/datasets/files".into()))
}

#[test]
#[ignore = "needs the lab datasets"]
fn each_approved_dataset_opens_and_has_the_rows_of_its_manifest() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let manifests = root.join("lab/datasets");
    let mut opened = 0;
    for entry in fs::read_dir(&manifests).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "toml") {
            continue;
        }
        let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
        let manifest = DatasetManifest::load_from(&manifests, &name).unwrap();
        let dataset = open_real(&manifest, &datasets_dir(&root).join(&name)).unwrap();
        let mut count = 0;
        for batch in dataset.rows(1, Scale(0)).unwrap() {
            count += batch.unwrap().rows as u64;
        }
        assert_eq!(count, manifest.rows, "{name}");
        opened += 1;
    }
    assert!(opened > 0, "no manifest");
}
