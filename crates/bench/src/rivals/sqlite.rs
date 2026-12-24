//! SQLite as a rival: one table with a primary key, in write-ahead logging mode. The settings, the
//! types and their reasons are in `lab/rivals/sqlite.md`.

use super::rocksdb::{
    Output, Shape, check_profile, claim_dir, dir_bytes, failed, not_loaded, not_settled,
    push_bytes, push_floats, selected,
};
use super::{Rival, RivalOpts, RivalReader};
use base::{Batch, ColumnId, ColumnType, ColumnVector, Error, Result, TableSchema, Value};
use rusqlite::types::{Assign, ToSql, ValueRef};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params_from_iter};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// The settings tried, the default first: the page size, then whether the rows are kept in the
/// tree of the primary key.
pub const PROFILES: &[&str] = &[
    "4096-rowid",
    "4096-without-rowid",
    "8192-rowid",
    "8192-without-rowid",
    "16384-rowid",
    "16384-without-rowid",
];

const FILE: &str = "data.sqlite";
const TRANSACTION_ROWS: u64 = 10_000;
const SYNCHRONOUS: &str = "FULL";

pub(crate) fn open(opts: &RivalOpts) -> Result<Box<dyn Rival>> {
    let profile = check_profile("sqlite", PROFILES, &opts.profile)?;
    let (page, table) = profile.split_once('-').unwrap_or_default();
    Ok(Box::new(Sqlite {
        opts: opts.clone(),
        profile,
        page_bytes: page.parse().unwrap_or(4096),
        without_rowid: table == "without-rowid",
        store: None,
        settled: false,
    }))
}

struct Sqlite {
    opts: RivalOpts,
    profile: &'static str,
    page_bytes: u32,
    without_rowid: bool,
    store: Option<(Connection, Arc<Table>)>,
    settled: bool,
}

struct Table {
    shape: Shape,
    /// Whether the order of the rowids is the order of the keys, so a scan can walk the table.
    rowid_order: bool,
}

impl Table {
    fn select(&self, wanted: &[usize]) -> String {
        let names: Vec<String> = wanted.iter().map(|&at| name(&self.shape, at)).collect();
        // Rows are still counted when no column is asked for.
        let names = match names.is_empty() {
            true => "1".to_owned(),
            false => names.join(", "),
        };
        format!("SELECT {names} FROM t")
    }

    fn order(&self) -> String {
        match self.rowid_order {
            true => "rowid".to_owned(),
            false => key_list(&self.shape),
        }
    }
}

fn name(shape: &Shape, at: usize) -> String {
    format!("c{}", shape.columns.get(at).map_or(0, |c| c.0.0))
}

/// The key columns with their directions.
fn key_list(shape: &Shape) -> String {
    let columns: Vec<String> = shape
        .key
        .iter()
        .zip(&shape.desc)
        .map(|(&at, &desc)| match desc {
            true => format!("{} DESC", name(shape, at)),
            false => name(shape, at),
        })
        .collect();
    columns.join(", ")
}

/// How a column is declared, which fixes its affinity.
fn declared(ty: ColumnType) -> &'static str {
    match ty {
        ColumnType::Bool
        | ColumnType::I16
        | ColumnType::I32
        | ColumnType::I64
        | ColumnType::Date
        | ColumnType::Time
        | ColumnType::Timestamp
        | ColumnType::TimestampTz => "INTEGER",
        ColumnType::Decimal { precision, .. } if precision <= 18 => "INTEGER",
        ColumnType::F64 => "REAL",
        ColumnType::Text | ColumnType::Json => "TEXT",
        _ => "BLOB",
    }
}

impl Sqlite {
    /// The settings a new database needs before anything is written to it.
    fn configure(&self, conn: &Connection) -> Result<()> {
        conn.pragma_update(None, "page_size", self.page_bytes)
            .map_err(|e| sqlite("page_size", &e))?;
        let mode: String = conn
            .pragma_update_and_check(None, "journal_mode", "wal", |row| row.get(0))
            .map_err(|e| sqlite("journal_mode", &e))?;
        if mode != "wal" {
            return Err(failed("sqlite", "journal_mode", "not in WAL mode"));
        }
        conn.pragma_update(None, "synchronous", SYNCHRONOUS)
            .map_err(|e| sqlite("synchronous", &e))?;
        tune(conn, &self.opts)
    }

