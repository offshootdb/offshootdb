//! DuckDB as a rival: one table without an index, filled through the appender. The settings, the
//! types and their reasons are in `lab/rivals/duckdb.md`.

use super::parquet::{MinusInfinity, append_batch, unix_days, unix_micros};
use super::rocksdb::{
    Output, Shape, check_profile, claim_dir, dir_bytes, failed, invalid, not_loaded, not_settled,
    selected,
};
use super::{Rival, RivalOpts, RivalReader};
use base::{Batch, ColumnId, ColumnType, Error, Result, TableSchema, Value};
use duckdb::types::{Decimal, TimeUnit, Value as Duck};
use duckdb::{Config, Connection, appender_params_from_iter, params_from_iter};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

/// One: DuckDB has no settings to try for this table.
pub const PROFILES: &[&str] = &["default"];

const FILE: &str = "data.duckdb";
/// DuckDB's own guide asks for at least this much memory for each thread.
const MEMORY_PER_THREAD: u64 = 125_000_000;
/// DuckDB writes minus infinity as the negated maximum, not as the minimum.
const MINUS_INFINITY: MinusInfinity = MinusInfinity {
    days: -i32::MAX,
    micros: -i64::MAX,
};

pub(crate) fn open(opts: &RivalOpts) -> Result<Box<dyn Rival>> {
    check_profile("duckdb", PROFILES, &opts.profile)?;
    Ok(Box::new(DuckDb {
        opts: opts.clone(),
        store: None,
        settled: false,
    }))
}

struct DuckDb {
    opts: RivalOpts,
    store: Option<Store>,
    settled: bool,
}

struct Store {
    conn: Connection,
    shape: Arc<Shape>,
    /// Every reader holds a clone: settle closes the database, which none may outlive.
    readers: Arc<()>,
}

impl DuckDb {
    fn path(&self) -> PathBuf {
        self.opts.dir.join(FILE)
    }

    fn config(&self) -> Result<Config> {
        let mut settings = vec![
            ("autoinstall_known_extensions", "false".to_owned()),
            ("autoload_known_extensions", "false".to_owned()),
            ("storage_compatibility_version", "latest".to_owned()),
            // Results keep uuid as 16 bytes instead of text.
            ("arrow_lossless_conversion", "true".to_owned()),
        ];
        let threads = self.opts.threads as u64;
        if threads > 0 {
            settings.push(("threads", threads.to_string()));
        }
        if self.opts.cache_bytes > 0 {
            let floor = MEMORY_PER_THREAD * threads.max(1);
            let bytes = self.opts.cache_bytes.max(floor);
            settings.push(("max_memory", format!("{}KB", bytes.div_ceil(1000))));
        }
        let mut config = Config::default();
        for (name, value) in settings {
            config = config.with(name, value).map_err(|e| duck(name, &e))?;
        }
        Ok(config)
    }

    fn connect(&self) -> Result<Connection> {
        Connection::open_with_flags(self.path(), self.config()?).map_err(|e| duck("open", &e))
    }

    /// The connection to the database, or before a load to one in memory with the same settings.
    fn with_connection<T>(&self, then: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        match &self.store {
            Some(store) => then(&store.conn),
            None => {
                let conn = Connection::open_in_memory_with_flags(self.config()?)
                    .map_err(|e| duck("open", &e))?;
                then(&conn)
            }
        }
    }
}

/// The type a column is declared as.
fn declared(ty: ColumnType) -> Result<String> {
    Ok(match ty {
        ColumnType::Bool => "BOOLEAN",
        ColumnType::I16 => "SMALLINT",
        ColumnType::I32 => "INTEGER",
        ColumnType::I64 => "BIGINT",
        ColumnType::F32 => "FLOAT",
        ColumnType::F64 => "DOUBLE",
        ColumnType::Decimal { precision, scale } => {
            return Ok(format!("DECIMAL({precision}, {scale})"));
        }
        ColumnType::Date => "DATE",
        ColumnType::Time => "TIME",
        ColumnType::Timestamp => "TIMESTAMP",
        ColumnType::TimestampTz => "TIMESTAMPTZ",
        ColumnType::Uuid => "UUID",
        ColumnType::Text | ColumnType::Json => "VARCHAR",
        ColumnType::Bytes => "BLOB",
        ColumnType::Vector { dims } => return Ok(format!("FLOAT[{dims}]")),
        _ => return Err(Error::NotSupported("a type that no rival takes")),
    }
    .to_owned())
}

