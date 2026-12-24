//! RocksDB as a rival: one key and value for each row, the key from `base::keyenc`. The settings
//! and their reasons are in `lab/rivals/rocksdb.md`.
//!
//! The adapter is the first part of this file. The last part is what all five adapters share:
//! the table as they see it, the batches a scan hands out, and the rules on folders and errors.
//!
//! A value holds a bitmap with one bit for each column outside the key, set for null, and then
//! the columns that are not null, in schema order:
//!
//! | Type | `fixed` | `varint` |
//! |---|---|---|
//! | bool | 1 byte | 1 byte |
//! | i16, i32, i64, date, time, timestamps | 2, 4 or 8 bytes, little-endian | zigzag varint |
//! | decimal | 4, 8 or 16 bytes, by precision | zigzag varint |
//! | f32, f64 | 4 or 8 bytes | the same |
//! | uuid | 16 bytes | the same |
//! | text, bytes, json | varint length, then the bytes | the same |
//! | vector(n) | n f32, little-endian | the same |

use super::{Rival, RivalOpts, RivalReader};
use base::keyenc::{decode_key, encode_key};
use base::{
    BATCH_ROWS, Batch, ColumnData, ColumnId, ColumnType, ColumnVector, Error, Result, TableSchema,
    Value,
};
use rocksdb::{
    BlockBasedIndexType, BlockBasedOptions, BottommostLevelCompaction, Cache, CompactOptions, DB,
    DBCompressionType, Options, ReadOptions, WaitForCompactOptions, WriteBatch, WriteOptions,
};
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// The settings tried, the default first: the block size, then how integers are written.
pub const PROFILES: &[&str] = &[
    "16k-varint",
    "16k-fixed",
    "32k-varint",
    "32k-fixed",
    "64k-varint",
    "64k-fixed",
];

const ZSTD_LEVEL: i32 = 3;
/// RocksDB's placeholder for the library's own window size.
const WINDOW_BITS: i32 = -14;
const DICTIONARY_BYTES: i32 = 16 * 1024;
const TRAINING_BYTES: i32 = 100 * DICTIONARY_BYTES;
const BLOOM_BITS_PER_KEY: f64 = 10.0;
const METADATA_BLOCK_BYTES: usize = 4096;
const SCAN_READAHEAD_BYTES: usize = 2 << 20;
/// With the default of seven levels, where a full compaction leaves every file.
const BOTTOM_LEVEL: i32 = 6;

#[derive(Clone, Copy, PartialEq)]
enum Numbers {
    Varint,
    Fixed,
}

pub(crate) fn open(opts: &RivalOpts) -> Result<Box<dyn Rival>> {
    let profile = check_profile("rocksdb", PROFILES, &opts.profile)?;
    let (block, numbers) = profile.split_once('-').unwrap_or_default();
    let kib: usize = block.trim_end_matches('k').parse().unwrap_or(16);
    Ok(Box::new(Rocks {
        opts: opts.clone(),
        profile,
        block_bytes: kib * 1024,
        numbers: match numbers {
            "fixed" => Numbers::Fixed,
            _ => Numbers::Varint,
        },
        store: None,
        settled: false,
    }))
}

struct Rocks {
    opts: RivalOpts,
    profile: &'static str,
    block_bytes: usize,
    numbers: Numbers,
    store: Option<Store>,
    settled: bool,
}

#[derive(Clone)]
struct Store {
    db: Arc<DB>,
    layout: Arc<Layout>,
}

impl Rocks {
    fn options(&self) -> Options {
        let mut table = BlockBasedOptions::default();
        table.set_block_size(self.block_bytes);
        table.set_index_type(BlockBasedIndexType::TwoLevelIndexSearch);
        table.set_partition_filters(true);
        table.set_metadata_block_size(METADATA_BLOCK_BYTES);
        table.set_bloom_filter(BLOOM_BITS_PER_KEY, false);
        table.set_whole_key_filtering(true);
        table.set_cache_index_and_filter_blocks(true);
        table.set_pin_l0_filter_and_index_blocks_in_cache(true);
        table.set_pin_top_level_index_and_filter(true);
        if self.opts.cache_bytes > 0 {
            let bytes = usize::try_from(self.opts.cache_bytes).unwrap_or(usize::MAX);
            // RocksDB's own default kind of cache, at the size asked for. A charge of 0 lets it
            // size its table by itself.
            table.set_block_cache(&Cache::new_hyper_clock_cache(bytes, 0));
        }

        let mut options = Options::default();
        options.create_if_missing(true);
        options.set_compression_type(DBCompressionType::Zstd);
        options.set_compression_options(WINDOW_BITS, ZSTD_LEVEL, 0, 0);
        options.set_bottommost_compression_type(DBCompressionType::Zstd);
        options.set_bottommost_compression_options(
            WINDOW_BITS,
            ZSTD_LEVEL,
            0,
            DICTIONARY_BYTES,
            true,
        );
        options.set_bottommost_zstd_max_train_bytes(TRAINING_BYTES, true);
        options.set_level_compaction_dynamic_level_bytes(true);
        options.set_use_direct_reads(true);
        options.set_use_direct_io_for_flush_and_compaction(true);
        if self.opts.threads > 0 {
            // Flush and compaction need a thread each, also with one thread.
            let jobs = i32::try_from(self.opts.threads.max(2)).unwrap_or(i32::MAX);
            options.increase_parallelism(jobs);
        }
        options.set_block_based_table_factory(&table);
        options
    }