    /// The settings of a database, read back from a connection to it.
    fn read_back(conn: &Connection) -> Result<BTreeMap<String, String>> {
        let mut settings = BTreeMap::new();
        for pragma in [
            "page_size",
            "journal_mode",
            "synchronous",
            "cache_size",
            "mmap_size",
            "threads",
            "auto_vacuum",
            "encoding",
            "wal_autocheckpoint",
            "page_count",
            "freelist_count",
        ] {
            let value = conn
                .pragma_query_value(None, pragma, |row| {
                    Ok(match row.get_ref(0)? {
                        ValueRef::Integer(v) => v.to_string(),
                        ValueRef::Text(v) => String::from_utf8_lossy(v).into_owned(),
                        _ => String::new(),
                    })
                })
                .map_err(|e| sqlite("pragma", &e))?;
            settings.insert(pragma.to_owned(), value);
        }
        Ok(settings)
    }

    /// Before a load there is no database, so one is made with the same settings, read and
    /// removed.
    fn probe(&self) -> Result<BTreeMap<String, String>> {
        static PROBES: AtomicU64 = AtomicU64::new(0);
        let probe = std::env::temp_dir().join(format!(
            "rival-probe-sqlite-{}-{}",
            std::process::id(),
            PROBES.fetch_add(1, Ordering::Relaxed)
        ));
        claim_dir(&probe)?;
        let read = Connection::open(probe.join(FILE))
            .map_err(|e| sqlite("open", &e))
            .and_then(|conn| {
                self.configure(&conn)?;
                Sqlite::read_back(&conn)
            });
        let _ = std::fs::remove_dir_all(&probe);
        read
    }
}

/// The settings of a connection, for the writer and for each reader.
fn tune(conn: &Connection, opts: &RivalOpts) -> Result<()> {
    if opts.cache_bytes > 0 {
        // A negative number is a size in KiB.
        let kib = i64::try_from((opts.cache_bytes / 1024).max(1)).unwrap_or(i64::MAX);
        conn.pragma_update(None, "cache_size", -kib)
            .map_err(|e| sqlite("cache_size", &e))?;
    }
    if opts.threads > 0 {
        // The threads a statement may start beside its own.
        let helpers = i64::try_from(opts.threads - 1).unwrap_or(i64::MAX);
        conn.pragma_update(None, "threads", helpers)
            .map_err(|e| sqlite("threads", &e))?;
    }
    Ok(())
}

