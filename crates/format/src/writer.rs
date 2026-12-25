//! Turning sorted row versions into data blocks.
//!
//! [`BlockWriter::push`] checks a batch and holds its rows by column, the internal columns in
//! front. [`BlockWriter::finish`] takes rows from the front, as many as make a data block close
//! to the target size, and keeps the rest for the next block. So before a table, an encryption
//! domain or the input ends, the caller calls `finish` until [`BlockWriter::pending_rows`] is 0.
//!
//! The same pushes and calls give the same bytes: nothing here depends on time or chance. With a
//! sealer the nonces are the sealer's.
//!
//! The **raw size** of rows is what their values take decoded: the width of each value of fixed
//! width, a null one too, and the length of each of variable length, long values with all of
//! theirs.

use crate::block::{
    BODY_HEADER_BYTES, BRANCH_COLUMN, BlockSpec, COLUMN_ENTRY_BYTES, EncodedBlock, EncodingId,
    INTERNAL_COLUMNS, MAX_KEY_COLUMNS, MAX_ROWS, MAX_STORED_BYTES, MAX_VALUE_BYTES,
    OPEN_HEADER_BYTES, OPERATION_COLUMN, RowBatch, RowOp, SEQ_COLUMN, Sealer, TAG_BYTES,
    Temperature, round8,
};
use crate::encoding::by_id;
use crate::encoding::column::{ColumnView, StorageClass};
use crate::encoding::packed::{Packed, SLOTS};
use crate::encoding::patch::{Patches, patches_len};
use crate::header::{BlockParts, ColumnPart, assemble};
use crate::longvalue::{encode_long, long_table_len};
use crate::picker::{pick, rank, take};
use crate::stats::{BlockStats, ColumnSize, column_stats};
use base::keyenc::{encode_key, shortest_separator};
use base::{
    BATCH_ROWS, Bitmap, ColumnData, ColumnId, ColumnType, ColumnVector, Error, Result, Seq,
    TableSchema, VarBytes, numeric,
};
use kernels::unpack::{self, Lane};
use std::ops::RangeInclusive;
use std::sync::Arc;

/// The targets a spec may have.
const TARGETS: RangeInclusive<u32> = 4096..=1 << 20;
/// The long value limits a spec may have.
const LONG_VALUE_LIMITS: RangeInclusive<u32> = 256..=65_536;
/// The raw size of the pending rows at which a block is full, and the most of one block.
const MAX_RAW_BYTES: u64 = 4 << 20;
/// The pending rows at which the first block gets its estimate.
const FIRST_ESTIMATE_ROWS: usize = 1024;
/// The most row counts that `finish` tries before it takes the best of them.
const TRIES: usize = 6;
/// Sequence numbers stay below this.
const SEQ_END: u64 = 1 << 63;

/// What [`BlockWriter::memory_bytes`] adds for `finish` over what is held: for each byte of the
/// next block's values, for each byte of its long values, for each of its rows and columns, once
/// for what encoders take whatever the input, once for long values, and once for the dictionary
/// trainer and the contexts of zstd, which allocates them itself.
const PER_VALUE_BYTE: usize = 4;
const PER_LONG_BYTE: usize = 4;
const PER_ROW: usize = 64;
const PER_COLUMN: usize = 1024;
const FOR_ENCODERS: usize = 3 << 19;
const FOR_LONG_VALUES: usize = 4 << 20;
const FOR_ZSTD: usize = 16 << 20;

/// One column of the blocks, the internal ones among them.
#[derive(Clone, Copy, Debug)]
struct Column {
    id: ColumnId,
    ty: ColumnType,
    class: StorageClass,
    /// 0 outside the key, else the place in it, from 1.
    key_position: u8,
    descending: bool,
    nullable: bool,
}

impl Column {
    /// Whether a long value of this column goes to long value blocks.
    fn may_be_long(&self) -> bool {
        self.class == StorageClass::Bytes && self.key_position == 0
    }

    /// The encoding that holds any column of the class.
    fn fallback(&self) -> EncodingId {
        match self.class {
            StorageClass::Bit => EncodingId::BOOLEAN,
            StorageClass::Bytes => EncodingId::PLAIN,
            _ => EncodingId::RAW,
        }
    }
}

/// The first rows encoded, as one try of `finish`.
struct Tried {
    rows: usize,
    /// The encoding and the column data of each column.
    columns: Vec<(EncodingId, Vec<u8>)>,
    /// The rows of each column that hold a long value.
    long_rows: Vec<Vec<u32>>,
    batch_keys: VarBytes,
    /// The size of the data block.
    len: usize,
}

/// Collects the rows of one table and schema version and cuts them into blocks.
///
/// Before a table, an encryption domain or the input ends, the caller calls
/// [`BlockWriter::finish`] until [`BlockWriter::pending_rows`] is 0.
pub struct BlockWriter {
    schema: Arc<TableSchema>,
    spec: BlockSpec,
    /// Why the spec or the schema cannot be used. Every push says it.
    refused: Option<String>,
    columns: Vec<Column>,
    /// Where the columns of the key stand among those of the schema, in key order.
    key: Vec<usize>,
    /// The pending rows by column.
    values: Vec<ColumnVector>,
    /// The lookup key of each pending row.
    keys: VarBytes,
    /// `raw[r] - raw[0]` is the raw size of the first `r` pending rows.
    raw: Vec<u64>,
    /// As `raw`, for the long values alone.
    long: Vec<u64>,
    /// The lookup key of the last row pushed, which may no longer be pending.
    last_key: Vec<u8>,
    /// The size of a data block and its rows, from which the next one is predicted.
    per_row: Option<(u64, u64)>,
}

