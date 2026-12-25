//! Real datasets, opened from the files that their manifests approve.
//!
//! Every file's length and SHA-256 are checked before any of them is read as Parquet. A file is
//! hashed once in a process, and read only while the system still says it is the file that was
//! hashed: the same device and inode, length and times of change.
//!
//! A value becomes ours without being changed, or the dataset is refused: see [`open_real`].
//! Messages name the file, the column and the row, counted from 0 in that file, and never a value,
//! which may be personal.

use crate::manifest::{DatasetManifest, hex};
use aws_lc_rs::digest::{SHA256, digest};
use base::{ColumnType, Result};
use datagen::Dataset;
use std::path::Path;

/// The dataset of an approved manifest, whose files lie in `dir`, the folder that
/// [`DatasetManifest::verify`] takes. Without the feature `rivals` there is no Parquet reader,
/// and this is `NotSupported`.
///
/// Its columns are the manifest's, with the ids 1 and up in that order. These values are taken:
///
/// - integers of the column's width, or of a wider one when every value fits;
/// - floats of the column's width, text, bools and dates;
/// - timestamps in milliseconds, microseconds or nanoseconds, without a remainder below a
///   microsecond, with a time zone for `timestamptz` and without one for `timestamp`;
/// - text of the usual 36 characters for `uuid`, and of RFC 3339 with an offset for
///   `timestamptz`;
/// - lists of 1,536 floats for `vector(1536)`. 64-bit numbers are rounded to 32, which is what
///   any vector column does.
///
/// Anything else is `InvalidArgument`: another type, a null in a column not marked nullable, a
/// value that does not fit, a list of another length, or a column that a file does not have. A
/// file that differs from the manifest is `Corrupt`.
#[cfg(feature = "rivals")]
pub fn open_real(manifest: &DatasetManifest, dir: &Path) -> Result<Box<dyn Dataset>> {
    files::open(manifest, dir)
}

/// The dataset of an approved manifest. It needs the feature `rivals`, which has the Parquet
/// reader, and this build does not have it.
#[cfg(not(feature = "rivals"))]
pub fn open_real(_manifest: &DatasetManifest, _dir: &Path) -> Result<Box<dyn Dataset>> {
    Err(base::Error::NotSupported("M04-S3"))
}

/// What a record says about where a real dataset comes from: the page that the manifest names for
/// it, with a note when its values are rounded, and one SHA-256 for all its files, taken over
/// their listed hashes, as written, in the manifest's order.
pub fn origin(manifest: &DatasetManifest) -> (String, String) {
    let hashes: String = manifest.files.iter().map(|f| f.sha256.as_str()).collect();
    let sha256 = hex(digest(&SHA256, hashes.as_bytes()).as_ref());
    let mut source = manifest.licence_url.clone();
    let vectors = |ty| matches!(ty, ColumnType::Vector { .. });
    if manifest.columns.iter().any(|column| vectors(column.ty)) {
        source.push_str(" (vectors hold 32-bit floats; 64-bit ones in the files are rounded)");
    }
    (source, sha256)
}

#[cfg(feature = "rivals")]
mod files {
    use crate::manifest::{Column, DatasetManifest, Kind, ROW_NUMBER};
    use crate::record::io_error;
    use arrow_array::cast::AsArray;
    use arrow_array::types::{
        Date32Type, Float32Type, Float64Type, Int8Type, Int16Type, Int32Type, Int64Type,
        TimestampMicrosecondType, TimestampMillisecondType, TimestampNanosecondType,
    };
    use arrow_array::{Array, RecordBatch};
    use arrow_schema::{DataType, TimeUnit};
    use base::{
        BATCH_ROWS, Batch, ColumnData, ColumnDef, ColumnId, ColumnType, ColumnVector,
        DEFAULT_BLOCK_BYTES, Error, Result, TableId, TableSchema, Value,
    };
    use datagen::Dataset;
    use datagen::real::{RawSource, RealDataset, RealKey};
    use datagen::{RowIter, WriteClock};
    use parquet::arrow::ProjectionMask;
    use parquet::arrow::arrow_reader::{
        ArrowReaderOptions, ParquetRecordBatchReader, ParquetRecordBatchReaderBuilder,
    };
    use parquet::basic::Type as PhysicalType;
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs::{self, File, Metadata};
    use std::os::unix::fs::MetadataExt;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    /// The numbers of a vector. No other length has a conversion.
    const DIMS: u16 = 1_536;
    /// The column that says when a row was written: the first of these that a manifest has.
    const CLOCK_COLUMNS: [&str; 2] = ["created_date", "tpep_pickup_datetime"];
    /// Days and microseconds from 1970-01-01, where Parquet counts from, to 2000-01-01, where we
    /// do.
    const EPOCH_DAYS: i32 = 10_957;
    const EPOCH_MICROS: i64 = EPOCH_DAYS as i64 * 86_400_000_000;

