//! The run behind `cargo xtask lab baseline`: every rival on the same seeded rows.
//!
//! In each full run each rival loads the rows into an empty folder,
//! `<work_dir>/baseline/<system>-run<n>`, settles, is sized, scanned, and read at random keys at
//! a fixed rate. One run of one system is one part of [`each_part`]. A system that returns other
//! rows than it was given is a finding.

use crate::latency::{Buckets, Histogram};
use crate::measure::{self, Load, OpenLoop, Throughput, Worker};
use crate::progress::{Progress, each_part};
use crate::record::{DatasetInfo, Metric, RunRecord, SystemInfo, create_dir_durably, io_error};
use crate::report;
use crate::rivals::{self, Rival, RivalOpts};
use crate::runs::RunArgs;
use base::{
    BATCH_ROWS, Batch, ColumnData, ColumnDef, ColumnId, ColumnType, ColumnVector,
    DEFAULT_BLOCK_BYTES, Error, Result, TableId, TableSchema, Value, VarBytes,
};
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng as _, SeedableRng as _};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const RUN: &str = "baseline";
/// Rows without `--scale`.
const ROWS: u64 = 10_000_000;
/// Point reads: requests a second, and the workers that serve them.
const RATE: f64 = 1_000.0;
const WORKERS: usize = 4;
/// Each run reads at random for this long before it counts, then counts for [`MIN_TIME`]: 30,000
/// reads, enough for a p99.9.
const WARM_UP: Duration = Duration::from_secs(5);
const MIN_TIME: Duration = Duration::from_secs(30);
const SCAN_MIN_TIME: Duration = Duration::from_secs(1);
/// Batches copied ahead of a loading system, so that copying them is not in its time.
const AHEAD: usize = 64;
/// 1 January 2026 in microseconds from 2000-01-01, the time of the first row.
const FIRST_CREATED: i64 = 9_497 * 86_400 * 1_000_000;
/// What the text of `body` is made of, so that it compresses as text does.
const WORDS: [&str; 32] = [
    "account", "after", "branch", "change", "client", "commit", "data", "delete", "error", "event",
    "file", "index", "insert", "item", "key", "label", "message", "new", "old", "order", "page",
    "query", "read", "record", "request", "row", "status", "table", "update", "user", "value",
    "write",
];

/// Opens a system on a folder of its own.
pub type Open<'a> = dyn Fn(&str, &RivalOpts) -> Result<Box<dyn Rival>> + 'a;

/// What a baseline measures and how long. [`run`] takes the rivals; a test puts its own.
pub struct Plan<'a> {
    /// The systems to measure, in order.
    pub systems: &'a [&'a str],
    pub open: &'a Open<'a>,
    /// The default profile of a system.
    pub profile: &'a dyn Fn(&str) -> Result<&'static str>,
    pub warm_up: Duration,
    pub min_time: Duration,
    pub scan_min_time: Duration,
    /// Whether the folders the systems wrote stay.
    pub keep_work: bool,
}

/// Returns the result file it wrote. Without the feature `rivals` there is nothing to measure.
pub fn run(args: &RunArgs) -> Result<Vec<PathBuf>> {
    if !cfg!(feature = "rivals") {
        return Err(Error::NotSupported("bench feature rivals"));
    }
    let default_profile = |name: &str| {
        let first = rivals::profiles(name)?.first().copied();
        first.ok_or(Error::NotSupported("a rival with no profile"))
    };
    let plan = Plan {
        systems: rivals::ALL,
        open: &rivals::open,
        profile: &default_profile,
        warm_up: WARM_UP,
        min_time: MIN_TIME,
        scan_min_time: SCAN_MIN_TIME,
        keep_work: std::env::var_os("KEEP_WORK").is_some_and(|value| value == "1"),
    };
    run_with(args, &plan)
}