impl BlockWriter {
    /// A writer for the rows of `schema`. A target outside 4,096 to 1 MiB, a long value limit
    /// outside 256 to 65,536 or a schema that no block can hold is reported by the first push.
    pub fn new(schema: Arc<TableSchema>, spec: BlockSpec) -> BlockWriter {
        let (columns, refused) = match columns_of(&schema, spec) {
            Ok(columns) => (columns, None),
            Err(why) => (Vec::new(), Some(why)),
        };
        let key = schema
            .key
            .iter()
            .filter_map(|&id| schema.columns.iter().position(|column| column.id == id))
            .collect();
        let values = columns.iter().map(|c| ColumnVector::new(c.ty)).collect();
        BlockWriter {
            schema,
            spec,
            refused,
            columns,
            key,
            values,
            keys: VarBytes::new(),
            raw: vec![0],
            long: vec![0],
            last_key: Vec::new(),
            per_row: None,
        }
    }

    /// Adds rows that sort after every row before them, by branch, then key, then the newest
    /// version first. A delete keeps its key columns and is null in every other. A batch that is
    /// refused changes nothing.
    pub fn push(&mut self, rows: &RowBatch) -> Result<()> {
        if let Some(why) = &self.refused {
            return Err(invalid(why.clone()));
        }
        let keys = self.check(rows)?;
        self.append(rows, &keys)?;
        self.estimate_first_block();
        Ok(())
    }

    /// Whether the pending rows fill a block: by the size predicted for them, or because there
    /// are 65,536 of them or 4 MiB of raw data.
    pub fn is_full(&self) -> bool {
        let rows = self.pending_rows();
        if rows == 0 {
            return false;
        }
        let target = u128::from(self.spec.target_bytes);
        rows >= MAX_ROWS
            || between(&self.raw, rows) >= MAX_RAW_BYTES
            || self
                .per_row
                .is_some_and(|(len, of)| rows as u128 * u128::from(len) >= target * u128::from(of))
    }

    /// Rows that no block holds yet.
    pub fn pending_rows(&self) -> usize {
        self.keys.len()
    }

    /// An upper bound of what the writer holds and what `finish` will need, for the caller's
    /// memory reservation.
    pub fn memory_bytes(&self) -> usize {
        let held = self
            .values
            .iter()
            .map(ColumnVector::heap_bytes)
            .sum::<usize>()
            + self.keys.heap_bytes()
            + (self.raw.capacity() + self.long.capacity()) * size_of::<u64>()
            + self.last_key.capacity()
            + self.columns.capacity() * (size_of::<Column>() + size_of::<ColumnVector>());
        let rows = self.most_rows();
        if rows == 0 {
            return held;
        }
        let long = usize::try_from(between(&self.long, rows)).unwrap_or(usize::MAX);
        let raw = usize::try_from(between(&self.raw, rows)).unwrap_or(usize::MAX);
        let zstd = self.spec.temperature == Temperature::Cold;
        [
            (raw.saturating_sub(long)).saturating_mul(PER_VALUE_BYTE),
            long.saturating_mul(PER_LONG_BYTE),
            rows * PER_ROW,
            self.columns.len() * PER_COLUMN,
            FOR_ENCODERS,
            if long > 0 { FOR_LONG_VALUES } else { 0 },
            if zstd { FOR_ZSTD } else { 0 },
        ]
        .into_iter()
        .fold(held, usize::saturating_add)
    }

    /// Makes a block of the first pending rows: the data block and behind it its long value
    /// blocks. The other rows stay pending. On an error all rows stay pending.
    ///
    /// The data block is at most 105% of the target; only a single row may make it larger, up to
    /// 16 MiB. It is at least 95% when enough rows are pending and one of the six tries finds a
    /// row count that gives that. It can come out smaller: when the size jumps as rows are added,
    /// as when a dictionary goes over 4,096 entries or a packed column starts a new batch, and
    /// at 65,536 rows or 4 MiB of raw data.
    ///
    /// `InvalidArgument` when no rows are pending, or when the first row alone makes a data
    /// block over 16 MiB; such a row can never be written.
    pub fn finish(&mut self, sealer: Option<&dyn Sealer>) -> Result<EncodedBlock> {
        if self.pending_rows() == 0 {
            return Err(invalid("no rows are pending"));
        }
        let tried = self.choose(sealer.is_some())?;
        let rows = tried.rows;
        let block = self.write(tried, sealer)?;
        self.remove(rows);
        self.per_row = Some((block.stats.block_len.into(), block.stats.rows.into()));
        Ok(block)
    }

