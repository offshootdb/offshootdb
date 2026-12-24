//! Parquet files as a rival, written and read with the `parquet` and Arrow crates. The settings
//! and their reasons are in `lab/rivals/parquet.md`.
//!
//! The end of the file holds what this adapter and DuckDB's share: our dates against theirs, and
//! Arrow columns as ours.

use super::rocksdb::{
    Output, Shape, check_profile, claim_dir, dir_bytes, failed, invalid, io_error, not_loaded,
    not_settled, push_bytes, push_floats, selected,
};
use super::{Rival, RivalOpts, RivalReader};
use arrow_array::cast::AsArray;
use arrow_array::types::{
    Date32Type, Decimal128Type, Float32Type, Float64Type, Int8Type, Int16Type, Int32Type,
    Int64Type, Time64MicrosecondType, TimestampMicrosecondType,
};
use arrow_array::{
    Array, ArrayRef, BinaryArray, BooleanArray, Date32Array, Decimal128Array, FixedSizeBinaryArray,
    FixedSizeListArray, Float32Array, Float64Array, Int16Array, Int32Array, Int64Array,
    RecordBatch, StringArray, Time64MicrosecondArray, TimestampMicrosecondArray,
};
use arrow_buffer::NullBuffer;
use arrow_schema::{DataType, Field, Schema, TimeUnit};
use base::{Batch, ColumnId, ColumnType, ColumnVector, Error, Result, TableSchema, Value};
use parquet::arrow::arrow_reader::{
    ArrowReaderMetadata, ArrowReaderOptions, ParquetRecordBatchReaderBuilder,
};
use parquet::arrow::{ArrowSchemaConverter, ArrowWriter, ProjectionMask};
use parquet::basic::{Compression, Encoding, Type as PhysicalType, ZstdLevel};
use parquet::errors::ParquetError;
use parquet::file::properties::{EnabledStatistics, WriterProperties, WriterVersion};
use parquet::file::reader::{ChunkReader, FileReader, SerializedFileReader};
use parquet::schema::types::ColumnPath;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// The settings tried, the default first: a dictionary everywhere, and what a column falls back
/// to when its dictionary grows too large.
pub const PROFILES: &[&str] = &["dict-plain", "dict-delta", "dict-delta-bss"];

const FILE: &str = "data.parquet";
const ZSTD_LEVEL: i32 = 3;
const ROW_GROUP_ROWS: usize = 1 << 20;
/// Both are timed once, and `decode_native` keeps the faster one.
const DECODE_BATCH_SIZES: [usize; 2] = [1024, 8192];
const CALIBRATION_ROUNDS: usize = 3;

pub(crate) fn open(opts: &RivalOpts) -> Result<Box<dyn Rival>> {
    let profile = check_profile("parquet", PROFILES, &opts.profile)?;
    Ok(Box::new(Parquet {
        dir: opts.dir.clone(),
        profile,
        shape: None,
        settled: false,
        decode_batch: Arc::default(),
    }))
}

struct Parquet {
    dir: PathBuf,
    profile: &'static str,
    /// Set once a load has written its file.
    shape: Option<Arc<Shape>>,
    settled: bool,
    /// The batch size the last reader kept, 0 before there was one.
    decode_batch: Arc<AtomicUsize>,
}

impl Parquet {
    fn path(&self) -> PathBuf {
        self.dir.join(FILE)
    }

    fn properties(&self, schema: &Schema) -> Result<WriterProperties> {
        let version = match self.profile {
            "dict-plain" => WriterVersion::PARQUET_1_0,
            _ => WriterVersion::PARQUET_2_0,
        };
        let level = ZstdLevel::try_new(ZSTD_LEVEL).map_err(|e| parquet_error("zstd level", &e))?;
        let mut properties = WriterProperties::builder()
            .set_writer_version(version)
            .set_compression(Compression::ZSTD(level))
            .set_dictionary_enabled(true)
            .set_max_row_group_row_count(Some(ROW_GROUP_ROWS))
            .set_statistics_enabled(EnabledStatistics::Page)
            .set_offset_index_disabled(false);
        if self.profile == "dict-delta-bss" {
            // The leaves of the file: a float column, or the floats of a vector column.
            let leaves = ArrowSchemaConverter::new()
                .convert(schema)
                .map_err(|e| parquet_error("schema", &e))?;
            for leaf in leaves.columns() {
                if matches!(
                    leaf.physical_type(),
                    PhysicalType::FLOAT | PhysicalType::DOUBLE
                ) {
                    properties = properties
                        .set_column_encoding(leaf.path().clone(), Encoding::BYTE_STREAM_SPLIT);
                }
            }
        }
        Ok(properties.build())
    }

