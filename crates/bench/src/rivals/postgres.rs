//! PostgreSQL 18 as a rival: a server of its own in the rival's folder, reached over a Unix socket.
//! It is stopped when the rival and its readers are dropped. The settings, the types and their
//! reasons are in `lab/rivals/postgres.md`.

use super::rocksdb::{
    Output, Shape, check_profile, claim_dir, failed, invalid, io_error, not_loaded, not_settled,
    push_bytes, push_floats, selected,
};
use super::{Rival, RivalOpts, RivalReader};
use base::{Batch, ColumnId, ColumnType, ColumnVector, Error, Result, TableSchema, Value};
use postgres::types::private::BytesMut;
use postgres::types::{FromSql, IsNull, ToSql, Type, to_sql_checked};
use postgres::{Client, NoTls, Statement};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

/// One: the settings below are what an expert would take for a bulk-loaded table.
pub const PROFILES: &[&str] = &["default"];

const MAJOR: u32 = 18;
const PORT: u16 = 5432;
const USER: &str = "postgres";
/// The name of a Unix socket holds at most this many bytes on macOS; Linux allows four more.
const SOCKET_PATH_BYTES: usize = 103;
/// The smallest `shared_buffers` PostgreSQL takes.
const MIN_SHARED_BUFFERS_KIB: u64 = 128;
const COPY_HEADER: &[u8] = b"PGCOPY\n\xff\r\n\0\0\0\0\0\0\0\0\0";
/// The id PostgreSQL gives `real`, which an array names for its elements.
const FLOAT4_OID: i32 = 700;
/// Longer than any field of a row we load.
const MAX_FIELD_BYTES: usize = 1 << 30;

pub(crate) fn open(opts: &RivalOpts) -> Result<Box<dyn Rival>> {
    check_profile("postgres", PROFILES, &opts.profile)?;
    let version = server_version(&opts.postgres_bin)?;
    Ok(Box::new(Postgres {
        opts: opts.clone(),
        version,
        store: None,
        settled: false,
    }))
}

struct Postgres {
    opts: RivalOpts,
    /// What `postgres --version` says after its name.
    version: String,
    store: Option<Store>,
    settled: bool,
}

struct Store {
    /// Declared before the server, so that it is closed before the server stops.
    client: RefCell<Client>,
    server: Arc<Server>,
    shape: Arc<Shape>,
}

/// A running server. Dropping the last handle stops it.
struct Server {
    bin: PathBuf,
    data: PathBuf,
    socket_dir: PathBuf,
}