/// [`run`] as `plan` says.
pub fn run_with(args: &RunArgs, plan: &Plan<'_>) -> Result<Vec<PathBuf>> {
    let rows = args.scale.unwrap_or(ROWS);
    if rows == 0 || i64::try_from(rows).is_err() || args.runs == 0 {
        return Err(Error::InvalidArgument(
            "baseline needs at least 1 row and 1 run".into(),
        ));
    }
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    if !plan.systems.iter().all(|s| s.bytes().all(plain)) {
        return Err(Error::InvalidArgument(
            "a system's name has only a-z, 0-9 and `-`".into(),
        ));
    }
    let mut record = RunRecord::start(RUN, args)?;
    let input = Input::of(args.seed, rows)?;
    let order: Vec<(u32, &str)> = (1..=args.runs)
        .flat_map(|run| plan.systems.iter().map(move |system| (run, *system)))
        .collect();
    let parts: Vec<String> = order
        .iter()
        .map(|(run, system)| format!("{system}-run{run}"))
        .collect();
    let of_part: BTreeMap<&str, (u32, &str)> =
        parts.iter().map(String::as_str).zip(order).collect();
    let measured: Vec<Part> = each_part(args, RUN, &parts, &mut |part| {
        let found = of_part.get(part).copied();
        let (run, system) = found.ok_or(Error::NotFound { what: "run part" })?;
        measure_part(args, plan, &input, system, run, part)
    })?;

    record.dataset = DatasetInfo {
        name: "seeded-rows".into(),
        source: "the generator of bench baseline".into(),
        rows,
        raw_bytes: input.sum.bytes,
        scale: rows,
        sha256: None,
    };
    let settings = [
        ("point_read_per_second", RATE.to_string()),
        ("point_read_workers", WORKERS.to_string()),
        ("point_read_warm_up", format!("{:?}", plan.warm_up)),
        ("point_read_min_time", format!("{:?}", plan.min_time)),
        ("scan_min_time", format!("{:?}", plan.scan_min_time)),
        ("cache_bytes", cache_bytes(args).to_string()),
        ("threads", threads(args).to_string()),
    ];
    record
        .settings
        .extend(settings.map(|(k, v)| (k.to_owned(), v)));
    for (at, system) in plan.systems.iter().enumerate() {
        let runs: Vec<&Part> = measured
            .iter()
            .skip(at)
            .step_by(plan.systems.len())
            .collect();
        add_system(&mut record, system, &runs)?;
    }
    record.notes.extend(Progress::stops(args, RUN)?);
    Ok(vec![record.write(&args.out_dir.join(RUN))?])
}

/// A quarter of the machine's memory, and never less than 1 GiB.
fn cache_bytes(args: &RunArgs) -> u64 {
    (args.machine.ram_bytes / 4).max(1 << 30)
}

/// The machine's cores, or what the system says when the facts do not.
fn threads(args: &RunArgs) -> usize {
    match args.machine.cores {
        0 => std::thread::available_parallelism().map_or(1, std::num::NonZero::get),
        cores => cores as usize,
    }
}

/// What one run of one system gave, as saved progress keeps it.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    version: Option<String>,
    settings: BTreeMap<String, String>,
    load_rows: Option<f64>,
    size: Option<u64>,
    scan_rows: Option<f64>,
    scans: u64,
    points: Option<Points>,
    notes: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Points {
    offered: f64,
    achieved: f64,
    p99: Option<f64>,
    latencies: Buckets,
}

/// Why a system's run did not finish.
enum Failure {
    /// The system answered, and wrongly. The text names counts, never values.
    Wrong(String),
    Other(Error),
}

impl From<Error> for Failure {
    fn from(error: Error) -> Failure {
        Failure::Other(error)
    }
}