    /// The options as RocksDB wrote them to its folder. Before a load there is no folder yet, so
    /// an empty database is made with the same options, read and removed. It is made beside the
    /// data folder, on the same file system: one in memory refuses direct reads.
    fn written_options(&self) -> Result<WrittenOptions> {
        if self.store.is_some() {
            return WrittenOptions::read(&self.opts.dir);
        }
        static PROBES: AtomicU64 = AtomicU64::new(0);
        let beside = self.opts.dir.parent();
        let root = match beside.filter(|parent| !parent.as_os_str().is_empty()) {
            Some(parent) => parent.to_owned(),
            None => std::env::temp_dir(),
        };
        let probe = root.join(format!(
            "rival-probe-{}-{}",
            std::process::id(),
            PROBES.fetch_add(1, Ordering::Relaxed)
        ));
        claim_dir(&probe)?;
        let written = DB::open(&self.options(), &probe)
            .map_err(|e| rocks("open", &e))
            .and_then(|db| {
                drop(db);
                WrittenOptions::read(&probe)
            });
        let _ = std::fs::remove_dir_all(&probe);
        written
    }

    fn store(&self) -> Result<&Store> {
        self.store.as_ref().ok_or_else(not_loaded)
    }
}

impl Rival for Rocks {
    fn name(&self) -> &'static str {
        "rocksdb"
    }

    fn version(&self) -> Result<String> {
        self.written_options()?
            .get("Version", "rocksdb_version")
            .map(str::to_owned)
            .ok_or_else(|| failed("rocksdb", "version", "the options file names none"))
    }

    fn settings(&self) -> Result<BTreeMap<String, String>> {
        let written = self.written_options()?;
        let mut settings = BTreeMap::new();
        let read_back: [(&str, &[&str]); 3] = [
            (
                "DBOptions",
                &[
                    "use_direct_reads",
                    "use_direct_io_for_flush_and_compaction",
                    "max_background_jobs",
                    "max_open_files",
                    "compaction_readahead_size",
                ],
            ),
            (
                "CFOptions \"default\"",
                &[
                    "compression",
                    "compression_opts",
                    "bottommost_compression",
                    "bottommost_compression_opts",
                    "compaction_style",
                    "level_compaction_dynamic_level_bytes",
                    "num_levels",
                    "write_buffer_size",
                    "target_file_size_base",
                ],
            ),
            (
                "TableOptions/BlockBasedTable \"default\"",
                &[
                    "block_size",
                    "index_type",
                    "partition_filters",
                    "metadata_block_size",
                    "filter_policy",
                    "whole_key_filtering",
                    "cache_index_and_filter_blocks",
                    "pin_l0_filter_and_index_blocks_in_cache",
                    "pin_top_level_index_and_filter",
                    "format_version",
                    "checksum",
                ],
            ),
        ];
        for (section, names) in read_back {
            for name in names {
                if let Some(value) = written.get(section, name) {
                    settings.insert((*name).to_owned(), value.to_owned());
                }
            }
        }
        let numbers = match self.numbers {
            Numbers::Fixed => "fixed",
            Numbers::Varint => "varint",
        };
        for (name, value) in [
            ("profile", self.profile.to_owned()),
            ("number_style", numbers.to_owned()),
            ("block_cache_type", "HyperClockCache".to_owned()),
            ("wal_during_load", "off".to_owned()),
            ("bottommost_level_compaction", "force".to_owned()),
            ("scan_readahead_size", SCAN_READAHEAD_BYTES.to_string()),
            ("scan_fill_cache", "false".to_owned()),
        ] {
            settings.insert(name.to_owned(), value);
        }
        if let Some(store) = &self.store {
            let capacity = property(&store.db, "rocksdb.block-cache-capacity")?;
            settings.insert("block_cache_bytes".to_owned(), capacity.to_string());
            let tables = store
                .db
                .property_value("rocksdb.aggregated-table-properties")
                .map_err(|e| rocks("property", &e))?
                .unwrap_or_default();
            for (name, label) in [
                ("data_bytes", "data block size"),
                ("index_bytes", "index block size"),
                ("filter_bytes", "filter block size"),
            ] {
                let value = table_property(&tables, label)
                    .ok_or_else(|| failed("rocksdb", "property", label))?;
                settings.insert(name.to_owned(), value.to_string());
            }
        }
        Ok(settings)
    }

    fn load(
        &mut self,
        schema: &TableSchema,
        rows: &mut dyn Iterator<Item = Result<Batch>>,
    ) -> Result<u64> {
        let layout = Layout::new(Shape::new(schema)?, self.numbers);
        claim_dir(&self.opts.dir)?;
        let db = DB::open(&self.options(), &self.opts.dir).map_err(|e| rocks("open", &e))?;
        let mut write = WriteOptions::default();
        write.disable_wal(true);
        let mut count = 0;
        let (mut row, mut key, mut last, mut value) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for batch in rows {
            let batch = batch?;
            layout.shape.check_batch(&batch)?;
            let mut pairs = WriteBatch::default();
            for at in selected(&batch) {
                layout.shape.read_row(&batch, at, &mut row)?;
                layout.encode_key(&row, &mut key)?;
                // A key seen twice would silently replace a row.
                if count > 0 && key <= last {
                    return Err(invalid("the rows are not sorted by a unique key"));
                }
                value.clear();
                layout.encode_value(&row, &mut value)?;
                pairs.put(&key, &value);
                last.clone_from(&key);
                count += 1;
            }
            db.write_opt(pairs, &write)
                .map_err(|e| rocks("write", &e))?;
        }
        self.store = Some(Store {
            db: Arc::new(db),
            layout: Arc::new(layout),
        });
        Ok(count)
    }

    fn settle(&mut self) -> Result<()> {
        let db = &self.store()?.db;
        // A second compaction would rewrite every file for nothing.
        if self.settled {
            return Ok(());
        }
        db.flush().map_err(|e| rocks("flush", &e))?;
        let mut compact = CompactOptions::default();
        compact.set_bottommost_level_compaction(BottommostLevelCompaction::Force);
        db.compact_range_opt(None::<&[u8]>, None::<&[u8]>, &compact);
        db.wait_for_compact(&WaitForCompactOptions::default())
            .map_err(|e| rocks("wait for compaction", &e))?;
        // `compact_range` reports no error, so look at what it left.
        for name in [
            "rocksdb.background-errors",
            "rocksdb.compaction-pending",
            "rocksdb.num-running-compactions",
            "rocksdb.num-running-flushes",
            "rocksdb.mem-table-flush-pending",
        ] {
            if property(db, name)? != 0 {
                return Err(failed("rocksdb", "settle", name));
            }
        }
        let files = db.live_files().map_err(|e| rocks("list files", &e))?;
        if files.iter().any(|file| file.level != BOTTOM_LEVEL) {
            return Err(failed("rocksdb", "settle", "a file above the bottom level"));
        }
        self.settled = true;
        Ok(())
    }

    fn size_on_disk(&self) -> Result<u64> {
        if !self.settled {
            return Err(not_settled());
        }
        // LOG and LOG.old.* are text logs. The numbered .log files are RocksDB's own log, which
        // it needs.
        dir_bytes(&self.opts.dir, &|name| {
            name == "LOG" || name.starts_with("LOG.")
        })
    }

    fn reader(&self) -> Result<Box<dyn RivalReader>> {
        Ok(Box::new(RocksReader {
            store: self.store()?.clone(),
        }))
    }
}