impl Server {
    fn connect(&self) -> Result<Client> {
        postgres::Config::new()
            .host_path(&self.socket_dir)
            .port(PORT)
            .user(USER)
            .dbname(USER)
            .connect(NoTls)
            .map_err(|e| pg("connect", &e))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // Nothing to hand an error to; a server that never started makes this a failure.
        let _ = Command::new(self.bin.join("pg_ctl"))
            .args(["stop", "-w", "-m", "fast", "-D"])
            .arg(&self.data)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// The version of the `postgres` program in `bin`, which must be of major version 18.
fn server_version(bin: &Path) -> Result<String> {
    if bin.as_os_str().is_empty() {
        return Err(invalid(
            "postgres needs the folder of the PostgreSQL 18 programs",
        ));
    }
    let program = bin.join("postgres");
    let output = Command::new(&program)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .map_err(io_error("run", &program))?;
    check_version(&String::from_utf8_lossy(&output.stdout))
}

/// Takes `postgres (PostgreSQL) 18.1 (...)` to `18.1 (...)`, and refuses other major versions.
fn check_version(line: &str) -> Result<String> {
    let version = line
        .split_once("(PostgreSQL)")
        .map(|(_, rest)| rest.trim())
        .ok_or_else(|| invalid("that `postgres` program is not PostgreSQL"))?;
    let digits: String = version.chars().take_while(char::is_ascii_digit).collect();
    match digits.parse::<u32>() {
        Ok(MAJOR) => Ok(version.to_owned()),
        Ok(other) => Err(Error::InvalidArgument(format!(
            "PostgreSQL {MAJOR} is needed, and this is version {other}"
        ))),
        Err(_) => Err(invalid("that `postgres` program states no version")),
    }
}

/// PostgreSQL refuses to run as root, and says so only deep in its own output.
fn refuse_root(uid: u32) -> Result<()> {
    match uid {
        0 => Err(invalid(
            "PostgreSQL does not run as root: run this as another user",
        )),
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn owner(path: &Path) -> Result<u32> {
    use std::os::unix::fs::MetadataExt;
    Ok(std::fs::metadata(path)
        .map_err(io_error("stat", path))?
        .uid())
}

#[cfg(not(unix))]
fn owner(_: &Path) -> Result<u32> {
    Err(Error::NotSupported("PostgreSQL as a rival outside Unix"))
}

impl Postgres {
    /// The lines added to `postgresql.conf`. The socket folder is left out of what is reported.
    fn configuration(&self) -> Vec<(&'static str, String)> {
        let mut lines = vec![
            ("listen_addresses", String::new()),
            ("port", PORT.to_string()),
            ("unix_socket_permissions", "0700".to_owned()),
            ("default_toast_compression", "lz4".to_owned()),
            ("max_wal_size", "16GB".to_owned()),
            ("wal_level", "minimal".to_owned()),
            ("max_wal_senders", "0".to_owned()),
            ("autovacuum", "off".to_owned()),
            ("maintenance_work_mem", "1GB".to_owned()),
            ("synchronize_seqscans", "off".to_owned()),
            ("logging_collector", "off".to_owned()),
        ];
        if self.opts.cache_bytes > 0 {
            let kib = (self.opts.cache_bytes / 1024).max(MIN_SHARED_BUFFERS_KIB);
            lines.push(("shared_buffers", format!("{kib}kB")));
        }
        if self.opts.threads > 0 {
            let threads = self.opts.threads;
            lines.push(("max_worker_processes", threads.max(8).to_string()));
            lines.push(("max_parallel_workers", threads.to_string()));
            // The workers that help the leader of an index build.
            lines.push((
                "max_parallel_maintenance_workers",
                (threads - 1).to_string(),
            ));
        }
        lines
    }

    /// Makes a server in the folder, which must be empty, and starts it.
    fn start(&self) -> Result<Arc<Server>> {
        claim_dir(&self.opts.dir)?;
        let dir =
            std::path::absolute(&self.opts.dir).map_err(io_error("resolve", &self.opts.dir))?;
        let socket = dir.join(format!(".s.PGSQL.{PORT}"));
        if socket.as_os_str().len() > SOCKET_PATH_BYTES {
            return Err(Error::InvalidArgument(format!(
                "the folder's path is too long for a Unix socket: {} bytes of {SOCKET_PATH_BYTES}",
                socket.as_os_str().len()
            )));
        }
        let socket_dir = dir
            .to_str()
            .ok_or_else(|| invalid("the folder's path is not UTF-8"))?;
        let data = dir.join("data");
        std::fs::create_dir(&data).map_err(io_error("create", &data))?;
        refuse_root(owner(&data)?)?;

        let bin = &self.opts.postgres_bin;
        let initdb = bin.join("initdb");
        let output = Command::new(&initdb)
            .arg("-D")
            .arg(&data)
            .args(["-U", USER, "--auth=trust", "--encoding=UTF8", "--locale=C"])
            .arg("--no-instructions")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .output()
            .map_err(io_error("run", &initdb))?;
        if !output.status.success() {
            // There are no rows yet, so the message can hold none.
            let said = last_lines(&String::from_utf8_lossy(&output.stderr));
            return Err(failed("postgres", "initdb", said));
        }

        let mut lines = self.configuration();
        lines.push(("unix_socket_directories", socket_dir.to_owned()));
        let lines: String = lines
            .iter()
            .map(|(name, value)| format!("{name} = '{}'\n", value.replace('\'', "''")))
            .collect();
        let conf = data.join("postgresql.conf");
        std::fs::OpenOptions::new()
            .append(true)
            .open(&conf)
            .and_then(|mut file| file.write_all(format!("\n{lines}").as_bytes()))
            .map_err(io_error("write", &conf))?;

        // Made before the start, so that a server half started is stopped as well.
        let server = Arc::new(Server {
            bin: bin.clone(),
            data: data.clone(),
            socket_dir: dir.clone(),
        });
        let pg_ctl = bin.join("pg_ctl");
        let log = dir.join("server.log");
        let status = Command::new(&pg_ctl)
            .args(["start", "-w", "-D"])
            .arg(&data)
            .arg("-l")
            .arg(&log)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(io_error("run", &pg_ctl))?;
        if !status.success() {
            // Before the first row, the log can hold none.
            let said = last_lines(&std::fs::read_to_string(&log).unwrap_or_default());
            return Err(failed("postgres", "pg_ctl start", said));
        }
        Ok(server)
    }
}

fn last_lines(text: &str) -> String {
    let mut lines: Vec<&str> = text.lines().rev().take(3).collect();
    lines.reverse();
    lines.join(" | ")
}

fn name(shape: &Shape, at: usize) -> String {
    format!("c{}", shape.columns.get(at).map_or(0, |c| c.0.0))
}

fn names(shape: &Shape, at: &[usize]) -> String {
    let names: Vec<String> = at.iter().map(|&at| name(shape, at)).collect();
    names.join(", ")
}

/// The type a column is declared as.
fn declared(ty: ColumnType) -> Result<String> {
    Ok(match ty {
        ColumnType::Bool => "boolean",
        ColumnType::I16 => "smallint",
        ColumnType::I32 => "integer",
        ColumnType::I64 => "bigint",
        ColumnType::F32 => "real",
        ColumnType::Vector { .. } => "real[]",
        ColumnType::F64 => "double precision",
        ColumnType::Decimal { precision, scale } => {
            return Ok(format!("numeric({precision}, {scale})"));
        }
        ColumnType::Date => "date",
        ColumnType::Time => "time",
        ColumnType::Timestamp => "timestamp",
        ColumnType::TimestampTz => "timestamptz",
        ColumnType::Uuid => "uuid",
        ColumnType::Text => "text",
        ColumnType::Json => "json",
        ColumnType::Bytes => "bytea",
        _ => return Err(Error::NotSupported("a type that no rival takes")),
    }
    .to_owned())
}

impl Rival for Postgres {
    fn name(&self) -> &'static str {
        "postgres"
    }

    fn version(&self) -> Result<String> {
        Ok(self.version.clone())
    }

    fn settings(&self) -> Result<BTreeMap<String, String>> {
        let mut settings = BTreeMap::new();
        match &self.store {
            None => {
                for (name, value) in self.configuration() {
                    settings.insert(name.to_owned(), value);
                }
                settings.insert("locale".to_owned(), "C".to_owned());
            }
            Some(store) => {
                let mut names: Vec<&str> = self.configuration().iter().map(|l| l.0).collect();
                names.extend([
                    "server_version",
                    "shared_buffers",
                    "block_size",
                    "work_mem",
                    "fsync",
                    "synchronous_commit",
                    "full_page_writes",
                    "data_checksums",
                    "server_encoding",
                    "io_method",
                    "jit",
                ]);
                let rows = store
                    .client
                    .borrow_mut()
                    .query(
                        "SELECT name, current_setting(name) FROM pg_settings WHERE name = ANY($1)",
                        &[&names],
                    )
                    .map_err(|e| pg("settings", &e))?;
                for row in rows {
                    let name: String = row.try_get(0).map_err(|e| pg("settings", &e))?;
                    let value: String = row.try_get(1).map_err(|e| pg("settings", &e))?;
                    settings.insert(name, value);
                }
                // The collation the database was made with, which initdb took from `--locale`.
                let row = store
                    .client
                    .borrow_mut()
                    .query_one(
                        "SELECT datcollate FROM pg_database WHERE datname = current_database()",
                        &[],
                    )
                    .map_err(|e| pg("settings", &e))?;
                let locale = row.try_get(0).map_err(|e| pg("settings", &e))?;
                settings.insert("locale".to_owned(), locale);
            }
        }
        for (name, value) in [
            ("profile", "default"),
            (
                "load",
                "COPY FROM STDIN (FORMAT binary), then the primary key",
            ),
        ] {
            settings.insert(name.to_owned(), value.to_owned());
        }
        Ok(settings)
    }

    fn load(
        &mut self,
        schema: &TableSchema,
        rows: &mut dyn Iterator<Item = Result<Batch>>,
    ) -> Result<u64> {
        let shape = Shape::new(schema)?;
        let columns = (0..shape.columns.len())
            .map(|at| {
                let required =
                    !shape.columns.get(at).is_some_and(|c| c.2) || shape.key.contains(&at);
                let rule = if required { " NOT NULL" } else { "" };
                Ok(format!(
                    "{} {}{rule}",
                    name(&shape, at),
                    declared(shape.ty(at))?
                ))
            })
            .collect::<Result<Vec<_>>>()?;

        // Both are dropped, and the server stopped, on every error below.
        let server = self.start()?;
        let mut client = server.connect()?;
        let mut transaction = client.transaction().map_err(|e| pg("begin", &e))?;
        // Made and filled in one transaction, so that the rows are not written to the WAL too.
        transaction
            .batch_execute(&format!("CREATE TABLE t ({})", columns.join(", ")))
            .map_err(|e| pg("create table", &e))?;
        let mut writer = transaction
            .copy_in("COPY t FROM STDIN (FORMAT binary)")
            .map_err(|e| pg("copy", &e))?;
        let send = |_| failed("postgres", "copy", "the connection broke");
        writer.write_all(COPY_HEADER).map_err(send)?;
        let count = u16::try_from(shape.columns.len())
            .map_err(|_| invalid("too many columns"))?
            .to_be_bytes();
        let mut written = 0;
        let (mut row, mut tuple) = (Vec::new(), Vec::new());
        for batch in rows {
            let batch = batch?;
            shape.check_batch(&batch)?;
            for at in selected(&batch) {
                shape.read_row(&batch, at, &mut row)?;
                tuple.clear();
                tuple.extend_from_slice(&count);
                for (i, value) in row.iter().enumerate() {
                    field(shape.ty(i), value, &mut tuple)?;
                }
                writer.write_all(&tuple).map_err(send)?;
                written += 1;
            }
        }
        writer.write_all(&(-1i16).to_be_bytes()).map_err(send)?;
        let copied = writer.finish().map_err(|e| pg("copy", &e))?;
        if copied != written {
            return Err(failed("postgres", "copy", "rows are missing"));
        }
        transaction
            .batch_execute(&format!(
                "ALTER TABLE t ADD PRIMARY KEY ({})",
                names(&shape, &shape.key)
            ))
            .map_err(|e| pg("primary key", &e))?;
        transaction.commit().map_err(|e| pg("commit", &e))?;
        self.store = Some(Store {
            client: RefCell::new(client),
            server,
            shape: Arc::new(shape),
        });
        Ok(copied)
    }

    fn settle(&mut self) -> Result<()> {
        let store = self.store.as_ref().ok_or_else(not_loaded)?;
        if self.settled {
            return Ok(());
        }
        let mut client = store.client.borrow_mut();
        // VACUUM runs in no transaction, so each statement goes alone.
        client
            .batch_execute("VACUUM (FULL, FREEZE, ANALYZE) t")
            .map_err(|e| pg("vacuum", &e))?;
        client
            .batch_execute("CHECKPOINT")
            .map_err(|e| pg("checkpoint", &e))?;
        self.settled = true;
        Ok(())
    }

    fn size_on_disk(&self) -> Result<u64> {
        if !self.settled {
            return Err(not_settled());
        }
        let store = self.store.as_ref().ok_or_else(not_loaded)?;
        let size: i64 = store
            .client
            .borrow_mut()
            .query_one("SELECT pg_total_relation_size('t')", &[])
            .and_then(|row| row.try_get(0))
            .map_err(|e| pg("size", &e))?;
        u64::try_from(size).map_err(|_| invalid("a negative size"))
    }

    fn reader(&self) -> Result<Box<dyn RivalReader>> {
        let store = self.store.as_ref().ok_or_else(not_loaded)?;
        Ok(Box::new(PostgresReader {
            client: store.server.connect()?,
            statements: BTreeMap::new(),
            shape: store.shape.clone(),
            _server: store.server.clone(),
        }))
    }
}

/// The fields are in this order so that the connection closes before the server may stop.
struct PostgresReader {
    client: Client,
    statements: BTreeMap<String, Statement>,
    shape: Arc<Shape>,
    _server: Arc<Server>,
}

impl RivalReader for PostgresReader {
    fn point_read(&mut self, key: &[Value], columns: &[ColumnId]) -> Result<Option<Vec<Value>>> {
        let shape = &self.shape;
        let wanted = shape.positions(columns)?;
        shape.check_key(key)?;
        let selected = match wanted.is_empty() {
            true => "true".to_owned(),
            false => names(shape, &wanted),
        };
        let filter: Vec<String> = shape
            .key
            .iter()
            .enumerate()
            .map(|(i, &at)| format!("{} = ${}", name(shape, at), i + 1))
            .collect();
        let sql = format!("SELECT {selected} FROM t WHERE {}", filter.join(" AND "));
        if !self.statements.contains_key(&sql) {
            let statement = self.client.prepare(&sql).map_err(|e| pg("prepare", &e))?;
            self.statements.insert(sql.clone(), statement);
        }
        let statement = self
            .statements
            .get(&sql)
            .ok_or_else(|| invalid("a statement is missing"))?;
        let params = key
            .iter()
            .zip(&shape.key)
            .map(|(value, &at)| {
                let mut bytes = Vec::new();
                binary(shape.ty(at), value, &mut bytes)?;
                Ok(Encoded(bytes))
            })
            .collect::<Result<Vec<_>>>()?;
        let params: Vec<&(dyn ToSql + Sync)> =
            params.iter().map(|p| p as &(dyn ToSql + Sync)).collect();
        let row = self
            .client
            .query_opt(statement, &params)
            .map_err(|e| pg("point read", &e))?;
        let Some(row) = row else {
            return Ok(None);
        };
        wanted
            .iter()
            .enumerate()
            .map(|(i, &at)| {
                let raw: Raw<'_> = row.try_get(i).map_err(|e| pg("point read", &e))?;
                match raw.0 {
                    Some(bytes) => value(shape.ty(at), bytes),
                    None => Ok(Value::Null),
                }
            })
            .collect::<Result<Vec<_>>>()
            .map(Some)
    }

    fn scan(
        &mut self,
        columns: &[ColumnId],
        each: &mut dyn FnMut(&Batch) -> Result<()>,
    ) -> Result<u64> {
        let shape = &self.shape;
        let wanted = shape.positions(columns)?;
        let mut out = Output::new(shape, &wanted, each);
        if wanted.is_empty() {
            let count: i64 = self
                .client
                .query_one("SELECT count(*) FROM t", &[])
                .and_then(|row| row.try_get(0))
                .map_err(|e| pg("scan", &e))?;
            let mut left = u64::try_from(count).map_err(|_| invalid("a negative count"))?;
            while left > 0 {
                let rows = left.min(out.room() as u64);
                left -= rows;
                out.add_rows(rows as usize)?;
            }
            return out.finish();
        }
        // COPY takes each column once. A sequential scan returns the rows in the order they were
        // loaded, which is the order of the keys, as long as no other scan joins it
        // (`synchronize_seqscans` is off).
        let mut copied = wanted.clone();
        copied.sort_unstable();
        copied.dedup();
        let sql = format!(
            "COPY t ({}) TO STDOUT (FORMAT binary)",
            names(shape, &copied)
        );
        let reader = self.client.copy_out(&sql).map_err(|e| pg("scan", &e))?;
        let mut stream = CopyStream { reader, offset: 0 };
        if stream.bytes::<19>()? != COPY_HEADER {
            return Err(stream.corrupt());
        }
        // Where each column asked for is in a tuple.
        let places: Vec<usize> = wanted
            .iter()
            .filter_map(|at| copied.iter().position(|c| c == at))
            .collect();
        let mut fields: Vec<Option<Vec<u8>>> = vec![None; copied.len()];
        loop {
            let count = i16::from_be_bytes(stream.bytes()?);
            if count == -1 {
                break;
            }
            if usize::try_from(count) != Ok(copied.len()) {
                return Err(stream.corrupt());
            }
            for slot in &mut fields {
                stream.field(slot)?;
            }
            for ((column, &at), &place) in out.columns.iter_mut().zip(&wanted).zip(&places) {
                let bytes = fields.get(place).and_then(Option::as_deref);
                push(column, shape.ty(at), bytes)?;
            }
            out.add_rows(1)?;
        }
        // Read to the end, so that the connection is ready for the next statement.
        let mut rest = Vec::new();
        stream
            .reader
            .read_to_end(&mut rest)
            .map_err(|_| failed("postgres", "scan", "the connection broke"))?;
        out.finish()
    }
}

struct CopyStream<R> {
    reader: R,
    offset: u64,
}

impl<R: Read> CopyStream<R> {
    fn corrupt(&self) -> Error {
        Error::Corrupt {
            what: "rival row",
            file: "postgres".into(),
            offset: self.offset,
        }
    }

    fn fill(&mut self, out: &mut [u8]) -> Result<()> {
        self.reader.read_exact(out).map_err(|_| self.corrupt())?;
        self.offset += out.len() as u64;
        Ok(())
    }

    fn bytes<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut out = [0; N];
        self.fill(&mut out)?;
        Ok(out)
    }

    /// Reads one field into `slot`, `None` for null.
    fn field(&mut self, slot: &mut Option<Vec<u8>>) -> Result<()> {
        let length = i32::from_be_bytes(self.bytes()?);
        if length == -1 {
            *slot = None;
            return Ok(());
        }
        let length = usize::try_from(length)
            .ok()
            .filter(|&l| l <= MAX_FIELD_BYTES)
            .ok_or_else(|| self.corrupt())?;
        let bytes = slot.get_or_insert_default();
        bytes.resize(length, 0);
        self.fill(bytes)
    }
}

/// A parameter already in PostgreSQL's binary form.
#[derive(Debug)]
struct Encoded(Vec<u8>);

impl ToSql for Encoded {
    fn to_sql(
        &self,
        _: &Type,
        out: &mut BytesMut,
    ) -> std::result::Result<IsNull, Box<dyn std::error::Error + Sync + Send>> {
        out.extend_from_slice(&self.0);
        Ok(IsNull::No)
    }

    fn accepts(_: &Type) -> bool {
        true
    }

    to_sql_checked!();
}

/// A field of a result, still in PostgreSQL's binary form.
struct Raw<'a>(Option<&'a [u8]>);

impl<'a> FromSql<'a> for Raw<'a> {
    fn from_sql(
        _: &Type,
        raw: &'a [u8],
    ) -> std::result::Result<Raw<'a>, Box<dyn std::error::Error + Sync + Send>> {
        Ok(Raw(Some(raw)))
    }

    fn from_sql_null(
        _: &Type,
    ) -> std::result::Result<Raw<'a>, Box<dyn std::error::Error + Sync + Send>> {
        Ok(Raw(None))
    }

    fn accepts(_: &Type) -> bool {
        true
    }
}