    fn write(&self, shape: &Shape, rows: &mut dyn Iterator<Item = Result<Batch>>) -> Result<u64> {
        let schema = Arc::new(arrow_schema(shape));
        let properties = self.properties(&schema)?;
        let path = self.path();
        let file = File::create_new(&path).map_err(io_error("create", &path))?;
        let mut writer = ArrowWriter::try_new(file, schema.clone(), Some(properties))
            .map_err(|e| parquet_error("create", &e))?;
        let mut count = 0;
        let mut row = Vec::new();
        for batch in rows {
            let batch = batch?;
            shape.check_batch(&batch)?;
            let mut columns = vec![Vec::with_capacity(batch.rows); shape.columns.len()];
            for at in selected(&batch) {
                shape.read_row(&batch, at, &mut row)?;
                for (column, value) in columns.iter_mut().zip(row.drain(..)) {
                    column.push(value);
                }
                count += 1;
            }
            let arrays = columns
                .iter()
                .enumerate()
                .map(|(at, values)| array(shape.ty(at), values))
                .collect::<Result<Vec<_>>>()?;
            let record = RecordBatch::try_new(schema.clone(), arrays)
                .map_err(|_| failed("parquet", "batch", "arrow error"))?;
            writer
                .write(&record)
                .map_err(|e| parquet_error("write", &e))?;
        }
        writer.close().map_err(|e| parquet_error("close", &e))?;
        Ok(count)
    }
}