struct RocksReader {
    store: Store,
}

impl RivalReader for RocksReader {
    fn point_read(&mut self, key: &[Value], columns: &[ColumnId]) -> Result<Option<Vec<Value>>> {
        let layout = &self.store.layout;
        let wanted = layout.shape.positions(columns)?;
        layout.shape.check_key(key)?;
        let mut bytes = Vec::new();
        encode_key(key, &layout.shape.desc, &mut bytes)?;
        let found = self
            .store
            .db
            .get_pinned(&bytes)
            .map_err(|e| rocks("get", &e))?;
        let Some(value) = found else {
            return Ok(None);
        };
        let mut spans = vec![None; layout.shape.columns.len()];
        layout.walk(&value, &mut spans)?;
        wanted
            .iter()
            .map(|&at| match layout.shape.key.iter().position(|&k| k == at) {
                Some(k) => key.get(k).cloned().ok_or_else(|| corrupt_row(0)),
                None => layout.value(&value, at, spans.get(at).copied().flatten()),
            })
            .collect::<Result<Vec<_>>>()
            .map(Some)
    }

    fn scan(
        &mut self,
        columns: &[ColumnId],
        each: &mut dyn FnMut(&Batch) -> Result<()>,
    ) -> Result<u64> {
        let layout = &self.store.layout;
        let wanted = layout.shape.positions(columns)?;
        let key_types = layout.shape.key_types();
        let wants_key = wanted.iter().any(|at| layout.shape.key.contains(at));
        let mut out = Output::new(&layout.shape, &wanted, each);
        let mut spans = vec![None; layout.shape.columns.len()];
        let mut read = ReadOptions::default();
        read.set_readahead_size(SCAN_READAHEAD_BYTES);
        read.fill_cache(false);
        let mut rows = self.store.db.raw_iterator_opt(read);
        rows.seek_to_first();
        while let Some((key, value)) = rows.item() {
            let key = match wants_key {
                true => decode_key(key, &key_types, &layout.shape.desc)?,
                false => Vec::new(),
            };
            layout.walk(value, &mut spans)?;
            for (column, &at) in out.columns.iter_mut().zip(&wanted) {
                match layout.shape.key.iter().position(|&k| k == at) {
                    Some(k) => column.push(key.get(k).ok_or_else(|| corrupt_row(0))?)?,
                    None => layout.push(column, value, at, spans.get(at).copied().flatten())?,
                }
            }
            out.add_rows(1)?;
            rows.next();
        }
        rows.status().map_err(|e| rocks("scan", &e))?;
        out.finish()
    }
}