/// Adds one field of a `COPY` tuple: its length, or -1 for null, and then its bytes.
fn field(ty: ColumnType, value: &Value, out: &mut Vec<u8>) -> Result<()> {
    if *value == Value::Null {
        out.extend_from_slice(&(-1i32).to_be_bytes());
        return Ok(());
    }
    let start = out.len();
    out.extend_from_slice(&[0; 4]);
    binary(ty, value, out)?;
    let length = i32::try_from(out.len() - start - 4).map_err(|_| invalid("a value too long"))?;
    if let Some(slot) = out.get_mut(start..start + 4) {
        slot.copy_from_slice(&length.to_be_bytes());
    }
    Ok(())
}

/// A value in PostgreSQL's binary form, which counts dates and times from 2000 as we do.
fn binary(ty: ColumnType, value: &Value, out: &mut Vec<u8>) -> Result<()> {
    match value {
        Value::Bool(v) => out.push(u8::from(*v)),
        Value::I16(v) => out.extend_from_slice(&v.to_be_bytes()),
        Value::I32(v) | Value::Date(v) => out.extend_from_slice(&v.to_be_bytes()),
        Value::I64(v) | Value::Time(v) | Value::Timestamp(v) | Value::TimestampTz(v) => {
            out.extend_from_slice(&v.to_be_bytes());
        }
        Value::F32(v) => out.extend_from_slice(&v.to_be_bytes()),
        Value::F64(v) => out.extend_from_slice(&v.to_be_bytes()),
        Value::Decimal(v) => {
            let ColumnType::Decimal { scale, .. } = ty else {
                return Err(invalid("a decimal for a column of another type"));
            };
            numeric(*v, scale, out);
        }
        Value::Uuid(v) => out.extend_from_slice(v),
        Value::Text(v) | Value::Json(v) => {
            if v.contains('\0') {
                return Err(invalid("PostgreSQL text holds no zero byte"));
            }
            out.extend_from_slice(v.as_bytes());
        }
        Value::Bytes(v) => out.extend_from_slice(v),
        Value::Vector(v) => {
            let length = i32::try_from(v.len()).map_err(|_| invalid("a vector too long"))?;
            // One dimension, no nulls, elements of `real`, the length and the lower bound.
            for word in [1, 0, FLOAT4_OID, length, 1] {
                out.extend_from_slice(&word.to_be_bytes());
            }
            for x in v.iter() {
                out.extend_from_slice(&4i32.to_be_bytes());
                out.extend_from_slice(&x.to_be_bytes());
            }
        }
        _ => return Err(Error::NotSupported("a type that no rival takes")),
    }
    Ok(())
}