/// Our value as DuckDB takes it.
fn bind(ty: ColumnType, value: Value) -> Result<Duck> {
    let micros = TimeUnit::Microsecond;
    Ok(match value {
        Value::Null => Duck::Null,
        Value::Bool(v) => Duck::Boolean(v),
        Value::I16(v) => Duck::SmallInt(v),
        Value::I32(v) => Duck::Int(v),
        Value::I64(v) => Duck::BigInt(v),
        Value::F32(v) => Duck::Float(v),
        Value::F64(v) => Duck::Double(v),
        Value::Decimal(v) => {
            let ColumnType::Decimal { precision, scale } = ty else {
                return Err(invalid("a decimal for a column of another type"));
            };
            Duck::Decimal(
                Decimal::new(precision, scale, v)
                    .map_err(|_| invalid("a decimal wider than its column"))?,
            )
        }
        Value::Date(v) => Duck::Date32(unix_days(v, MINUS_INFINITY)?),
        Value::Time(v) => Duck::Time64(micros, v),
        Value::Timestamp(v) | Value::TimestampTz(v) => {
            Duck::Timestamp(micros, unix_micros(v, MINUS_INFINITY)?)
        }
        // The crate has no value of this type; DuckDB reads the text form into its 16 bytes.
        Value::Uuid(v) => Duck::Text(uuid_text(v)),
        Value::Text(v) | Value::Json(v) => Duck::Text(v.into()),
        Value::Bytes(v) => Duck::Blob(v.into()),
        Value::Vector(v) => Duck::Array(v.iter().map(|&x| Duck::Float(x)).collect()),
        _ => return Err(Error::NotSupported("a type that no rival takes")),
    })
}

fn uuid_text(bytes: [u8; 16]) -> String {
    let all = u128::from_be_bytes(bytes);
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        (all >> 96) as u32,
        (all >> 80) as u16,
        (all >> 64) as u16,
        (all >> 48) as u16,
        all & 0xFFFF_FFFF_FFFF
    )
}

fn name(shape: &Shape, at: usize) -> String {
    format!("c{}", shape.columns.get(at).map_or(0, |c| c.0.0))
}

fn select(shape: &Shape, wanted: &[usize]) -> String {
    let names: Vec<String> = wanted.iter().map(|&at| name(shape, at)).collect();
    // Rows are still counted when no column is asked for.
    let names = match names.is_empty() {
        true => "true".to_owned(),
        false => names.join(", "),
    };
    format!("SELECT {names} FROM t")
}

/// Runs a query and hands its rows on in our batches. `wanted` names the columns selected.
fn run(
    conn: &Connection,
    shape: &Shape,
    wanted: &[usize],
    sql: &str,
    values: Vec<Duck>,
    each: &mut dyn FnMut(&Batch) -> Result<()>,
) -> Result<u64> {
    let mut statement = conn.prepare_cached(sql).map_err(|e| duck("prepare", &e))?;
    let batches = statement
        .stream_arrow(params_from_iter(values))
        .map_err(|e| duck("query", &e))?;
    let mut out = Output::new(shape, wanted, each);
    // The batch holds the selected columns in the order asked, each of them once or more.
    let mut in_batch = wanted.to_vec();
    in_batch.sort_unstable();
    in_batch.dedup();
    for batch in batches {
        let batch = batch.map_err(|e| duck("query", &e))?;
        if wanted.is_empty() {
            let mut left = batch.num_rows();
            while left > 0 {
                let rows = left.min(out.room());
                left -= rows;
                out.add_rows(rows)?;
            }
            continue;
        }
        let order: Vec<usize> = in_batch
            .iter()
            .filter_map(|at| wanted.iter().position(|w| w == at))
            .collect();
        let batch = batch
            .project(&order)
            .map_err(|_| failed("duckdb", "query", "arrow error"))?;
        append_batch(&mut out, shape, wanted, &in_batch, &batch, MINUS_INFINITY)?;
    }
    out.finish()
}