impl Rival for Parquet {
    fn name(&self) -> &'static str {
        "parquet"
    }

    fn version(&self) -> Result<String> {
        Ok(WriterProperties::builder().build().created_by().to_owned())
    }

    fn settings(&self) -> Result<BTreeMap<String, String>> {
        // Any column: every setting but the encoding of floats is the same for all.
        let any = ColumnPath::from("c");
        let schema = match &self.shape {
            Some(shape) => arrow_schema(shape),
            None => Schema::empty(),
        };
        let used = self.properties(&schema)?;
        let fallback = match self.profile {
            "dict-plain" => "plain",
            "dict-delta" => "delta",
            _ => "delta, byte stream split for floats and vectors",
        };
        let sizes = DECODE_BATCH_SIZES.map(|size| size.to_string()).join(",");
        let mut settings: BTreeMap<String, String> = [
            ("profile", self.profile.to_owned()),
            ("writer_version", format!("{:?}", used.writer_version())),
            ("compression", format!("{:?}", used.compression(&any))),
            ("dictionary", used.dictionary_enabled(&any).to_string()),
            ("fallback_encoding", fallback.to_owned()),
            (
                "max_row_group_rows",
                format!("{:?}", used.max_row_group_row_count()),
            ),
            ("statistics", format!("{:?}", used.statistics_enabled(&any))),
            ("page_index", (!used.offset_index_disabled()).to_string()),
            (
                "dictionary_page_size_limit",
                used.column_dictionary_page_size_limit(&any).to_string(),
            ),
            (
                "data_page_size_limit",
                used.column_data_page_size_limit(&any).to_string(),
            ),
            (
                "data_page_row_count_limit",
                used.data_page_row_count_limit().to_string(),
            ),
            ("created_by", used.created_by().to_owned()),
            ("write_threads", "1".to_owned()),
            ("decode_threads", "1".to_owned()),
            ("decode_batch_sizes", sizes),
            ("decode_string_type", "Utf8View, BinaryView".to_owned()),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
        let chosen = self.decode_batch.load(Ordering::Relaxed);
        if chosen > 0 {
            settings.insert("decode_native_batch_size".to_owned(), chosen.to_string());
        }
        if self.shape.is_some() {
            // What the file itself says.
            let path = self.path();
            let file = File::open(&path).map_err(io_error("open", &path))?;
            let reader = SerializedFileReader::new(file).map_err(|e| parquet_error("open", &e))?;
            let metadata = reader.metadata();
            let chunks: Vec<_> = (0..metadata.num_row_groups())
                .flat_map(|group| metadata.row_group(group).columns())
                .collect();
            let encodings: BTreeSet<String> = chunks
                .iter()
                .flat_map(|chunk| {
                    chunk
                        .encodings()
                        .map(|encoding| format!("{}:{encoding:?}", chunk.column_path().string()))
                })
                .collect();
            let indexed = chunks
                .iter()
                .all(|c| c.column_index_offset().is_some() && c.offset_index_offset().is_some());
            let encodings = Vec::from_iter(encodings).join(" ");
            let codecs: BTreeSet<String> = chunks
                .iter()
                .map(|chunk| format!("{:?}", chunk.compression()))
                .collect();
            settings.insert(
                "file_version".to_owned(),
                metadata.file_metadata().version().to_string(),
            );
            settings.insert(
                "file_compression".to_owned(),
                Vec::from_iter(codecs).join(" "),
            );
            settings.insert(
                "file_row_groups".to_owned(),
                metadata.num_row_groups().to_string(),
            );
            settings.insert("file_encodings".to_owned(), encodings);
            settings.insert("file_has_page_index".to_owned(), indexed.to_string());
        }
        Ok(settings)
    }

    fn load(
        &mut self,
        schema: &TableSchema,
        rows: &mut dyn Iterator<Item = Result<Batch>>,
    ) -> Result<u64> {
        let shape = Shape::new(schema)?;
        claim_dir(&self.dir)?;
        let count = self.write(&shape, rows)?;
        self.shape = Some(Arc::new(shape));
        Ok(count)
    }

    fn settle(&mut self) -> Result<()> {
        self.shape.as_ref().ok_or_else(not_loaded)?;
        // The file is complete; make it and its name durable.
        for path in [self.path(), self.dir.clone()] {
            File::open(&path)
                .and_then(|file| file.sync_all())
                .map_err(io_error("sync", &path))?;
        }
        self.settled = true;
        Ok(())
    }

    fn size_on_disk(&self) -> Result<u64> {
        if !self.settled {
            return Err(not_settled());
        }
        dir_bytes(&self.dir, &|_| false)
    }

    fn reader(&self) -> Result<Box<dyn RivalReader>> {
        let shape = self.shape.clone().ok_or_else(not_loaded)?;
        let path = self.path();
        let file = File::open(&path).map_err(io_error("open", &path))?;
        let length = file.metadata().map_err(io_error("stat", &path))?.len();
        let length = usize::try_from(length).map_err(|_| invalid("the file is too large"))?;
        let data = file
            .get_bytes(0, length)
            .map_err(|e| parquet_error("read", &e))?;
        reader(path, shape, data, &self.decode_batch)
    }
}

/// `data` is the whole file in memory. Its type is that of the `bytes` crate, which `bench` does
/// not depend on, so it stays a parameter.
fn reader<B: ChunkReader + Clone + Send + 'static>(
    path: PathBuf,
    shape: Arc<Shape>,
    data: B,
    decode_batch: &AtomicUsize,
) -> Result<Box<dyn RivalReader>> {
    let plain = ArrowReaderMetadata::load(&data, ArrowReaderOptions::new())
        .map_err(|e| parquet_error("open", &e))?;
    // Views decode strings without a copy: the fastest the Arrow reader offers.
    let fields: Vec<Field> = plain
        .schema()
        .fields()
        .iter()
        .map(|field| {
            let field = field.as_ref().clone();
            match field.data_type() {
                DataType::Utf8 => field.with_data_type(DataType::Utf8View),
                DataType::Binary => field.with_data_type(DataType::BinaryView),
                _ => field,
            }
        })
        .collect();
    let views = Arc::new(Schema::new_with_metadata(
        fields,
        plain.schema().metadata().clone(),
    ));
    let native = ArrowReaderMetadata::load(&data, ArrowReaderOptions::new().with_schema(views))
        .map_err(|e| parquet_error("open", &e))?;
    let mut reader = ParquetReader {
        path,
        shape,
        data,
        native,
        batch_size: DECODE_BATCH_SIZES[0],
    };
    // Timed here, when the reader is made, so that no measured call pays for the choice.
    let all: Vec<usize> = (0..reader.shape.columns.len()).collect();
    let mut fastest = Duration::MAX;
    for size in DECODE_BATCH_SIZES {
        for _ in 0..CALIBRATION_ROUNDS {
            let start = Instant::now();
            reader.decode(&all, size)?;
            if start.elapsed() < fastest {
                fastest = start.elapsed();
                reader.batch_size = size;
            }
        }
    }
    decode_batch.store(reader.batch_size, Ordering::Relaxed);
    Ok(Box::new(reader))
}