    /// Refuses a batch that cannot be appended, and gives the lookup keys of one that can.
    fn check(&self, rows: &RowBatch) -> Result<VarBytes> {
        let count = rows.meta.len();
        let batch = &rows.batch;
        if batch.selection.is_some() {
            return Err(invalid("a batch with a selection"));
        }
        if batch.rows != count {
            return Err(invalid(format!(
                "{count} rows of internal columns for a batch of {} rows",
                batch.rows
            )));
        }
        let columns = self.columns.get(INTERNAL_COLUMNS..).unwrap_or_default();
        if batch.columns.len() != columns.len() {
            return Err(invalid(format!(
                "a batch of {} columns for a schema of {}",
                batch.columns.len(),
                columns.len()
            )));
        }
        for (values, column) in batch.columns.iter().zip(columns) {
            if !has_shape(values, column.ty, count) {
                return Err(invalid(format!(
                    "column {} of the batch does not have its type or {count} rows",
                    column.id.0
                )));
            }
        }

        let mut keys = VarBytes::new();
        let mut key = Vec::new();
        let mut key_values = Vec::with_capacity(self.key.len());
        for (row, meta) in rows.meta.iter().enumerate() {
            if meta.seq.0 >= SEQ_END {
                return Err(invalid(format!(
                    "row {row} has a sequence number of 2^63 or more"
                )));
            }
            let put = meta.op == RowOp::Put;
            for (values, column) in batch.columns.iter().zip(columns) {
                if values.is_null(row) {
                    if put && !column.nullable {
                        return Err(invalid(format!(
                            "row {row} has no value in column {}, which needs one",
                            column.id.0
                        )));
                    }
                } else if put || column.key_position > 0 {
                    check_value(values, column, row)?;
                }
            }

            key.clear();
            key.extend_from_slice(&meta.branch.0.to_be_bytes());
            key_values.clear();
            for values in self.key.iter().filter_map(|&at| batch.columns.get(at)) {
                key_values.push(values.get(row)?);
            }
            encode_key(&key_values, &self.schema.key_desc, &mut key).map_err(
                |error| match error {
                    Error::InvalidArgument(why) => invalid(format!("row {row}: {why}")),
                    other => other,
                },
            )?;
            key.extend_from_slice(&(!meta.seq.0).to_be_bytes());
            // Before the first row ever stands the empty key, which every key is above.
            let before = match row.checked_sub(1) {
                Some(before) => keys.get(before).unwrap_or_default(),
                None => &self.last_key,
            };
            if key.as_slice() <= before {
                return Err(invalid(format!(
                    "row {row} does not sort after the row before it"
                )));
            }
            keys.push(&key)?;
        }

        // The offsets of the pending values are u32.
        let fits = |held: &VarBytes, more: &VarBytes| {
            u32::try_from(held.bytes.len().saturating_add(more.bytes.len())).is_ok()
        };
        let mut all = self
            .values
            .iter()
            .skip(INTERNAL_COLUMNS)
            .zip(&batch.columns);
        let room = fits(&self.keys, &keys)
            && all.all(
                |(held, more)| match (strings(&held.data), strings(&more.data)) {
                    (Some(held), Some(more)) => fits(held, more),
                    _ => true,
                },
            );
        if !room {
            return Err(invalid("over 4 GB of bytes would be pending in one column"));
        }
        Ok(keys)
    }

    /// Appends a batch that [`BlockWriter::check`] has passed.
    fn append(&mut self, rows: &RowBatch, keys: &VarBytes) -> Result<()> {
        let count = rows.meta.len();
        let mut columns = self.values.iter_mut();
        if let (Some(branches), Some(seqs), Some(operations)) =
            (columns.next(), columns.next(), columns.next())
            && let ColumnData::I32(branches) = &mut branches.data
            && let ColumnData::I64(seqs) = &mut seqs.data
            && let ColumnData::I16(operations) = &mut operations.data
        {
            branches.extend(rows.meta.iter().map(|meta| meta.branch.0.cast_signed()));
            seqs.extend(rows.meta.iter().map(|meta| meta.seq.0.cast_signed()));
            operations.extend(
                rows.meta
                    .iter()
                    .map(|meta| i16::from(meta.op == RowOp::Delete)),
            );
        }

        // The raw size and the long bytes of each new row.
        let mut raw = vec![0; count];
        let mut long = vec![0; count];
        for column in &self.columns {
            if let Some(width) = column.class.stored_width() {
                raw.iter_mut().for_each(|raw| *raw += width as u64);
            }
        }
        let limit = self.spec.long_value_limit as usize;
        let schema_columns = self.columns.iter().skip(INTERNAL_COLUMNS);
        for ((to, from), column) in columns.zip(&rows.batch.columns).zip(schema_columns) {
            for (row, meta) in rows.meta.iter().enumerate() {
                let deleted = meta.op == RowOp::Delete && column.key_position == 0;
                let null = deleted || from.is_null(row);
                append_value(to, from, row, null)?;
                if null {
                    continue;
                }
                if let Some(value) = strings(&from.data).and_then(|values| values.get(row)) {
                    if let Some(raw) = raw.get_mut(row) {
                        *raw += value.len() as u64;
                    }
                    if column.may_be_long()
                        && value.len() > limit
                        && let Some(long) = long.get_mut(row)
                    {
                        *long += value.len() as u64;
                    }
                }
            }
        }

        for (sums, added) in [(&mut self.raw, raw), (&mut self.long, long)] {
            let mut sum = sums.last().copied().unwrap_or(0);
            sums.extend(added.into_iter().map(|added| {
                sum += added;
                sum
            }));
        }
        for row in 0..keys.len() {
            self.keys.push(keys.get(row).unwrap_or_default())?;
        }
        if let Some(last) = count.checked_sub(1).and_then(|last| keys.get(last)) {
            self.last_key.clear();
            self.last_key.extend_from_slice(last);
        }
        Ok(())
    }

    /// Before the first block there is no size to predict from. The picker gives one, once, when
    /// 1,024 rows or a target of raw data are pending.
    fn estimate_first_block(&mut self) {
        let pending = self.pending_rows();
        let enough = pending >= FIRST_ESTIMATE_ROWS
            || between(&self.raw, pending) >= u64::from(self.spec.target_bytes);
        if self.per_row.is_some() || !enough {
            return;
        }
        let rows = self.most_rows();
        // What cannot be estimated here fails again in `finish`, which reports it.
        self.per_row = self.estimate(rows).ok().map(|len| (len, rows as u64));
    }

    /// The most rows the next block may take: at most 65,536 and 4 MiB of raw data, but one.
    fn most_rows(&self) -> usize {
        let rows = self.pending_rows().min(MAX_ROWS);
        let first = self.raw.first().copied().unwrap_or(0);
        let ends = self.raw.get(1..=rows).unwrap_or_default();
        let within = ends.partition_point(|&end| end - first <= MAX_RAW_BYTES);
        within.max(rows.min(1))
    }

    /// The first rows of a column as its column data holds them, long values emptied, and the
    /// rows of those.
    fn stored(&self, column: &Column, values: &ColumnVector, rows: usize) -> Result<Stored> {
        let limit = if column.may_be_long() {
            self.spec.long_value_limit as usize
        } else {
            usize::MAX
        };
        let mut long_rows = Vec::new();
        if column.may_be_long()
            && let Some(strings) = strings(&values.data)
        {
            for row in 0..rows {
                if strings.get(row).is_some_and(|value| value.len() > limit) {
                    long_rows.push(row as u32);
                }
            }
        }
        #[expect(clippy::single_range_in_vec_init, reason = "one run of rows")]
        let values = take(values, &[0..rows], limit)?;
        Ok(Stored { values, long_rows })
    }