/// One run of one system, from an empty folder, which goes again unless it is to be kept.
fn measure_part(
    args: &RunArgs,
    plan: &Plan<'_>,
    input: &Input,
    system: &str,
    run: u32,
    part: &str,
) -> Result<Part> {
    let dir = args.work_dir.join(RUN).join(part);
    remove(&dir)?;
    create_dir_durably(&dir)?;
    let measured = measure_system(args, plan, input, system, run, &dir);
    let removed = if plan.keep_work { Ok(()) } else { remove(&dir) };
    match measured {
        Ok(measured) => removed.map(|()| measured),
        Err(Failure::Other(error)) => Err(error),
        Err(Failure::Wrong(what)) => {
            // No restart may measure past a wrong answer (contracts A8).
            let text = format!("{system}: {what}");
            Progress::finding(args, RUN, &text)?;
            Err(Error::InvalidArgument(format!("{RUN}: {text}")))
        }
    }
}

fn remove(dir: &Path) -> Result<()> {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io_error("remove", dir, &e)),
    }
}

/// A step that a system does not support becomes a note; any other failure ends the run.
fn step<T, E: Into<Failure>>(
    part: &mut Part,
    system: &str,
    what: &str,
    result: std::result::Result<T, E>,
) -> std::result::Result<Option<T>, Failure> {
    match result.map_err(Into::into) {
        Ok(value) => Ok(Some(value)),
        Err(Failure::Other(Error::NotSupported(why))) => {
            part.notes
                .push(format!("{system}: {what}: not supported ({why})"));
            Ok(None)
        }
        Err(failure) => Err(failure),
    }
}

fn measure_system(
    args: &RunArgs,
    plan: &Plan<'_>,
    input: &Input,
    system: &str,
    run: u32,
    dir: &Path,
) -> std::result::Result<Part, Failure> {
    let mut part = Part::default();
    let profile = (plan.profile)(system);
    let Some(profile) = step(&mut part, system, "a profile", profile)? else {
        return Ok(part);
    };
    part.settings.insert("profile".into(), profile.into());
    let opts = RivalOpts {
        dir: dir.to_path_buf(),
        profile: profile.into(),
        cache_bytes: cache_bytes(args),
        threads: threads(args),
        postgres_bin: args.postgres_bin.clone(),
    };
    let rival = (plan.open)(system, &opts);
    let Some(mut rival) = step(&mut part, system, "opening", rival)? else {
        return Ok(part);
    };
    let loaded = load(rival.as_mut(), input);
    let Some(took) = step(&mut part, system, "loading", loaded)? else {
        return Ok(part);
    };
    let took = took.max(Duration::from_nanos(1));
    part.load_rows = Some(input.rows as f64 / took.as_secs_f64());
    part.version = step(&mut part, system, "its version", rival.version())?;
    let settled = step(&mut part, system, "settling", rival.settle())?.is_some();
    // Some of them say what the files are, and only settling makes the files that are measured.
    if let Some(settings) = step(&mut part, system, "its settings", rival.settings())? {
        part.settings.extend(settings);
    }
    if settled {
        part.size = step(&mut part, system, "its size", rival.size_on_disk())?;
    } else {
        // A size before the background work is done is not the size.
        part.notes
            .push(format!("{system}: no size, as it cannot settle"));
    }
    let scanned = scan(rival.as_ref(), plan, input, system);
    if let Some((rate, scans)) = step(&mut part, system, "scanning", scanned)? {
        (part.scan_rows, part.scans) = (Some(rate), scans);
    }
    let points = point_reads(rival.as_ref(), args.seed, run, plan, input, system);
    part.points = step(&mut part, system, "point reads", points)?;
    Ok(part)
}

/// Loads the rows and returns the time it took. The rows were made before, so that a system
/// faster than the generator is not timed at the generator's speed. A second thread copies them.
fn load(rival: &mut dyn Rival, input: &Input) -> std::result::Result<Duration, Failure> {
    let rows = input.rows;
    let (loaded, took) = std::thread::scope(|scope| {
        let (send, receive) = std::sync::mpsc::sync_channel(AHEAD);
        // It stops when the rival stops taking rows, as the other end is then gone.
        scope.spawn(move || {
            let mut copies = input.batches.iter().cloned();
            copies.try_for_each(|batch| send.send(Ok(batch)))
        });
        let mut batches = receive.into_iter();
        let started = Instant::now();
        let loaded = rival.load(&schema(), &mut batches);
        (loaded, started.elapsed())
    });
    match loaded? {
        loaded if loaded == rows => Ok(took),
        loaded => Err(Failure::Wrong(format!(
            "loading took {loaded} of {rows} rows"
        ))),
    }
}

