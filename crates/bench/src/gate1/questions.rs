//! The run `gate1-questions`: the open questions of spec section 13 (M04-S5). It measures block
//! size, padding, the limit for long values, what each encoding contributes and what the internal
//! columns cost. It reports numbers and judges nothing.
//!
//! The base is a 65,536 byte block with long values over 8,192 bytes. Every other variant differs
//! from it in one setting, is built from the same rows and passes [`OurTable::verify`].
//!
//! One run of one dataset is one part of [`each_part`], so a stop costs that part and no more.
//! The record of a dataset is written as soon as its last run is done.

use super::ours::{Field, OurTable};
use super::{Entry, Gathered};
use crate::compare::median;
use crate::latency::Histogram;
use crate::measure::{self, Throughput};
use crate::progress::{Progress, each_part};
use crate::record::RunRecord;
use crate::runs::RunArgs;
use base::{
    BATCH_ROWS, Batch, ColumnData, ColumnId, ColumnType, ColumnVector, Error, Result, TableSchema,
    Value,
};
use datagen::rng::DataRng;
use datagen::{Dataset, Kind, RowIter, Scale, WriteClock, raw_bytes};
use format::block::{MAX_ROWS, OPEN_HEADER_BYTES, SEQ_COLUMN, corrupt};
use format::encoding::column::{ColumnView, StorageClass};
use format::encoding::packed::{Packed, SLOTS};
use format::encoding::patch::patches_len;
use format::encoding::{all, by_id};
use format::header::ColumnDesc;
use format::{BlockReader, BlockSpec, EncodingId, Temperature};
use std::collections::{BTreeMap, BTreeSet};
use std::hint::black_box;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const RUN: &str = "gate1-questions";
/// MiB of raw data in each generated dataset, without `--scale`.
const SCALE: u64 = 200;
/// Before a decode or scan is counted, and the least time that is counted, as in gate 1.
const WARM_UP: Duration = Duration::from_secs(5);
const MIN_TIME: Duration = Duration::from_secs(10);
const POINT_READS: usize = 200_000;
/// The blocks whose column chunks every encoding is tried on.
const ENCODING_BLOCKS: usize = 200;
/// The temperatures and their names in a record.
const TEMPERATURES: [(Temperature, &str); 2] =
    [(Temperature::Hot, "hot"), (Temperature::Cold, "cold")];

/// What one variant is built with. Every field but the name is a setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Variant {
    pub name: &'static str,
    /// The block size, for the writer and for the schema.
    pub block_bytes: u32,
    pub long_value_limit: u32,
    /// One sequence number for every row, in place of those that `ours.rs` assigns.
    pub one_seq: bool,
}

const fn variant(name: &'static str, block_bytes: u32, long_value_limit: u32) -> Variant {
    Variant {
        name,
        block_bytes,
        long_value_limit,
        one_seq: false,
    }
}

pub const BASE: Variant = variant("base", 65_536, 8_192);

pub const BLOCK_VARIANTS: [Variant; 4] = [
    variant("block_16k", 16_384, 8_192),
    variant("block_64k", 65_536, 8_192),
    variant("block_128k", 131_072, 8_192),
    variant("block_256k", 262_144, 8_192),
];

pub const LONG_VARIANTS: [Variant; 4] = [
    variant("long_2k", 65_536, 2_048),
    variant("long_4k", 65_536, 4_096),
    variant("long_8k", 65_536, 8_192),
    variant("long_16k", 65_536, 16_384),
];

pub const SEQ_VARIANTS: [Variant; 2] = [
    variant("seq_assigned", 65_536, 8_192),
    Variant {
        one_seq: true,
        ..variant("seq_one", 65_536, 8_192)
    },
];

/// What the run measures. [`run`] takes the datasets of the repository; a test puts its own, and
/// shorter times.
pub struct Plan<'a> {
    pub datasets: &'a [Entry],
    /// Of each decode and scan.
    pub warm_up: Duration,
    pub min_time: Duration,
    pub point_reads: usize,
    pub encoding_blocks: usize,
}

/// Returns the result files it wrote.
pub fn run(args: &RunArgs) -> Result<Vec<PathBuf>> {
    // A start without `--scale` and one with the default are the same start.
    let args = RunArgs {
        scale: args.scale.or(Some(SCALE)),
        ..args.clone()
    };
    let datasets = super::datasets(&args)?;
    let plan = Plan {
        datasets: &datasets,
        warm_up: WARM_UP,
        min_time: MIN_TIME,
        point_reads: POINT_READS,
        encoding_blocks: ENCODING_BLOCKS,
    };
    run_with(&args, &plan)
}