/// `numeric` on the wire: the number of base-10000 digits, the power of the first, the sign, the
/// decimal places to show, and the digits.
fn numeric(value: i128, scale: u8, out: &mut Vec<u8>) {
    let scale = usize::from(scale);
    let digits = format!("{:0width$}", value.unsigned_abs(), width = scale + 1);
    let (whole, fraction) = digits.split_at(digits.len() - scale);
    // Both sides grow to a multiple of four places, away from the decimal point.
    let lead = (4 - whole.len() % 4) % 4;
    let trail = (4 - fraction.len() % 4) % 4;
    let all = format!("{}{whole}{fraction}{}", "0".repeat(lead), "0".repeat(trail));
    let mut groups: Vec<u16> = all
        .as_bytes()
        .chunks(4)
        .map(|group| group.iter().fold(0, |n, d| n * 10 + u16::from(d - b'0')))
        .collect();
    let mut weight = ((lead + whole.len()) / 4) as i16 - 1;
    let zeros = groups.iter().take_while(|&&g| g == 0).count();
    groups.drain(..zeros);
    weight -= zeros as i16;
    while groups.last() == Some(&0) {
        groups.pop();
    }
    if groups.is_empty() {
        weight = 0;
    }
    let sign: u16 = if value < 0 { 0x4000 } else { 0 };
    out.extend_from_slice(&(groups.len() as u16).to_be_bytes());
    out.extend_from_slice(&weight.to_be_bytes());
    out.extend_from_slice(&sign.to_be_bytes());
    out.extend_from_slice(&(scale as u16).to_be_bytes());
    for group in groups {
        out.extend_from_slice(&group.to_be_bytes());
    }
}