    /// The batch keys of the first rows: nothing for the first batch, and for each other the
    /// shortest separator of the lookup keys around its start.
    fn batch_keys(&self, rows: usize) -> Result<VarBytes> {
        let mut batch_keys = VarBytes::new();
        batch_keys.push(&[])?;
        for start in (BATCH_ROWS..rows).step_by(BATCH_ROWS) {
            let low = self.keys.get(start - 1).unwrap_or_default();
            let high = self.keys.get(start).unwrap_or_default();
            batch_keys.push(&shortest_separator(low, high))?;
        }
        Ok(batch_keys)
    }

    /// What the data block of the first rows would take, by the picker's estimates.
    fn estimate(&self, rows: usize) -> Result<u64> {
        let mut lengths = Vec::with_capacity(self.columns.len());
        for (column, values) in self.columns.iter().zip(&self.values) {
            let stored = self.stored(column, values, rows)?;
            let picked = rank(&stored.values, self.spec.temperature)?;
            let fallback = by_id(column.fallback())?.estimate(&stored.values);
            let len = picked.iter().map(|&(_, len)| len).chain(fallback).min();
            lengths.push((len.unwrap_or(0), stored.long_rows.len()));
        }
        let key_bytes = self.batch_keys(rows)?.bytes.len();
        Ok(block_len(lengths.into_iter(), rows, key_bytes, false) as u64)
    }

    /// Chooses the rows of the next block and encodes them.
    fn choose(&self, sealed: bool) -> Result<Tried> {
        let cap = self.most_rows();
        let target = u128::from(self.spec.target_bytes);
        let fits = |len: usize| len as u128 * 100 <= target * 105 && len <= MAX_STORED_BYTES;
        let (len, of) = match self.per_row {
            Some(per_row) => per_row,
            None => (self.estimate(cap)?, cap as u64),
        };
        let guess = target * u128::from(of) / u128::from(len.max(1));
        let mut rows = usize::try_from(guess).unwrap_or(cap).clamp(1, cap);

        // The picks of the first try serve them all.
        let mut picks = Vec::with_capacity(self.columns.len());
        for (column, values) in self.columns.iter().zip(&self.values) {
            let stored = self.stored(column, values, rows)?;
            picks.push(pick(&stored.values, self.spec.temperature)?);
        }

        // `low` is the most rows seen to come out small enough and `high` the fewest seen to
        // come out too large, each with its size. A try lies between them.
        let (mut low, mut high) = ((0, 0), (cap + 1, 0));
        let mut best = None;
        let mut single = None;
        let mut fitted_before = None;
        for _ in 0..TRIES {
            let tried = self.encode(rows, &picks, sealed)?;
            let len = tried.len;
            // Two tries on one side: the size does not rise evenly between the two sides.
            let stuck = fitted_before.replace(fits(len)) == Some(fits(len));
            if fits(len) {
                low = (rows, len);
                best = Some(tried);
                if len as u128 * 100 >= target * 95 || rows == cap {
                    break;
                }
            } else {
                high = (rows, len);
                if rows == 1 {
                    single = Some(tried);
                }
            }
            if high.0 - low.0 <= 1 {
                break;
            }
            rows = next_rows(low, high, stuck, cap, target);
        }

        let tried = match best.or(single) {
            Some(tried) => tried,
            // Every try was too large: halve until one fits or one row is left.
            None => {
                let mut rows = high.0;
                loop {
                    rows = (rows / 2).max(1);
                    let tried = self.encode(rows, &picks, sealed)?;
                    if rows == 1 || fits(tried.len) {
                        break tried;
                    }
                }
            }
        };
        if tried.len > MAX_STORED_BYTES {
            return Err(invalid(format!(
                "the first pending row makes a block of {} bytes, over {MAX_STORED_BYTES}",
                tried.len
            )));
        }
        Ok(tried)
    }

    /// Encodes the first rows with these picks.
    fn encode(&self, rows: usize, picks: &[Vec<EncodingId>], sealed: bool) -> Result<Tried> {
        let mut columns = Vec::with_capacity(self.columns.len());
        let mut long_rows = Vec::with_capacity(self.columns.len());
        for ((column, values), picks) in self.columns.iter().zip(&self.values).zip(picks) {
            let stored = self.stored(column, values, rows)?;
            columns.push(encode_column(&stored.values, column.fallback(), picks)?);
            long_rows.push(stored.long_rows);
        }
        let batch_keys = self.batch_keys(rows)?;
        let lengths = columns
            .iter()
            .zip(&long_rows)
            .map(|((_, data), long): (&(_, Vec<u8>), &Vec<u32>)| (data.len(), long.len()));
        let len = block_len(lengths, rows, batch_keys.bytes.len(), sealed);
        Ok(Tried {
            rows,
            columns,
            long_rows,
            batch_keys,
            len,
        })
    }