/// [`run`] as `plan` says. Writes one record for each dataset, then prints the report.
pub fn run_with(args: &RunArgs, plan: &Plan<'_>) -> Result<Vec<PathBuf>> {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    let mut names = BTreeSet::new();
    for entry in plan.datasets {
        let name = entry.dataset.name();
        if name.is_empty() || !name.bytes().all(plain) || !names.insert(name) {
            return Err(invalid(
                "each dataset needs a name of its own of a-z, 0-9 and `-`",
            ));
        }
    }
    if args.runs == 0 || plan.datasets.is_empty() {
        return Err(invalid("at least 1 run and 1 dataset are needed"));
    }
    if plan.point_reads == 0 || plan.encoding_blocks == 0 {
        return Err(invalid("at least 1 point read and 1 block are needed"));
    }
    let start = RunRecord::start(RUN, args)?;
    let dir = args.out_dir.join(RUN);

    let mut records = Vec::new();
    let mut files = Vec::new();
    for entry in plan.datasets {
        let mut runs = Vec::new();
        for run in 1..=args.runs {
            let part = format!("{}-run{run}", entry.dataset.name());
            let found = each_part(args, RUN, &[part], &mut |_| {
                measure_part(args, plan, entry, run)
            })?;
            runs.extend(found);
        }
        let stops = Progress::stops(args, RUN)?;
        let record = super::record(&start, entry, &runs, &stops)?;
        files.push(record.write(&dir)?);
        records.push(record);
    }
    println!("{}", report(&records));
    Ok(files)
}

fn invalid(why: &str) -> Error {
    Error::InvalidArgument(format!("{RUN}: {why}"))
}

/// A dataset with another block size in its schema, and otherwise as it is.
struct WithBlockBytes<'a> {
    inner: &'a dyn Dataset,
    block_bytes: u32,
}

impl Dataset for WithBlockBytes<'_> {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn kind(&self) -> Kind {
        self.inner.kind()
    }

    fn is_real(&self) -> bool {
        self.inner.is_real()
    }

    fn schema(&self) -> Arc<TableSchema> {
        let mut schema = TableSchema::clone(&self.inner.schema());
        schema.block_bytes = self.block_bytes;
        Arc::new(schema)
    }

    fn clock(&self, scale: Scale) -> Option<WriteClock> {
        self.inner.clock(scale)
    }

    fn rows(&self, seed: u64, scale: Scale) -> Result<RowIter<'_>> {
        self.inner.rows(seed, scale)
    }
}

/// The values of a dataset that the smallest limit of [`LONG_VARIANTS`] would store apart: a
/// text, json or bytes value outside the key that is longer.
#[derive(Default)]
struct LongOnes {
    /// The numbers of the rows that hold one, rising.
    rows: Vec<u64>,
    /// The columns that hold one.
    columns: BTreeSet<ColumnId>,
}

fn long_ones(dataset: &dyn Dataset, seed: u64, scale: Scale) -> Result<LongOnes> {
    let smallest = LONG_VARIANTS
        .iter()
        .map(|v| v.long_value_limit as usize)
        .min()
        .unwrap_or_default();
    // The rows first: a generator that is not written yet says so here.
    let batches = dataset.rows(seed, scale)?;
    let schema = dataset.schema();
    let may_be_long: Vec<(usize, ColumnId)> = schema
        .columns
        .iter()
        .enumerate()
        .filter(|(_, column)| {
            matches!(
                column.ty,
                ColumnType::Text | ColumnType::Json | ColumnType::Bytes
            ) && !schema.key.contains(&column.id)
        })
        .map(|(at, column)| (at, column.id))
        .collect();
    let mut found = LongOnes::default();
    if may_be_long.is_empty() {
        return Ok(found);
    }
    let mut first = 0;
    for batch in batches {
        let batch = batch?;
        for row in 0..batch.rows {
            let mut long = false;
            for &(at, id) in &may_be_long {
                let column = batch.columns.get(at);
                let value = match column.map(|column| &column.data) {
                    Some(
                        ColumnData::Text(values)
                        | ColumnData::Json(values)
                        | ColumnData::Bytes(values),
                    ) => values.get(row),
                    _ => None,
                };
                if value.is_some_and(|value| value.len() > smallest) {
                    found.columns.insert(id);
                    long = true;
                }
            }
            if long {
                found.rows.push(first + row as u64);
            }
        }
        first += batch.rows as u64;
    }
    Ok(found)
}

/// Our table of one variant's settings, read back before anything is taken from it. A table that
/// gives other rows is a finding (contracts A8).
fn build(args: &RunArgs, entry: &Entry, spec: BlockSpec) -> Result<OurTable> {
    let dataset = WithBlockBytes {
        inner: entry.dataset.as_ref(),
        block_bytes: spec.target_bytes,
    };
    let mut table = OurTable::build(&dataset, args.seed, entry.scale, spec)?;
    if let Err(error) = table.verify() {
        if matches!(error, Error::Corrupt { .. }) {
            Progress::finding(args, RUN, &format!("{}: {error}", dataset.name()))?;
        }
        return Err(error);
    }
    Ok(table)
}