/// The rows of a batch that count.
fn counted(batch: &Batch) -> u64 {
    batch.selection.as_ref().map_or(batch.rows, Vec::len) as u64
}

/// Full scans, timed; then one more, whose every value is checked. Returns the rows a second of
/// the timed ones and how many there were.
fn scan(
    rival: &dyn Rival,
    plan: &Plan<'_>,
    input: &Input,
    system: &str,
) -> std::result::Result<(f64, u64), Failure> {
    let mut reader = rival.reader()?;
    let columns = columns();
    let cfg = Throughput {
        metric: "scan_rows".into(),
        system: system.into(),
        unit: "per_second".into(),
        warm_up: Duration::ZERO,
        min_time: plan.scan_min_time,
        runs: 1,
    };
    let mut wrong = None;
    let timed = measure::throughput(&cfg, &mut || {
        let mut handed = 0;
        let rows = reader.scan(&columns, &mut |batch| {
            handed += counted(batch);
            std::hint::black_box(batch);
            Ok(())
        })?;
        if (rows, handed) != (input.rows, input.rows) {
            wrong = Some(format!(
                "a scan of {} rows returned {rows} and handed over {handed}",
                input.rows
            ));
            return Err(Error::Cancelled);
        }
        Ok(rows)
    });
    if let Some(wrong) = wrong {
        return Err(Failure::Wrong(wrong));
    }
    let timed = timed?;
    // Checked on a scan of its own, so that the check costs the timed ones nothing.
    let mut sum = Sum::default();
    let mut unfit = None;
    let rows = reader.scan(&columns, &mut |batch| {
        sum.add(batch).map_err(|why| {
            unfit = Some(why);
            Error::Cancelled
        })
    });
    if let Some(why) = unfit {
        return Err(Failure::Wrong(format!(
            "a scan differs from the input: {why}"
        )));
    }
    let rows = rows?;
    if rows != input.rows || sum != input.sum {
        return Err(Failure::Wrong(format!(
            "a scan differs from the input: {rows} rows returned and {} handed over of {}, \
             checksum of the values {}",
            sum.rows,
            input.rows,
            if sum.hashes == input.sum.hashes {
                "equal"
            } else {
                "different"
            }
        )));
    }
    let rate = timed.runs.first().copied();
    let rate = rate.ok_or(Error::NotFound { what: "scan rate" })?;
    Ok((rate, timed.samples))
}

/// Point reads of uniform random existing keys, at [`RATE`].
fn point_reads(
    rival: &dyn Rival,
    seed: u64,
    run: u32,
    plan: &Plan<'_>,
    input: &Input,
    system: &str,
) -> std::result::Result<Points, Failure> {
    let cfg = OpenLoop {
        metric: "point_read".into(),
        system: system.into(),
        rate_per_sec: RATE,
        workers: WORKERS,
        warm_up: plan.warm_up,
        min_time: plan.min_time,
        runs: 1,
    };
    // Drawn before the load starts, so that drawing them is in no latency.
    let requests = plan.warm_up.saturating_add(plan.min_time).as_secs_f64() * RATE;
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    rng.set_stream(u64::from(run));
    let keys: Arc<Vec<i64>> = Arc::new(
        (0..=requests.ceil() as usize)
            .map(|_| below(&mut rng, input.rows) as i64)
            .collect(),
    );
    let wrong = Arc::new(AtomicBool::new(false));
    let columns = columns();
    let load = measure::open_loop_with_latencies(&cfg, &|_| {
        let mut reader = rival.reader()?;
        let (keys, wrong, columns) = (keys.clone(), wrong.clone(), columns.clone());
        let worker: Worker = Box::new(move |i| {
            let key = keys.get(i as usize % keys.len()).copied();
            let key = key.ok_or(Error::NotFound {
                what: "key to read",
            })?;
            match reader.point_read(&[Value::I64(key)], &columns)? {
                Some(row)
                    if row.len() == columns.len() && row.first() == Some(&Value::I64(key)) =>
                {
                    Ok(())
                }
                _ => {
                    wrong.store(true, Ordering::SeqCst);
                    Err(Error::Cancelled)
                }
            }
        });
        Ok(worker)
    });
    if wrong.load(Ordering::SeqCst) {
        return Err(Failure::Wrong(
            "a point read of an existing key did not return its row".into(),
        ));
    }
    let (load, latencies) = load?;
    Ok(Points {
        offered: load.offered,
        achieved: load.achieved,
        p99: load.metric.runs.first().copied(),
        latencies: latencies.buckets(),
    })
}