/// Where the bytes of one column lie in a value, or `None` for null.
type Span = Option<(usize, usize)>;

struct Layout {
    shape: Shape,
    /// The columns outside the key, in schema order.
    rest: Vec<usize>,
    numbers: Numbers,
}

impl Layout {
    fn new(shape: Shape, numbers: Numbers) -> Layout {
        let rest = (0..shape.columns.len())
            .filter(|at| !shape.key.contains(at))
            .collect();
        Layout {
            shape,
            rest,
            numbers,
        }
    }

    fn encode_key(&self, row: &[Value], out: &mut Vec<u8>) -> Result<()> {
        let values: Vec<Value> = self
            .shape
            .key
            .iter()
            .filter_map(|&at| row.get(at).cloned())
            .collect();
        out.clear();
        encode_key(&values, &self.shape.desc, out)
    }

    fn encode_value(&self, row: &[Value], out: &mut Vec<u8>) -> Result<()> {
        let bitmap = out.len();
        out.resize(bitmap + self.rest.len().div_ceil(8), 0);
        for (i, &at) in self.rest.iter().enumerate() {
            let value = row.get(at).ok_or_else(|| invalid("a row is short"))?;
            match value {
                Value::Null => {
                    if let Some(byte) = out.get_mut(bitmap + i / 8) {
                        *byte |= 1 << (i % 8);
                    }
                }
                Value::Bool(v) => out.push(u8::from(*v)),
                Value::I16(v) => self.integer(i128::from(*v), 2, out),
                Value::I32(v) | Value::Date(v) => self.integer(i128::from(*v), 4, out),
                Value::I64(v) | Value::Time(v) | Value::Timestamp(v) | Value::TimestampTz(v) => {
                    self.integer(i128::from(*v), 8, out);
                }
                Value::Decimal(v) => self.integer(*v, self.width(at), out),
                Value::F32(v) => out.extend_from_slice(&v.to_le_bytes()),
                Value::F64(v) => out.extend_from_slice(&v.to_le_bytes()),
                Value::Uuid(v) => out.extend_from_slice(v),
                Value::Text(v) | Value::Json(v) => variable(v.as_bytes(), out),
                Value::Bytes(v) => variable(v, out),
                Value::Vector(v) => v
                    .iter()
                    .for_each(|x| out.extend_from_slice(&x.to_le_bytes())),
                _ => return Err(invalid("a value of a type that no rival takes")),
            }
        }
        Ok(())
    }

    fn integer(&self, value: i128, width: usize, out: &mut Vec<u8>) {
        match self.numbers {
            Numbers::Fixed => out.extend(value.to_le_bytes().iter().take(width)),
            Numbers::Varint => varint(((value << 1) ^ (value >> 127)) as u128, out),
        }
    }

    /// The bytes of a fixed number of a column.
    fn width(&self, at: usize) -> usize {
        match self.shape.ty(at) {
            ColumnType::I16 => 2,
            ColumnType::I32 | ColumnType::Date => 4,
            ColumnType::Decimal { precision, .. } if precision <= 9 => 4,
            ColumnType::Decimal { precision, .. } if precision <= 18 => 8,
            ColumnType::Decimal { .. } => 16,
            _ => 8,
        }
    }

