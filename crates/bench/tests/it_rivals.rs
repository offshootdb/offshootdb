//! Every rival returns the rows it was given, under every profile.
//!
//! `TEST_SEED=<n>` picks the random rows, 1 unless set; a failing test prints the command that
//! replays it. The PostgreSQL tests need `PG18_BIN`, the folder of the PostgreSQL 18 programs:
//! `PG18_BIN=<folder> cargo test -p bench --features rivals -- --include-ignored postgres`.

#![cfg(feature = "rivals")]
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use base::keyenc::encode_key;
use base::{
    BATCH_ROWS, Batch, ColumnDef, ColumnId, ColumnType, ColumnVector, Error, Result, TableId,
    TableSchema, Value,
};
use bench::rivals::{self, ALL, Rival, RivalOpts, RivalReader};
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng, SeedableRng};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

const CACHE_BYTES: u64 = 64 << 20;

/// The seed of a test, printed with the command that replays it. The test harness shows it when
/// the test fails.
fn random(test: &str) -> ChaCha8Rng {
    let seed = std::env::var("TEST_SEED")
        .map_or(1, |seed| seed.parse().expect("TEST_SEED must be a number"));
    println!(
        "replay with: TEST_SEED={seed} cargo test -p bench --features rivals --test it_rivals \
         {test} -- --include-ignored"
    );
    ChaCha8Rng::seed_from_u64(seed)
}

fn below(rng: &mut ChaCha8Rng, n: u64) -> u64 {
    rng.next_u64() % n
}