/// Puts one system and its runs into the record.
fn add_system(record: &mut RunRecord, system: &str, runs: &[&Part]) -> Result<()> {
    let version = runs.iter().find_map(|run| run.version.clone());
    record.systems.push(SystemInfo {
        name: system.into(),
        version: version.unwrap_or_else(|| "not reported".into()),
        settings: runs.first().map(|r| r.settings.clone()).unwrap_or_default(),
    });
    for note in runs.iter().flat_map(|run| &run.notes) {
        if !record.notes.contains(note) {
            record.notes.push(note.clone());
        }
    }
    let loads: Vec<f64> = runs.iter().filter_map(|r| r.load_rows).collect();
    let scans: Vec<f64> = runs.iter().filter_map(|r| r.scan_rows).collect();
    let sizes: Vec<f64> = runs
        .iter()
        .filter_map(|r| r.size)
        .map(|s| s as f64)
        .collect();
    let calls = runs.iter().map(|r| r.scans).sum();
    for (name, unit, values, samples) in [
        ("load_rows", "per_second", loads, None),
        ("scan_rows", "per_second", scans, Some(calls)),
        ("size", "bytes", sizes, None),
    ] {
        // What was not measured has no metric: the report says so, and never 0.
        if values.is_empty() {
            continue;
        }
        record.metrics.push(Metric {
            name: name.into(),
            system: system.into(),
            unit: unit.into(),
            p50: None,
            p99: None,
            p999: None,
            mean: None,
            samples: samples.unwrap_or(values.len() as u64),
            runs: values,
        });
    }
    let points: Vec<&Points> = runs.iter().filter_map(|r| r.points.as_ref()).collect();
    let Some(offered) = points.first().map(|p| p.offered) else {
        return Ok(());
    };
    let mut latencies = Histogram::new();
    for run in &points {
        latencies.merge(&Histogram::from_buckets(&run.latencies)?);
    }
    let achieved = points.iter().map(|p| p.achieved).fold(offered, f64::min);
    let figure = |q| latencies.quantile(q).map(|ns| ns as f64);
    let load = Load {
        offered,
        achieved,
        saturated: measure::saturated(offered, achieved),
        metric: Metric {
            name: "point_read".into(),
            system: system.into(),
            unit: "nanos".into(),
            p50: figure(0.5),
            p99: figure(0.99),
            p999: figure(0.999),
            mean: latencies.mean(),
            samples: latencies.count(),
            runs: points.iter().filter_map(|p| p.p99).collect(),
        },
    };
    report::add_load(record, &load, latencies.buckets().clamped);
    Ok(())
}

/// `id i64` key, `grp i32`, `amount f64`, `created timestamptz`, `body text`.
fn schema() -> TableSchema {
    let types = [
        ColumnType::I64,
        ColumnType::I32,
        ColumnType::F64,
        ColumnType::TimestampTz,
        ColumnType::Text,
    ];
    TableSchema {
        table: TableId(1_000),
        version: 1,
        columns: columns()
            .into_iter()
            .zip(types)
            .map(|(id, ty)| ColumnDef {
                id,
                ty,
                nullable: false,
                missing: None,
            })
            .collect(),
        key: vec![ColumnId(1)],
        key_desc: Vec::new(),
        domain_column: None,
        block_bytes: DEFAULT_BLOCK_BYTES,
    }
}