/// The scaled integer of a `numeric`, or `None` if the bytes are not one of this scale.
fn scaled(bytes: &[u8], scale: u8) -> Option<i128> {
    let (header, digits) = bytes.split_at_checked(8)?;
    let (words, _) = header.as_chunks::<2>();
    let [count, weight, sign, _] = <[[u8; 2]; 4]>::try_from(words).ok()?;
    let count = usize::from(u16::from_be_bytes(count));
    let (digits, rest) = digits.as_chunks::<2>();
    if digits.len() != count || !rest.is_empty() {
        return None;
    }
    let mut total: i128 = 0;
    for (i, digit) in digits.iter().enumerate() {
        let digit = i128::from(u16::from_be_bytes(*digit));
        // The power of ten this digit stands for, counted in units of the last decimal place.
        let power =
            4 * (i32::from(i16::from_be_bytes(weight)) - i32::try_from(i).ok()?) + i32::from(scale);
        let part = match u32::try_from(power) {
            Ok(power) => 10i128.checked_pow(power)?.checked_mul(digit)?,
            Err(_) => {
                let below = 10i128.checked_pow(power.unsigned_abs())?;
                (digit % below == 0).then_some(digit / below)?
            }
        };
        total = total.checked_add(part)?;
    }
    match u16::from_be_bytes(sign) {
        0 => Some(total),
        0x4000 => total.checked_neg(),
        _ => None,
    }
}