    #[cfg(test)]
    thread_local! {
        /// How many files this thread has hashed.
        static HASHES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    /// What tells that a file is still the one that was hashed.
    type Stamp = (u64, u64, u64, i64, i64, i64, i64);

    fn stamp(meta: &Metadata) -> Stamp {
        (
            meta.dev(),
            meta.ino(),
            meta.len(),
            meta.mtime(),
            meta.mtime_nsec(),
            meta.ctime(),
            meta.ctime_nsec(),
        )
    }

    /// The files that this process has hashed and found right, by path, length and hash.
    static HASHED: Mutex<BTreeMap<(PathBuf, u64, String), Stamp>> = Mutex::new(BTreeMap::new());

    fn hashed() -> MutexGuard<'static, BTreeMap<(PathBuf, u64, String), Stamp>> {
        HASHED.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A file that was found to be what its manifest says.
    struct Checked {
        path: PathBuf,
        stamp: Stamp,
    }

    /// Checks the length and the SHA-256 of every file, hashing those that are new or have changed
    /// since this process hashed them.
    fn check_files(manifest: &DatasetManifest, dir: &Path) -> Result<Vec<Checked>> {
        let check = |file: &crate::manifest::DataFile| {
            let path = dir.join(&file.file);
            // Taken before the file is read, so that a change while it is read shows later.
            let meta = fs::metadata(&path).map_err(|e| io_error("open", &path, &e))?;
            let stamp = stamp(&meta);
            let key = (path.clone(), file.bytes, file.sha256.clone());
            if hashed().get(&key) != Some(&stamp) {
                let one = DatasetManifest {
                    files: vec![file.clone()],
                    ..manifest.clone()
                };
                one.verify(dir)?;
                #[cfg(test)]
                HASHES.set(HASHES.get() + 1);
                hashed().insert(key, stamp);
            }
            Ok(Checked { path, stamp })
        };
        manifest.files.iter().map(check).collect()
    }

    /// The real dataset of `manifest`.
    pub(super) fn open(manifest: &DatasetManifest, dir: &Path) -> Result<Box<dyn Dataset>> {
        // `DatasetManifest::load` refuses such a manifest; one made by hand is refused here.
        let approval = [
            &manifest.licence,
            &manifest.licence_url,
            &manifest.approved_by,
            &manifest.approved_on,
        ];
        if approval.iter().any(|field| field.trim().is_empty()) {
            return Err(Error::InvalidArgument(format!(
                "dataset {}: the manifest is not approved",
                manifest.name
            )));
        }
        let files = Files {
            files: check_files(manifest, dir)?,
            columns: manifest.columns.clone(),
        };
        // A column that a file does not have is found before any row is read.
        let every: Vec<&Column> = files.columns.iter().collect();
        for file in &files.files {
            reader(file, &every)?;
        }

        let columns = (1..).zip(&manifest.columns).map(|(id, column)| ColumnDef {
            id: ColumnId(id),
            ty: column.ty,
            nullable: column.nullable,
            missing: None,
        });
        let columns: Vec<_> = columns.collect();
        let (key, key_columns) = if manifest.key == [ROW_NUMBER] {
            (RealKey::RowNumber, Vec::new())
        } else {
            let id_of = |name: &String| {
                let at = manifest.columns.iter().position(|c| c.name == *name);
                let column = at.and_then(|at| columns.get(at));
                column.map(|column| column.id).ok_or_else(|| {
                    Error::InvalidArgument(format!(
                        "dataset {}: the key names no column",
                        manifest.name
                    ))
                })
            };
            let ids = manifest.key.iter().map(id_of);
            (RealKey::Columns, ids.collect::<Result<_>>()?)
        };
        let schema = TableSchema {
            table: TableId(1_000),
            version: 1,
            columns,
            key: key_columns,
            key_desc: Vec::new(),
            domain_column: None,
            block_bytes: DEFAULT_BLOCK_BYTES,
        };
        let kind = match manifest.kind {
            Kind::Text => datagen::Kind::Text,
            Kind::Table => datagen::Kind::Table,
            Kind::Vectors => datagen::Kind::Vectors,
        };
        let clock = clock(&files)?;
        Ok(Box::new(RealDataset::new(
            &manifest.name,
            kind,
            Arc::new(schema),
            key,
            clock,
            Arc::new(files),
        )))
    }

    /// The write clock from the column that says when a row was written. It starts at the 1% point
    /// of that column and ends at the 99% point, as some data holds dates that cannot be, and its
    /// tick is a span in which about 10 rows are written.
    fn clock(files: &Files) -> Result<Option<WriteClock>> {
        let time =
            |column: &Column| matches!(column.ty, ColumnType::Timestamp | ColumnType::TimestampTz);
        let found = CLOCK_COLUMNS.iter().find_map(|name| {
            let columns = (1..).zip(&files.columns);
            columns
                .into_iter()
                .find(|(_, column)| column.name == *name && time(column))
        });
        let Some((id, column)) = found else {
            return Ok(None);
        };

        let mut times = Vec::new();
        let mut rows = 0;
        for batch in files.read(vec![column]) {
            let batch = batch?;
            rows += batch.rows as u64;
            for column in &batch.columns {
                if let ColumnData::Timestamp(values) | ColumnData::TimestampTz(values) =
                    &column.data
                {
                    let present = values.iter().enumerate();
                    let present = present.filter(|&(row, _)| !column.is_null(row));
                    times.extend(present.map(|(_, &micros)| micros));
                }
            }
        }
        times.sort_unstable();
        let low = times.len().saturating_sub(1) / 100;
        let high = times.len().saturating_sub(1) - low;
        let (Some(&start), Some(&end)) = (times.get(low), times.get(high)) else {
            return Ok(None);
        };
        let tick = (i128::from(end) - i128::from(start)) * 10 / i128::from(rows);
        Ok(Some(WriteClock {
            column: ColumnId(id),
            start_micros: start,
            tick_micros: i64::try_from(tick).unwrap_or(i64::MAX).max(1),
        }))
    }

    /// The checked files of a dataset and the columns it loads.
    struct Files {
        files: Vec<Checked>,
        columns: Vec<Column>,
    }

    impl Files {
        /// The rows of `columns`, file after file.
        fn read<'a>(&'a self, columns: Vec<&'a Column>) -> Reading<'a> {
            Reading {
                columns,
                files: self.files.iter(),
                current: None,
                done: false,
            }
        }
    }

    impl RawSource for Files {
        fn rows(&self) -> Result<RowIter<'_>> {
            Ok(Box::new(self.read(self.columns.iter().collect())))
        }
    }