fn columns() -> Vec<ColumnId> {
    (1..=5).map(ColumnId).collect()
}

/// A number below `n`, from the high bits of a product (Lemire, 2019).
fn below(rng: &mut ChaCha8Rng, n: u64) -> u64 {
    ((u128::from(rng.next_u64()) * u128::from(n)) >> 64) as u64
}

/// The rows in key order, a batch at a time. The same seed gives the same rows.
struct Rows {
    rng: ChaCha8Rng,
    next: u64,
    end: u64,
}

impl Rows {
    fn new(seed: u64, rows: u64) -> Rows {
        Rows {
            rng: ChaCha8Rng::seed_from_u64(seed),
            next: 0,
            end: rows,
        }
    }

    fn batch(&mut self, rows: u64) -> Result<Batch> {
        let (mut ids, mut grps, mut amounts, mut times) = (vec![], vec![], vec![], vec![]);
        let mut bodies = VarBytes::new();
        let mut text = String::new();
        for id in self.next..self.next + rows {
            let id = id as i64;
            ids.push(id);
            grps.push(below(&mut self.rng, 1_000) as i32);
            amounts.push(below(&mut self.rng, 1_000_000) as f64 / 100.0);
            // A row a second, at a random moment of it.
            let second = FIRST_CREATED.saturating_add(id.saturating_mul(1_000_000));
            times.push(second.saturating_add(below(&mut self.rng, 1_000_000) as i64));
            let len = 40 + below(&mut self.rng, 161) as usize;
            text.clear();
            while text.len() < len {
                if !text.is_empty() {
                    text.push(' ');
                }
                let word = below(&mut self.rng, WORDS.len() as u64) as usize;
                text.push_str(WORDS.get(word).copied().unwrap_or_default());
            }
            // The words are ASCII, so any length is between two letters.
            text.truncate(len);
            bodies.push(text.as_bytes())?;
        }
        let column = |data| ColumnVector {
            data,
            validity: None,
        };
        Ok(Batch {
            rows: rows as usize,
            columns: vec![
                column(ColumnData::I64(ids)),
                column(ColumnData::I32(grps)),
                column(ColumnData::F64(amounts)),
                column(ColumnData::TimestampTz(times)),
                column(ColumnData::Text(bodies)),
            ],
            selection: None,
        })
    }
}

impl Iterator for Rows {
    type Item = Result<Batch>;

    fn next(&mut self) -> Option<Result<Batch>> {
        let rows = (self.end - self.next).min(BATCH_ROWS as u64);
        if rows == 0 {
            return None;
        }
        let batch = self.batch(rows);
        self.next += rows;
        Some(batch)
    }
}

/// The input, made before any system sees it. It takes about 1.5 GB for 10 million rows.
struct Input {
    rows: u64,
    batches: Vec<Batch>,
    sum: Sum,
}

impl Input {
    fn of(seed: u64, rows: u64) -> Result<Input> {
        let mut sum = Sum::default();
        let mut batches = Vec::new();
        for batch in Rows::new(seed, rows) {
            let batch = batch?;
            sum.add(&batch)
                .map_err(|why| Error::InvalidArgument(format!("the generated rows: {why}")))?;
            batches.push(batch);
        }
        Ok(Input { rows, batches, sum })
    }
}

/// A checksum over rows in any order: each row is hashed, and the hashes are added.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Sum {
    rows: u64,
    hashes: u64,
    /// The bytes of the values themselves.
    bytes: u64,
}

