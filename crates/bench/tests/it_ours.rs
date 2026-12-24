//! Our own table round-trips, hot and cold, and the gate 1 run goes on after a stop.

// Tests are exempt from the ban of contracts A3.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use base::numeric::{NumericParts, NumericSign, encode};
use base::{
    BATCH_ROWS, Batch, ColumnDef, ColumnId, ColumnType, ColumnVector, Error, MAIN, Result, TableId,
    TableSchema, Value,
};
use bench::gate1::ours::{Field, OurTable};
use bench::gate1::{DatasetRun, Entry, Gathered, Plan, run_with};
use bench::latency::Histogram;
use bench::record::{RunRecord, SystemInfo};
use bench::runs::{RunArgs, Verdict};
use datagen::rng::DataRng;
use datagen::words::sentence;
use datagen::{Dataset, Kind, RowIter, Scale, WriteClock, raw_bytes};
use format::{BlockSpec, RowOp, Temperature};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use testkit::{TestRng, for_each_seed};

/// The row whose text is 20 KB, and so a long value.
const LONG_ROW: u64 = 1_234;
/// The time of row 0, with a row every millisecond and a tick of 10 ms.
const START: i64 = 820_000_000_000_000;
const TICK: i64 = 10_000;

/// Rows of every column type, keyed by a text and a number.
struct Mixed {
    name: &'static str,
    kind: Kind,
    rows: u64,
    clock: bool,
}

fn mixed(rows: u64) -> Mixed {
    Mixed {
        name: "mixed",
        kind: Kind::Table,
        rows,
        clock: true,
    }
}

fn types() -> [ColumnType; 21] {
    use ColumnType as T;
    let decimal = T::Decimal {
        precision: 20,
        scale: 4,
    };
    [
        T::Text,
        T::I64,
        T::Bool,
        T::I16,
        T::I32,
        T::F32,
        T::F64,
        decimal,
        T::Numeric,
        T::Date,
        T::Time,
        T::Timestamp,
        T::TimestampTz,
        T::Interval,
        T::Uuid,
        T::Text,
        T::Bytes,
        T::Json,
        T::Vector { dims: 8 },
        T::HalfVector { dims: 8 },
        T::BitVector { bits: 12 },
    ]
}

/// Row `row` of a seed. The key is the first two columns; every other column is null in one row
/// of eleven.
fn values(seed: u64, row: u64) -> Vec<Value> {
    let mut rng = DataRng::new(seed, "it_ours", row);
    let small = |rng: &mut DataRng| rng.below(2_000) as i64 - 1_000;
    let numeric = NumericParts {
        sign: NumericSign::Positive,
        weight: 1,
        dscale: 4,
        digits: vec![1 + rng.below(9_999) as u16, rng.below(10_000) as u16, 25],
    };
    let float = match row {
        _ if row % 101 == 5 => f64::NAN,
        _ if row % 103 == 7 => -0.0,
        _ => small(&mut rng) as f64 / 100.0,
    };
    // A row in 97 says that it was written before the clock began.
    let written = match row % 97 {
        3 => START - 5_000_000,
        _ => START + row as i64 * 1_000,
    };
    let body = match row {
        LONG_ROW => "a long document ".repeat(1_280),
        _ => {
            let words = rng.below(30) as usize;
            sentence(&mut rng, words)
        }
    };
    let bytes: Vec<u8> = (0..rng.below(40)).map(|_| rng.next_u64() as u8).collect();
    let mut values = vec![
        Value::Text(format!("tenant-{:02}", row / 400).into()),
        Value::I64(row as i64 * 3),
        Value::Bool(rng.chance(1, 3)),
        Value::I16(small(&mut rng) as i16),
        Value::I32(small(&mut rng) as i32),
        Value::F32(small(&mut rng) as f32 / 8.0),
        Value::F64(float),
        Value::Decimal(i128::from(rng.next_u64() as i64 / 1_000)),
        Value::Numeric(encode(&numeric).unwrap().into()),
        Value::Date(rng.below(10_000) as i32),
        Value::Time(rng.below(86_400_000_000) as i64),
        Value::Timestamp(START + small(&mut rng)),
        Value::TimestampTz(written),
        Value::Interval {
            months: small(&mut rng) as i32,
            days: small(&mut rng) as i32,
            micros: small(&mut rng),
        },
        Value::Uuid([rng.next_u64() as u8; 16]),
        Value::Text(body.into()),
        Value::Bytes(bytes.into()),
        Value::Json(format!("{{\"n\":{}}}", small(&mut rng)).into()),
        Value::Vector((0..8).map(|_| small(&mut rng) as f32 / 1_000.0).collect()),
        Value::HalfVector((0..8).map(|_| rng.next_u64() as u16).collect()),
        Value::BitVector([rng.next_u64() as u8, rng.next_u64() as u8 & 0x0F].into()),
    ];
    for (column, value) in values.iter_mut().enumerate().skip(2) {
        if (row + 7 * column as u64).is_multiple_of(11) {
            *value = Value::Null;
        }
    }
    values
}