    /// Finds every column outside the key in a value. The bytes come from disk.
    fn walk(&self, value: &[u8], spans: &mut [Span]) -> Result<()> {
        let mut cursor = Cursor {
            bytes: value,
            at: 0,
        };
        let bitmap = cursor.take(self.rest.len().div_ceil(8))?;
        for (i, &at) in self.rest.iter().enumerate() {
            let null = bitmap.get(i / 8).is_some_and(|b| b >> (i % 8) & 1 == 1);
            let span = if null {
                None
            } else {
                // `None` for a varint, which says itself where it ends.
                let length = match self.shape.ty(at) {
                    ColumnType::Bool => Some(1),
                    ColumnType::F32 => Some(4),
                    ColumnType::F64 => Some(8),
                    ColumnType::Uuid => Some(16),
                    ColumnType::Vector { dims } => Some(4 * usize::from(dims)),
                    ColumnType::Text | ColumnType::Bytes | ColumnType::Json => {
                        let length = cursor.varint()?;
                        Some(usize::try_from(length).map_err(|_| corrupt_row(cursor.at))?)
                    }
                    _ if self.numbers == Numbers::Fixed => Some(self.width(at)),
                    _ => None,
                };
                let start = cursor.at;
                match length {
                    Some(length) => {
                        cursor.take(length)?;
                    }
                    None => {
                        cursor.varint()?;
                    }
                }
                Some((start, cursor.at))
            };
            if let Some(slot) = spans.get_mut(at) {
                *slot = span;
            }
        }
        if cursor.at != value.len() {
            return Err(corrupt_row(cursor.at));
        }
        Ok(())
    }

    fn value(&self, value: &[u8], at: usize, span: Span) -> Result<Value> {
        let Some((start, end)) = span else {
            return Ok(Value::Null);
        };
        let bytes = value.get(start..end).ok_or_else(|| corrupt_row(start))?;
        let bad = || corrupt_row(start);
        let text = || std::str::from_utf8(bytes).map_err(|_| bad());
        let integer = || self.number(bytes, start);
        let long = || i64::try_from(integer()?).map_err(|_| bad());
        let int = || i32::try_from(integer()?).map_err(|_| bad());
        Ok(match self.shape.ty(at) {
            ColumnType::Bool => Value::Bool(match bytes {
                [0] => false,
                [1] => true,
                _ => return Err(bad()),
            }),
            ColumnType::I16 => Value::I16(i16::try_from(integer()?).map_err(|_| bad())?),
            ColumnType::I32 => Value::I32(int()?),
            ColumnType::Date => Value::Date(int()?),
            ColumnType::I64 => Value::I64(long()?),
            ColumnType::Time => Value::Time(long()?),
            ColumnType::Timestamp => Value::Timestamp(long()?),
            ColumnType::TimestampTz => Value::TimestampTz(long()?),
            ColumnType::Decimal { .. } => Value::Decimal(integer()?),
            ColumnType::F32 => Value::F32(f32::from_le_bytes(bytes.try_into().map_err(|_| bad())?)),
            ColumnType::F64 => Value::F64(f64::from_le_bytes(bytes.try_into().map_err(|_| bad())?)),
            ColumnType::Uuid => Value::Uuid(bytes.try_into().map_err(|_| bad())?),
            ColumnType::Text => Value::Text(text()?.into()),
            ColumnType::Json => Value::Json(text()?.into()),
            ColumnType::Bytes => Value::Bytes(bytes.into()),
            ColumnType::Vector { .. } => Value::Vector(floats(bytes).collect()),
            _ => return Err(bad()),
        })
    }

    /// Adds one column of a value to a batch, without a copy of its own for text and vectors.
    fn push(&self, column: &mut ColumnVector, value: &[u8], at: usize, span: Span) -> Result<()> {
        let bytes = span.and_then(|(start, end)| value.get(start..end));
        match (self.shape.ty(at), bytes) {
            (ColumnType::Text | ColumnType::Bytes | ColumnType::Json, Some(bytes)) => {
                push_bytes(column, bytes)
            }
            (ColumnType::Vector { .. }, Some(bytes)) => push_floats(column, floats(bytes)),
            _ => column.push(&self.value(value, at, span)?),
        }
    }

    fn number(&self, bytes: &[u8], offset: usize) -> Result<i128> {
        match self.numbers {
            Numbers::Fixed => {
                let negative = bytes.last().is_some_and(|b| b & 0x80 != 0);
                let mut wide = [if negative { 0xFF } else { 0 }; 16];
                wide.get_mut(..bytes.len())
                    .ok_or_else(|| corrupt_row(offset))?
                    .copy_from_slice(bytes);
                Ok(i128::from_le_bytes(wide))
            }
            Numbers::Varint => {
                let raw = Cursor { bytes, at: 0 }.varint()?;
                Ok((raw >> 1) as i128 ^ -((raw & 1) as i128))
            }
        }
    }
}

fn floats(bytes: &[u8]) -> impl Iterator<Item = f32> + '_ {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|four| f32::from_le_bytes(*four))
}

/// Seven bits in each byte, the lowest first; the top bit says that another byte follows.
fn varint(mut value: u128, out: &mut Vec<u8>) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn variable(bytes: &[u8], out: &mut Vec<u8>) {
    varint(bytes.len() as u128, out);
    out.extend_from_slice(bytes);
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let taken = self
            .at
            .checked_add(length)
            .and_then(|end| self.bytes.get(self.at..end))
            .ok_or_else(|| corrupt_row(self.at))?;
        self.at += length;
        Ok(taken)
    }

    fn varint(&mut self) -> Result<u128> {
        let start = self.at;
        let mut value = 0u128;
        for shift in (0..128).step_by(7) {
            let byte = *self
                .bytes
                .get(self.at)
                .ok_or_else(|| corrupt_row(self.at))?;
            self.at += 1;
            value |= u128::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(corrupt_row(start))
    }
}