impl Sum {
    /// Adds the rows of a batch that count, or says why it does not hold our five columns.
    fn add(&mut self, batch: &Batch) -> std::result::Result<(), &'static str> {
        let [id, grp, amount, created, body] = batch.columns.as_slice() else {
            return Err("not the five columns that were asked for");
        };
        let (
            ColumnData::I64(ids),
            ColumnData::I32(grps),
            ColumnData::F64(amounts),
            ColumnData::TimestampTz(times),
            ColumnData::Text(bodies),
        ) = (&id.data, &grp.data, &amount.data, &created.data, &body.data)
        else {
            return Err("a column of another type");
        };
        for at in 0..counted(batch) as usize {
            let selected = batch.selection.as_ref().map(|s| s.get(at).copied());
            let row = match selected {
                None => at,
                Some(row) => usize::from(row.ok_or("a selection shorter than it says")?),
            };
            if batch.columns.iter().any(|column| column.is_null(row)) {
                return Err("a null");
            }
            let (Some(id), Some(grp), Some(amount), Some(time), Some(body)) = (
                ids.get(row),
                grps.get(row),
                amounts.get(row),
                times.get(row),
                bodies.get(row),
            ) else {
                return Err("a column shorter than the batch");
            };
            let mut hasher = DefaultHasher::new();
            (id, grp, amount.to_bits(), time, body).hash(&mut hasher);
            self.rows += 1;
            self.hashes = self.hashes.wrapping_add(hasher.finish());
            self.bytes += 8 + 4 + 8 + 8 + body.len() as u64;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn batches(seed: u64, rows: u64) -> Vec<Batch> {
        Rows::new(seed, rows).map(Result::unwrap).collect()
    }

    #[test]
    fn the_rows_are_those_of_the_seed_and_in_key_order() {
        let made = batches(3, 2_500);
        assert_eq!(made, batches(3, 2_500));
        assert_ne!(made, batches(4, 2_500));
        let sizes: Vec<usize> = made.iter().map(|b| b.rows).collect();
        assert_eq!(sizes, [1_024, 1_024, 452]);
        schema().validate().unwrap();
        let mut keys = Vec::new();
        for batch in &made {
            for row in 0..batch.rows {
                let value = |column: usize| batch.columns[column].get(row).unwrap();
                for (column, def) in schema().columns.iter().enumerate() {
                    assert!(def.ty.accepts(&value(column)) && value(column) != Value::Null);
                }
                let Value::I64(id) = value(0) else { panic!() };
                let Value::Text(body) = value(4) else {
                    panic!()
                };
                assert!((40..=200).contains(&body.len()), "{} bytes", body.len());
                keys.push(id);
            }
        }
        assert_eq!(keys, (0..2_500).collect::<Vec<i64>>());
    }

    fn sum(batches: &[Batch]) -> Sum {
        let mut sum = Sum::default();
        for batch in batches {
            sum.add(batch).unwrap();
        }
        sum
    }

    #[test]
    fn the_checksum_is_of_the_rows_in_any_order() {
        let mut made = batches(3, 2_500);
        let whole = sum(&made);
        assert_eq!(Input::of(3, 2_500).unwrap().sum, whole);
        made.reverse();
        assert_eq!(sum(&made), whole);
        let ColumnData::I32(grps) = &mut made[1].columns[1].data else {
            panic!()
        };
        grps[7] += 1;
        let changed = sum(&made);
        assert_eq!((changed.rows, changed.bytes), (whole.rows, whole.bytes));
        assert_ne!(changed.hashes, whole.hashes);
    }

    #[test]
    fn the_checksum_counts_only_selected_rows() {
        let mut batch = batches(3, 10).remove(0);
        let mut both = Sum::default();
        batch.selection = Some(vec![1, 3]);
        both.add(&batch).unwrap();
        assert_eq!(both.rows, 2);
        batch.selection = Some(vec![10]);
        assert!(both.add(&batch).is_err());
        batch.selection = None;
        batch.columns.pop();
        assert!(both.add(&batch).is_err());
    }

    #[cfg(not(feature = "rivals"))]
    #[test]
    fn without_the_feature_nothing_is_measured() {
        let result = run(&RunArgs::default());
        assert!(matches!(result, Err(Error::NotSupported(_))));
    }
}