    /// Makes the block of a try: the long value blocks, the statistics and the data block.
    fn write(&self, tried: Tried, sealer: Option<&dyn Sealer>) -> Result<EncodedBlock> {
        let rows = tried.rows;
        let temperature = self.spec.temperature;
        let mut long_blocks = Vec::new();
        let mut parts = Vec::with_capacity(self.columns.len());
        let mut sizes = Vec::with_capacity(self.columns.len());
        let mut padding = 0;
        let mut long_count = 0;
        let columns = self.columns.iter().zip(&self.values);
        for ((column, values), ((encoding, data), long_rows)) in
            columns.zip(tried.columns.into_iter().zip(tried.long_rows))
        {
            // The statistics and the long values are of the real values.
            #[expect(clippy::single_range_in_vec_init, reason = "one run of rows")]
            let real = take(values, &[0..rows], usize::MAX)?;
            let stats = column_stats(column.ty, &real)?;
            let raw_bytes = match column.class.stored_width() {
                Some(width) => width * rows,
                None => strings(&real.data).map_or(0, |values| values.bytes.len()),
            };

            let mut long_values = Vec::with_capacity(long_rows.len());
            for row in long_rows {
                let value = strings(&real.data).and_then(|values| values.get(row as usize));
                let reference = encode_long(
                    value.unwrap_or_default(),
                    column.id,
                    self.schema.table,
                    temperature,
                    sealer,
                    &mut long_blocks,
                )?;
                long_values.push((row, reference));
            }
            let table_bytes = if long_values.is_empty() {
                0
            } else {
                long_table_len(long_values.len())
            };

            long_count += long_values.len() as u32;
            padding += padding_bytes(&data)?;
            sizes.push(ColumnSize {
                id: column.id,
                encoding,
                stored_bytes: (data.len() + table_bytes) as u64,
                raw_bytes: raw_bytes as u64,
                nulls: stats.nulls,
            });
            parts.push(ColumnPart {
                id: column.id,
                ty: column.ty,
                key_position: column.key_position,
                descending: column.descending,
                encoding,
                stats,
                data,
                long_values,
            });
        }

        let seqs = self.values.get(1).map(|column| &column.data);
        let Some(ColumnData::I64(seqs)) = seqs else {
            return Err(invalid("the writer has no sequence numbers"));
        };
        let seqs = seqs.get(..rows).unwrap_or_default().iter();
        let min_seq = Seq(seqs.clone().min().map_or(0, |&seq| seq.cast_unsigned()));
        let max_seq = Seq(seqs.max().map_or(0, |&seq| seq.cast_unsigned()));
        let deletes = match self.values.get(2).map(|column| &column.data) {
            Some(ColumnData::I16(operations)) => {
                operations.iter().take(rows).filter(|&&op| op == 1).count() as u32
            }
            _ => 0,
        };

        let parts = BlockParts {
            table: self.schema.table,
            schema_version: self.schema.version,
            temperature,
            key_columns: self.key.len() as u16,
            rows: rows as u32,
            min_seq,
            max_seq,
            deletes,
            batch_keys: tried.batch_keys,
            columns: parts,
        };
        let mut bytes = assemble(&parts, sealer)?;
        debug_assert_eq!(bytes.len(), tried.len, "block_len and assemble disagree");
        let stats = BlockStats {
            rows: rows as u32,
            deletes,
            block_len: bytes.len() as u32,
            first_key: self.keys.get(0).unwrap_or_default().to_vec(),
            last_key: self.keys.get(rows - 1).unwrap_or_default().to_vec(),
            min_seq,
            max_seq,
            raw_bytes: between(&self.raw, rows),
            padding_bytes: padding,
            long_values: long_count,
            columns: sizes,
        };
        bytes.reserve_exact(long_blocks.len());
        bytes.extend_from_slice(&long_blocks);
        Ok(EncodedBlock { bytes, stats })
    }

    /// Takes the first rows, which a block now holds, out of the pending ones.
    fn remove(&mut self, rows: usize) {
        for column in &mut self.values {
            remove_front(column, rows);
        }
        remove_strings(&mut self.keys, rows);
        for sums in [&mut self.raw, &mut self.long] {
            sums.drain(..rows.min(sums.len()));
        }
    }
}

/// The first rows of a column as a block stores them.
struct Stored {
    values: ColumnVector,
    long_rows: Vec<u32>,
}

fn invalid(message: impl Into<String>) -> Error {
    Error::InvalidArgument(message.into())
}

/// The columns of the blocks of a schema: the internal ones, then the schema's. `Err` says why
/// the schema or the spec cannot be used.
fn columns_of(schema: &TableSchema, spec: BlockSpec) -> std::result::Result<Vec<Column>, String> {
    if !TARGETS.contains(&spec.target_bytes) {
        return Err(format!(
            "a target of {} bytes is outside {} to {}",
            spec.target_bytes,
            TARGETS.start(),
            TARGETS.end()
        ));
    }
    if !LONG_VALUE_LIMITS.contains(&spec.long_value_limit) {
        return Err(format!(
            "a long value limit of {} bytes is outside {} to {}",
            spec.long_value_limit,
            LONG_VALUE_LIMITS.start(),
            LONG_VALUE_LIMITS.end()
        ));
    }
    schema.validate().map_err(|error| match error {
        Error::InvalidArgument(why) => why,
        other => other.to_string(),
    })?;
    if schema.key.len() > MAX_KEY_COLUMNS {
        return Err(format!(
            "a block holds at most {MAX_KEY_COLUMNS} key columns, not {}",
            schema.key.len()
        ));
    }

    let internal = |id, ty, class| Column {
        id,
        ty,
        class,
        key_position: 0,
        descending: false,
        nullable: false,
    };
    let mut columns = vec![
        internal(BRANCH_COLUMN, ColumnType::I32, StorageClass::I32),
        internal(SEQ_COLUMN, ColumnType::I64, StorageClass::I64),
        internal(OPERATION_COLUMN, ColumnType::I16, StorageClass::I16),
    ];
    for def in &schema.columns {
        if def.id.0 >= BRANCH_COLUMN.0 {
            return Err(format!("column id {} is reserved", def.id.0));
        }
        let class = StorageClass::of_type(def.ty)
            .map_err(|_| format!("a value of column {} is over 8 MiB", def.id.0))?;
        let at = schema.key.iter().position(|&id| id == def.id);
        columns.push(Column {
            id: def.id,
            ty: def.ty,
            class,
            key_position: at.map_or(0, |at| (at + 1) as u8),
            descending: at.and_then(|at| schema.key_desc.get(at)) == Some(&true),
            nullable: def.nullable,
        });
    }
    Ok(columns)
}