/// The `[section]` and `name=value` lines of the newest `OPTIONS-<number>` file.
struct WrittenOptions(BTreeMap<(String, String), String>);

impl WrittenOptions {
    fn read(dir: &Path) -> Result<WrittenOptions> {
        let mut newest: Option<(u64, PathBuf)> = None;
        for entry in std::fs::read_dir(dir).map_err(io_error("list", dir))? {
            let path = entry.map_err(io_error("list", dir))?.path();
            let number = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_prefix("OPTIONS-"))
                .and_then(|number| number.parse().ok());
            if let Some(number) = number
                && newest.as_ref().is_none_or(|(n, _)| number > *n)
            {
                newest = Some((number, path));
            }
        }
        let (_, path) = newest.ok_or_else(|| failed("rocksdb", "settings", "no options file"))?;
        let text = std::fs::read_to_string(&path).map_err(io_error("read", &path))?;
        let mut options = BTreeMap::new();
        let mut section = String::new();
        for line in text.lines().map(str::trim) {
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = name.to_owned();
            } else if let Some((name, value)) = line.split_once('=') {
                options.insert((section.clone(), name.to_owned()), value.to_owned());
            }
        }
        Ok(WrittenOptions(options))
    }

    fn get(&self, section: &str, name: &str) -> Option<&str> {
        self.0
            .get(&(section.to_owned(), name.to_owned()))
            .map(String::as_str)
    }
}

/// The number after `label...=` in the text RocksDB gives for the properties of its tables.
fn table_property(text: &str, label: &str) -> Option<u64> {
    text.split(';')
        .map(str::trim)
        .find(|part| part.starts_with(label))?
        .rsplit_once('=')?
        .1
        .parse()
        .ok()
}

fn property(db: &DB, name: &str) -> Result<u64> {
    db.property_int_value(name)
        .map_err(|e| rocks("property", &e))?
        .ok_or_else(|| failed("rocksdb", "property", name))
}

fn rocks(op: &str, error: &rocksdb::Error) -> Error {
    // The kind only: a message of RocksDB can quote a key.
    failed("rocksdb", op, format!("{:?}", error.kind()))
}

fn corrupt_row(offset: usize) -> Error {
    Error::Corrupt {
        what: "rival row",
        file: "rocksdb".into(),
        offset: offset as u64,
    }
}

// What the five adapters share.

/// The table as the adapters see it: columns and key by position.
pub(super) struct Shape {
    /// The id, type and nullability of each column.
    pub columns: Vec<(ColumnId, ColumnType, bool)>,
    /// The position of each key column.
    pub key: Vec<usize>,
    /// One entry for each key column: whether it descends.
    pub desc: Vec<bool>,
}

impl Shape {
    pub(super) fn new(schema: &TableSchema) -> Result<Shape> {
        schema.validate()?;
        for column in &schema.columns {
            let refused = match column.ty {
                ColumnType::Numeric => "numeric in a rival",
                ColumnType::Interval => "interval in a rival",
                ColumnType::HalfVector { .. } => "halfvec in a rival",
                ColumnType::BitVector { .. } => "bit vector in a rival",
                _ => continue,
            };
            return Err(Error::NotSupported(refused));
        }
        let columns: Vec<_> = schema
            .columns
            .iter()
            .map(|c| (c.id, c.ty, c.nullable))
            .collect();
        let mut key = Vec::with_capacity(schema.key.len());
        for id in &schema.key {
            let at = columns
                .iter()
                .position(|c| c.0 == *id)
                .ok_or_else(|| invalid("an unknown key column"))?;
            // Systems differ on whether -0 and 0, or two NaN, are one key.
            if matches!(
                columns.get(at),
                Some((_, ColumnType::F32 | ColumnType::F64, _))
            ) {
                return Err(Error::NotSupported("a float key column in a rival"));
            }
            key.push(at);
        }
        let desc = (0..key.len())
            .map(|i| schema.key_desc.get(i).copied().unwrap_or(false))
            .collect();
        Ok(Shape { columns, key, desc })
    }

    pub(super) fn ty(&self, at: usize) -> ColumnType {
        self.columns.get(at).map_or(ColumnType::Bool, |c| c.1)
    }

    pub(super) fn key_types(&self) -> Vec<ColumnType> {
        self.key.iter().map(|&at| self.ty(at)).collect()
    }

    /// The positions of the columns asked for, in the order asked.
    pub(super) fn positions(&self, columns: &[ColumnId]) -> Result<Vec<usize>> {
        columns
            .iter()
            .map(|id| {
                self.columns
                    .iter()
                    .position(|c| c.0 == *id)
                    .ok_or_else(|| Error::InvalidArgument(format!("unknown column id {}", id.0)))
            })
            .collect()
    }