/// A folder that is removed when the test is done with it.
struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn dir(rival: &str) -> Dir {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    // PostgreSQL's socket needs a short path. The others stay on the disk of the build, since
    // RocksDB reads past the page cache, which a temporary folder in memory does not allow.
    let root = match rival {
        "postgres" => std::env::temp_dir(),
        _ => PathBuf::from(env!("CARGO_TARGET_TMPDIR")),
    };
    let path = root.join(format!("rv-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    Dir(path)
}

fn postgres_bin() -> PathBuf {
    std::env::var_os("PG18_BIN")
        .expect("PG18_BIN names the folder of the PostgreSQL 18 programs")
        .into()
}

fn opts(rival: &str, profile: &str, dir: &Path) -> RivalOpts {
    RivalOpts {
        dir: dir.to_owned(),
        profile: profile.to_owned(),
        cache_bytes: CACHE_BYTES,
        threads: 2,
        postgres_bin: match rival {
            "postgres" => postgres_bin(),
            _ => PathBuf::new(),
        },
    }
}

fn open(rival: &str, profile: &str, dir: &Path) -> Box<dyn Rival> {
    rivals::open(rival, &opts(rival, profile, dir)).unwrap()
}

/// A table whose columns have the ids 1, 2 and so on. Key columns take no null.
fn schema(types: &[ColumnType], key: &[u32], desc: &[bool]) -> TableSchema {
    let columns = types
        .iter()
        .zip(1..)
        .map(|(&ty, id)| ColumnDef {
            id: ColumnId(id),
            ty,
            nullable: !key.contains(&id),
            missing: None,
        })
        .collect();
    let schema = TableSchema {
        table: TableId(1),
        version: 1,
        columns,
        key: key.iter().map(|&id| ColumnId(id)).collect(),
        key_desc: desc.to_vec(),
        domain_column: None,
        block_bytes: base::DEFAULT_BLOCK_BYTES,
    };
    schema.validate().unwrap();
    schema
}

fn ids(schema: &TableSchema) -> Vec<ColumnId> {
    schema.columns.iter().map(|c| c.id).collect()
}

fn append(columns: &mut [ColumnVector], row: &[Value]) {
    for (column, value) in columns.iter_mut().zip(row) {
        column.push(value).unwrap();
    }
}

/// The rows as batches. Every second batch also holds rows that its selection leaves out.
fn batches(schema: &TableSchema, rows: &[Vec<Value>]) -> Vec<Result<Batch>> {
    rows.chunks(700)
        .enumerate()
        .map(|(n, chunk)| {
            let mut columns: Vec<ColumnVector> = schema
                .columns
                .iter()
                .map(|c| ColumnVector::new(c.ty))
                .collect();
            let selective = n % 2 == 1;
            let mut selection = Vec::new();
            let mut count = 0;
            for (i, row) in chunk.iter().enumerate() {
                if selective {
                    if i % 5 == 0 {
                        // A row that must not be loaded.
                        append(&mut columns, &chunk[chunk.len() - 1 - i]);
                        count += 1;
                    }
                    selection.push(u16::try_from(count).unwrap());
                }
                append(&mut columns, row);
                count += 1;
            }
            Ok(Batch {
                rows: count,
                columns,
                selection: selective.then_some(selection),
            })
        })
        .collect()
}

fn load(rival: &mut dyn Rival, schema: &TableSchema, rows: &[Vec<Value>]) -> Result<u64> {
    rival.load(schema, &mut batches(schema, rows).into_iter())
}

fn scan(reader: &mut dyn RivalReader, columns: &[ColumnId]) -> Vec<Vec<Value>> {
    let mut rows = Vec::new();
    let count = reader
        .scan(columns, &mut |batch| {
            assert!(batch.rows > 0 && batch.rows <= BATCH_ROWS);
            assert_eq!(batch.columns.len(), columns.len());
            assert_eq!(batch.selection, None);
            for row in 0..batch.rows {
                let values = batch.columns.iter().map(|c| c.get(row));
                rows.push(values.collect::<Result<Vec<_>>>()?);
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(count, rows.len() as u64);
    rows
}

/// Compares bit by bit, and names the first row and column that differ.
fn assert_same(what: &str, got: &[Vec<Value>], wanted: &[Vec<Value>]) {
    assert_eq!(got.len(), wanted.len(), "{what}: the number of rows");
    for (row, (got, wanted)) in got.iter().zip(wanted).enumerate() {
        assert_same_row(&format!("{what}, row {row}"), got, wanted);
    }
}

fn assert_same_row(what: &str, got: &[Value], wanted: &[Value]) {
    assert_eq!(got.len(), wanted.len(), "{what}: the number of columns");
    for (column, (got, wanted)) in got.iter().zip(wanted).enumerate() {
        assert!(
            got.same_bits(wanted),
            "{what}, column {column}: got {got:?}, wanted {wanted:?}"
        );
    }
}

fn pick(row: &[Value], columns: &[ColumnId]) -> Vec<Value> {
    columns
        .iter()
        .map(|id| row[id.0 as usize - 1].clone())
        .collect()
}

fn key_of(schema: &TableSchema, row: &[Value]) -> Vec<Value> {
    pick(row, &schema.key)
}

/// Every file under a folder, as the rival's own count should see it.
fn bytes_on_disk(dir: &Path, rival: &str) -> u64 {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            let text_log = rival == "rocksdb" && (name == "LOG" || name.starts_with("LOG."));
            if entry.file_type().unwrap().is_dir() {
                bytes_on_disk(&entry.path(), rival)
            } else if text_log {
                0
            } else {
                entry.metadata().unwrap().len()
            }
        })
        .sum()
}

/// The files of the table, its indexes and its overflow table, asked of the server.
fn postgres_bytes_on_disk(dir: &Path) -> u64 {
    let mut client = postgres::Config::new()
        .host_path(dir)
        .user("postgres")
        .dbname("postgres")
        .connect(postgres::NoTls)
        .unwrap();
    let paths = client
        .query(
            "WITH heaps AS (
                 SELECT 't'::regclass::oid AS oid
                 UNION SELECT reltoastrelid FROM pg_class
                       WHERE oid = 't'::regclass AND reltoastrelid <> 0
             )
             SELECT pg_relation_filepath(oid) FROM heaps
             UNION ALL
             SELECT pg_relation_filepath(indexrelid) FROM pg_index
             WHERE indrelid IN (SELECT oid FROM heaps)",
            &[],
        )
        .unwrap();
    paths
        .iter()
        .map(|row| {
            let path = dir.join("data").join(row.get::<_, String>(0));
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            // The file, its further segments, and its maps of free and visible space.
            std::fs::read_dir(path.parent().unwrap())
                .unwrap()
                .map(|entry| entry.unwrap())
                .filter(|entry| {
                    let other = entry.file_name().into_string().unwrap();
                    let stem = other.split(['.', '_']).next();
                    stem == Some(name.as_str())
                })
                .map(|entry| entry.metadata().unwrap().len())
                .sum::<u64>()
        })
        .sum()
}

/// Settles, and checks the size against the files and against a second settle.
fn settle_and_measure(rival: &mut dyn Rival, name: &str, dir: &Path) -> u64 {
    let early = rival.size_on_disk();
    assert!(
        matches!(early, Err(Error::InvalidArgument(_))),
        "size before settle: {early:?}"
    );
    rival.settle().unwrap();
    let size = rival.size_on_disk().unwrap();
    let files = match name {
        "postgres" => postgres_bytes_on_disk(dir),
        _ => bytes_on_disk(dir, name),
    };
    assert_eq!(size, files, "{name}: the size and the files");
    rival.settle().unwrap();
    assert_eq!(
        rival.size_on_disk().unwrap(),
        size,
        "{name}: a second settle"
    );
    size
}

/// Every setting the rival reports has a line with its name in the rival's file.
fn assert_settings_are_written_down(rival: &dyn Rival, dir: &Path) {
    let name = rival.name();
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../lab/rivals")
        .join(format!("{name}.md"));
    let text = std::fs::read_to_string(&path).unwrap();
    let settings = rival.settings().unwrap();
    assert!(!settings.is_empty());
    for (setting, value) in &settings {
        assert!(
            text.lines()
                .any(|line| line.starts_with('|') && line.contains(&format!("`{setting}`"))),
            "{name}: the setting `{setting}` is not in {name}.md"
        );
        // Result files hold no path, and so no user name.
        assert!(
            !value.contains(dir.to_str().unwrap()),
            "{name}: the setting `{setting}` names the data folder"
        );
    }
    let version = rival.version().unwrap();
    assert!(!version.is_empty());
    let number = version.trim_start_matches('v');
    let number = number.strip_prefix("parquet-rs version ").unwrap_or(number);
    let number = number.split(' ').next().unwrap();
    // The server is whichever minor version is installed; the others are built in.
    let written = match name {
        "postgres" => "PostgreSQL 18".to_owned(),
        _ => number.to_owned(),
    };
    assert!(
        text.contains(&written),
        "{name}: version {written} is not in {name}.md"
    );
}

// The table of the shared test.

fn main_schema() -> TableSchema {
    use ColumnType as T;
    let decimal = |precision, scale| T::Decimal { precision, scale };
    schema(
        &[
            T::I64,
            T::Bool,
            T::I32,
            T::I64,
            T::F64,
            decimal(18, 4),
            T::TimestampTz,
            T::Uuid,
            T::Text,
            T::Bytes,
            T::Vector { dims: 8 },
        ],
        &[1],
        &[],
    )
}

fn text(rng: &mut ChaCha8Rng) -> String {
    const LETTERS: [char; 12] = [
        'a', 'b', 'z', ' ', '\'', '"', '\\', '%', 'é', 'ß', '中', '🚀',
    ];
    let length = below(rng, 40);
    (0..length)
        .map(|_| LETTERS[below(rng, LETTERS.len() as u64) as usize])
        .collect()
}

fn bytes(rng: &mut ChaCha8Rng) -> Vec<u8> {
    let length = below(rng, 40);
    (0..length).map(|_| rng.next_u32() as u8).collect()
}

/// One of the edge values now and then, else a random one.
fn of<T: Copy>(rng: &mut ChaCha8Rng, edges: &[T], else_: impl FnOnce(&mut ChaCha8Rng) -> T) -> T {
    match below(rng, 8) {
        0 => edges[below(rng, edges.len() as u64) as usize],
        _ => else_(rng),
    }
}

const FLOATS: [f64; 7] = [
    f64::NAN,
    -0.0,
    0.0,
    f64::INFINITY,
    f64::NEG_INFINITY,
    f64::MAX,
    f64::MIN_POSITIVE,
];

/// About two centuries around 2000, in microseconds.
fn micros(rng: &mut ChaCha8Rng) -> i64 {
    below(rng, 6_000_000_000_000_000) as i64 - 3_000_000_000_000_000
}

fn timestamp(rng: &mut ChaCha8Rng) -> i64 {
    of(rng, &[i64::MIN, i64::MAX, 0, -1], micros)
}

/// `rows` rows with ids that leave a gap after each, negative ones first.
fn main_rows(rng: &mut ChaCha8Rng, rows: usize) -> Vec<Vec<Value>> {
    let widest = 999_999_999_999_999_999_i64;
    (0..rows)
        .map(|i| {
            let mut row = vec![
                Value::I64(2 * i as i64 - rows as i64),
                Value::Bool(rng.next_u32() & 1 == 1),
                Value::I32(of(rng, &[i32::MIN, i32::MAX, 0], |r| r.next_u32() as i32)),
                Value::I64(of(rng, &[i64::MIN, i64::MAX, 0], |r| r.next_u64() as i64)),
                Value::F64(of(rng, &FLOATS, |r| (r.next_u64() as i64 as f64) / 1e6)),
                Value::Decimal(i128::from(of(rng, &[widest, -widest, 0, -1], |r| {
                    r.next_u64() as i64 % widest
                }))),
                Value::TimestampTz(timestamp(rng)),
                Value::Uuid({
                    let mut uuid = [0; 16];
                    rng.fill_bytes(&mut uuid);
                    uuid
                }),
                Value::Text(text(rng).into()),
                Value::Bytes(bytes(rng).into()),
                Value::Vector(
                    (0..8)
                        .map(|_| of(rng, &[-0.0, f32::MAX], |r| r.next_u32() as i32 as f32 / 1e3))
                        .collect(),
                ),
            ];
            for value in row.iter_mut().skip(1) {
                if below(rng, 12) == 0 {
                    *value = Value::Null;
                }
            }
            row
        })
        .collect()
}

/// Loads, settles and reads back `rows`, which are in key order.
fn round_trip(
    rival: &str,
    profile: &str,
    schema: &TableSchema,
    rows: &[Vec<Value>],
    reads: &[usize],
    missing: &[Vec<Value>],
) {
    let what = format!("{rival} {profile}");
    let dir = dir(rival);
    let mut loaded = open(rival, profile, &dir.0);
    assert_eq!(loaded.name(), rival);
    assert_eq!(
        load(loaded.as_mut(), schema, rows).unwrap(),
        rows.len() as u64
    );
    settle_and_measure(loaded.as_mut(), rival, &dir.0);
    let mut reader = loaded.reader().unwrap();

    let all = ids(schema);
    assert_same(&what, &scan(reader.as_mut(), &all), rows);
    // Some columns, in another order, one of them twice.
    let last = *all.last().unwrap();
    let some = [last, all[0], all[all.len() / 2], last];
    let wanted: Vec<_> = rows.iter().map(|row| pick(row, &some)).collect();
    assert_same(&what, &scan(reader.as_mut(), &some), &wanted);
    assert_eq!(scan(reader.as_mut(), &[]).len(), rows.len(), "{what}");

    if rival == "parquet" {
        let refused = reader.point_read(&missing[0], &all);
        assert!(matches!(refused, Err(Error::NotSupported(_))), "{what}");
        for columns in [&all[..], &some, &[]] {
            assert_eq!(reader.decode_native(columns).unwrap(), rows.len() as u64);
        }
    } else {
        for &at in reads {
            let key = key_of(schema, &rows[at]);
            let got = reader.point_read(&key, &all).unwrap();
            let got = got.unwrap_or_else(|| panic!("{what}: row {at} is not found"));
            assert_same_row(&format!("{what}, read of row {at}"), &got, &rows[at]);
            let got = reader.point_read(&key, &some).unwrap().unwrap();
            assert_same_row(&format!("{what}, row {at}"), &got, &pick(&rows[at], &some));
        }
        for key in missing {
            assert_eq!(reader.point_read(key, &all).unwrap(), None, "{what}");
        }
        assert!(matches!(
            reader.decode_native(&all),
            Err(Error::NotSupported(_))
        ));
    }
    assert!(matches!(
        reader.scan(&[ColumnId(999)], &mut |_| Ok(())),
        Err(Error::InvalidArgument(_))
    ));
    assert_settings_are_written_down(loaded.as_ref(), &dir.0);
}

fn every_profile_returns_its_rows(rival: &str, test: &str) {
    let mut rng = random(test);
    let schema = main_schema();
    let rows = main_rows(&mut rng, 5_000);
    let reads: Vec<usize> = (0..200)
        .map(|_| below(&mut rng, rows.len() as u64) as usize)
        .collect();
    // In a gap, before the first key and after the last.
    let missing: Vec<Vec<Value>> = [1 - 5_000, 4_999, -5_001, i64::MIN, i64::MAX]
        .map(|id| vec![Value::I64(id)])
        .into();
    for profile in rivals::profiles(rival).unwrap() {
        round_trip(rival, profile, &schema, &rows, &reads, &missing);
    }
}

// The other types, and a key of several columns with one of them descending.

fn other_schema() -> TableSchema {
    use ColumnType as T;
    let decimal = |precision, scale| T::Decimal { precision, scale };
    schema(
        &[
            T::Text,
            T::TimestampTz,
            T::Uuid,
            T::I16,
            T::F32,
            T::Date,
            T::Time,
            T::Timestamp,
            T::Json,
            decimal(9, 2),
            decimal(38, 10),
            decimal(38, 0),
            decimal(30, 30),
        ],
        &[1, 2, 3],
        &[false, true, false],
    )
}

fn other_rows(rng: &mut ChaCha8Rng, rows: usize) -> Vec<Vec<Value>> {
    let schema = other_schema();
    let wide = |rng: &mut ChaCha8Rng, limit: i128| {
        let random = |r: &mut ChaCha8Rng| {
            let bits = u128::from(r.next_u64()) << 64 | u128::from(r.next_u64());
            bits as i128 % limit
        };
        Value::Decimal(of(rng, &[limit - 1, 1 - limit, 0, 1, -10_000], random))
    };
    let mut rows: Vec<Vec<Value>> = (0..rows)
        .map(|i| {
            let mut uuid = [0; 16];
            uuid[8..].copy_from_slice(&(i as u64).to_be_bytes());
            let mut row = vec![
                // Few different names and times, so that the later key columns decide.
                Value::Text(["", "a", "a b", "ab", "é"][below(rng, 5) as usize].into()),
                Value::TimestampTz(of(rng, &[i64::MIN, i64::MAX], |r| below(r, 4) as i64)),
                Value::Uuid(uuid),
                Value::I16(of(rng, &[i16::MIN, i16::MAX], |r| r.next_u32() as i16)),
                Value::F32(of(rng, &FLOATS.map(|f| f as f32), |r| {
                    r.next_u32() as i32 as f32 / 1e4
                })),
                Value::Date(of(rng, &[i32::MIN, i32::MAX, 0], |r| {
                    below(r, 73_000) as i32 - 36_500
                })),
                Value::Time(of(rng, &[0, 86_399_999_999], |r| {
                    below(r, 86_400_000_000) as i64
                })),
                Value::Timestamp(timestamp(rng)),
                Value::Json(format!("{{\"n\": {i}, \"s\": \"é\"}}").into()),
                wide(rng, 10i128.pow(9)),
                wide(rng, 10i128.pow(38)),
                wide(rng, 10i128.pow(38)),
                wide(rng, 10i128.pow(30)),
            ];
            for value in row.iter_mut().skip(3) {
                if below(rng, 12) == 0 {
                    *value = Value::Null;
                }
            }
            row
        })
        .collect();
    rows.sort_by_cached_key(|row| {
        let mut key = Vec::new();
        encode_key(&key_of(&schema, row), &schema.key_desc, &mut key).unwrap();
        key
    });
    rows
}

fn other_types_come_back(rival: &str, test: &str) {
    let mut rng = random(test);
    let schema = other_schema();
    let rows = other_rows(&mut rng, 2_500);
    let reads: Vec<usize> = (0..100)
        .map(|_| below(&mut rng, rows.len() as u64) as usize)
        .collect();
    let mut absent = key_of(&schema, &rows[0]);
    absent[2] = Value::Uuid([0xFF; 16]);
    for profile in rivals::profiles(rival).unwrap() {
        round_trip(
            rival,
            profile,
            &schema,
            &rows,
            &reads,
            std::slice::from_ref(&absent),
        );
    }
}

// No rows, one row and a long text.

fn few_and_long_rows(rival: &str, test: &str) {
    let mut rng = random(test);
    let schema = main_schema();
    let one = main_rows(&mut rng, 1);
    let mut long = main_rows(&mut rng, 3);
    let megabyte: String = std::iter::repeat_with(|| text(&mut rng))
        .flat_map(|piece| piece.chars().collect::<Vec<_>>())
        .scan(0, |bytes, c| {
            *bytes += c.len_utf8();
            (*bytes <= 1 << 20).then_some(c)
        })
        .collect();
    assert!(megabyte.len() > (1 << 20) - 4);
    long[1][8] = Value::Text(megabyte.into());
    // An empty text, empty bytes and a null are three different things.
    long[0][8] = Value::Text("".into());
    long[0][9] = Value::Bytes(Vec::new().into());
    long[2][8] = Value::Null;
    long[2][9] = Value::Null;

    for profile in rivals::profiles(rival).unwrap() {
        let missing = [vec![Value::I64(12_345)]];
        round_trip(rival, profile, &schema, &[], &[], &missing);
        round_trip(rival, profile, &schema, &one, &[0], &missing);
        round_trip(rival, profile, &schema, &long, &[0, 1, 2], &missing);
    }
}

macro_rules! each_rival {
    ($($rival:ident)*) => {$(
        mod $rival {
            #[test]
            fn returns_the_rows_it_was_given() {
                let name = stringify!($rival);
                super::every_profile_returns_its_rows(name, concat!(stringify!($rival), "::returns"));
            }

            #[test]
            fn keeps_the_other_types_and_a_composite_key() {
                let name = stringify!($rival);
                super::other_types_come_back(name, concat!(stringify!($rival), "::keeps"));
            }

            #[test]
            fn takes_no_rows_one_row_and_a_long_text() {
                let name = stringify!($rival);
                super::few_and_long_rows(name, concat!(stringify!($rival), "::takes"));
            }
        }
    )*};
}

each_rival!(rocksdb sqlite duckdb parquet);

mod postgres_18 {
    #[test]
    #[ignore = "needs PostgreSQL 18"]
    fn postgres_returns_the_rows_it_was_given() {
        super::every_profile_returns_its_rows("postgres", "postgres_returns");
    }

    #[test]
    #[ignore = "needs PostgreSQL 18"]
    fn postgres_keeps_the_other_types_and_a_composite_key() {
        super::other_types_come_back("postgres", "postgres_keeps");
    }

    #[test]
    #[ignore = "needs PostgreSQL 18"]
    fn postgres_takes_no_rows_one_row_and_a_long_text() {
        super::few_and_long_rows("postgres", "postgres_takes");
    }
}

/// 100,000 rows that compress well, and their bytes as values.
fn compressible(rival: &str) {
    let schema = schema(
        &[ColumnType::I64, ColumnType::Text, ColumnType::I64],
        &[1],
        &[],
    );
    let rows: Vec<Vec<Value>> = (0..100_000_i64)
        .map(|i| {
            let note = format!("order {} of customer {}, delivered and paid", i % 50, i % 7);
            vec![Value::I64(i), Value::Text(note.into()), Value::I64(i % 100)]
        })
        .collect();
    let raw: u64 = rows
        .iter()
        .map(|row| {
            let text = match &row[1] {
                Value::Text(text) => text.len() as u64,
                _ => 0,
            };
            16 + text
        })
        .sum();
    for profile in rivals::profiles(rival).unwrap() {
        let dir = dir(rival);
        let mut loaded = open(rival, profile, &dir.0);
        load(loaded.as_mut(), &schema, &rows).unwrap();
        let size = settle_and_measure(loaded.as_mut(), rival, &dir.0);
        assert!(size < raw, "{rival} {profile}: {size} bytes for {raw} raw");
    }
}

#[test]
fn rocksdb_compresses() {
    compressible("rocksdb");
}

#[test]
fn parquet_compresses() {
    compressible("parquet");
}

#[test]
fn duckdb_compresses() {
    compressible("duckdb");
}

// What is refused.

/// The rivals that need no server.
fn embedded() -> impl Iterator<Item = &'static str> {
    ALL.iter().copied().filter(|&name| name != "postgres")
}

#[test]
fn an_unknown_profile_is_refused() {
    for &rival in ALL {
        let options = RivalOpts {
            profile: "fastest".to_owned(),
            ..RivalOpts::default()
        };
        let result = rivals::open(rival, &options).map(|_| ());
        assert!(
            matches!(result, Err(Error::InvalidArgument(_))),
            "{rival}: {result:?}"
        );
        let profiles = rivals::profiles(rival).unwrap();
        assert!(!profiles.is_empty(), "{rival}");
    }
}

#[test]
fn a_folder_that_is_not_empty_is_refused() {
    let schema = main_schema();
    for rival in embedded() {
        let dir = dir(rival);
        std::fs::create_dir_all(&dir.0).unwrap();
        std::fs::write(dir.0.join("notes"), "mine").unwrap();
        let profile = rivals::profiles(rival).unwrap()[0];
        let result = load(open(rival, profile, &dir.0).as_mut(), &schema, &[]);
        assert!(
            matches!(result, Err(Error::AlreadyExists { .. })),
            "{rival}: {result:?}"
        );
        assert_eq!(std::fs::read(dir.0.join("notes")).unwrap(), b"mine");
    }
}

#[test]
fn what_a_rival_cannot_hold_is_refused() {
    let numeric = schema(&[ColumnType::I64, ColumnType::Numeric], &[1], &[]);
    let float_key = schema(&[ColumnType::F64], &[1], &[]);
    let plain = main_schema();
    let mut rows = main_rows(&mut ChaCha8Rng::seed_from_u64(7), 2);
    rows[1][0] = Value::Null;
    for rival in embedded() {
        let profile = rivals::profiles(rival).unwrap()[0];
        for table in [&numeric, &float_key] {
            let dir = dir(rival);
            let result = load(open(rival, profile, &dir.0).as_mut(), table, &[]);
            assert!(
                matches!(result, Err(Error::NotSupported(_))),
                "{rival}: {result:?}"
            );
        }
        // A null in the key.
        let dir = dir(rival);
        let result = load(open(rival, profile, &dir.0).as_mut(), &plain, &rows);
        assert!(
            matches!(result, Err(Error::InvalidArgument(_))),
            "{rival}: {result:?}"
        );
    }
}

#[test]
fn nothing_is_read_or_settled_before_a_load() {
    for rival in embedded() {
        let dir = dir(rival);
        let profile = rivals::profiles(rival).unwrap()[0];
        let mut unloaded = open(rival, profile, &dir.0);
        for result in [
            unloaded.reader().map(|_| ()),
            unloaded.settle(),
            unloaded.size_on_disk().map(|_| ()),
        ] {
            assert!(
                matches!(result, Err(Error::InvalidArgument(_))),
                "{rival}: {result:?}"
            );
        }
        // What a rival would use is known before it has any data.
        assert_settings_are_written_down(unloaded.as_ref(), &dir.0);
    }
}

#[test]
fn an_error_of_the_rows_comes_back_as_it_is() {
    let schema = main_schema();
    for rival in embedded() {
        let dir = dir(rival);
        let profile = rivals::profiles(rival).unwrap()[0];
        let forced = Error::InvalidArgument("forced".to_owned());
        let mut rows = [Err(forced.clone())].into_iter();
        let result = open(rival, profile, &dir.0).load(&schema, &mut rows);
        assert_eq!(result, Err(forced), "{rival}");
    }
}

#[test]
fn a_key_seen_twice_is_refused_where_it_would_lose_a_row() {
    let schema = main_schema();
    let mut rows = main_rows(&mut ChaCha8Rng::seed_from_u64(7), 2);
    rows[1][0] = rows[0][0].clone();
    for rival in ["rocksdb", "sqlite"] {
        let dir = dir(rival);
        let profile = rivals::profiles(rival).unwrap()[0];
        let result = load(open(rival, profile, &dir.0).as_mut(), &schema, &rows);
        assert!(
            matches!(result, Err(Error::InvalidArgument(_))),
            "{rival}: {result:?}"
        );
    }
}

#[test]
fn postgres_without_its_programs_is_refused() {
    let empty = dir("parquet");
    std::fs::create_dir_all(&empty.0).unwrap();
    for bin in [PathBuf::new(), empty.0.clone()] {
        let options = RivalOpts {
            profile: "default".to_owned(),
            postgres_bin: bin,
            ..RivalOpts::default()
        };
        let result = rivals::open("postgres", &options).map(|_| ());
        assert!(
            matches!(result, Err(Error::InvalidArgument(_) | Error::Io { .. })),
            "{result:?}"
        );
    }
}

/// The processes whose command line names a folder.
fn processes_of(dir: &Path) -> usize {
    let output = Command::new("ps")
        .args(["-axo", "command"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let data = dir.join("data");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| line.contains(data.to_str().unwrap()))
        .count()
}

#[test]
#[ignore = "needs PostgreSQL 18"]
fn postgres_leaves_no_server_process_behind() {
    let schema = main_schema();
    let mut rows = main_rows(&mut random("postgres_leaves"), 100);

    // A server runs while the rival or one of its readers lives.
    let folder = dir("postgres");
    let mut rival = open("postgres", "default", &folder.0);
    load(rival.as_mut(), &schema, &rows).unwrap();
    let data = std::fs::canonicalize(&folder.0).unwrap().join("data");
    assert!(data.join("postmaster.pid").exists());
    assert!(
        processes_of(&folder.0) > 0,
        "the check sees no server at all"
    );
    let mut reader = rival.reader().unwrap();
    drop(rival);
    assert_eq!(scan(reader.as_mut(), &ids(&schema)).len(), rows.len());
    drop(reader);
    assert_eq!(processes_of(&folder.0), 0);
    assert!(!data.join("postmaster.pid").exists());

    // The rows fail halfway.
    let folder = dir("postgres");
    let mut rival = open("postgres", "default", &folder.0);
    let forced = Error::InvalidArgument("forced".to_owned());
    let mut failing = batches(&schema, &rows);
    failing.push(Err(forced.clone()));
    let result = rival.load(&schema, &mut failing.into_iter());
    assert_eq!(result, Err(forced));
    // Gone before the rival is dropped.
    assert_eq!(processes_of(&folder.0), 0);

    // The server itself refuses the rows: the primary key is not unique.
    rows[1][0] = rows[0][0].clone();
    let folder = dir("postgres");
    let mut rival = open("postgres", "default", &folder.0);
    let result = load(rival.as_mut(), &schema, &rows);
    let Err(Error::InvalidArgument(message)) = result else {
        panic!("{result:?}");
    };
    assert!(message.contains("SQLSTATE 23505"), "{message}");
    assert_eq!(processes_of(&folder.0), 0);
}

#[test]
#[ignore = "needs PostgreSQL 18"]
fn postgres_refuses_a_folder_that_is_not_empty() {
    let folder = dir("postgres");
    std::fs::create_dir_all(&folder.0).unwrap();
    std::fs::write(folder.0.join("notes"), "mine").unwrap();
    let mut rival = open("postgres", "default", &folder.0);
    let result = load(rival.as_mut(), &main_schema(), &[]);
    assert!(
        matches!(result, Err(Error::AlreadyExists { .. })),
        "{result:?}"
    );
    assert_eq!(processes_of(&folder.0), 0);
}

// What the profiles and the settings promise.

/// Loads and settles, and returns what the rival then says it used.
fn settings_after_a_load(
    rival: &str,
    profile: &str,
    schema: &TableSchema,
    rows: &[Vec<Value>],
) -> BTreeMap<String, String> {
    let dir = dir(rival);
    let mut loaded = open(rival, profile, &dir.0);
    load(loaded.as_mut(), schema, rows).unwrap();
    loaded.settle().unwrap();
    assert_settings_are_written_down(loaded.as_ref(), &dir.0);
    loaded.settings().unwrap()
}

#[test]
fn a_sqlite_profile_sets_the_page_size_and_the_kind_of_table() {
    let schema = main_schema();
    let rows = main_rows(&mut ChaCha8Rng::seed_from_u64(7), 100);
    for &profile in rivals::profiles("sqlite").unwrap() {
        let used = settings_after_a_load("sqlite", profile, &schema, &rows);
        let (page_size, table) = profile.split_once('-').unwrap();
        assert_eq!(used["page_size"], page_size, "{profile}");
        let without_rowid = (table == "without-rowid").to_string();
        assert_eq!(used["without_rowid"], without_rowid, "{profile}");
    }
}

#[test]
fn a_rocksdb_profile_sets_the_block_size_and_the_number_style() {
    let schema = main_schema();
    let rows = main_rows(&mut ChaCha8Rng::seed_from_u64(7), 5_000);
    let mut data_bytes = BTreeMap::new();
    for &profile in rivals::profiles("rocksdb").unwrap() {
        let used = settings_after_a_load("rocksdb", profile, &schema, &rows);
        let (block, style) = profile.split_once("k-").unwrap();
        let block_size = block.parse::<u64>().unwrap() * 1024;
        assert_eq!(used["block_size"], block_size.to_string(), "{profile}");
        assert_eq!(used["number_style"], style, "{profile}");
        data_bytes.insert(profile.to_owned(), used["data_bytes"].clone());
    }
    // The name of the style is not enough: the values must be written otherwise.
    for block in ["16k", "32k", "64k"] {
        assert_ne!(
            data_bytes[&format!("{block}-varint")],
            data_bytes[&format!("{block}-fixed")],
            "{block}"
        );
    }
}

#[test]
fn a_parquet_profile_sets_the_encodings_of_the_file() {
    // Enough different values that the dictionaries overflow and the fallback is used.
    let schema = schema(
        &[ColumnType::I64, ColumnType::F64, ColumnType::Text],
        &[1],
        &[],
    );
    let rows: Vec<Vec<Value>> = (0..200_000_i64)
        .map(|i| {
            let note = format!("note number {i}");
            vec![
                Value::I64(i),
                Value::F64(i as f64 * 0.7),
                Value::Text(note.into()),
            ]
        })
        .collect();
    for &profile in rivals::profiles("parquet").unwrap() {
        let used = settings_after_a_load("parquet", profile, &schema, &rows);
        let version = if profile == "dict-plain" { "1" } else { "2" };
        assert_eq!(used["file_version"], version, "{profile}");
        assert!(used["file_compression"].starts_with("ZSTD"), "{profile}");
        let encodings = &used["file_encodings"];
        assert_eq!(
            encodings.contains("DELTA_BINARY_PACKED"),
            profile != "dict-plain",
            "{profile}: {encodings}"
        );
        assert_eq!(
            encodings.contains("BYTE_STREAM_SPLIT"),
            profile == "dict-delta-bss",
            "{profile}: {encodings}"
        );
    }
}

#[test]
fn a_busy_checkpoint_in_sqlite_is_an_error() {
    let schema = main_schema();
    let rows = main_rows(&mut ChaCha8Rng::seed_from_u64(7), 100);
    let dir = dir("sqlite");
    let profile = rivals::profiles("sqlite").unwrap()[0];
    let mut loaded = open("sqlite", profile, &dir.0);
    load(loaded.as_mut(), &schema, &rows).unwrap();

    // Someone else is reading from the log, so the checkpoint cannot empty it.
    let other = rusqlite::Connection::open(dir.0.join("data.sqlite")).unwrap();
    other.execute_batch("BEGIN").unwrap();
    let count: i64 = other
        .query_row("SELECT count(*) FROM t", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 100);
    let result = loaded.settle();
    let Err(Error::InvalidArgument(message)) = result else {
        panic!("{result:?}");
    };
    assert!(message.contains("checkpoint"), "{message}");

    // Once they are gone it settles, and the failed try did not count as settled.
    drop(other);
    settle_and_measure(loaded.as_mut(), "sqlite", &dir.0);
}

#[test]
#[ignore = "needs PostgreSQL 18"]
fn postgres_reports_what_its_server_uses() {
    let schema = main_schema();
    let rows = main_rows(&mut ChaCha8Rng::seed_from_u64(7), 10);
    let used = settings_after_a_load("postgres", "default", &schema, &rows);
    for (name, value) in [
        ("shared_buffers", "64MB"),
        ("listen_addresses", ""),
        ("default_toast_compression", "lz4"),
        ("max_wal_size", "16GB"),
        ("locale", "C"),
    ] {
        assert_eq!(used[name], value, "{name}");
    }
}