impl Dataset for Mixed {
    fn name(&self) -> &str {
        self.name
    }

    fn kind(&self) -> Kind {
        self.kind
    }

    fn is_real(&self) -> bool {
        false
    }

    fn schema(&self) -> Arc<TableSchema> {
        let columns = types().into_iter().zip(1..).map(|(ty, id)| ColumnDef {
            id: ColumnId(id),
            ty,
            nullable: id > 2,
            missing: None,
        });
        Arc::new(TableSchema {
            table: TableId(1_000),
            version: 1,
            columns: columns.collect(),
            key: vec![ColumnId(1), ColumnId(2)],
            key_desc: Vec::new(),
            domain_column: None,
            block_bytes: 65_536,
        })
    }

    fn clock(&self, _scale: Scale) -> Option<WriteClock> {
        self.clock.then_some(WriteClock {
            column: ColumnId(13),
            start_micros: START,
            tick_micros: TICK,
        })
    }

    fn rows(&self, seed: u64, _scale: Scale) -> Result<RowIter<'_>> {
        let firsts = (0..self.rows).step_by(BATCH_ROWS);
        Ok(Box::new(firsts.map(move |first| {
            let mut columns: Vec<_> = types().into_iter().map(ColumnVector::new).collect();
            let end = self.rows.min(first + BATCH_ROWS as u64);
            for row in first..end {
                for (column, value) in columns.iter_mut().zip(values(seed, row)) {
                    column.push(&value)?;
                }
            }
            Ok(Batch {
                rows: (end - first) as usize,
                columns,
                selection: None,
            })
        })))
    }
}

fn spec(temperature: Temperature) -> BlockSpec {
    BlockSpec {
        temperature,
        ..BlockSpec::default()
    }
}

/// A verified table and the raw bytes of what went into it.
fn verified(data: &Mixed, temperature: Temperature) -> (OurTable, u64) {
    let mut table = OurTable::build(data, 1, Scale(1), spec(temperature)).unwrap();
    table.verify().unwrap();
    let batches = data.rows(1, Scale(1)).unwrap();
    let input = batches.map(|batch| raw_bytes(&batch.unwrap())).sum();
    assert_eq!(table.raw_bytes(), input);
    assert_eq!(table.decode_all().unwrap(), input);
    (table, input)
}

/// Reads one row by its key and compares every column with what went in. Returns how many were
/// long values.
fn read_back(table: &OurTable, row: u64) -> usize {
    let want = values(1, row);
    let (block, _) = table.block_of(row).unwrap();
    let fields = table.read_in_block(block, &want[..2]).unwrap().unwrap();
    assert_eq!(fields.len(), want.len());
    let mut long = 0;
    for (column, (field, want)) in fields.into_iter().zip(&want).enumerate() {
        let got = match field {
            Field::Value(value) => value,
            Field::Long(at) => {
                long += 1;
                table.read_long(block, &at).unwrap()
            }
        };
        assert!(got.same_bits(want), "row {row}, column {}", column + 1);
    }
    long
}

#[test]
fn every_type_passes_verify_and_reads_back_hot_and_cold() {
    for temperature in [Temperature::Hot, Temperature::Cold] {
        let (table, _) = verified(&mixed(3_000), temperature);
        assert!(table.blocks() > 1, "{temperature:?}");
        assert_eq!(read_back(&table, LONG_ROW), 1, "the 20 KB text");
        for_each_seed(5, |seed| {
            let mut rng = TestRng::new(seed);
            for _ in 0..500 {
                read_back(&table, rng.below(3_000));
            }
        });
        // A key that no row has, in the range of a block.
        let mut absent = values(1, 700)[..2].to_vec();
        absent[1] = Value::I64(700 * 3 + 1);
        let (block, _) = table.block_of(700).unwrap();
        assert_eq!(table.read_in_block(block, &absent).unwrap(), None);
    }
}