/// The values of a column of variable length.
fn strings(data: &ColumnData) -> Option<&VarBytes> {
    match data {
        ColumnData::Numeric(values)
        | ColumnData::Text(values)
        | ColumnData::Bytes(values)
        | ColumnData::Json(values) => Some(values),
        _ => None,
    }
}

/// Whether `values` is a column of `ty` with `rows` rows, every one of which can be read.
fn has_shape(values: &ColumnVector, ty: ColumnType, rows: usize) -> bool {
    use ColumnData as D;
    let data = match (&values.data, &ColumnVector::new(ty).data) {
        (D::Vector { dims, values }, D::Vector { dims: wanted, .. }) => {
            dims == wanted && values.len() == rows * usize::from(*dims)
        }
        (D::HalfVector { dims, values }, D::HalfVector { dims: wanted, .. }) => {
            dims == wanted && values.len() == rows * usize::from(*dims)
        }
        (D::BitVector { bits, bytes }, D::BitVector { bits: wanted, .. }) => {
            bits == wanted && bytes.len() == rows * bits.div_ceil(8) as usize
        }
        (data, wanted) => std::mem::discriminant(data) == std::mem::discriminant(wanted),
    };
    data && values.len() == rows
        && values.validity.as_ref().is_none_or(|v| v.len() == rows)
        && strings(&values.data).is_none_or(|v| (0..rows).all(|row| v.get(row).is_some()))
}

/// Refuses a value that no block may hold: one that is not of its column's type, or too long.
fn check_value(values: &ColumnVector, column: &Column, row: usize) -> Result<()> {
    let value = strings(&values.data).and_then(|values| values.get(row));
    let of_its_type = match (&values.data, value) {
        (ColumnData::Decimal(values), _) => values
            .get(row)
            .is_some_and(|&v| column.ty.accepts(&base::Value::Decimal(v))),
        (ColumnData::Numeric(_), Some(value)) => numeric::order_part(value).is_ok(),
        (ColumnData::Text(_) | ColumnData::Json(_), Some(value)) => {
            std::str::from_utf8(value).is_ok()
        }
        _ => true,
    };
    if !of_its_type {
        return Err(invalid(format!(
            "row {row} holds something else than a value of its type in column {}",
            column.id.0
        )));
    }
    if value.is_some_and(|value| value.len() > MAX_VALUE_BYTES) {
        return Err(invalid(format!(
            "row {row} holds a value of over {MAX_VALUE_BYTES} bytes in column {}",
            column.id.0
        )));
    }
    Ok(())
}

/// Appends row `row` of `from` to `to`, a column of the same type; a null when `null`.
fn append_value(to: &mut ColumnVector, from: &ColumnVector, row: usize, null: bool) -> Result<()> {
    fn copy<T: Copy + Default>(to: &mut Vec<T>, from: &[T], width: usize, row: usize, null: bool) {
        match from.get(row * width..(row + 1) * width) {
            Some(value) if !null => to.extend_from_slice(value),
            _ => to.resize(to.len() + width, T::default()),
        }
    }
    use ColumnData as D;
    let rows = to.len();
    match (&mut to.data, &from.data) {
        (D::Bool(to), D::Bool(from)) => copy(to, from, 1, row, null),
        (D::I16(to), D::I16(from)) => copy(to, from, 1, row, null),
        (D::I32(to), D::I32(from)) | (D::Date(to), D::Date(from)) => {
            copy(to, from, 1, row, null);
        }
        (D::I64(to), D::I64(from))
        | (D::Time(to), D::Time(from))
        | (D::Timestamp(to), D::Timestamp(from))
        | (D::TimestampTz(to), D::TimestampTz(from)) => copy(to, from, 1, row, null),
        (D::F32(to), D::F32(from)) => copy(to, from, 1, row, null),
        (D::F64(to), D::F64(from)) => copy(to, from, 1, row, null),
        (D::Decimal(to), D::Decimal(from)) => copy(to, from, 1, row, null),
        (D::Interval(to), D::Interval(from)) => copy(to, from, 1, row, null),
        (D::Uuid(to), D::Uuid(from)) => copy(to, from, 1, row, null),
        (D::Numeric(to), D::Numeric(from))
        | (D::Text(to), D::Text(from))
        | (D::Bytes(to), D::Bytes(from))
        | (D::Json(to), D::Json(from)) => {
            let value = if null { None } else { from.get(row) };
            to.push(value.unwrap_or_default())?;
        }
        (D::Vector { dims, values: to }, D::Vector { values: from, .. }) => {
            copy(to, from, usize::from(*dims), row, null);
        }
        (D::HalfVector { dims, values: to }, D::HalfVector { values: from, .. }) => {
            copy(to, from, usize::from(*dims), row, null);
        }
        (D::BitVector { bits, bytes: to }, D::BitVector { bytes: from, .. }) => {
            copy(to, from, bits.div_ceil(8) as usize, row, null);
        }
        _ => return Err(invalid("a column of another type")),
    }
    match &mut to.validity {
        Some(validity) => validity.push(!null),
        None if null => {
            let mut validity = Bitmap::filled(rows, true);
            validity.push(false);
            to.validity = Some(validity);
        }
        None => {}
    }
    Ok(())
}