/// The block size and long value limit a variant is built with.
fn built_with(v: &Variant) -> (u32, u32) {
    (v.block_bytes, v.long_value_limit)
}

/// One run of one dataset: every variant, each table built once however many variants share its
/// settings.
fn measure_part(args: &RunArgs, plan: &Plan<'_>, entry: &Entry, run: u32) -> Result<Gathered> {
    let mut gathered = Gathered::default();
    gathered.set("point_reads", &plan.point_reads.to_string());
    gathered.set("encoding_blocks", &plan.encoding_blocks.to_string());
    gathered.set("warm_up_ms", &plan.warm_up.as_millis().to_string());
    gathered.set("min_time_ms", &plan.min_time.as_millis().to_string());

    let long = long_ones(entry.dataset.as_ref(), args.seed, entry.scale)?;
    let long_variants: &[Variant] = if long.rows.is_empty() {
        gathered.note(
            "q3: no text, json or bytes value of this dataset outside the key is over 2,048 \
             bytes, so no long value limit was measured",
        );
        &[]
    } else {
        gathered.note(&format!(
            "q3_point_read_long asks among the {} rows that hold a value over 2,048 bytes",
            long.rows.len()
        ));
        &LONG_VARIANTS
    };

    let mut settings = Vec::new();
    for v in BLOCK_VARIANTS.iter().chain(long_variants) {
        if !settings.contains(&built_with(v)) {
            settings.push(built_with(v));
        }
    }
    for of in settings {
        let block = BLOCK_VARIANTS.iter().find(|v| built_with(v) == of);
        let long_variant = long_variants.iter().find(|v| built_with(v) == of);
        let is_base = built_with(&BASE) == of;
        for (temperature, temperature_name) in TEMPERATURES {
            let spec = BlockSpec {
                target_bytes: of.0,
                temperature,
                long_value_limit: of.1,
            };
            let mut table = build(args, entry, spec)?;
            let sizes = table.sizes()?;
            let stored = sizes.block_bytes + sizes.long_bytes + sizes.dictionary_bytes;
            let hot = temperature == Temperature::Hot;
            if let Some(v) = block {
                let name = format!("q1_{temperature_name}_bytes");
                gathered.add_value(&name, v.name, "bytes", stored as f64);
                block_figures(&mut gathered, v, hot, &table, stored)?;
            }
            if let Some(v) = long_variant {
                let name = format!("q3_{temperature_name}_bytes");
                gathered.add_value(&name, v.name, "bytes", stored as f64);
            }
            if hot {
                let reads = Reads {
                    args,
                    plan,
                    run,
                    block,
                    long_variant,
                    long: &long,
                };
                reads.measure(&mut gathered, &mut table)?;
            }
            if is_base {
                encodings(&mut gathered, plan, &table, temperature, temperature_name)?;
                if hot {
                    gathered.rows = table.rows();
                    gathered.raw_bytes = table.raw_bytes();
                    internal(&mut gathered, &table)?;
                }
            }
        }
    }
    Ok(gathered)
}

/// The figures of a block size that are counted: padding, and for hot blocks the rows of one.
fn block_figures(
    gathered: &mut Gathered,
    v: &Variant,
    hot: bool,
    table: &OurTable,
    stored: u64,
) -> Result<()> {
    let prefix = if hot { "q2" } else { "q2_cold" };
    let temperature = if hot { "hot" } else { "cold" };
    let (mut padding, mut short, mut full) = (0.0, 0u64, 0u64);
    let (mut bytes_before_last, blocks) = (0u64, table.blocks());
    for number in 0..blocks {
        let (block, _) = table.block_bytes(number)?;
        let (bytes, rows) = block_padding(block)?;
        padding += bytes;
        short += u64::from((rows as usize) < BATCH_ROWS);
        full += u64::from(rows as usize == MAX_ROWS);
        if number + 1 < blocks {
            bytes_before_last += block.len() as u64;
        }
    }
    let of_blocks = |count: u64| count as f64 / blocks.max(1) as f64;
    gathered.add_value(&format!("{prefix}_padding_bytes"), v.name, "bytes", padding);
    let share = padding / stored.max(1) as f64;
    gathered.add_value(&format!("{prefix}_padding_share"), v.name, "share", share);
    let name = format!("{prefix}_small_block_share");
    gathered.add_value(&name, v.name, "share", of_blocks(short));
    if hot {
        let rows = table.rows() as f64 / blocks.max(1) as f64;
        gathered.add_value("q1_rows_per_block", v.name, "rows", rows);
    }

    // A block size that the format or the writer does not reach is said, not worked around.
    let mean = bytes_before_last / (blocks as u64).saturating_sub(1).max(1);
    if blocks > 1 && mean * 10 < u64::from(v.block_bytes) * 9 {
        gathered.note(&format!(
            "{} {temperature}: the blocks before the last average {mean} bytes, under 90% of the \
             block size. {full} of {blocks} blocks ended at 65,536 rows, the most that \
             docs/format.md 12 allows. A writer also ends a block at 4 MiB of raw data, and \
             before a row that would take it far over its size",
            v.name
        ));
    }
    Ok(())
}