    /// Refuses a key that has another number of values or another type than the table's.
    pub(super) fn check_key(&self, key: &[Value]) -> Result<()> {
        let fits = key.len() == self.key.len()
            && key
                .iter()
                .zip(&self.key)
                .all(|(value, &at)| *value != Value::Null && self.ty(at).accepts(value));
        match fits {
            true => Ok(()),
            false => Err(invalid("the key does not fit the table's key columns")),
        }
    }

    pub(super) fn check_batch(&self, batch: &Batch) -> Result<()> {
        let fits = batch.columns.len() == self.columns.len()
            && batch
                .columns
                .iter()
                .zip(&self.columns)
                .all(|(column, c)| same_type(&column.data, c.1) && column.len() == batch.rows)
            && batch
                .selection
                .iter()
                .flatten()
                .all(|&row| usize::from(row) < batch.rows);
        match fits {
            true => Ok(()),
            false => Err(invalid("a batch does not fit the table's columns")),
        }
    }

    /// The values of one row, checked: the type and size of each, and no null where the table or
    /// the key allows none.
    pub(super) fn read_row(&self, batch: &Batch, row: usize, out: &mut Vec<Value>) -> Result<()> {
        out.clear();
        for (at, (column, &(id, ty, nullable))) in
            batch.columns.iter().zip(&self.columns).enumerate()
        {
            let value = column.get(row)?;
            let allowed = match value {
                Value::Null => nullable && !self.key.contains(&at),
                _ => ty.accepts(&value),
            };
            if !allowed {
                return Err(Error::InvalidArgument(format!(
                    "column id {}: row {row} does not fit the column",
                    id.0
                )));
            }
            out.push(value);
        }
        Ok(())
    }
}

fn same_type(data: &ColumnData, ty: ColumnType) -> bool {
    let empty = ColumnVector::new(ty).data;
    match (data, &empty) {
        (ColumnData::Vector { dims: a, .. }, ColumnData::Vector { dims: b, .. }) => a == b,
        _ => std::mem::discriminant(data) == std::mem::discriminant(&empty),
    }
}

/// The rows of a batch that count.
pub(super) fn selected(batch: &Batch) -> Box<dyn Iterator<Item = usize> + '_> {
    match &batch.selection {
        Some(rows) => Box::new(rows.iter().map(|&row| usize::from(row))),
        None => Box::new(0..batch.rows),
    }
}

/// Collects the rows of a scan and hands them on in batches.
pub(super) struct Output<'a> {
    /// One for each column asked for. Every row adds one value to each.
    pub columns: Vec<ColumnVector>,
    rows: usize,
    total: u64,
    each: &'a mut dyn FnMut(&Batch) -> Result<()>,
}

impl<'a> Output<'a> {
    pub(super) fn new(
        shape: &Shape,
        wanted: &[usize],
        each: &'a mut dyn FnMut(&Batch) -> Result<()>,
    ) -> Output<'a> {
        Output {
            columns: wanted
                .iter()
                .map(|&at| ColumnVector::new(shape.ty(at)))
                .collect(),
            rows: 0,
            total: 0,
            each,
        }
    }

    /// The rows still free in the batch being filled, never zero.
    pub(super) fn room(&self) -> usize {
        BATCH_ROWS - self.rows
    }

    /// Counts rows that were added to every column, at most [`Output::room`] of them.
    pub(super) fn add_rows(&mut self, rows: usize) -> Result<()> {
        self.rows += rows;
        if self.rows >= BATCH_ROWS {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        let mut batch = Batch {
            rows: self.rows,
            columns: std::mem::take(&mut self.columns),
            selection: None,
        };
        (self.each)(&batch)?;
        batch.columns.iter_mut().for_each(ColumnVector::clear);
        self.columns = batch.columns;
        self.total += self.rows as u64;
        self.rows = 0;
        Ok(())
    }

    pub(super) fn finish(mut self) -> Result<u64> {
        if self.rows > 0 {
            self.flush()?;
        }
        Ok(self.total)
    }
}

/// Adds a present text, bytes or JSON value.
pub(super) fn push_bytes(column: &mut ColumnVector, bytes: &[u8]) -> Result<()> {
    match &mut column.data {
        ColumnData::Text(v) | ColumnData::Bytes(v) | ColumnData::Json(v) => v.push(bytes)?,
        _ => return Err(invalid("bytes for a column of another type")),
    }
    if let Some(validity) = &mut column.validity {
        validity.push(true);
    }
    Ok(())
}