impl Rival for Sqlite {
    fn name(&self) -> &'static str {
        "sqlite"
    }

    fn version(&self) -> Result<String> {
        Ok(rusqlite::version().to_owned())
    }

    fn settings(&self) -> Result<BTreeMap<String, String>> {
        let mut settings = match &self.store {
            Some((conn, _)) => {
                let mut settings = Sqlite::read_back(conn)?;
                let without_rowid: bool = conn
                    .query_row(
                        "SELECT wr FROM pragma_table_list WHERE name = 't'",
                        [],
                        |row| row.get(0),
                    )
                    .map_err(|e| sqlite("table_list", &e))?;
                settings.insert("without_rowid".to_owned(), without_rowid.to_string());
                settings
            }
            None => {
                let mut settings = self.probe()?;
                settings.insert("without_rowid".to_owned(), self.without_rowid.to_string());
                settings
            }
        };
        for (name, value) in [
            ("profile", self.profile.to_owned()),
            ("transaction_rows", TRANSACTION_ROWS.to_string()),
            ("prepared_statements", "true".to_owned()),
        ] {
            settings.insert(name.to_owned(), value);
        }
        Ok(settings)
    }

    fn load(
        &mut self,
        schema: &TableSchema,
        rows: &mut dyn Iterator<Item = Result<Batch>>,
    ) -> Result<u64> {
        let shape = Shape::new(schema)?;
        claim_dir(&self.opts.dir)?;
        let conn = Connection::open(self.opts.dir.join(FILE)).map_err(|e| sqlite("open", &e))?;
        self.configure(&conn)?;

        // One integer key in ascending order can be the rowid itself.
        let is_rowid = !self.without_rowid
            && shape.key.len() == 1
            && shape.desc == [false]
            && shape
                .key_types()
                .iter()
                .all(|&ty| declared(ty) == "INTEGER");
        let mut columns: Vec<String> = shape
            .columns
            .iter()
            .enumerate()
            .map(|(at, &(_, ty, nullable))| {
                let rule = if is_rowid && shape.key.contains(&at) {
                    " PRIMARY KEY"
                } else if !nullable {
                    " NOT NULL"
                } else {
                    ""
                };
                format!("{} {}{rule}", name(&shape, at), declared(ty))
            })
            .collect();
        if !is_rowid {
            columns.push(format!("PRIMARY KEY ({})", key_list(&shape)));
        }
        let kind = match self.without_rowid {
            true => " WITHOUT ROWID",
            false => "",
        };
        conn.execute_batch(&format!("CREATE TABLE t ({}){kind}", columns.join(", ")))
            .map_err(|e| sqlite("create table", &e))?;

        let marks = vec!["?"; shape.columns.len()].join(", ");
        let insert = format!("INSERT INTO t VALUES ({marks})");
        conn.execute_batch("BEGIN")
            .map_err(|e| sqlite("begin", &e))?;
        let mut count = 0;
        let mut row = Vec::new();
        for batch in rows {
            let batch = batch?;
            shape.check_batch(&batch)?;
            let mut statement = conn
                .prepare_cached(&insert)
                .map_err(|e| sqlite("prepare", &e))?;
            for at in selected(&batch) {
                shape.read_row(&batch, at, &mut row)?;
                for (i, value) in row.iter().enumerate() {
                    statement
                        .raw_bind_parameter(i + 1, bind(shape.ty(i), value)?)
                        .map_err(|e| sqlite("bind", &e))?;
                }
                statement.raw_execute().map_err(|e| sqlite("insert", &e))?;
                count += 1;
                if count % TRANSACTION_ROWS == 0 {
                    conn.execute_batch("COMMIT; BEGIN")
                        .map_err(|e| sqlite("commit", &e))?;
                }
            }
        }
        conn.execute_batch("COMMIT")
            .map_err(|e| sqlite("commit", &e))?;
        let table = Table {
            shape,
            rowid_order: !self.without_rowid,
        };
        self.store = Some((conn, Arc::new(table)));
        Ok(count)
    }

    fn settle(&mut self) -> Result<()> {
        let (conn, _) = self.store.as_ref().ok_or_else(not_loaded)?;
        if self.settled {
            return Ok(());
        }
        conn.execute_batch("ANALYZE; VACUUM")
            .map_err(|e| sqlite("analyze and vacuum", &e))?;
        let busy: i64 = conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))
            .map_err(|e| sqlite("checkpoint", &e))?;
        if busy != 0 {
            return Err(failed("sqlite", "checkpoint", "busy"));
        }
        self.settled = true;
        Ok(())
    }

    fn size_on_disk(&self) -> Result<u64> {
        if !self.settled {
            return Err(not_settled());
        }
        dir_bytes(&self.opts.dir, &|_| false)
    }

    fn reader(&self) -> Result<Box<dyn RivalReader>> {
        let (_, table) = self.store.as_ref().ok_or_else(not_loaded)?;
        let path: PathBuf = self.opts.dir.join(FILE);
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags).map_err(|e| sqlite("open", &e))?;
        tune(&conn, &self.opts)?;
        Ok(Box::new(SqliteReader {
            conn,
            table: table.clone(),
        }))
    }
}

struct SqliteReader {
    conn: Connection,
    table: Arc<Table>,
}