/// What the reads of one hot table are given.
struct Reads<'a> {
    args: &'a RunArgs,
    plan: &'a Plan<'a>,
    run: u32,
    /// The variants that this table stands for.
    block: Option<&'a Variant>,
    long_variant: Option<&'a Variant>,
    long: &'a LongOnes,
}

impl Reads<'_> {
    /// Bytes per second of `op`, which says how many bytes it read.
    fn rate(&self, metric: &str, system: &str, op: &mut dyn FnMut() -> Result<u64>) -> Result<f64> {
        let config = Throughput {
            metric: metric.to_owned(),
            system: system.to_owned(),
            unit: "bytes_per_second".to_owned(),
            warm_up: self.plan.warm_up,
            min_time: self.plan.min_time,
            runs: 1,
        };
        let measured = measure::throughput(&config, op)?;
        measured
            .runs
            .first()
            .copied()
            .ok_or_else(|| invalid("a throughput without a run"))
    }

    /// Decode and point reads of a block size; scan and point reads of a long value limit.
    fn measure(&self, gathered: &mut Gathered, table: &mut OurTable) -> Result<()> {
        if let Some(v) = self.block {
            let rate = self.rate("q1_decode", v.name, &mut || table.decode_all())?;
            gathered.add_value("q1_decode", v.name, "bytes_per_second", rate);
        }

        // The same rows for every variant of a run.
        let rows = table.rows();
        if rows == 0 {
            return Err(invalid("a dataset without rows"));
        }
        let mut rng = DataRng::new(self.args.seed, "gate1-questions/any", u64::from(self.run));
        let asked: Vec<u64> = (0..self.plan.point_reads)
            .map(|_| rng.below(rows))
            .collect();
        let reads = point_reads(self.args, table, &asked, false)?;
        if let Some(v) = self.block {
            gathered.add_latency("q1_point_read", v.name, &reads);
        }

        let Some(v) = self.long_variant else {
            return Ok(());
        };
        gathered.add_latency("q3_point_read", v.name, &reads);
        let others: Vec<(ColumnId, ColumnType)> = table
            .schema()
            .columns
            .iter()
            .filter(|column| !self.long.columns.contains(&column.id))
            .map(|column| (column.id, column.ty))
            .collect();
        let mut into = Batch {
            rows: 0,
            columns: others
                .iter()
                .map(|&(_, ty)| ColumnVector::new(ty))
                .collect(),
            selection: None,
        };
        let rate = self.rate("q3_scan_other", v.name, &mut || {
            scan(table, &others, &mut into)
        })?;
        gathered.add_value("q3_scan_other", v.name, "bytes_per_second", rate);

        let mut rng = DataRng::new(self.args.seed, "gate1-questions/long", u64::from(self.run));
        let asked: Vec<u64> = (0..self.plan.point_reads)
            .map(|_| *rng.pick(&self.long.rows))
            .collect();
        let reads = point_reads(self.args, table, &asked, true)?;
        gathered.add_latency("q3_point_read_long", v.name, &reads);
        Ok(())
    }
}

/// Opens every block, which checks its checksum, and decodes the internal columns and `columns`.
/// Returns the raw bytes of the latter.
fn scan(table: &OurTable, columns: &[(ColumnId, ColumnType)], into: &mut Batch) -> Result<u64> {
    let (mut bytes, mut meta, mut scratch) = (0, Vec::new(), Vec::new());
    for number in 0..table.blocks() {
        let reader = table.open(number, &mut scratch)?;
        for batch in 0..reader.header().batches() {
            reader.read_meta(batch, &mut meta)?;
            for (&(id, _), values) in columns.iter().zip(&mut into.columns) {
                reader.read_batch(id, batch, values)?;
            }
            into.rows = meta.len();
            bytes += raw_bytes(into);
        }
    }
    Ok(bytes)
}