#[test]
fn sizes_add_up_to_the_bytes_held() {
    for temperature in [Temperature::Hot, Temperature::Cold] {
        let (table, _) = verified(&mixed(3_000), temperature);
        let sizes = table.sizes().unwrap();
        let (mut data, mut long, mut internal) = (0, 0, 0);
        for block in 0..table.blocks() {
            let (bytes, behind) = table.block_bytes(block).unwrap();
            data += bytes.len() as u64;
            long += behind.len() as u64;
            let mut scratch = Vec::new();
            let reader = table.open(block, &mut scratch).unwrap();
            // The three internal columns come first in a block.
            let columns = reader.header().columns[..3].iter();
            internal += columns.map(|c| u64::from(c.length)).sum::<u64>();
        }
        assert_eq!(sizes.block_bytes, data);
        assert_eq!(sizes.long_bytes, long);
        assert!(long > 0, "the long value has blocks of its own");
        assert_eq!(sizes.dictionary_bytes, 0);
        assert_eq!(sizes.internal_bytes, internal);
        assert!(internal > 0);
        assert_eq!(sizes.blocks, table.blocks() as u64);
        assert_eq!(sizes.keys, 3_000);
    }
}

/// The sequence numbers of a table, row by row.
fn seqs(table: &OurTable) -> Vec<u64> {
    let mut seqs = Vec::new();
    for block in 0..table.blocks() {
        let mut scratch = Vec::new();
        let reader = table.open(block, &mut scratch).unwrap();
        for batch in 0..reader.header().batches() {
            let mut meta = Vec::new();
            reader.read_meta(batch, &mut meta).unwrap();
            assert!(meta.iter().all(|m| m.branch == MAIN && m.op == RowOp::Put));
            seqs.extend(meta.iter().map(|m| m.seq.0));
        }
    }
    seqs
}

#[test]
fn sequence_numbers_follow_the_write_clock_or_else_the_row() {
    let (table, _) = verified(&mixed(3_000), Temperature::Hot);
    let want: Vec<u64> = (0..3_000)
        .map(|row| match values(1, row)[12] {
            Value::TimestampTz(time) if time > START => 1 + ((time - START) / TICK) as u64,
            // Null, or before the start.
            _ => 1,
        })
        .collect();
    assert!(want.contains(&1) && want.contains(&300));
    assert_eq!(seqs(&table), want);

    let without = Mixed {
        clock: false,
        ..mixed(3_000)
    };
    let (table, _) = verified(&without, Temperature::Hot);
    let want: Vec<u64> = (0..3_000).map(|row| 1 + row / 10).collect();
    assert_eq!(seqs(&table), want);
}

#[test]
fn no_rows_and_one_row_work() {
    for temperature in [Temperature::Hot, Temperature::Cold] {
        let (empty, input) = verified(&mixed(0), temperature);
        assert_eq!((input, empty.blocks(), empty.block_of(0)), (0, 0, None));
        assert_eq!(empty.sizes().unwrap(), Default::default());
        let nothing = empty.read_in_block(0, &values(1, 0)[..2]);
        assert!(
            matches!(nothing, Err(Error::InvalidArgument(_))),
            "{nothing:?}"
        );

        let (one, input) = verified(&mixed(1), temperature);
        assert!(input > 0);
        let sizes = one.sizes().unwrap();
        assert_eq!((sizes.blocks, sizes.keys), (1, 1));
        assert_eq!((one.block_of(0), one.block_of(1)), (Some((0, 0)), None));
        read_back(&one, 0);
    }
}

/// A repository of one commit for a gate 1 run, with work folders beside it.
struct Lab {
    dir: PathBuf,
}