impl Rival for DuckDb {
    fn name(&self) -> &'static str {
        "duckdb"
    }

    fn version(&self) -> Result<String> {
        self.with_connection(|conn| conn.version().map_err(|e| duck("version", &e)))
    }

    fn settings(&self) -> Result<BTreeMap<String, String>> {
        self.with_connection(|conn| {
            let text = |sql: &str| -> Result<String> {
                conn.query_row(sql, [], |row| row.get(0))
                    .map_err(|e| duck("settings", &e))
            };
            let mut settings = BTreeMap::new();
            for name in [
                "threads",
                "memory_limit",
                "preserve_insertion_order",
                "autoinstall_known_extensions",
                "autoload_known_extensions",
                "storage_compatibility_version",
                "arrow_lossless_conversion",
                "checkpoint_threshold",
                "force_compression",
            ] {
                let sql = format!("SELECT current_setting('{name}')::VARCHAR");
                settings.insert(name.to_owned(), text(&sql)?);
            }
            settings.insert("profile".to_owned(), "default".to_owned());
            settings.insert("primary_key".to_owned(), "none".to_owned());
            settings.insert("load".to_owned(), "appender".to_owned());
            if self.store.is_some() {
                for (name, sql) in [
                    (
                        "storage_version",
                        "SELECT tags['storage_version'] FROM duckdb_databases() \
                         WHERE database_name = current_database()",
                    ),
                    (
                        "file_block_size",
                        "SELECT block_size::VARCHAR FROM pragma_database_size()",
                    ),
                    (
                        "file_free_blocks",
                        "SELECT free_blocks::VARCHAR FROM pragma_database_size()",
                    ),
                    (
                        "file_compressions",
                        "SELECT string_agg(DISTINCT compression, ' ' ORDER BY compression) \
                         FROM pragma_storage_info('t')",
                    ),
                ] {
                    // A table without rows has no compression to report.
                    let value: Option<String> = conn
                        .query_row(sql, [], |row| row.get(0))
                        .map_err(|e| duck("settings", &e))?;
                    settings.insert(name.to_owned(), value.unwrap_or_default());
                }
            }
            Ok(settings)
        })
    }

    fn load(
        &mut self,
        schema: &TableSchema,
        rows: &mut dyn Iterator<Item = Result<Batch>>,
    ) -> Result<u64> {
        let shape = Shape::new(schema)?;
        let columns = (0..shape.columns.len())
            .map(|at| Ok(format!("{} {}", name(&shape, at), declared(shape.ty(at))?)))
            .collect::<Result<Vec<_>>>()?;
        claim_dir(&self.opts.dir)?;
        let conn = self.connect()?;
        conn.execute_batch(&format!("CREATE TABLE t ({})", columns.join(", ")))
            .map_err(|e| duck("create table", &e))?;
        let mut count = 0;
        {
            let mut appender = conn.appender("t").map_err(|e| duck("appender", &e))?;
            let mut row = Vec::new();
            for batch in rows {
                let batch = batch?;
                shape.check_batch(&batch)?;
                for at in selected(&batch) {
                    shape.read_row(&batch, at, &mut row)?;
                    let values = row
                        .drain(..)
                        .enumerate()
                        .map(|(i, value)| bind(shape.ty(i), value))
                        .collect::<Result<Vec<_>>>()?;
                    appender
                        .append_row(appender_params_from_iter(values))
                        .map_err(|e| duck("append", &e))?;
                    count += 1;
                }
            }
            appender.flush().map_err(|e| duck("flush", &e))?;
        }
        self.store = Some(Store {
            conn,
            shape: Arc::new(shape),
            readers: Arc::default(),
        });
        Ok(count)
    }

    fn settle(&mut self) -> Result<()> {
        let store = self.store.as_ref().ok_or_else(not_loaded)?;
        if self.settled {
            return Ok(());
        }
        if Arc::strong_count(&store.readers) > 1 {
            return Err(invalid("drop the readers before settle"));
        }
        store
            .conn
            .execute_batch("FORCE CHECKPOINT")
            .map_err(|e| duck("checkpoint", &e))?;
        // Close, so that nothing stays only in memory, and open again.
        if let Some(Store {
            conn,
            shape,
            readers,
        }) = self.store.take()
        {
            conn.close().map_err(|(_, e)| duck("close", &e))?;
            self.store = Some(Store {
                conn: self.connect()?,
                shape,
                readers,
            });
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
        let store = self.store.as_ref().ok_or_else(not_loaded)?;
        Ok(Box::new(DuckReader {
            conn: store.conn.try_clone().map_err(|e| duck("connect", &e))?,
            shape: store.shape.clone(),
            _reader: store.readers.clone(),
        }))
    }
}

struct DuckReader {
    conn: Connection,
    shape: Arc<Shape>,
    _reader: Arc<()>,
}

impl RivalReader for DuckReader {
    fn point_read(&mut self, key: &[Value], columns: &[ColumnId]) -> Result<Option<Vec<Value>>> {
        let shape = &self.shape;
        let wanted = shape.positions(columns)?;
        shape.check_key(key)?;
        let mut filter = Vec::new();
        let mut values = Vec::new();
        for (value, &at) in key.iter().zip(&shape.key) {
            let ty = shape.ty(at);
            filter.push(format!(
                "{} = CAST(? AS {})",
                name(shape, at),
                declared(ty)?
            ));
            values.push(bind(ty, value.clone())?);
        }
        let sql = format!("{} WHERE {}", select(shape, &wanted), filter.join(" AND "));
        let mut found = None;
        run(&self.conn, shape, &wanted, &sql, values, &mut |batch| {
            let row = batch.columns.iter().map(|c| c.get(0));
            found = Some(row.collect::<Result<Vec<_>>>()?);
            Ok(())
        })?;
        Ok(found)
    }

    fn scan(
        &mut self,
        columns: &[ColumnId],
        each: &mut dyn FnMut(&Batch) -> Result<()>,
    ) -> Result<u64> {
        let wanted = self.shape.positions(columns)?;
        // No ORDER BY: DuckDB keeps the order of insertion, which is the order of the keys.
        let sql = select(&self.shape, &wanted);
        run(&self.conn, &self.shape, &wanted, &sql, Vec::new(), each)
    }
}

fn duck(op: &str, error: &duckdb::Error) -> Error {
    // Only the class DuckDB puts first: the rest of a message can quote a value.
    let message = error.to_string();
    let class = message
        .split_once(':')
        .map(|(class, _)| class)
        .filter(|class| class.ends_with("Error") && class.len() < 40)
        .unwrap_or("library error");
    failed("duckdb", op, class)
}