impl RivalReader for SqliteReader {
    fn point_read(&mut self, key: &[Value], columns: &[ColumnId]) -> Result<Option<Vec<Value>>> {
        let shape = &self.table.shape;
        let wanted = shape.positions(columns)?;
        shape.check_key(key)?;
        let filter: Vec<String> = shape
            .key
            .iter()
            .map(|&at| format!("{} = ?", name(shape, at)))
            .collect();
        let sql = format!(
            "{} WHERE {}",
            self.table.select(&wanted),
            filter.join(" AND ")
        );
        let mut statement = self
            .conn
            .prepare_cached(&sql)
            .map_err(|e| sqlite("prepare", &e))?;
        let bound = key
            .iter()
            .zip(&shape.key)
            .map(|(value, &at)| bind(shape.ty(at), value))
            .collect::<Result<Vec<_>>>()?;
        let row = statement
            .query_row(params_from_iter(bound), |row| {
                let mut values = Vec::with_capacity(wanted.len());
                for (i, &at) in wanted.iter().enumerate() {
                    values.push(value(shape.ty(at), row.get_ref(i)?, 0));
                }
                Ok(values)
            })
            .optional()
            .map_err(|e| sqlite("point read", &e))?;
        row.map(|values| values.into_iter().collect()).transpose()
    }

    fn scan(
        &mut self,
        columns: &[ColumnId],
        each: &mut dyn FnMut(&Batch) -> Result<()>,
    ) -> Result<u64> {
        let shape = &self.table.shape;
        let wanted = shape.positions(columns)?;
        let sql = format!(
            "{} ORDER BY {}",
            self.table.select(&wanted),
            self.table.order()
        );
        let mut statement = self
            .conn
            .prepare_cached(&sql)
            .map_err(|e| sqlite("prepare", &e))?;
        let mut rows = statement.query([]).map_err(|e| sqlite("scan", &e))?;
        let mut out = Output::new(shape, &wanted, each);
        let mut number = 0;
        while let Some(row) = rows.next().map_err(|e| sqlite("scan", &e))? {
            for (i, (column, &at)) in out.columns.iter_mut().zip(&wanted).enumerate() {
                push(column, shape.ty(at), row, i, number)?;
            }
            out.add_rows(1)?;
            number += 1;
        }
        out.finish()
    }
}

/// A parameter: borrowed from our value, or bytes made for it.
enum Bound<'a> {
    Ref(ValueRef<'a>),
    Blob(Vec<u8>),
}

impl ToSql for Bound<'_> {
    fn to_sql(&self, assign: Assign) -> rusqlite::Result<()> {
        match self {
            Bound::Ref(value) => value.to_sql(assign),
            Bound::Blob(bytes) => ValueRef::Blob(bytes).to_sql(assign),
        }
    }
}

/// Our value as SQLite stores it.
fn bind(ty: ColumnType, value: &Value) -> Result<Bound<'_>> {
    let integer = |v: i64| Bound::Ref(ValueRef::Integer(v));
    Ok(match value {
        Value::Null => Bound::Ref(ValueRef::Null),
        Value::Bool(v) => integer(i64::from(*v)),
        Value::I16(v) => integer(i64::from(*v)),
        Value::I32(v) | Value::Date(v) => integer(i64::from(*v)),
        Value::I64(v) | Value::Time(v) | Value::Timestamp(v) | Value::TimestampTz(v) => integer(*v),
        Value::Decimal(v) if declared(ty) == "INTEGER" => {
            let too_wide = |_| Error::InvalidArgument("a decimal wider than its column".to_owned());
            integer(i64::try_from(*v).map_err(too_wide)?)
        }
        // Big-endian with the sign turned, so that bytes compare as the numbers do.
        Value::Decimal(v) => Bound::Blob((*v as u128 ^ (1 << 127)).to_be_bytes().to_vec()),
        // SQLite has floats of 8 bytes only, so one of 4 is kept as its bytes.
        Value::F32(v) => Bound::Blob(v.to_le_bytes().to_vec()),
        // SQLite stores NaN as null and -0 as the integer 0, so both are kept as their bytes.
        Value::F64(v) if v.is_nan() || (*v == 0.0 && v.is_sign_negative()) => {
            Bound::Blob(v.to_le_bytes().to_vec())
        }
        Value::F64(v) => Bound::Ref(ValueRef::Real(*v)),
        Value::Uuid(v) => Bound::Ref(ValueRef::Blob(v)),
        Value::Text(v) | Value::Json(v) => Bound::Ref(ValueRef::Text(v.as_bytes())),
        Value::Bytes(v) => Bound::Ref(ValueRef::Blob(v)),
        Value::Vector(v) => Bound::Blob(v.iter().flat_map(|x| x.to_le_bytes()).collect()),
        _ => return Err(Error::NotSupported("a type that no rival takes")),
    })
}