struct ParquetReader<B> {
    path: PathBuf,
    shape: Arc<Shape>,
    data: B,
    native: ArrowReaderMetadata,
    batch_size: usize,
}

impl<B: ChunkReader + Clone + 'static> ParquetReader<B> {
    fn decode(&self, columns: &[usize], batch_size: usize) -> Result<u64> {
        let builder = ParquetRecordBatchReaderBuilder::new_with_metadata(
            self.data.clone(),
            self.native.clone(),
        );
        if columns.is_empty() {
            return rows_in(builder.metadata().file_metadata().num_rows());
        }
        let mask = ProjectionMask::roots(builder.parquet_schema(), columns.iter().copied());
        let batches = builder
            .with_projection(mask)
            .with_batch_size(batch_size)
            .build()
            .map_err(|e| parquet_error("decode", &e))?;
        let mut rows = 0;
        for batch in batches {
            let batch = batch.map_err(|_| failed("parquet", "decode", "arrow error"))?;
            for column in batch.columns() {
                std::hint::black_box(column);
            }
            rows += batch.num_rows() as u64;
        }
        Ok(rows)
    }
}

impl<B: ChunkReader + Clone + Send + 'static> RivalReader for ParquetReader<B> {
    fn point_read(&mut self, _: &[Value], _: &[ColumnId]) -> Result<Option<Vec<Value>>> {
        Err(Error::NotSupported("point reads of Parquet files"))
    }

    fn scan(
        &mut self,
        columns: &[ColumnId],
        each: &mut dyn FnMut(&Batch) -> Result<()>,
    ) -> Result<u64> {
        let wanted = self.shape.positions(columns)?;
        // From the file, as every rival reads, not from the copy in memory.
        let file = File::open(&self.path).map_err(io_error("open", &self.path))?;
        let builder = ParquetRecordBatchReaderBuilder::try_new(file)
            .map_err(|e| parquet_error("open", &e))?;
        let mut out = Output::new(&self.shape, &wanted, each);
        if wanted.is_empty() {
            let mut left = rows_in(builder.metadata().file_metadata().num_rows())?;
            while left > 0 {
                let rows = left.min(out.room() as u64);
                left -= rows;
                out.add_rows(rows as usize)?;
            }
            return out.finish();
        }
        // The reader gives the columns in the order of the file, each once.
        let in_file: Vec<usize> = BTreeSet::from_iter(wanted.iter().copied())
            .into_iter()
            .collect();
        let mask = ProjectionMask::roots(builder.parquet_schema(), in_file.iter().copied());
        let batches = builder
            .with_projection(mask)
            .with_batch_size(base::BATCH_ROWS)
            .build()
            .map_err(|e| parquet_error("scan", &e))?;
        for batch in batches {
            let batch = batch.map_err(|_| failed("parquet", "scan", "arrow error"))?;
            append_batch(
                &mut out,
                &self.shape,
                &wanted,
                &in_file,
                &batch,
                MinusInfinity::PARQUET,
            )?;
        }
        out.finish()
    }

    fn decode_native(&mut self, columns: &[ColumnId]) -> Result<u64> {
        let wanted = self.shape.positions(columns)?;
        self.decode(&wanted, self.batch_size)
    }
}

fn rows_in(rows: i64) -> Result<u64> {
    u64::try_from(rows).map_err(|_| invalid("a negative number of rows"))
}

fn arrow_type(ty: ColumnType) -> DataType {
    let micros = TimeUnit::Microsecond;
    match ty {
        ColumnType::Bool => DataType::Boolean,
        ColumnType::I16 => DataType::Int16,
        ColumnType::I32 => DataType::Int32,
        ColumnType::F32 => DataType::Float32,
        ColumnType::F64 => DataType::Float64,
        ColumnType::Decimal { precision, scale } => DataType::Decimal128(precision, scale as i8),
        ColumnType::Date => DataType::Date32,
        ColumnType::Time => DataType::Time64(micros),
        ColumnType::Timestamp => DataType::Timestamp(micros, None),
        ColumnType::TimestampTz => DataType::Timestamp(micros, Some("UTC".into())),
        ColumnType::Uuid => DataType::FixedSizeBinary(16),
        ColumnType::Text | ColumnType::Json => DataType::Utf8,
        ColumnType::Bytes => DataType::Binary,
        ColumnType::Vector { dims } => DataType::FixedSizeList(item(), i32::from(dims)),
        // `Shape::new` refuses the types that are left.
        _ => DataType::Int64,
    }
}