/// Adds a present vector, which must have as many numbers as the column says.
pub(super) fn push_floats(
    column: &mut ColumnVector,
    floats: impl Iterator<Item = f32>,
) -> Result<()> {
    let ColumnData::Vector { dims, values } = &mut column.data else {
        return Err(invalid("numbers for a column of another type"));
    };
    let before = values.len();
    values.extend(floats);
    if values.len() - before != usize::from(*dims) {
        values.truncate(before);
        return Err(invalid("a vector of another size than its column"));
    }
    if let Some(validity) = &mut column.validity {
        validity.push(true);
    }
    Ok(())
}

pub(super) fn check_profile(
    system: &str,
    profiles: &[&'static str],
    profile: &str,
) -> Result<&'static str> {
    profiles
        .iter()
        .copied()
        .find(|p| *p == profile)
        .ok_or_else(|| Error::InvalidArgument(format!("{system} has no profile `{profile}`")))
}

/// Makes the folder a rival loads into, and refuses one that holds anything.
pub(super) fn claim_dir(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir).map_err(io_error("create", dir))?;
    let mut entries = std::fs::read_dir(dir).map_err(io_error("list", dir))?;
    match entries.next() {
        None => Ok(()),
        Some(_) => Err(Error::AlreadyExists {
            what: "a rival's data folder that is not empty",
        }),
    }
}

/// The bytes of every file in a folder and below it, but for those `skip` names.
pub(super) fn dir_bytes(dir: &Path, skip: &dyn Fn(&str) -> bool) -> Result<u64> {
    let mut total = 0;
    for entry in std::fs::read_dir(dir).map_err(io_error("list", dir))? {
        let entry = entry.map_err(io_error("list", dir))?;
        let path = entry.path();
        let found = entry.metadata().map_err(io_error("stat", &path))?;
        if found.is_dir() {
            total += dir_bytes(&path, skip)?;
        } else if !entry.file_name().to_str().is_some_and(skip) {
            total += found.len();
        }
    }
    Ok(total)
}

pub(super) fn io_error<'a>(
    op: &'static str,
    path: &'a Path,
) -> impl FnOnce(std::io::Error) -> Error + 'a {
    move |error| match error.kind() {
        ErrorKind::StorageFull => Error::DiskFull,
        kind => Error::Io {
            op,
            path: path.display().to_string(),
            kind,
        },
    }
}

/// A library of another system failed. `why` must hold no value and no key.
pub(super) fn failed(system: &str, op: &str, why: impl std::fmt::Display) -> Error {
    Error::InvalidArgument(format!("{system}: {op} failed: {why}"))
}

pub(super) fn invalid(message: &str) -> Error {
    Error::InvalidArgument(message.to_owned())
}

pub(super) fn not_loaded() -> Error {
    invalid("load the rival first")
}

pub(super) fn not_settled() -> Error {
    invalid("settle the rival first: its size is not final")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_of_every_size_come_back() {
        let long = u128::from(u64::MAX);
        for value in [0, 1, 127, 128, 16_383, 16_384, long, u128::MAX] {
            let mut out = Vec::new();
            varint(value, &mut out);
            let mut cursor = Cursor { bytes: &out, at: 0 };
            assert_eq!(cursor.varint(), Ok(value));
            assert_eq!(cursor.at, out.len());
        }
        // Cut short, and more bytes than 128 bits fill.
        for bytes in [&[0x80u8][..], &[0xFF; 20]] {
            assert!(Cursor { bytes, at: 0 }.varint().is_err());
        }
    }

    #[test]
    fn a_damaged_value_is_an_error_not_a_panic() {
        let column = |id, ty| base::ColumnDef {
            id: ColumnId(id),
            ty,
            nullable: true,
            missing: None,
        };
        let schema = TableSchema {
            table: base::TableId(1),
            version: 1,
            columns: vec![
                column(1, ColumnType::I64),
                column(2, ColumnType::Text),
                column(3, ColumnType::I32),
                column(4, ColumnType::Bool),
            ],
            key: vec![ColumnId(1)],
            key_desc: vec![],
            domain_column: None,
            block_bytes: base::DEFAULT_BLOCK_BYTES,
        };
        for numbers in [Numbers::Varint, Numbers::Fixed] {
            let layout = Layout::new(Shape::new(&schema).unwrap(), numbers);
            let row = [
                Value::I64(1),
                Value::Text("abc".into()),
                Value::I32(-7),
                Value::Bool(true),
            ];
            let mut good = Vec::new();
            layout.encode_value(&row, &mut good).unwrap();
            let mut spans = vec![None; 4];
            layout.walk(&good, &mut spans).unwrap();
            for (at, value) in row.iter().enumerate().skip(1) {
                assert_eq!(layout.value(&good, at, spans[at]).as_ref(), Ok(value));
            }
            for end in 0..good.len() {
                assert!(
                    layout.walk(&good[..end], &mut spans).is_err(),
                    "cut at {end}"
                );
            }
            let mut long = good.clone();
            long.push(0);
            assert!(layout.walk(&long, &mut spans).is_err());
        }
    }
}