/// Removes the first `rows` rows of a column, in place.
fn remove_front(column: &mut ColumnVector, rows: usize) {
    fn cut<T>(values: &mut Vec<T>, count: usize) {
        values.drain(..count.min(values.len()));
    }
    use ColumnData as D;
    match &mut column.data {
        D::Bool(values) => cut(values, rows),
        D::I16(values) => cut(values, rows),
        D::I32(values) | D::Date(values) => cut(values, rows),
        D::I64(values) | D::Time(values) | D::Timestamp(values) | D::TimestampTz(values) => {
            cut(values, rows);
        }
        D::F32(values) => cut(values, rows),
        D::F64(values) => cut(values, rows),
        D::Decimal(values) => cut(values, rows),
        D::Interval(values) => cut(values, rows),
        D::Uuid(values) => cut(values, rows),
        D::Numeric(values) | D::Text(values) | D::Bytes(values) | D::Json(values) => {
            remove_strings(values, rows);
        }
        D::Vector { dims, values } => cut(values, rows * usize::from(*dims)),
        D::HalfVector { dims, values } => cut(values, rows * usize::from(*dims)),
        D::BitVector { bits, bytes } => cut(bytes, rows * bits.div_ceil(8) as usize),
    }
    if let Some(validity) = &column.validity {
        let mut rest = Bitmap::new();
        for row in rows..validity.len() {
            rest.push(validity.get(row));
        }
        column.validity = Some(rest);
    }
}

/// Removes the first `count` values, in place.
fn remove_strings(values: &mut VarBytes, count: usize) {
    let count = count.min(values.len());
    let cut = values.offsets.get(count).copied().unwrap_or(0);
    values.bytes.drain(..(cut as usize).min(values.bytes.len()));
    values.offsets.drain(..count);
    for offset in &mut values.offsets {
        *offset = offset.saturating_sub(cut);
    }
}

/// The rows of the next try, strictly between two tries that are rows and bytes, `(0, 0)`
/// standing for no try below and `(cap + 1, 0)` for none above. With one side only they are in
/// proportion to that try. With both they are in proportion to where the target lies between the
/// two sizes, or halfway when `stuck`: a size that jumps would keep such tries on one side.
fn next_rows(
    low: (usize, usize),
    high: (usize, usize),
    stuck: bool,
    cap: usize,
    target: u128,
) -> usize {
    let (low_rows, low_len) = (low.0 as u128, low.1 as u128);
    let (high_rows, high_len) = (high.0 as u128, high.1 as u128);
    let guess = if low_rows == 0 {
        high_rows * target / high_len.max(1)
    } else if high_len == 0 {
        low_rows * target / low_len.max(1)
    } else if stuck {
        u128::midpoint(low_rows, high_rows)
    } else {
        let rise = high_len.saturating_sub(low_len).max(1);
        low_rows + (high_rows - low_rows) * target.saturating_sub(low_len) / rise
    };
    let guess = usize::try_from(guess).unwrap_or(cap);
    guess.clamp(low.0 + 1, (high.0 - 1).min(cap))
}

/// How far `sums` rises over its first `rows` steps.
fn between(sums: &[u64], rows: usize) -> u64 {
    let first = sums.first().copied().unwrap_or(0);
    sums.get(rows).map_or(0, |&end| end - first)
}

/// The size of a data block whose columns take these bytes of column data and hold this many
/// long values each.
fn block_len(
    columns: impl ExactSizeIterator<Item = (usize, usize)>,
    rows: usize,
    key_bytes: usize,
    sealed: bool,
) -> usize {
    let batches = rows.div_ceil(BATCH_ROWS);
    let header =
        BODY_HEADER_BYTES + COLUMN_ENTRY_BYTES * columns.len() + 4 * (batches + 1) + key_bytes;
    let body = columns.fold(header, |end, (data, long)| {
        let end = round8(end) + data;
        match long {
            0 => end,
            long => round8(end) + long_table_len(long),
        }
    });
    OPEN_HEADER_BYTES + body + if sealed { TAG_BYTES } else { 0 }
}

/// A column encoded with each of the picks, the smaller kept, and with the fallback of its class
/// when neither is smaller than that. A pick that cannot hold the column is left out.
fn encode_column(
    values: &ColumnVector,
    fallback: EncodingId,
    picks: &[EncodingId],
) -> Result<(EncodingId, Vec<u8>)> {
    let encoded = |id| -> Result<Option<Vec<u8>>> {
        let mut data = Vec::new();
        match by_id(id)?.encode(values, &mut data) {
            Ok(()) => Ok(Some(data)),
            Err(Error::InvalidArgument(_)) => Ok(None),
            Err(error) => Err(error),
        }
    };
    let mut best: Option<(EncodingId, Vec<u8>)> = None;
    for &id in picks {
        if let Some(data) = encoded(id)?
            && best
                .as_ref()
                .is_none_or(|(_, kept)| data.len() < kept.len())
        {
            best = Some((id, data));
        }
    }
    // The estimate of a fallback is its exact size.
    let fallback_len = by_id(fallback)?.estimate(values);
    match best {
        Some((id, data)) if id == fallback || fallback_len.is_some_and(|len| data.len() < len) => {
            Ok((id, data))
        }
        best => match encoded(fallback)? {
            Some(data) => Ok((fallback, data)),
            None => best.ok_or_else(|| invalid("no encoding holds a column of the rows")),
        },
    }
}

/// The bytes of packed batches that are there only because a short last batch was padded to
/// 1,024 numbers: the padded numbers' share of the packed words, and their patches.
fn padding_bytes(data: &[u8]) -> Result<u64> {
    let view = ColumnView::parse(data)?;
    let Some(last) = view.batches().checked_sub(1) else {
        return Ok(0);
    };
    let rows = view.batch_rows(last).len();
    let batch = view.batch(last)?;
    let from = |at: usize| batch.get(at..).unwrap_or_default();
    // The packed numbers in the lanes of the column's own width.
    let own = |bytes: &[u8], with_reference: bool| match view.class() {
        StorageClass::I16 => padded::<u16>(bytes, with_reference, rows),
        StorageClass::I32 | StorageClass::F32 => padded::<u32>(bytes, with_reference, rows),
        _ => padded::<u64>(bytes, with_reference, rows),
    };
    let padding = match view.encoding() {
        EncodingId::PLAIN | EncodingId::FSST | EncodingId::ZSTD | EncodingId::ZSTD_DICT => {
            padded::<u32>(batch, false, rows)?.0
        }
        EncodingId::DICTIONARY => {
            padded::<u16>(batch, false, rows)?.0 + padding_bytes(view.shared())?
        }
        // The codes hold no padding, and entries that are not squeezed have packed lengths.
        EncodingId::SQUEEZED_DICT => padding_bytes(view.shared())?,
        EncodingId::BITPACKED => own(batch, false)?.0,
        // An i128 has its reference in front and its differences in 64 bits.
        EncodingId::FRAME if view.class() == StorageClass::I128 => {
            padded::<u64>(from(16), false, rows)?.0
        }
        EncodingId::FRAME => own(batch, true)?.0,
        // Behind the bases.
        EncodingId::DELTA => own(from(128), true)?.0,
        EncodingId::ALP => own(from(8), true)?.0,
        EncodingId::ALP_RD => {
            let (codes, len) = padded::<u16>(from(8), false, rows)?;
            codes + own(from(round8(8 + len)), false)?.0
        }
        _ => 0,
    };
    Ok(padding)
}