impl Lab {
    fn new(name: &str) -> Lab {
        let id = std::process::id();
        let dir = std::env::temp_dir().join(format!("bench-ours-{id}-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::write(dir.join("repo/README"), "a repository for one test\n").unwrap();
        let lab = Lab { dir };
        lab.git(&["init", "--quiet"]);
        lab.git(&["add", "-A"]);
        lab.git(&[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@localhost",
            "commit",
            "--quiet",
            "-m",
            "start",
        ]);
        lab
    }

    fn git(&self, args: &[&str]) {
        let mut command = Command::new("git");
        // A hook or a rebase names its own repository here.
        for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
            command.env_remove(name);
        }
        let status = command.arg("-C").arg(self.dir.join("repo")).args(args);
        assert!(status.status().unwrap().success(), "git {args:?}");
    }

    fn args(&self, work: &str) -> RunArgs {
        RunArgs {
            seed: 1,
            runs: 3,
            work_dir: self.dir.join(work),
            datasets_dir: self.dir.join("data"),
            out_dir: self.dir.join("repo/lab/results"),
            ..RunArgs::default()
        }
    }

    fn results(&self) -> usize {
        std::fs::read_dir(self.dir.join("repo/lab/results/gate1")).map_or(0, Iterator::count)
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn entries() -> Vec<Entry> {
    let entry = |name, kind| Entry {
        dataset: Box::new(Mixed {
            name,
            kind,
            ..mixed(1_500)
        }),
        scale: Scale(1),
        source: "made by the test".to_owned(),
        sha256: None,
    };
    vec![entry("mixed", Kind::Table), entry("vectors", Kind::Vectors)]
}

fn no_rules(_: &[RunRecord]) -> Result<Verdict> {
    Ok(Verdict {
        gate: "a test".to_owned(),
        conditions: Vec::new(),
        blocked: Vec::new(),
    })
}

/// Measurements that the test makes up, and what they were asked.
#[derive(Default)]
struct Fake {
    /// The measurement, the dataset, the run and the profile it was told.
    asked: RefCell<Vec<(&'static str, String, u32, String)>>,
    /// Stops the run once: in decode, at the second run of `mixed`.
    stop: Cell<bool>,
}

impl Fake {
    fn record(&self, what: &'static str, run: &DatasetRun<'_>, gathered: &Gathered) {
        assert!(run.work_dir.is_dir());
        let profile = gathered.get("profile").unwrap_or("none").to_owned();
        let asked = (what, run.dataset.name().to_owned(), run.run, profile);
        self.asked.borrow_mut().push(asked);
    }

    fn size(&self, run: &DatasetRun<'_>, gathered: &mut Gathered) -> Result<()> {
        // Only the first run chooses a profile.
        if gathered.get("profile").is_none() {
            let profile = format!("chosen for {}", run.dataset.name());
            gathered.set("profile", &profile);
        }
        self.record("size", run, gathered);
        let bytes = f64::from(100 + run.run);
        gathered.add_value("cold_bytes", "ours", "bytes", bytes);
        gathered.add_system(SystemInfo {
            name: "ours".to_owned(),
            version: "test".to_owned(),
            settings: Default::default(),
        });
        gathered.note("measured by the test");
        Ok(())
    }

    fn decode(&self, run: &DatasetRun<'_>, gathered: &mut Gathered) -> Result<()> {
        self.record("decode", run, gathered);
        if run.run == 2 && run.dataset.name() == "mixed" && self.stop.replace(false) {
            return Err(Error::InvalidArgument("the test stops here".to_owned()));
        }
        let speed = f64::from(1_000 * run.run);
        gathered.add_value("decode", "ours", "bytes_per_second", speed);
        Ok(())
    }

    fn point_read(&self, run: &DatasetRun<'_>, gathered: &mut Gathered) -> Result<()> {
        self.record("point_read", run, gathered);
        let mut histogram = Histogram::new();
        for ns in 0..2_000 {
            histogram.record(ns * u64::from(run.run));
        }
        gathered.add_latency("point_read", "ours", &histogram);
        Ok(())
    }

    fn run(&self, args: &RunArgs) -> Result<Vec<PathBuf>> {
        let datasets = entries();
        let size = |run: &DatasetRun<'_>, g: &mut Gathered| self.size(run, g);
        let decode = |run: &DatasetRun<'_>, g: &mut Gathered| self.decode(run, g);
        let point_read = |run: &DatasetRun<'_>, g: &mut Gathered| self.point_read(run, g);
        let plan = Plan {
            datasets: &datasets,
            size: &size,
            decode: &decode,
            point_read: &point_read,
            judge: no_rules,
            keep_work: false,
        };
        run_with(args, &plan)
    }
}

fn records(files: &[PathBuf]) -> Vec<RunRecord> {
    files.iter().map(|f| RunRecord::read(f).unwrap()).collect()
}

fn empty(dir: &Path) -> bool {
    std::fs::read_dir(dir).unwrap().next().is_none()
}

#[test]
fn a_run_stopped_in_run_2_goes_on_there_with_what_run_1_chose() {
    let lab = Lab::new("resume");
    let straight = Fake::default();
    let files = straight.run(&lab.args("work-straight")).unwrap();
    let whole = records(&files);
    assert!(empty(&lab.dir.join("work-straight/gate1")));

    let stopped = Fake::default();
    stopped.stop.set(true);
    let failed = stopped.run(&lab.args("work-stopped"));
    assert!(failed.is_err(), "{failed:?}");
    assert_eq!(lab.results(), 2, "a stopped run writes no record");
    stopped.asked.borrow_mut().clear();

    let resumed = records(&stopped.run(&lab.args("work-stopped")).unwrap());
    let asked = stopped.asked.take();
    let first = ("size", "mixed".to_owned(), 2, "chosen for mixed".to_owned());
    assert_eq!(asked.first(), Some(&first), "run 1 is not measured again");
    for (_, dataset, run, profile) in &asked {
        assert!(*run >= 2);
        assert_eq!(profile, &format!("chosen for {dataset}"));
    }
    // Vectors are only sized.
    let of_vectors = asked.iter().filter(|a| a.1 == "vectors");
    assert!(of_vectors.clone().all(|a| a.0 == "size"));
    assert_eq!(of_vectors.count(), 2);

    let notes = resumed[0].notes.join("\n");
    assert!(notes.contains("was begun 2 times"), "{notes}");
    assert!(notes.contains("was taken from saved progress"), "{notes}");
    assert_eq!(resumed.len(), whole.len());
    for (mut resumed, mut whole) in resumed.into_iter().zip(whole.clone()) {
        // Besides the notes, only the time of the start may differ.
        resumed.notes.clear();
        whole.notes.clear();
        resumed.started_utc.clone_from(&whole.started_utc);
        assert_eq!(resumed, whole);
    }

    // What the runs add up to.
    let record = &whole[0];
    assert_eq!(record.dataset.name, "mixed");
    assert_eq!(record.dataset.rows, 1_500);
    assert!(record.dataset.raw_bytes > 0);
    assert_eq!(record.settings["profile"], "chosen for mixed");
    assert_eq!(record.settings["rehearsal"], "false");
    assert_eq!(record.systems.len(), 1);
    assert_eq!(record.notes, ["measured by the test"]);
    let metric = |name: &str| record.metrics.iter().find(|m| m.name == name).unwrap();
    assert_eq!(metric("cold_bytes").runs, [101.0, 102.0, 103.0]);
    assert_eq!(metric("decode").runs, [1_000.0, 2_000.0, 3_000.0]);
    let reads = metric("point_read");
    assert_eq!((reads.unit.as_str(), reads.samples), ("nanos", 6_000));
    assert_eq!(reads.runs.len(), 3, "a p99 for each run");
    assert!(reads.p50 < reads.p99 && reads.p99.is_some());
    let vectors = &whole[1];
    assert_eq!(vectors.metrics.len(), 1);
}

#[test]
fn a_wrong_answer_is_a_finding_that_no_restart_passes() {
    let lab = Lab::new("finding");
    let datasets = entries();
    let size = |_: &DatasetRun<'_>, gathered: &mut Gathered| {
        gathered.wrong_answer("a system gave 1 row too few");
        Ok(())
    };
    let never = |_: &DatasetRun<'_>, _: &mut Gathered| -> Result<()> {
        panic!("nothing is measured after a wrong answer")
    };
    let plan = Plan {
        datasets: &datasets,
        size: &size,
        decode: &never,
        point_read: &never,
        judge: no_rules,
        keep_work: false,
    };
    let found = run_with(&lab.args("work"), &plan);
    let Err(Error::InvalidArgument(why)) = found else {
        panic!("{found:?}");
    };
    assert!(why.contains("mixed: a system gave 1 row too few"), "{why}");
    let again = Fake::default();
    assert!(again.run(&lab.args("work")).is_err());
    assert!(again.asked.borrow().is_empty());
    assert_eq!(lab.results(), 0);
}

#[test]
fn a_metric_that_comes_twice_in_a_run_writes_no_record() {
    let lab = Lab::new("twice");
    let datasets = entries();
    let size = |_: &DatasetRun<'_>, gathered: &mut Gathered| {
        gathered.add_value("cold_bytes", "ours", "bytes", 1.0);
        gathered.add_value("cold_bytes", "ours", "bytes", 1.0);
        Ok(())
    };
    let none = |_: &DatasetRun<'_>, _: &mut Gathered| Ok(());
    let plan = Plan {
        datasets: &datasets,
        size: &size,
        decode: &none,
        point_read: &none,
        judge: no_rules,
        keep_work: false,
    };
    let result = run_with(&lab.args("work"), &plan);
    assert!(
        matches!(result, Err(Error::InvalidArgument(_))),
        "{result:?}"
    );
    assert_eq!(lab.results(), 0);
}