/// The time of each read of a row by its key: open its block, which checks the checksum, find the
/// key, read every column, and with `resolve` its long values too. Finding the block is not
/// timed.
fn point_reads(args: &RunArgs, table: &OurTable, rows: &[u64], resolve: bool) -> Result<Histogram> {
    // The keys first, with the rows of one block together, so that each block is opened once.
    let mut places = Vec::with_capacity(rows.len());
    for (at, &row) in rows.iter().enumerate() {
        let (block, within) = table
            .block_of(row)
            .ok_or_else(|| invalid("a row that no block holds"))?;
        places.push((block, within, at));
    }
    places.sort_unstable();
    let mut reads: Vec<(usize, Vec<Value>)> = vec![(0, Vec::new()); rows.len()];
    let mut scratch = Vec::new();
    for of_block in places.chunk_by(|a, b| a.0 == b.0) {
        let Some(&(block, _, _)) = of_block.first() else {
            continue;
        };
        let reader = table.open(block, &mut scratch)?;
        for &(_, within, at) in of_block {
            if let Some(read) = reads.get_mut(at) {
                *read = (block, table.key_of(&reader, within)?);
            }
        }
    }

    let mut latencies = Histogram::new();
    for (block, key) in &reads {
        let start = Instant::now();
        let row = table.read_in_block(*block, key)?;
        if resolve {
            for field in row.iter().flatten() {
                if let Field::Long(at) = field {
                    black_box(table.read_long(*block, at)?);
                }
            }
        }
        let row = black_box(row);
        latencies.record(u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX));
        if row.is_none() {
            let text = format!("a row of block {block} was not found by its key");
            Progress::finding(args, RUN, &text)?;
            return Err(invalid(&text));
        }
    }
    Ok(latencies)
}

/// The column data of one column of a data block that is not sealed.
fn column_data<'a>(block: &'a [u8], column: &ColumnDesc) -> Result<&'a [u8]> {
    let start = OPEN_HEADER_BYTES + column.offset as usize;
    block
        .get(start..start + column.length as usize)
        .ok_or_else(|| corrupt("a column past the end of its block", start as u64))
}

/// The padding of one data block that is not sealed, over all its columns, and its rows.
pub fn block_padding(block: &[u8]) -> Result<(f64, u32)> {
    let mut scratch = Vec::new();
    let reader = BlockReader::open(block, None, &mut scratch)?;
    let header = reader.header();
    let mut bytes = 0.0;
    for column in &header.columns {
        bytes += column_padding(column_data(block, column)?)?;
    }
    Ok((bytes, header.rows))
}

/// The padding of one column data, in bytes: the share `1 - rows / (1,024 x batches)` of its
/// packed part, which is the words and patches of its packed batches. A dictionary's entries are
/// a column of their own, with their own share. `docs/decisions/M04-S5.md` says where this is
/// exact.
pub fn column_padding(data: &[u8]) -> Result<f64> {
    let view = ColumnView::parse(data)?;
    // The lanes of numbers that are the column's own values.
    let own = match view.class() {
        StorageClass::I16 => 16,
        StorageClass::I32 | StorageClass::F32 => 32,
        _ => 64,
    };
    let mut packed_part = 0;
    for number in 0..view.batches() {
        let batch = view.batch(number)?;
        let from = |at: usize| batch.get(at..).unwrap_or_default();
        // The layouts of docs/format.md 7.
        packed_part += match view.encoding() {
            EncodingId::PLAIN | EncodingId::FSST | EncodingId::ZSTD | EncodingId::ZSTD_DICT => {
                packed(batch, 32, false)?.0
            }
            EncodingId::DICTIONARY => packed(batch, 16, false)?.0,
            EncodingId::BITPACKED => packed(batch, own, false)?.0,
            // An i128 has its reference in front and its differences in 64 bits.
            EncodingId::FRAME if view.class() == StorageClass::I128 => {
                packed(from(16), 64, false)?.0
            }
            EncodingId::FRAME => packed(batch, own, true)?.0,
            // Behind the bases.
            EncodingId::DELTA => packed(from(128), own, true)?.0,
            EncodingId::ALP => packed(from(8), own, true)?.0,
            EncodingId::ALP_RD => {
                let (codes, len) = packed(from(8), 16, false)?;
                codes + packed(from((8 + len).next_multiple_of(8)), own, false)?.0
            }
            _ => 0,
        };
    }
    let share = 1.0 - view.rows() as f64 / (view.batches() * SLOTS) as f64;
    let entries = match view.encoding() {
        EncodingId::DICTIONARY => column_padding(view.shared())?,
        _ => 0.0,
    };
    Ok(share * packed_part as f64 + entries)
}

/// The packed batch at the start of `bytes`, over lanes of `lane` bits: the bytes of its words
/// and patches, and its whole length.
fn packed(bytes: &[u8], lane: u8, with_reference: bool) -> Result<(usize, usize)> {
    macro_rules! of {
        ($lane:ty) => {{
            let batch = Packed::<$lane>::parse(bytes, with_reference)?;
            (batch.width(), batch.patch_count(), batch.encoded_len())
        }};
    }
    let (width, patches, len) = match lane {
        16 => of!(u16),
        32 => of!(u32),
        _ => of!(u64),
    };
    // 1,024 numbers of `width` bits.
    let words = SLOTS / 8 * usize::from(width);
    Ok((words + patches_len(patches, usize::from(lane / 8)), len))
}