/// The padding of the packed batch at the start of `bytes`, of `rows` rows, and its length.
fn padded<L: Lane>(bytes: &[u8], with_reference: bool, rows: usize) -> Result<(u64, usize)> {
    let packed = Packed::<L>::parse(bytes, with_reference)?;
    let len = packed.encoded_len();
    if rows >= SLOTS {
        return Ok((0, len));
    }
    let width = usize::from(packed.width());
    let words = unpack::packed_bytes(packed.width());
    let value_bytes = usize::from(L::BITS / 8);
    let count = packed.patch_count();
    let patches_at = len - patches_len(count, value_bytes);
    let patches = Patches::parse(
        bytes.get(patches_at..).unwrap_or_default(),
        count,
        value_bytes,
    )?;
    let padded = patches.iter().filter(|&(at, _)| at >= rows).count();
    let patch_bytes = patches_len(count, value_bytes) - patches_len(count - padded, value_bytes);
    let word_bytes = words.saturating_sub((rows * width).div_ceil(8));
    Ok(((word_bytes + patch_bytes) as u64, len))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::Value;

    /// Every layout that packs numbers is read where its packed batches are: a wrong place would
    /// be `Corrupt`, or padding where none is.
    #[test]
    fn padding_is_found_in_every_packed_layout() {
        let mix = |row: usize| (row as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 20;
        let column = |ty, rows: usize, value: &dyn Fn(usize) -> Value| {
            let mut column = ColumnVector::new(ty);
            (0..rows).for_each(|row| column.push(&value(row)).unwrap());
            column
        };
        let int16 = |row| Value::I16((mix(row) % 500) as i16);
        let int32 = |row| Value::I32((mix(row) % 5_000) as i32);
        let int64 = |row| Value::I64((mix(row) % 70_000) as i64);
        let decimal = |row| Value::Decimal(i128::from(mix(row)));
        let cents32 = |row| Value::F32((mix(row) % 1_000) as f32 / 4.0);
        let cents64 = |row| Value::F64((mix(row) % 100_000) as f64 / 100.0);
        let bits32 = |row| Value::F32(f32::from_bits(0x3F80_0000 | (mix(row) as u32 >> 9)));
        let bits64 = |row| Value::F64(f64::from_bits(0x3FF0_0000_0000_0000 | mix(row)));
        let text = |row| Value::Text(format!("value {}", mix(row) % 300).into());

        let decimal_type = ColumnType::Decimal {
            precision: 38,
            scale: 0,
        };
        type Case<'a> = (EncodingId, ColumnType, &'a dyn Fn(usize) -> Value);
        let cases: [Case<'_>; 17] = [
            (EncodingId::PLAIN, ColumnType::Text, &text),
            (EncodingId::FSST, ColumnType::Text, &text),
            (EncodingId::ZSTD, ColumnType::Text, &text),
            (EncodingId::ZSTD_DICT, ColumnType::Text, &text),
            (EncodingId::DICTIONARY, ColumnType::Text, &text),
            (EncodingId::DICTIONARY, ColumnType::I64, &int64),
            (EncodingId::BITPACKED, ColumnType::I16, &int16),
            (EncodingId::BITPACKED, ColumnType::I64, &int64),
            (EncodingId::FRAME, ColumnType::I32, &int32),
            (EncodingId::FRAME, decimal_type, &decimal),
            (EncodingId::DELTA, ColumnType::I16, &int16),
            (EncodingId::DELTA, ColumnType::I64, &int64),
            (EncodingId::ALP, ColumnType::F32, &cents32),
            (EncodingId::ALP, ColumnType::F64, &cents64),
            (EncodingId::ALP_RD, ColumnType::F32, &bits32),
            (EncodingId::ALP_RD, ColumnType::F64, &bits64),
            (EncodingId::RAW, ColumnType::I64, &int64),
        ];
        for (id, ty, value) in cases {
            let padding = |rows| {
                let mut data = Vec::new();
                by_id(id)
                    .unwrap()
                    .encode(&column(ty, rows, value), &mut data)
                    .unwrap();
                (padding_bytes(&data).unwrap(), data.len() as u64)
            };
            // A dictionary of texts packs the lengths of its 300 entries: a short batch whatever
            // the rows.
            let entries = id == EncodingId::DICTIONARY && ty == ColumnType::Text;
            let full = padding(2_048).0;
            assert_eq!(full > 0, entries, "encoding {} of {ty:?}: {full}", id.0);
            // A last batch of 600 rows: with only a handful, width 0 and patches can be smaller
            // than any width, and then nothing is padding.
            let (short, len) = padding(1_624);
            let packs = id != EncodingId::RAW;
            assert_eq!(short > 0, packs, "encoding {} of {ty:?}: {short}", id.0);
            assert!(short < len, "encoding {} of {ty:?}: {short} of {len}", id.0);
        }
    }
}