/// What PostgreSQL sent, as our value.
fn value(ty: ColumnType, bytes: &[u8]) -> Result<Value> {
    let bad = || Error::Corrupt {
        what: "rival row",
        file: "postgres".into(),
        offset: 0,
    };
    let two = || bytes.try_into().map(i16::from_be_bytes).map_err(|_| bad());
    let four = || <[u8; 4]>::try_from(bytes).map_err(|_| bad());
    let eight = || <[u8; 8]>::try_from(bytes).map_err(|_| bad());
    let int = || four().map(i32::from_be_bytes);
    let long = || eight().map(i64::from_be_bytes);
    let text = || std::str::from_utf8(bytes).map_err(|_| bad());
    Ok(match ty {
        ColumnType::Bool => Value::Bool(match bytes {
            [0] => false,
            [1] => true,
            _ => return Err(bad()),
        }),
        ColumnType::I16 => Value::I16(two()?),
        ColumnType::I32 => Value::I32(int()?),
        ColumnType::Date => Value::Date(int()?),
        ColumnType::I64 => Value::I64(long()?),
        ColumnType::Time => Value::Time(long()?),
        ColumnType::Timestamp => Value::Timestamp(long()?),
        ColumnType::TimestampTz => Value::TimestampTz(long()?),
        ColumnType::F32 => Value::F32(f32::from_be_bytes(four()?)),
        ColumnType::F64 => Value::F64(f64::from_be_bytes(eight()?)),
        ColumnType::Decimal { scale, .. } => Value::Decimal(scaled(bytes, scale).ok_or_else(bad)?),
        ColumnType::Uuid => Value::Uuid(bytes.try_into().map_err(|_| bad())?),
        ColumnType::Text => Value::Text(text()?.into()),
        ColumnType::Json => Value::Json(text()?.into()),
        ColumnType::Bytes => Value::Bytes(bytes.into()),
        ColumnType::Vector { dims } => {
            let floats = floats(bytes, dims).ok_or_else(bad)?;
            Value::Vector(floats.collect())
        }
        _ => return Err(bad()),
    })
}