fn item() -> Arc<Field> {
    Arc::new(Field::new("item", DataType::Float32, false))
}

/// The columns are named `c<id>`.
fn arrow_schema(shape: &Shape) -> Schema {
    Schema::new(
        shape
            .columns
            .iter()
            .map(|&(id, ty, nullable)| Field::new(format!("c{}", id.0), arrow_type(ty), nullable))
            .collect::<Vec<_>>(),
    )
}

/// One column as an Arrow array. The values were checked against the type; what is not of it is
/// null.
fn array(ty: ColumnType, values: &[Value]) -> Result<ArrayRef> {
    let refused = |_| failed("parquet", "array", "arrow error");
    macro_rules! collect {
        ($($variant:ident)|+) => {
            values
                .iter()
                .map(|value| match value {
                    $(Value::$variant(v))|+ => Some(*v),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
    }
    let minus = MinusInfinity::PARQUET;
    let micros = || {
        values
            .iter()
            .map(|value| match value {
                Value::Timestamp(v) | Value::TimestampTz(v) => unix_micros(*v, minus).map(Some),
                _ => Ok(None),
            })
            .collect::<Result<Vec<_>>>()
    };
    let bytes = || {
        values
            .iter()
            .map(|value| match value {
                Value::Text(v) | Value::Json(v) => Some(v.as_bytes()),
                Value::Bytes(v) => Some(&v[..]),
                Value::Uuid(v) => Some(&v[..]),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let text = || {
        values
            .iter()
            .map(|value| match value {
                Value::Text(v) | Value::Json(v) => Some(&**v),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    Ok(match ty {
        ColumnType::Bool => Arc::new(BooleanArray::from(collect!(Bool))),
        ColumnType::I16 => Arc::new(Int16Array::from(collect!(I16))),
        ColumnType::I32 => Arc::new(Int32Array::from(collect!(I32))),
        ColumnType::I64 => Arc::new(Int64Array::from(collect!(I64))),
        ColumnType::F32 => Arc::new(Float32Array::from(collect!(F32))),
        ColumnType::F64 => Arc::new(Float64Array::from(collect!(F64))),
        ColumnType::Decimal { precision, scale } => Arc::new(
            Decimal128Array::from(collect!(Decimal))
                .with_precision_and_scale(precision, scale as i8)
                .map_err(refused)?,
        ),
        ColumnType::Date => Arc::new(Date32Array::from(
            values
                .iter()
                .map(|value| match value {
                    Value::Date(v) => unix_days(*v, minus).map(Some),
                    _ => Ok(None),
                })
                .collect::<Result<Vec<_>>>()?,
        )),
        ColumnType::Time => Arc::new(Time64MicrosecondArray::from(collect!(Time))),
        ColumnType::Timestamp => Arc::new(TimestampMicrosecondArray::from(micros()?)),
        ColumnType::TimestampTz => {
            Arc::new(TimestampMicrosecondArray::from(micros()?).with_timezone("UTC"))
        }
        ColumnType::Uuid => Arc::new(
            FixedSizeBinaryArray::try_from_sparse_iter_with_size(bytes().into_iter(), 16)
                .map_err(refused)?,
        ),
        ColumnType::Text | ColumnType::Json => Arc::new(StringArray::from(text())),
        ColumnType::Bytes => Arc::new(BinaryArray::from(bytes())),
        ColumnType::Vector { dims } => {
            let mut floats = Vec::with_capacity(values.len() * usize::from(dims));
            let present: Vec<bool> = values
                .iter()
                .map(|value| match value {
                    Value::Vector(v) => {
                        floats.extend_from_slice(v);
                        true
                    }
                    // A null list still takes its place in the child.
                    _ => {
                        floats.resize(floats.len() + usize::from(dims), 0.0);
                        false
                    }
                })
                .collect();
            Arc::new(
                FixedSizeListArray::try_new(
                    item(),
                    i32::from(dims),
                    Arc::new(Float32Array::from(floats)),
                    Some(NullBuffer::from(present)),
                )
                .map_err(refused)?,
            )
        }
        _ => return Err(invalid("a type that no rival takes")),
    })
}

fn parquet_error(op: &str, error: &ParquetError) -> Error {
    // The kind only: a message could quote a value.
    let kind = match error {
        ParquetError::General(_) => "general error",
        ParquetError::NYI(_) => "not implemented",
        ParquetError::EOF(_) => "end of file",
        ParquetError::ArrowError(_) => "arrow error",
        ParquetError::External(_) => "external error",
        _ => "other error",
    };
    failed("parquet", op, kind)
}

// What this adapter and DuckDB's share.

/// Days from 1970-01-01, where Arrow, Parquet and DuckDB count from, to 2000-01-01, where we do.
const EPOCH_DAYS: i32 = 10_957;
const EPOCH_MICROS: i64 = EPOCH_DAYS as i64 * 86_400_000_000;

/// What a system writes for minus infinity. All of them write the largest integer for plus
/// infinity, as we do.
#[derive(Clone, Copy)]
pub(super) struct MinusInfinity {
    pub days: i32,
    pub micros: i64,
}

impl MinusInfinity {
    /// Parquet has no infinity, so ours stay as they are.
    pub(super) const PARQUET: MinusInfinity = MinusInfinity {
        days: i32::MIN,
        micros: i64::MIN,
    };
}

fn out_of_range() -> Error {
    invalid("a date or a time out of the system's range")
}

/// Our date as days since 1970. The infinities stay infinities.
pub(super) fn unix_days(days: i32, minus: MinusInfinity) -> Result<i32> {
    match days {
        i32::MIN => Ok(minus.days),
        i32::MAX => Ok(i32::MAX),
        _ => days
            .checked_add(EPOCH_DAYS)
            .filter(|&d| d != minus.days && d != i32::MAX)
            .ok_or_else(out_of_range),
    }
}

pub(super) fn unix_micros(micros: i64, minus: MinusInfinity) -> Result<i64> {
    match micros {
        i64::MIN => Ok(minus.micros),
        i64::MAX => Ok(i64::MAX),
        _ => micros
            .checked_add(EPOCH_MICROS)
            .filter(|&m| m != minus.micros && m != i64::MAX)
            .ok_or_else(out_of_range),
    }
}

fn our_days(days: i32, minus: MinusInfinity) -> Result<i32> {
    match days {
        i32::MAX => Ok(i32::MAX),
        _ if days == minus.days => Ok(i32::MIN),
        _ => days.checked_sub(EPOCH_DAYS).ok_or_else(out_of_range),
    }
}

fn our_micros(micros: i64, minus: MinusInfinity) -> Result<i64> {
    match micros {
        i64::MAX => Ok(i64::MAX),
        _ if micros == minus.micros => Ok(i64::MIN),
        _ => micros.checked_sub(EPOCH_MICROS).ok_or_else(out_of_range),
    }
}

/// Adds a whole Arrow batch. `in_file` names, ascending, the table's column behind each column of
/// the batch, and `wanted` the columns of the output.
pub(super) fn append_batch(
    out: &mut Output<'_>,
    shape: &Shape,
    wanted: &[usize],
    in_file: &[usize],
    batch: &RecordBatch,
    minus: MinusInfinity,
) -> Result<()> {
    let mut at = 0;
    while at < batch.num_rows() {
        let rows = out.room().min(batch.num_rows() - at);
        for (column, position) in out.columns.iter_mut().zip(wanted) {
            let array = in_file
                .binary_search(position)
                .ok()
                .and_then(|i| batch.columns().get(i))
                .ok_or_else(|| invalid("a column is missing from an Arrow batch"))?;
            append(column, shape.ty(*position), array, at..at + rows, minus).map_err(|error| {
                match error {
                    Error::InvalidArgument(why) => invalid(&format!(
                        "{why}, column of Arrow type {}",
                        array.data_type()
                    )),
                    other => other,
                }
            })?;
        }
        out.add_rows(rows)?;
        at += rows;
    }
    Ok(())
}

/// Adds rows of an Arrow column to one of ours.
fn append(
    column: &mut ColumnVector,
    ty: ColumnType,
    array: &dyn Array,
    rows: Range<usize>,
    minus: MinusInfinity,
) -> Result<()> {
    fn each<A: Array>(
        column: &mut ColumnVector,
        array: Option<&A>,
        rows: Range<usize>,
        mut push: impl FnMut(&mut ColumnVector, &A, usize) -> Result<()>,
    ) -> Result<()> {
        let array = array
            .filter(|a| rows.end <= a.len())
            .ok_or_else(|| invalid("an Arrow column of another type than expected"))?;
        for row in rows {
            match array.is_null(row) {
                true => column.push(&Value::Null)?,
                false => push(column, array, row)?,
            }
        }
        Ok(())
    }
    macro_rules! primitive {
        ($arrow:ty, $value:expr) => {
            each(
                column,
                array.as_primitive_opt::<$arrow>(),
                rows,
                |c, a, i| c.push(&$value(a.value(i))?),
            )
        };
    }
    match ty {
        // DuckDB hands a boolean over as a byte when it keeps every type exact.
        ColumnType::Bool => match array.as_primitive_opt::<Int8Type>() {
            Some(bytes) => each(column, Some(bytes), rows, |c, a, i| {
                c.push(&Value::Bool(a.value(i) != 0))
            }),
            None => each(column, array.as_boolean_opt(), rows, |c, a, i| {
                c.push(&Value::Bool(a.value(i)))
            }),
        },
        ColumnType::I16 => primitive!(Int16Type, |v| Ok::<_, Error>(Value::I16(v))),
        ColumnType::I32 => primitive!(Int32Type, |v| Ok::<_, Error>(Value::I32(v))),
        ColumnType::I64 => primitive!(Int64Type, |v| Ok::<_, Error>(Value::I64(v))),
        ColumnType::F32 => primitive!(Float32Type, |v| Ok::<_, Error>(Value::F32(v))),
        ColumnType::F64 => primitive!(Float64Type, |v| Ok::<_, Error>(Value::F64(v))),
        ColumnType::Decimal { .. } => {
            primitive!(Decimal128Type, |v| Ok::<_, Error>(Value::Decimal(v)))
        }
        ColumnType::Date => primitive!(Date32Type, |v| our_days(v, minus).map(Value::Date)),
        ColumnType::Time => {
            primitive!(Time64MicrosecondType, |v| Ok::<_, Error>(Value::Time(v)))
        }
        ColumnType::Timestamp => primitive!(TimestampMicrosecondType, |v| {
            our_micros(v, minus).map(Value::Timestamp)
        }),
        ColumnType::TimestampTz => primitive!(TimestampMicrosecondType, |v| {
            our_micros(v, minus).map(Value::TimestampTz)
        }),
        ColumnType::Uuid => each(column, array.as_fixed_size_binary_opt(), rows, |c, a, i| {
            let uuid = a.value(i).try_into();
            c.push(&Value::Uuid(
                uuid.map_err(|_| invalid("a uuid of another size"))?,
            ))
        }),
        ColumnType::Text | ColumnType::Json => match array.as_string_view_opt() {
            Some(views) => each(column, Some(views), rows, |c, a, i| {
                push_bytes(c, a.value(i).as_bytes())
            }),
            None => each(column, array.as_string_opt::<i32>(), rows, |c, a, i| {
                push_bytes(c, a.value(i).as_bytes())
            }),
        },
        ColumnType::Bytes => match array.as_binary_view_opt() {
            Some(views) => each(column, Some(views), rows, |c, a, i| {
                push_bytes(c, a.value(i))
            }),
            None => each(column, array.as_binary_opt::<i32>(), rows, |c, a, i| {
                push_bytes(c, a.value(i))
            }),
        },
        ColumnType::Vector { .. } => {
            each(column, array.as_fixed_size_list_opt(), rows, |c, a, i| {
                let start = a.value_offset_at(i);
                let length = usize::try_from(a.value_length()).unwrap_or(0);
                let floats = a
                    .values()
                    .as_primitive_opt::<Float32Type>()
                    .and_then(|child| child.values().get(start..start + length))
                    .ok_or_else(|| invalid("a vector without its floats"))?;
                push_floats(c, floats.iter().copied())
            })
        }
        _ => Err(invalid("a type that no rival takes")),
    }
}