/// The values of one column of a block as the block stores them: a long value is empty.
fn stored_values(data: &[u8], column: &ColumnDesc) -> Result<ColumnVector> {
    let view = ColumnView::parse(data)?;
    let encoding = by_id(column.encoding)?;
    let mut values = ColumnVector::new(column.ty);
    let mut batch = ColumnVector::new(column.ty);
    for number in 0..view.batches() {
        encoding.decode_batch(data, number, &mut batch)?;
        for row in 0..batch.len() {
            values.push(&batch.get(row)?)?;
        }
    }
    Ok(values)
}

/// The size of a column chunk under every encoding that estimates it and that the temperature
/// allows: a hot column never gets zstd.
pub fn chunk_sizes(
    chunk: &ColumnVector,
    temperature: Temperature,
) -> Result<Vec<(EncodingId, usize)>> {
    let mut sizes = Vec::new();
    for encoding in all() {
        let id = encoding.id();
        let zstd = matches!(id, EncodingId::ZSTD | EncodingId::ZSTD_DICT);
        if (zstd && temperature == Temperature::Hot) || encoding.estimate(chunk).is_none() {
            continue;
        }
        let mut data = Vec::new();
        match encoding.encode(chunk, &mut data) {
            Ok(()) => sizes.push((id, data.len())),
            // As for the writer: an encoding that cannot hold the chunk is left out.
            Err(Error::InvalidArgument(_)) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(sizes)
}

/// What leaving an encoding out costs on one chunk: the smallest size without it less the
/// smallest with it. `None` when no other encoding holds the chunk.
pub fn loss(sizes: &[(EncodingId, usize)], left_out: EncodingId) -> Option<usize> {
    let smallest = sizes.iter().map(|&(_, size)| size).min()?;
    let others = sizes.iter().filter(|&&(id, _)| id != left_out);
    let without = others.map(|&(_, size)| size).min()?;
    Some(without - smallest)
}

/// What one encoding did over the chunks.
#[derive(Clone, Copy, Default)]
struct Tally {
    loss: u64,
    chosen: u64,
    /// The chunks that no other encoding holds; they are in no loss.
    sole: u64,
}

/// Up to `most` of the numbers below `count`, spread evenly from the first to the last.
fn spread(count: usize, most: usize) -> impl Iterator<Item = usize> {
    let taken = count.min(most);
    let between = taken.saturating_sub(1).max(1);
    (0..taken).map(move |at| at * count.saturating_sub(1) / between)
}

/// Every encoding on every column chunk of the blocks, and how far the writer's choice is from
/// the smallest.
fn encodings(
    gathered: &mut Gathered,
    plan: &Plan<'_>,
    table: &OurTable,
    temperature: Temperature,
    temperature_name: &str,
) -> Result<()> {
    let (mut chunks, mut smallest, mut used) = (0u64, 0u64, 0u64);
    let mut tallies: BTreeMap<EncodingId, Tally> = BTreeMap::new();
    let mut scratch = Vec::new();
    for number in spread(table.blocks(), plan.encoding_blocks) {
        let (block, _) = table.block_bytes(number)?;
        let reader = table.open(number, &mut scratch)?;
        for column in &reader.header().columns {
            let data = column_data(block, column)?;
            let chunk = stored_values(data, column)?;
            let mut sizes = chunk_sizes(&chunk, temperature)?;
            // The writer estimates from a sample, so it may hold a chunk in an encoding that
            // does not estimate the whole of it.
            if !sizes.iter().any(|&(id, _)| id == column.encoding) {
                sizes.push((column.encoding, data.len()));
            }
            let Some(best) = sizes.iter().map(|&(_, size)| size).min() else {
                continue;
            };
            chunks += 1;
            smallest += best as u64;
            used += data.len() as u64;
            for &(id, size) in &sizes {
                let tally = tallies.entry(id).or_default();
                tally.chosen += u64::from(size == best);
                match loss(&sizes, id) {
                    Some(bytes) => tally.loss += bytes as u64,
                    None => tally.sole += 1,
                }
            }
        }
    }

    let share = |bytes: u64| bytes as f64 / smallest.max(1) as f64;
    gathered.add_value("q4_chunks", temperature_name, "chunks", chunks as f64);
    let gap = (used as f64 - smallest as f64) / smallest.max(1) as f64;
    gathered.add_value("q4_picker_gap", temperature_name, "share", gap);
    for encoding in all() {
        let tally = tallies.get(&encoding.id()).copied().unwrap_or_default();
        let system = format!("{temperature_name}_{}", encoding.name());
        gathered.add_value("q4_loss_bytes", &system, "bytes", tally.loss as f64);
        gathered.add_value("q4_loss_share", &system, "share", share(tally.loss));
        gathered.add_value("q4_chosen", &system, "chunks", tally.chosen as f64);
        gathered.add_value("q4_sole", &system, "chunks", tally.sole as f64);
    }
    Ok(())
}

/// The internal columns with the sequence numbers of `ours.rs`, and with one number for all rows.
/// `ours.rs` cannot set them, so the second figure replaces each block's sequence column by that
/// column encoded alone, and leaves everything else as it is.
fn internal(gathered: &mut Gathered, table: &OurTable) -> Result<()> {
    let assigned = table.sizes()?.internal_bytes;
    let mut one = assigned;
    let mut scratch = Vec::new();
    for number in 0..table.blocks() {
        let reader = table.open(number, &mut scratch)?;
        let header = reader.header();
        let seq = header
            .column(SEQ_COLUMN)
            .ok_or_else(|| corrupt("a block without sequence numbers", 0))?;
        let same = ColumnVector {
            data: ColumnData::I64(vec![1; header.rows as usize]),
            validity: None,
        };
        // The writer takes the smallest of the encodings it picks, and for one value that is
        // the constant.
        let mut data = Vec::new();
        by_id(EncodingId::CONSTANT)?.encode(&same, &mut data)?;
        one = one - u64::from(seq.length) + data.len() as u64;
    }
    for (v, bytes) in SEQ_VARIANTS.iter().zip([assigned, one]) {
        gathered.add_value("q5_internal_bytes", v.name, "bytes", bytes as f64);
    }
    Ok(())
}

/// How a figure of a metric is printed.
#[derive(Clone, Copy)]
enum Figure {
    Count,
    Tenths,
    Share,
    /// Bytes per second as MB/s.
    Rate,
    P50,
    P99,
    P999,
}

fn cell(record: &RunRecord, metric: &str, system: &str, figure: Figure) -> String {
    let found = record
        .metrics
        .iter()
        .find(|m| m.name == metric && m.system == system);
    let Some(found) = found else {
        return "-".to_owned();
    };
    let latency = |ns: Option<f64>| ns.map_or("too few".to_owned(), |ns| format!("{ns:.0}"));
    match figure {
        Figure::P50 => return latency(found.p50),
        Figure::P99 => return latency(found.p99),
        Figure::P999 => return latency(found.p999),
        _ => {}
    }
    let Some(value) = median(&mut found.runs.clone()) else {
        return "-".to_owned();
    };
    match figure {
        Figure::Tenths => format!("{value:.1}"),
        Figure::Share => format!("{:.2}%", value * 100.0),
        Figure::Rate => format!("{:.0}", value / 1e6),
        _ => format!("{value:.0}"),
    }
}

fn line(out: &mut String, cells: &[String]) {
    out.push_str("| ");
    out.push_str(&cells.join(" | "));
    out.push_str(" |\n");
}

fn heading(out: &mut String, title: &str, columns: &[String]) {
    out.push_str(&format!("\n## {title}\n\n"));
    let mut cells = vec!["dataset".to_owned(), "figure".to_owned()];
    cells.extend_from_slice(columns);
    line(out, &cells);
    out.push_str(&"|---".repeat(cells.len()));
    out.push_str("|\n");
}

/// The name of a variant, with the base marked.
fn label(v: &Variant) -> String {
    let base = Variant {
        name: BASE.name,
        ..*v
    } == BASE;
    match base {
        true => format!("{} (base)", v.name),
        false => v.name.to_owned(),
    }
}

/// A table with one line for each dataset and figure. A dataset without a figure of the prefix in
/// `skip` has one line that says why.
fn table_of(
    out: &mut String,
    records: &[RunRecord],
    title: &str,
    variants: &[Variant],
    rows: &[(&str, &str, Figure)],
    skip: Option<(&str, &str)>,
) {
    let columns: Vec<String> = variants.iter().map(label).collect();
    heading(out, title, &columns);
    for record in records {
        let dataset = record.dataset.name.clone();
        if let Some((prefix, why)) = skip
            && !record.metrics.iter().any(|m| m.name.starts_with(prefix))
        {
            let mut cells = vec![dataset, why.to_owned()];
            cells.extend(variants.iter().map(|_| "-".to_owned()));
            line(out, &cells);
            continue;
        }
        for &(name, metric, figure) in rows {
            let mut cells = vec![dataset.clone(), name.to_owned()];
            cells.extend(
                variants
                    .iter()
                    .map(|v| cell(record, metric, v.name, figure)),
            );
            line(out, &cells);
        }
    }
}

fn encoding_table(out: &mut String, records: &[RunRecord]) {
    let mut columns = vec!["all encodings (base)".to_owned()];
    columns.extend(all().iter().map(|e| format!("without {}", e.name())));
    heading(out, "Encodings", &columns);
    let rows = [
        ("loss bytes", "q4_loss_bytes", Figure::Count),
        ("loss share", "q4_loss_share", Figure::Share),
        ("chunks where smallest", "q4_chosen", Figure::Count),
        ("chunks only it holds", "q4_sole", Figure::Count),
    ];
    for record in records {
        for (_, temperature) in TEMPERATURES {
            for (name, metric, figure) in rows {
                // Nothing is left out of the base: it loses nothing and has every chunk.
                let base = match metric {
                    "q4_loss_bytes" => "0".to_owned(),
                    "q4_loss_share" => "0.00%".to_owned(),
                    "q4_chosen" => cell(record, "q4_chunks", temperature, Figure::Count),
                    _ => "-".to_owned(),
                };
                let mut cells = vec![
                    record.dataset.name.clone(),
                    format!("{temperature}: {name}"),
                    base,
                ];
                cells.extend(all().iter().map(|encoding| {
                    let system = format!("{temperature}_{}", encoding.name());
                    cell(record, metric, &system, figure)
                }));
                line(out, &cells);
            }
            let mut cells = vec![
                record.dataset.name.clone(),
                format!("{temperature}: picker over smallest"),
                cell(record, "q4_picker_gap", temperature, Figure::Share),
            ];
            cells.extend(all().iter().map(|_| "-".to_owned()));
            line(out, &cells);
        }
    }
}

/// The five tables of the records: variants as columns, datasets as rows. A value is the median
/// of the runs, and a latency is over all runs together.
pub fn report(records: &[RunRecord]) -> String {
    use Figure::{Count, P50, P99, P999, Rate, Share, Tenths};
    let mut out = String::from("# Format questions\n\n");
    if let Some(first) = records.first() {
        let rehearsal = first
            .settings
            .get(crate::record::REHEARSAL)
            .map_or("unknown", String::as_str);
        out.push_str(&format!(
            "Commit {}, seed {}, machine {}, virtualised: {}, rehearsal: {rehearsal}.\n",
            first.commit, first.seed, first.machine.label, first.machine.virtualised
        ));
    }
    out.push_str("A value is the median of the runs; a latency is over all runs together.\n");

    table_of(
        &mut out,
        records,
        "Block size",
        &BLOCK_VARIANTS,
        &[
            ("cold bytes", "q1_cold_bytes", Count),
            ("hot bytes", "q1_hot_bytes", Count),
            ("decode MB/s", "q1_decode", Rate),
            ("point read p50 ns", "q1_point_read", P50),
            ("point read p99 ns", "q1_point_read", P99),
            ("point read p99.9 ns", "q1_point_read", P999),
            ("rows per block", "q1_rows_per_block", Tenths),
        ],
        None,
    );
    out.push_str(
        "\nHeld constant: the rows, long values over 8,192 bytes, the sequence numbers. Decode, \
         point reads and rows per block are of hot blocks, on one thread.\n",
    );

    table_of(
        &mut out,
        records,
        "Padding",
        &BLOCK_VARIANTS,
        &[
            ("hot: padding bytes", "q2_padding_bytes", Count),
            ("hot: share of stored", "q2_padding_share", Share),
            (
                "hot: blocks under 1,024 rows",
                "q2_small_block_share",
                Share,
            ),
            ("cold: padding bytes", "q2_cold_padding_bytes", Count),
            ("cold: share of stored", "q2_cold_padding_share", Share),
            (
                "cold: blocks under 1,024 rows",
                "q2_cold_small_block_share",
                Share,
            ),
        ],
        None,
    );
    out.push_str(
        "\nHeld constant: the rows, long values over 8,192 bytes, the sequence numbers. Padding \
         is the padded share of each column's packed words and patches.\n",
    );

    table_of(
        &mut out,
        records,
        "Long value limit",
        &LONG_VARIANTS,
        &[
            ("cold bytes", "q3_cold_bytes", Count),
            ("hot bytes", "q3_hot_bytes", Count),
            ("scan of other columns MB/s", "q3_scan_other", Rate),
            ("point read p50 ns", "q3_point_read", P50),
            ("point read p99 ns", "q3_point_read", P99),
            ("point read p99.9 ns", "q3_point_read", P999),
            ("long row read p50 ns", "q3_point_read_long", P50),
            ("long row read p99 ns", "q3_point_read_long", P99),
            ("long row read p99.9 ns", "q3_point_read_long", P999),
        ],
        Some(("q3_", "no value over 2,048 bytes")),
    );
    out.push_str(
        "\nHeld constant: the rows, 65,536 byte blocks, the sequence numbers. Scans and reads are \
         of hot blocks, on one thread. A point read asks for any row and resolves nothing; a long \
         row read asks for a row with a value over 2,048 bytes and resolves its long values.\n",
    );

    encoding_table(&mut out, records);
    out.push_str(
        "\nHeld constant: the rows, 65,536 byte blocks, long values over 8,192 bytes, the column \
         chunks of up to 200 blocks. A loss is against every encoding the temperature allows; a \
         share is of the smallest sizes of those chunks.\n",
    );

    table_of(
        &mut out,
        records,
        "Internal columns",
        &SEQ_VARIANTS,
        &[("internal bytes", "q5_internal_bytes", Count)],
        None,
    );
    out.push_str(
        "\nHeld constant: the rows, hot 65,536 byte blocks cut as with the assigned numbers, long \
         values over 8,192 bytes.\n",
    );
    out
}