/// The elements of a `real[]` of one dimension with `dims` elements, none null.
fn floats(bytes: &[u8], dims: u16) -> Option<impl Iterator<Item = f32> + '_> {
    let (header, elements) = bytes.split_at_checked(20)?;
    let mut expected = Vec::with_capacity(20);
    for word in [1, 0, FLOAT4_OID, i32::from(dims), 1] {
        expected.extend_from_slice(&word.to_be_bytes());
    }
    let (elements, rest) = elements.as_chunks::<8>();
    let sound = header == expected
        && rest.is_empty()
        && elements.len() == usize::from(dims)
        && elements.iter().all(|e| e.starts_with(&4i32.to_be_bytes()));
    sound.then(|| {
        elements
            .iter()
            .map(|&[_, _, _, _, a, b, c, d]| f32::from_be_bytes([a, b, c, d]))
    })
}

/// Adds one field to a batch, without a copy of its own for text and vectors.
fn push(column: &mut ColumnVector, ty: ColumnType, bytes: Option<&[u8]>) -> Result<()> {
    let Some(bytes) = bytes else {
        return column.push(&Value::Null);
    };
    match ty {
        ColumnType::Text | ColumnType::Json | ColumnType::Bytes => push_bytes(column, bytes),
        ColumnType::Vector { dims } => match floats(bytes, dims) {
            Some(floats) => push_floats(column, floats),
            None => column.push(&value(ty, bytes)?),
        },
        _ => column.push(&value(ty, bytes)?),
    }
}