/// What SQLite stored, as our value. The bytes come from disk.
fn value(ty: ColumnType, stored: ValueRef<'_>, row: u64) -> Result<Value> {
    let bad = || corrupt_row(row);
    let integer = || match stored {
        ValueRef::Integer(v) => Ok(v),
        _ => Err(bad()),
    };
    let blob = || match stored {
        ValueRef::Blob(v) => Ok(v),
        _ => Err(bad()),
    };
    let text = || match stored {
        ValueRef::Text(v) => std::str::from_utf8(v).map_err(|_| bad()),
        _ => Err(bad()),
    };
    let int = || i32::try_from(integer()?).map_err(|_| bad());
    if stored == ValueRef::Null {
        return Ok(Value::Null);
    }
    Ok(match ty {
        ColumnType::Bool => Value::Bool(match integer()? {
            0 => false,
            1 => true,
            _ => return Err(bad()),
        }),
        ColumnType::I16 => Value::I16(i16::try_from(integer()?).map_err(|_| bad())?),
        ColumnType::I32 => Value::I32(int()?),
        ColumnType::Date => Value::Date(int()?),
        ColumnType::I64 => Value::I64(integer()?),
        ColumnType::Time => Value::Time(integer()?),
        ColumnType::Timestamp => Value::Timestamp(integer()?),
        ColumnType::TimestampTz => Value::TimestampTz(integer()?),
        ColumnType::Decimal { .. } if declared(ty) == "INTEGER" => {
            Value::Decimal(i128::from(integer()?))
        }
        ColumnType::Decimal { .. } => {
            let bytes = blob()?.try_into().map_err(|_| bad())?;
            Value::Decimal((u128::from_be_bytes(bytes) ^ (1 << 127)) as i128)
        }
        ColumnType::F32 => Value::F32(f32::from_le_bytes(blob()?.try_into().map_err(|_| bad())?)),
        ColumnType::F64 => match stored {
            ValueRef::Real(v) => Value::F64(v),
            _ => Value::F64(f64::from_le_bytes(blob()?.try_into().map_err(|_| bad())?)),
        },
        ColumnType::Uuid => Value::Uuid(blob()?.try_into().map_err(|_| bad())?),
        ColumnType::Text => Value::Text(text()?.into()),
        ColumnType::Json => Value::Json(text()?.into()),
        ColumnType::Bytes => Value::Bytes(blob()?.into()),
        ColumnType::Vector { dims } => {
            let (floats, rest) = blob()?.as_chunks::<4>();
            if floats.len() != usize::from(dims) || !rest.is_empty() {
                return Err(bad());
            }
            Value::Vector(floats.iter().map(|x| f32::from_le_bytes(*x)).collect())
        }
        _ => return Err(bad()),
    })
}

/// Adds column `i` of a row to a batch, without a copy of its own for text and vectors.
fn push(
    column: &mut ColumnVector,
    ty: ColumnType,
    row: &Row<'_>,
    i: usize,
    number: u64,
) -> Result<()> {
    let stored = row.get_ref(i).map_err(|e| sqlite("scan", &e))?;
    match (ty, stored) {
        (ColumnType::Text | ColumnType::Json, ValueRef::Text(v))
        | (ColumnType::Bytes, ValueRef::Blob(v)) => push_bytes(column, v),
        (ColumnType::Vector { .. }, ValueRef::Blob(v)) => {
            let floats = v.as_chunks::<4>().0;
            push_floats(column, floats.iter().map(|x| f32::from_le_bytes(*x)))
        }
        _ => column.push(&value(ty, stored, number)?),
    }
}

fn corrupt_row(row: u64) -> Error {
    Error::Corrupt {
        what: "rival row",
        file: "sqlite".into(),
        offset: row,
    }
}

fn sqlite(op: &str, error: &rusqlite::Error) -> Error {
    // The code only: a message can quote the statement or a value.
    let why = match error {
        rusqlite::Error::SqliteFailure(failure, _) => format!("code {}", failure.extended_code),
        _ => "library error".to_owned(),
    };
    failed("sqlite", op, why)
}