    /// One file being read.
    struct Current<'a> {
        file: &'a Checked,
        batches: ParquetRecordBatchReader,
        /// Where each wanted column stands in the batches.
        at: Vec<usize>,
        /// The rows of the file read before.
        row: u64,
    }

    struct Reading<'a> {
        columns: Vec<&'a Column>,
        files: std::slice::Iter<'a, Checked>,
        current: Option<Current<'a>>,
        done: bool,
    }

    impl Reading<'_> {
        fn batch(&mut self) -> Result<Option<Batch>> {
            loop {
                if let Some(current) = &mut self.current {
                    if let Some(read) = current.batches.next() {
                        // An error of the reader may quote a value, so it is not passed on.
                        let read = read.map_err(|_| unreadable(&current.file.path))?;
                        let batch = convert(current, &self.columns, &read)?;
                        current.row += read.num_rows() as u64;
                        return Ok(Some(batch));
                    }
                    self.current = None;
                }
                let Some(file) = self.files.next() else {
                    return Ok(None);
                };
                let (batches, at) = reader(file, &self.columns)?;
                self.current = Some(Current {
                    file,
                    batches,
                    at,
                    row: 0,
                });
            }
        }
    }

    impl Iterator for Reading<'_> {
        type Item = Result<Batch>;

        fn next(&mut self) -> Option<Result<Batch>> {
            if self.done {
                return None;
            }
            let batch = self.batch().transpose();
            // Nothing is read after an error.
            self.done = !matches!(batch, Some(Ok(_)));
            batch
        }
    }

    fn unreadable(path: &Path) -> Error {
        Error::Corrupt {
            what: "parquet file",
            file: path.display().to_string(),
            offset: 0,
        }
    }

    fn refused(path: &Path, column: &Column, row: u64, why: &str) -> Error {
        Error::InvalidArgument(format!(
            "{}: column {}, row {row}: {why}",
            path.display(),
            column.source
        ))
    }

    /// Opens a checked file for the columns, 1,024 rows at a time. Also says where each column
    /// stands in the batches, which hold them in the order of the file, each once.
    fn reader(
        file: &Checked,
        columns: &[&Column],
    ) -> Result<(ParquetRecordBatchReader, Vec<usize>)> {
        let path = &file.path;
        let opened = File::open(path).map_err(|e| io_error("open", path, &e))?;
        let meta = opened.metadata().map_err(|e| io_error("stat", path, &e))?;
        if stamp(&meta) != file.stamp {
            return Err(Error::Corrupt {
                what: "dataset file, which changed after it was checked",
                file: path.display().to_string(),
                offset: 0,
            });
        }
        // Parquet's own types only: what Arrow wrote beside them could give the same data as
        // several types.
        let options = ArrowReaderOptions::new().with_skip_arrow_metadata(true);
        let builder = ParquetRecordBatchReaderBuilder::try_new_with_options(opened, options)
            .map_err(|_| unreadable(path))?;

        let parquet = builder.parquet_schema();
        let fields = builder.schema().fields();
        let mut roots = Vec::with_capacity(columns.len());
        for column in columns {
            let mut named = fields.iter().enumerate();
            let mut named = named
                .by_ref()
                .filter(|(_, field)| *field.name() == column.source);
            let root = match (named.next(), named.next()) {
                (Some((root, field)), None) => {
                    if !converts(field.data_type(), column.ty) {
                        let why = format!(
                            "the file holds {}, which does not become the column's type",
                            field.data_type()
                        );
                        return Err(refused(path, column, 0, &why));
                    }
                    root
                }
                (None, _) => return Err(refused(path, column, 0, "the file has no such column")),
                _ => return Err(refused(path, column, 0, "the file has this column twice")),
            };
            // The reader wraps such a time around when it is far from 1970.
            let old_time = (0..parquet.num_columns()).any(|leaf| {
                parquet.get_column_root_idx(leaf) == root
                    && parquet.column(leaf).physical_type() == PhysicalType::INT96
            });
            if old_time {
                return Err(refused(path, column, 0, "INT96 times are not taken"));
            }
            roots.push(root);
        }
        let in_batch = Vec::from_iter(BTreeSet::from_iter(roots.iter().copied()));
        let at = roots
            .iter()
            .filter_map(|root| in_batch.binary_search(root).ok());
        let at = at.collect();
        let mask = ProjectionMask::roots(parquet, in_batch);
        let batches = builder
            .with_projection(mask)
            .with_batch_size(BATCH_ROWS)
            .build()
            .map_err(|_| unreadable(path))?;
        Ok((batches, at))
    }

    /// Whether a column of Arrow type `from` can become ours of type `to`.
    fn converts(from: &DataType, to: ColumnType) -> bool {
        use ColumnType as T;
        use DataType as D;
        match (to, from) {
            (T::Bool, D::Boolean)
            | (T::I16, D::Int16 | D::Int32 | D::Int64)
            | (T::I32, D::Int32 | D::Int64)
            | (T::I64, D::Int64)
            | (T::F32, D::Float32)
            | (T::F64, D::Float64)
            | (T::Text | T::Uuid | T::TimestampTz, D::Utf8)
            | (T::Date, D::Date32) => true,
            (T::Timestamp, D::Timestamp(unit, None))
            | (T::TimestampTz, D::Timestamp(unit, Some(_))) => *unit != TimeUnit::Second,
            (T::Vector { dims: DIMS }, D::List(item)) => {
                matches!(item.data_type(), D::Float32 | D::Float64)
            }
            _ => false,
        }
    }

    /// The wanted columns of a batch of the file as ours.
    fn convert(current: &Current<'_>, columns: &[&Column], read: &RecordBatch) -> Result<Batch> {
        let path = &current.file.path;
        let mut converted = Vec::with_capacity(columns.len());
        for (column, &at) in columns.iter().zip(&current.at) {
            let array = read.columns().get(at).ok_or_else(|| unreadable(path))?;
            let mut ours = ColumnVector::new(column.ty);
            for row in 0..read.num_rows() {
                let refuse = |why| refused(path, column, current.row + row as u64, why);
                let value = match (array.is_null(row), column.nullable) {
                    (false, _) => value(array.as_ref(), column.ty, row).map_err(refuse)?,
                    (true, true) => Value::Null,
                    (true, false) => {
                        return Err(refuse("a null, and the column is not marked nullable"));
                    }
                };
                ours.push(&value)?;
            }
            converted.push(ours);
        }
        Ok(Batch {
            rows: read.num_rows(),
            columns: converted,
            selection: None,
        })
    }

    const OTHER_TYPE: &str = "a value of another type";
    const NO_FIT: &str = "a value that does not fit the column's type";

    /// The value of a present row, which [`converts`] has said can become one of type `ty`.
    fn value(
        array: &dyn Array,
        ty: ColumnType,
        row: usize,
    ) -> std::result::Result<Value, &'static str> {
        let text = || {
            let array = array.as_string_opt::<i32>().ok_or(OTHER_TYPE)?;
            Ok::<_, &'static str>(array.value(row))
        };
        Ok(match ty {
            ColumnType::Bool => Value::Bool(array.as_boolean_opt().ok_or(OTHER_TYPE)?.value(row)),
            ColumnType::I16 => Value::I16(i16::try_from(integer(array, row)?).map_err(|_| NO_FIT)?),
            ColumnType::I32 => Value::I32(i32::try_from(integer(array, row)?).map_err(|_| NO_FIT)?),
            ColumnType::I64 => Value::I64(integer(array, row)?),
            ColumnType::F32 => {
                let array = array.as_primitive_opt::<Float32Type>().ok_or(OTHER_TYPE)?;
                Value::F32(array.value(row))
            }
            ColumnType::F64 => {
                let array = array.as_primitive_opt::<Float64Type>().ok_or(OTHER_TYPE)?;
                Value::F64(array.value(row))
            }
            ColumnType::Text => Value::Text(text()?.into()),
            ColumnType::Uuid => Value::Uuid(uuid(text()?).ok_or("text that is not a uuid")?),
            ColumnType::Date => {
                let array = array.as_primitive_opt::<Date32Type>().ok_or(OTHER_TYPE)?;
                let days = array.value(row).checked_sub(EPOCH_DAYS);
                // The smallest and the largest number mean infinity to us.
                Value::Date(
                    days.filter(|&d| d != i32::MIN && d != i32::MAX)
                        .ok_or(NO_FIT)?,
                )
            }
            ColumnType::Timestamp => Value::Timestamp(micros(array, row)?),
            ColumnType::TimestampTz => match array.data_type() {
                DataType::Utf8 => Value::TimestampTz(rfc3339(text()?)?),
                _ => Value::TimestampTz(micros(array, row)?),
            },
            ColumnType::Vector { .. } => Value::Vector(vector(array, row)?),
            _ => return Err(OTHER_TYPE),
        })
    }

    fn integer(array: &dyn Array, row: usize) -> std::result::Result<i64, &'static str> {
        let value = match array.data_type() {
            DataType::Int8 => array
                .as_primitive_opt::<Int8Type>()
                .map(|a| i64::from(a.value(row))),
            DataType::Int16 => array
                .as_primitive_opt::<Int16Type>()
                .map(|a| i64::from(a.value(row))),
            DataType::Int32 => array
                .as_primitive_opt::<Int32Type>()
                .map(|a| i64::from(a.value(row))),
            _ => array.as_primitive_opt::<Int64Type>().map(|a| a.value(row)),
        };
        value.ok_or(OTHER_TYPE)
    }

    /// A timestamp of the file as microseconds since 2000.
    fn micros(array: &dyn Array, row: usize) -> std::result::Result<i64, &'static str> {
        let DataType::Timestamp(unit, _) = array.data_type() else {
            return Err(OTHER_TYPE);
        };
        let since_1970 = match unit {
            TimeUnit::Millisecond => {
                let array = array.as_primitive_opt::<TimestampMillisecondType>();
                array.ok_or(OTHER_TYPE)?.value(row).checked_mul(1_000)
            }
            TimeUnit::Microsecond => {
                let array = array.as_primitive_opt::<TimestampMicrosecondType>();
                Some(array.ok_or(OTHER_TYPE)?.value(row))
            }
            TimeUnit::Nanosecond => {
                let array = array.as_primitive_opt::<TimestampNanosecondType>();
                let nanos = array.ok_or(OTHER_TYPE)?.value(row);
                if nanos % 1_000 != 0 {
                    return Err("a time with a part of a microsecond");
                }
                Some(nanos / 1_000)
            }
            TimeUnit::Second => return Err(OTHER_TYPE),
        };
        since_1970.and_then(since_2000).ok_or(NO_FIT)
    }

    /// Microseconds since 1970 as microseconds since 2000, `None` when we have no such time.
    fn since_2000(micros: i64) -> Option<i64> {
        let micros = micros.checked_sub(EPOCH_MICROS)?;
        (micros != i64::MIN && micros != i64::MAX).then_some(micros)
    }

    /// The 16 bytes of `01234567-89ab-cdef-0123-456789abcdef`, in either case.
    fn uuid(text: &str) -> Option<[u8; 16]> {
        let text = text.as_bytes();
        let dashes = [8, 13, 18, 23];
        if text.len() != 36 || dashes.iter().any(|&at| text.get(at) != Some(&b'-')) {
            return None;
        }
        let mut digits = text.iter().enumerate();
        let mut digit = || {
            let (_, &byte) = digits.find(|(at, _)| !dashes.contains(at))?;
            char::from(byte).to_digit(16)
        };
        let mut uuid = [0; 16];
        for byte in &mut uuid {
            *byte = (digit()? * 16 + digit()?) as u8;
        }
        Some(uuid)
    }

    const NOT_A_TIME: &str = "text that is not an RFC 3339 time with an offset";

    /// An RFC 3339 `date-time`, such as `2023-02-05T14:23:50.983374+01:00`, as microseconds since
    /// 2000 in UTC. A leap second and digits below a microsecond other than 0 are refused, as we
    /// cannot hold them.
    fn rfc3339(text: &str) -> std::result::Result<i64, &'static str> {
        let text = text.as_bytes();
        let number = |from: usize, digits: usize| {
            let part = text.get(from..from + digits).ok_or(NOT_A_TIME)?;
            part.iter().try_fold(0, |sum, &byte| match byte {
                b'0'..=b'9' => Ok(sum * 10 + i64::from(byte - b'0')),
                _ => Err(NOT_A_TIME),
            })
        };
        let marks = [(4, "-"), (7, "-"), (10, "Tt"), (13, ":"), (16, ":")];
        let marked = |&(at, any): &(usize, &str)| {
            text.get(at)
                .is_some_and(|byte| any.as_bytes().contains(byte))
        };
        if !marks.iter().all(marked) {
            return Err(NOT_A_TIME);
        }
        let (year, month, day) = (number(0, 4)?, number(5, 2)?, number(8, 2)?);
        let (hour, minute, second) = (number(11, 2)?, number(14, 2)?, number(17, 2)?);
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let month_days = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => 28 + i64::from(leap),
            _ => return Err(NOT_A_TIME),
        };
        if !(1..=month_days).contains(&day) || hour > 23 || minute > 59 || second > 59 {
            return Err(NOT_A_TIME);
        }

        let mut at = 19;
        let mut fraction = 0;
        if text.get(at) == Some(&b'.') {
            at += 1;
            let rest = text.get(at..).unwrap_or_default();
            let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
            if digits == 0 {
                return Err(NOT_A_TIME);
            }
            if rest.iter().take(digits).skip(6).any(|&byte| byte != b'0') {
                return Err("a time with a part of a microsecond");
            }
            let kept = digits.min(6);
            fraction = number(at, kept)? * 10_i64.pow(6 - kept as u32);
            at += digits;
        }
        let offset_minutes = match text.get(at..) {
            Some(b"Z" | b"z") => 0,
            Some([sign @ (b'+' | b'-'), _, _, b':', _, _]) => {
                let (hours, minutes) = (number(at + 1, 2)?, number(at + 4, 2)?);
                if hours > 23 || minutes > 59 {
                    return Err(NOT_A_TIME);
                }
                let east = hours * 60 + minutes;
                if *sign == b'+' { east } else { -east }
            }
            _ => return Err(NOT_A_TIME),
        };

        // Howard Hinnant, "chrono-Compatible Low-Level Date Algorithms", days_from_civil.
        let year = year - i64::from(month <= 2);
        let era = year.div_euclid(400);
        let year_of_era = year.rem_euclid(400);
        let month_from_march = (month + 9) % 12;
        let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        let days = era * 146_097 + day_of_era - 719_468;
        let seconds = days * 86_400 + hour * 3_600 + (minute - offset_minutes) * 60 + second;
        since_2000(seconds * 1_000_000 + fraction).ok_or(NO_FIT)
    }

    /// The numbers of a list of [`DIMS`] floats.
    fn vector(array: &dyn Array, row: usize) -> std::result::Result<Box<[f32]>, &'static str> {
        let list = array.as_list_opt::<i32>().ok_or(OTHER_TYPE)?.value(row);
        if list.len() != usize::from(DIMS) {
            return Err("a list of another length than the vector");
        }
        if list.null_count() > 0 {
            return Err("a null in a list");
        }
        if let Some(floats) = list.as_primitive_opt::<Float32Type>() {
            return Ok(floats.values().iter().copied().collect());
        }
        let doubles = list.as_primitive_opt::<Float64Type>().ok_or(OTHER_TYPE)?;
        let round = |&double: &f64| {
            let float = double as f32;
            // Rounding is what a vector does; a number too large for one is another matter.
            if float.is_infinite() && double.is_finite() {
                Err(NO_FIT)
            } else {
                Ok(float)
            }
        };
        doubles.values().iter().map(round).collect()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::manifest::{DataFile, hex};
        use aws_lc_rs::digest::{SHA256, digest};

        #[test]
        fn a_file_is_hashed_once_while_it_stays_as_it_was() {
            let dir = std::env::temp_dir().join(format!("bench-hashed-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let file = |name: &str| {
                fs::write(dir.join(name), name).unwrap();
                DataFile {
                    url: "https://example.org".to_owned(),
                    file: name.to_owned(),
                    sha256: hex(digest(&SHA256, name.as_bytes()).as_ref()),
                    bytes: name.len() as u64,
                }
            };
            let manifest = DatasetManifest {
                name: "small".to_owned(),
                kind: Kind::Table,
                licence: "CC0".to_owned(),
                licence_url: "https://example.org".to_owned(),
                approved_by: "someone".to_owned(),
                approved_on: "2026-12-25".to_owned(),
                rows: 0,
                key: vec![ROW_NUMBER.to_owned()],
                files: vec![file("one"), file("two")],
                columns: Vec::new(),
            };
            let hashed = || {
                check_files(&manifest, &dir).map(drop)?;
                Ok::<_, Error>(HASHES.get())
            };
            assert_eq!(hashed(), Ok(2));
            assert_eq!(hashed(), Ok(2));
            // Another file with the same bytes is read again.
            fs::write(dir.join("new"), "two").unwrap();
            fs::rename(dir.join("new"), dir.join("two")).unwrap();
            assert_eq!(hashed(), Ok(3));
            fs::write(dir.join("new"), "six").unwrap();
            fs::rename(dir.join("new"), dir.join("two")).unwrap();
            assert!(matches!(hashed(), Err(Error::Corrupt { .. })));
            fs::remove_dir_all(&dir).unwrap();
        }
    }
}

#[cfg(all(test, not(feature = "rivals")))]
mod tests {
    use super::*;
    use base::Error;

    #[test]
    fn without_the_feature_no_real_dataset_opens() {
        let manifest = DatasetManifest {
            name: "small".to_owned(),
            kind: crate::manifest::Kind::Table,
            licence: "CC0".to_owned(),
            licence_url: "https://example.org".to_owned(),
            approved_by: "someone".to_owned(),
            approved_on: "2026-12-25".to_owned(),
            rows: 0,
            key: Vec::new(),
            files: Vec::new(),
            columns: Vec::new(),
        };
        let refused = open_real(&manifest, Path::new("nowhere")).err();
        assert_eq!(refused, Some(Error::NotSupported("M04-S3")));
    }
}