fn pg(op: &str, error: &postgres::Error) -> Error {
    // The code only: a message can quote a key.
    let code = match error.code() {
        Some(code) => format!("SQLSTATE {}", code.code()),
        None => "no connection".to_owned(),
    };
    failed("postgres", op, code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_major_version_18_is_taken() {
        for line in [
            "postgres (PostgreSQL) 18.1\n",
            "postgres (PostgreSQL) 18.0 (Debian 18.0-1.pgdg120+3)\n",
            "postgres (PostgreSQL) 18devel",
        ] {
            assert!(check_version(line).is_ok(), "{line}");
        }
        for line in [
            "postgres (PostgreSQL) 17.6",
            "postgres (PostgreSQL) 19.0",
            "postgres (PostgreSQL) 180.1",
            "postgres (PostgreSQL) x",
            "something else 18.1",
            "",
        ] {
            assert!(
                matches!(check_version(line), Err(Error::InvalidArgument(_))),
                "{line}"
            );
        }
    }

    #[test]
    fn root_is_refused_in_words() {
        let Err(Error::InvalidArgument(message)) = refuse_root(0) else {
            panic!("root was taken");
        };
        assert!(message.contains("root"));
        assert!(refuse_root(501).is_ok());
    }

    #[test]
    fn numerics_come_back_from_their_wire_form() {
        let widest = 10i128.pow(38) - 1;
        for value in [
            0,
            1,
            -1,
            9999,
            10_000,
            -10_001,
            100_000_000,
            widest,
            -widest,
        ] {
            for scale in [0, 1, 2, 4, 5, 18, 37, 38] {
                let mut out = Vec::new();
                numeric(value, scale, &mut out);
                assert_eq!(scaled(&out, scale), Some(value), "{value} at {scale}");
            }
        }
        // 12345.67 is the digits 1, 2345 and 6700, the first worth 10000.
        let mut out = Vec::new();
        numeric(1_234_567, 2, &mut out);
        let words: Vec<u16> = out
            .as_chunks::<2>()
            .0
            .iter()
            .map(|w| u16::from_be_bytes(*w))
            .collect();
        assert_eq!(words, [3, 1, 0, 2, 1, 2345, 6700]);
        // Cut short, a wrong scale and a sign that is none.
        assert_eq!(scaled(&out[..out.len() - 1], 2), None);
        assert_eq!(scaled(&out, 0), None);
        let mut bad = out.clone();
        bad[4] = 0xC0;
        assert_eq!(scaled(&bad, 2), None);
    }
}
