//! Gate 1's measurements and verdict: each rule at its limit, what blocks the gate and what is not
//! there, on records made by hand; and the measurements themselves, through the loop of the run.

// Tests are exempt from the ban of contracts A3.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use base::{
    BATCH_ROWS, Batch, ColumnData, ColumnDef, ColumnId, ColumnType, ColumnVector, Error, Result,
    TableId, TableSchema, Value,
};
use bench::gate1::ours::{OurTable, Sizes};
use bench::gate1::verdict::{KIND, REAL, TARGET_FEATURES};
use bench::gate1::{DatasetRun, Entry, Gathered, Plan, decode, run_with, size, verdict};
use bench::record::{DatasetInfo, Drive, Fio, Machine, Metric, REHEARSAL, RunRecord};
use bench::report::markdown;
use bench::rivals::{Rival, RivalOpts, RivalReader};
use bench::runs::{self, Condition, RunArgs, Verdict};
use datagen::{Dataset, Kind, RowIter, Scale, WriteClock};
use format::{BlockSpec, Temperature};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

const OURS: &str = "ours";
/// Where each rule stands among the conditions of a dataset.
const PARQUET_SIZE: usize = 0;
const ROCKSDB_SIZE: usize = 1;
const DECODE: usize = 2;
const POINT_READ: usize = 3;

fn machine() -> Machine {
    Machine {
        label: "lab-1".into(),
        cpu_model: "a processor".into(),
        sockets: 1,
        cores: 8,
        threads: 16,
        simd: vec!["avx2".into()],
        ram_bytes: 1 << 36,
        swap_bytes: 0,
        kernel: "6.8".into(),
        distro: "a distribution".into(),
        virtualised: "none".into(),
        governor: "performance".into(),
        turbo: Some(false),
        smt: true,
        drives: vec![Drive {
            name: "nvme0n1".into(),
            model: "a drive".into(),
            bytes: 2_000,
            scheduler: "none".into(),
        }],
        filesystem: "ext4".into(),
        mount_options: "noatime".into(),
        fio: Some(Fio {
            p50_us: 80.0,
            p99_us: 120.0,
            p999_us: 300.0,
            taken_utc: "2026-12-25T11:00:00Z".into(),
        }),
    }
}

/// A metric with the same number in three runs.
fn value(name: &str, system: &str, unit: &str, number: f64) -> Metric {
    Metric {
        name: name.into(),
        system: system.into(),
        unit: unit.into(),
        p50: None,
        p99: None,
        p999: None,
        mean: None,
        samples: 3,
        runs: vec![number; 3],
    }
}

/// A record that passes every rule and counts for the gate.
fn record(name: &str, kind: &str, real: bool) -> RunRecord {
    let mut metrics = vec![
        value("cold_bytes", OURS, "bytes", 990_000.0),
        value("cold_bytes_with_index", OURS, "bytes", 1_000_000.0),
        value(
            "cold_bytes_with_index_and_filter",
            OURS,
            "bytes",
            1_010_000.0,
        ),
        value("rival_bytes", "parquet", "bytes", 1_000_000.0),
        value("rival_bytes", "rocksdb", "bytes", 1_500_000.0),
        value("rival_bytes", "sqlite", "bytes", 3_000_000.0),
    ];
    if kind != "vectors" {
        metrics.push(value("decode", OURS, "bytes_per_second", 4e9));
        metrics.push(value("decode", "parquet", "bytes_per_second", 1e9));
        metrics.push(Metric {
            p50: Some(3_000.0),
            p99: Some(5_000.0),
            samples: 3_000_000,
            ..value("point_read", OURS, "nanos", 5_000.0)
        });
    }
    let settings = [
        (REHEARSAL, "false"),
        (KIND, kind),
        (REAL, if real { "true" } else { "false" }),
        (TARGET_FEATURES, "x86_64: avx2"),
    ];
    RunRecord {
        run: "gate1".into(),
        started_utc: "2026-12-25T12:00:00Z".into(),
        commit: "abc123".into(),
        dirty: false,
        seed: 1,
        machine: machine(),
        systems: Vec::new(),
        dataset: DatasetInfo {
            name: name.into(),
            source: "made by the test".into(),
            rows: 1_000,
            raw_bytes: 2_000_000,
            scale: 1_000,
            sha256: None,
        },
        settings: BTreeMap::from(settings.map(|(k, v)| (k.to_owned(), v.to_owned()))),
        metrics,
        notes: Vec::new(),
    }
}

/// One record for each dataset the gate asks for, all passing.
fn records() -> Vec<RunRecord> {
    vec![
        record("chat", "text", false),
        record("toolcalls", "text", false),
        record("orders", "table", false),
        record("events", "table", false),
        record("embeddings", "vectors", false),
        record("oasst1", "text", true),
        record("nyc-yellow-taxi", "table", true),
    ]
}

/// What `bench judge gate1` asks.
fn judge(records: &[RunRecord]) -> Verdict {
    let judge = runs::find("gate1").and_then(|run| run.judge).unwrap();
    judge(records).unwrap()
}

fn of<'a>(records: &'a mut [RunRecord], dataset: &str) -> &'a mut RunRecord {
    let found = records.iter_mut().find(|r| r.dataset.name == dataset);
    found.unwrap()
}

fn metric<'a>(record: &'a mut RunRecord, name: &str, system: &str) -> &'a mut Metric {
    let mut all = record.metrics.iter_mut();
    let found = all.find(|m| m.name == name && m.system == system);
    found.unwrap()
}

/// Gives every run of a metric of `chat` this number.
fn set(records: &mut [RunRecord], name: &str, system: &str, number: f64) {
    metric(of(records, "chat"), name, system).runs = vec![number; 3];
}

fn conditions<'a>(verdict: &'a Verdict, dataset: &str) -> Vec<&'a Condition> {
    let all = verdict.conditions.iter();
    all.filter(|c| c.dataset == dataset).collect()
}

/// Whether `chat` passes `rule` once its records are changed. Every other condition must pass,
/// and the gate passes when the rule does.
fn passes(rule: usize, change: impl FnOnce(&mut Vec<RunRecord>)) -> bool {
    let mut records = records();
    change(&mut records);
    let verdict = judge(&records);
    assert_eq!(verdict.blocked, Vec::<String>::new());
    let found = conditions(&verdict, "chat")[rule];
    for other in verdict.conditions.iter().filter(|c| *c != found) {
        assert!(other.passed, "{other:?}");
    }
    assert_eq!(verdict.passed(), found.passed, "{found:?}");
    found.passed
}

#[test]
fn records_within_every_limit_pass_all_four_rules() {
    let verdict = judge(&records());
    assert!(verdict.passed(), "{verdict:?}");
    assert_eq!(verdict.gate, "gate 1");
    // Four rules on each of the six datasets that do not hold vectors.
    assert_eq!(verdict.conditions.len(), 24);
    let chat = conditions(&verdict, "chat");
    let limits: Vec<f64> = chat.iter().map(|c| c.limit).collect();
    assert_eq!(limits, [1.15, 1.0, 3.0, 20_000.0]);
    let measured: Vec<Option<f64>> = chat.iter().map(|c| c.measured).collect();
    let want = [1.0, 1_010_000.0 / 1_500_000.0, 4.0, 5_000.0];
    assert_eq!(measured, want.map(Some));
    for (condition, words) in chat.iter().zip([
        "no more than 15% larger than Parquet with zstd level 3",
        "smaller than RocksDB with zstd",
        "decodes at least 3x faster than Parquet with zstd",
        "One row can be read from an in-memory hot block in under 20 microseconds",
    ]) {
        assert!(condition.rule.contains(words), "{condition:?}");
    }
    let read = &chat[POINT_READ].rule;
    assert!(read.contains("at p99; p50 3000 ns"), "{read}");
}

#[test]
fn ours_may_be_15_percent_larger_than_parquet_and_not_a_byte_more() {
    let size = |parquet: f64, ours: f64| {
        passes(PARQUET_SIZE, |records| {
            set(records, "rival_bytes", "parquet", parquet);
            set(records, "cold_bytes_with_index", OURS, ours);
        })
    };
    assert!(size(100_000.0, 114_999.0));
    assert!(size(100_000.0, 115_000.0));
    assert!(!size(100_000.0, 115_001.0));
    // 1.15 times 100 is a little under 115 as a float.
    assert!(size(100.0, 115.0));
    assert!(!size(100.0, 116.0));
}

#[test]
fn ours_must_be_smaller_than_rocksdb_and_equal_is_not() {
    let size = |ours: f64| {
        passes(ROCKSDB_SIZE, |records| {
            set(records, "rival_bytes", "rocksdb", 1_500_000.0);
            set(records, "cold_bytes_with_index_and_filter", OURS, ours);
        })
    };
    assert!(size(1_499_999.0));
    assert!(!size(1_500_000.0));
    assert!(!size(1_500_001.0));
}

#[test]
fn ours_must_decode_3_times_as_fast_as_parquet() {
    let speed = |parquet: f64, ours: f64| {
        passes(DECODE, |records| {
            set(records, "decode", "parquet", parquet);
            set(records, "decode", OURS, ours);
        })
    };
    assert!(speed(1e9, 3_000_000_001.0));
    assert!(speed(1e9, 3e9));
    assert!(speed(700_000_001.0, 2_100_000_003.0));
    assert!(!speed(1e9, 2_999_999_999.0));
}

#[test]
fn a_point_read_must_take_under_20_microseconds() {
    let read = |nanos: f64| {
        passes(POINT_READ, |records| {
            set(records, "point_read", OURS, nanos);
        })
    };
    assert!(read(19_999.0));
    assert!(!read(20_000.0));
    assert!(!read(20_001.0));
}

#[test]
fn the_median_of_the_runs_decides() {
    let size = |runs: [f64; 3]| {
        passes(PARQUET_SIZE, |records| {
            set(records, "rival_bytes", "parquet", 100_000.0);
            metric(of(records, "chat"), "cold_bytes_with_index", OURS).runs = runs.to_vec();
        })
    };
    assert!(size([100_000.0, 900_000.0, 100_000.0]));
    assert!(!size([115_001.0, 100_000.0, 115_001.0]));
    // Ours against the median of the rival, too.
    assert!(passes(DECODE, |records| {
        metric(of(records, "chat"), "decode", "parquet").runs = vec![1e9, 9e9, 1e9];
    }));
    assert!(!passes(DECODE, |records| {
        metric(of(records, "chat"), "decode", "parquet").runs = vec![2e9, 1e9, 2e9];
    }));
    // The p99 of the runs, and not the p99 of all reads together.
    assert!(passes(POINT_READ, |records| {
        let read = metric(of(records, "chat"), "point_read", OURS);
        read.p99 = Some(90_000.0);
        read.runs = vec![19_000.0, 90_000.0, 19_000.0];
    }));
}

#[test]
fn one_failing_dataset_fails_the_gate() {
    let mut records = records();
    metric(of(&mut records, "events"), "decode", OURS).runs = vec![2e9; 3];
    let verdict = judge(&records);
    assert!(!verdict.passed(), "{verdict:?}");
    let failed: Vec<&Condition> = verdict.conditions.iter().filter(|c| !c.passed).collect();
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(failed[0].dataset, "events");
}

#[test]
fn vectors_never_fail_the_gate() {
    let mut records = records();
    records.push(record("dbpedia-openai-1m", "vectors", true));
    for name in ["embeddings", "dbpedia-openai-1m"] {
        for metric in &mut of(&mut records, name).metrics {
            if metric.system == OURS {
                metric.runs = vec![1e15; 3];
            }
        }
    }
    let verdict = judge(&records);
    assert!(verdict.passed(), "{verdict:?}");
    for name in ["embeddings", "dbpedia-openai-1m"] {
        assert!(conditions(&verdict, name).is_empty(), "{name}");
    }
}

#[test]
fn a_generated_dataset_cannot_pass_as_vectors() {
    let mut records = records();
    let chat = of(&mut records, "chat");
    chat.settings.insert(KIND.into(), "vectors".into());
    metric(chat, "decode", OURS).runs = vec![1e9; 3];
    let verdict = judge(&records);
    assert_eq!(conditions(&verdict, "chat").len(), 4);
    assert!(!conditions(&verdict, "chat")[DECODE].passed);
    assert_eq!(verdict.blocked.len(), 1, "{:?}", verdict.blocked);
    assert!(verdict.blocked[0].contains("what kind of data"));
}

/// Judges records that one change makes unfit. All numbers still pass, so only what is blocked
/// stands in the way; every reason given must be the expected one.
fn blocked_by(why: &str, change: impl FnOnce(&mut Vec<RunRecord>)) {
    let mut records = records();
    change(&mut records);
    let verdict = judge(&records);
    assert!(verdict.conditions.iter().all(|c| c.passed), "{why}");
    assert!(!verdict.blocked.is_empty(), "nothing blocked: {why}");
    for reason in &verdict.blocked {
        assert!(reason.contains(why), "{why}: {:?}", verdict.blocked);
    }
    assert!(!verdict.passed(), "{why}");
}

fn without(records: &mut Vec<RunRecord>, dataset: &str) {
    let before = records.len();
    records.retain(|r| r.dataset.name != dataset);
    assert_eq!(records.len(), before - 1);
}

#[test]
fn each_reason_blocks_the_gate_by_itself() {
    // What a record says against itself (contracts A8).
    blocked_by("no commit holds", |r| r[0].dirty = true);
    blocked_by("a rehearsal", |r| {
        r[0].settings.insert(REHEARSAL.into(), "true".into());
    });
    blocked_by("fewer than 3 full runs", |r| {
        metric(&mut r[0], "decode", OURS).runs.pop();
    });
    blocked_by("a virtual machine", |r| {
        r.iter_mut()
            .for_each(|r| r.machine.virtualised = "kvm".into());
    });
    blocked_by("missing machine facts", |r| {
        r.iter_mut().for_each(|r| r.machine.fio = None);
    });
    // Records that do not belong together.
    blocked_by("different commits", |r| r[1].commit = "def456".into());
    blocked_by("different machines", |r| r[1].machine.ram_bytes += 1);
    blocked_by("different seeds", |r| r[1].seed = 2);
    blocked_by("of the run `gate1-questions`", |r| {
        r[0].run = "gate1-questions".into();
    });
    blocked_by("more than one record", |r| r.push(r[5].clone()));
    // A dataset that is missing.
    for name in ["chat", "toolcalls", "orders", "events", "embeddings"] {
        let why = format!("the generated dataset {name} is missing");
        blocked_by(&why, |r| without(r, name));
    }
    blocked_by("there is no real text dataset", |r| without(r, "oasst1"));
    blocked_by("there is no real table dataset", |r| {
        without(r, "nyc-yellow-taxi");
    });
    // What a record does not say.
    blocked_by("which processor features", |r| {
        r[0].settings.remove(TARGET_FEATURES);
    });
    blocked_by("which processor features", |r| {
        r[4].settings.insert(TARGET_FEATURES.into(), String::new());
    });
    blocked_by("what kind of data", |r| {
        r[0].settings.remove(KIND);
    });
    blocked_by("whether its data is real", |r| {
        r.push(record("another", "table", true));
        r.last_mut().unwrap().settings.remove(REAL);
    });
}

#[test]
fn no_record_at_all_is_not_a_pass() {
    let verdict = judge(&[]);
    assert!(!verdict.passed());
    assert!(verdict.conditions.is_empty());
    // Five generated datasets and two real ones.
    assert_eq!(verdict.blocked.len(), 7, "{:?}", verdict.blocked);
}

/// Takes one metric, by name and system, out of use.
type Spoil = fn(&mut RunRecord, &str, &str);

#[test]
fn a_number_that_is_not_there_fails_its_rule() {
    let needed = [
        ("cold_bytes_with_index", OURS, PARQUET_SIZE),
        ("rival_bytes", "parquet", PARQUET_SIZE),
        ("cold_bytes_with_index_and_filter", OURS, ROCKSDB_SIZE),
        ("rival_bytes", "rocksdb", ROCKSDB_SIZE),
        ("decode", OURS, DECODE),
        ("decode", "parquet", DECODE),
        ("point_read", OURS, POINT_READ),
    ];
    // Gone, in another unit, or a number that no measurement gives.
    let spoil: [Spoil; 5] = [
        |r, name, system| r.metrics.retain(|m| m.name != name || m.system != system),
        |r, name, system| metric(r, name, system).unit = "seconds".into(),
        |r, name, system| metric(r, name, system).runs = vec![0.0; 3],
        |r, name, system| metric(r, name, system).runs = vec![f64::NAN; 3],
        |r, name, system| {
            let twice = metric(r, name, system).clone();
            r.metrics.push(twice);
        },
    ];
    for (name, system, rule) in needed {
        for (way, spoil) in spoil.iter().enumerate() {
            let mut records = records();
            spoil(of(&mut records, "chat"), name, system);
            let verdict = judge(&records);
            let chat = conditions(&verdict, "chat");
            let what = format!("{name} of {system}, way {way}");
            assert_eq!(chat[rule].measured, None, "{what}");
            assert!(!chat[rule].passed && !verdict.passed(), "{what}");
            let failed = verdict.conditions.iter().filter(|c| !c.passed);
            assert_eq!(failed.count(), 1, "{what}");
        }
    }
}

#[test]
fn a_build_without_avx2_is_refused_on_a_processor_that_has_it() {
    let refused = decode::check_instructions(true, false).unwrap_err();
    let want = "set RUSTFLAGS=\"-C target-cpu=native\"";
    assert_eq!(refused, Error::InvalidArgument(want.to_owned()));
    for (processor, build) in [(true, true), (false, false), (false, true)] {
        assert_eq!(decode::check_instructions(processor, build), Ok(()));
    }
    let features = decode::target_features();
    assert!(features.starts_with(std::env::consts::ARCH), "{features}");
}

#[test]
fn a_build_with_gather_is_refused_where_the_microcode_makes_it_slow() {
    let native = "-C target-cpu=native";
    let without = "-C target-cpu=native -C target-feature=+prefer-no-gather";
    let refused = decode::check_gather("Mitigation: Microcode\n", native).unwrap_err();
    let want = format!("set RUSTFLAGS=\"{without}\"");
    assert_eq!(refused, Error::InvalidArgument(want));
    // Fast gather, a processor without the flaw, and a system that is not Linux.
    for (linux_says, flags) in [
        ("Mitigation: Microcode\n", without),
        ("Vulnerable: No microcode\n", native),
        ("Not affected\n", native),
        ("", native),
    ] {
        assert_eq!(decode::check_gather(linux_says, flags), Ok(()));
    }
}

#[test]
fn a_rival_may_cache_a_quarter_of_the_memory_and_at_least_1_gib() {
    let meminfo = |kib: u64| format!("MemTotal:       {kib} kB\nMemFree:  1 kB\n");
    assert_eq!(size::cache_bytes_of(&meminfo(64 << 20)), 16 << 30);
    assert_eq!(size::cache_bytes_of(&meminfo(4 << 20)), 1 << 30);
    assert_eq!(size::cache_bytes_of(&meminfo(1 << 20)), 1 << 30);
    assert_eq!(size::cache_bytes_of(""), 1 << 30);
}

/// The rows of the dataset the measurements are run on.
const ROWS: u64 = 3_000;
/// The profiles of the fake rival: the default first, and it is the larger.
const FAKE_PROFILES: [&str; 2] = ["large", "small"];

/// A small table of fixed rows, keyed by their number, with a text of 20 KB, and so a long value,
/// in every 500th row.
struct Small {
    name: &'static str,
    kind: Kind,
}

const SMALL: Small = Small {
    name: "small",
    kind: Kind::Table,
};

const TYPES: [ColumnType; 9] = [
    ColumnType::I64,
    ColumnType::I64,
    ColumnType::Text,
    ColumnType::Bool,
    ColumnType::F64,
    ColumnType::Decimal {
        precision: 18,
        scale: 4,
    },
    ColumnType::TimestampTz,
    ColumnType::Uuid,
    ColumnType::Bytes,
];

/// The number of a row, mixed (SplitMix64) so that nothing compresses it: the table must fill more
/// than one block, cold too.
fn mixed(row: u64) -> u64 {
    let mut z = row.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn values(row: u64) -> Vec<Value> {
    let number = row as i64;
    let word = match row % 500 {
        100 => "a long document ".repeat(1_280),
        _ => format!("word-{} of row {row}", row % 50),
    };
    let mut uuid = [0; 16];
    uuid[..8].copy_from_slice(&mixed(row).to_le_bytes());
    uuid[8..].copy_from_slice(&mixed(!row).to_le_bytes());
    vec![
        Value::I64(number),
        Value::I64(number * 7 % 1_000),
        Value::Text(word.into()),
        Value::Bool(row.is_multiple_of(3)),
        Value::F64(number as f64 / 8.0),
        Value::Decimal(i128::from(number) * 125),
        Value::TimestampTz(820_000_000_000_000 + number * 1_000),
        Value::Uuid(uuid),
        Value::Bytes(mixed(row).to_le_bytes()[..(row % 9) as usize].into()),
    ]
}

impl Dataset for Small {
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
        let columns = TYPES.into_iter().zip(1..).map(|(ty, id)| ColumnDef {
            id: ColumnId(id),
            ty,
            nullable: id > 1,
            missing: None,
        });
        Arc::new(TableSchema {
            table: TableId(1_000),
            version: 1,
            columns: columns.collect(),
            key: vec![ColumnId(1)],
            key_desc: Vec::new(),
            domain_column: None,
            block_bytes: base::DEFAULT_BLOCK_BYTES,
        })
    }

    fn clock(&self, _scale: Scale) -> Option<WriteClock> {
        None
    }

    fn rows(&self, _seed: u64, _scale: Scale) -> Result<RowIter<'_>> {
        let firsts = (0..ROWS).step_by(BATCH_ROWS);
        Ok(Box::new(firsts.map(|first| {
            let mut columns: Vec<_> = TYPES.into_iter().map(ColumnVector::new).collect();
            let end = ROWS.min(first + BATCH_ROWS as u64);
            for row in first..end {
                for (column, value) in columns.iter_mut().zip(values(row)) {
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

/// A repository for one run of the gate's loop, on a real disk: RocksDB reads past the cache of
/// the system, which `tmpfs` does not allow.
struct Lab {
    dir: PathBuf,
}

impl Lab {
    fn new(name: &str) -> Lab {
        let id = std::process::id();
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("gate1-{id}-{name}"));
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

    fn args(&self) -> RunArgs {
        RunArgs {
            seed: 1,
            runs: 3,
            work_dir: self.dir.join("work"),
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

fn entry(dataset: Small) -> Entry {
    Entry {
        dataset: Box::new(dataset),
        scale: Scale(1),
        source: "made by the test".to_owned(),
        sha256: None,
    }
}

/// What a fake rival does wrong.
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    Nothing,
    /// A full scan returns one value that is one more than what was loaded.
    ChangedValue,
    /// A full scan returns one row fewer.
    LostRow,
    /// Loading says that it took one row fewer.
    ShortLoad,
}

/// A rival that keeps what it loads in memory.
struct FakeRival {
    profile: String,
    fault: Fault,
    batches: Vec<Batch>,
}

impl Rival for FakeRival {
    fn name(&self) -> &'static str {
        "fake"
    }

    fn version(&self) -> Result<String> {
        Ok("1".to_owned())
    }

    fn settings(&self) -> Result<BTreeMap<String, String>> {
        Ok(BTreeMap::from([(
            "profile".to_owned(),
            self.profile.clone(),
        )]))
    }

    fn load(
        &mut self,
        _schema: &TableSchema,
        rows: &mut dyn Iterator<Item = Result<Batch>>,
    ) -> Result<u64> {
        self.batches = rows.collect::<Result<_>>()?;
        let loaded: u64 = self.batches.iter().map(|b| b.rows as u64).sum();
        Ok(loaded - u64::from(self.fault == Fault::ShortLoad))
    }

    fn settle(&mut self) -> Result<()> {
        Ok(())
    }

    fn size_on_disk(&self) -> Result<u64> {
        Ok(if self.profile == "small" { 100 } else { 200 })
    }

    fn reader(&self) -> Result<Box<dyn RivalReader>> {
        Ok(Box::new(FakeReader {
            batches: self.batches.clone(),
            fault: self.fault,
        }))
    }
}

struct FakeReader {
    batches: Vec<Batch>,
    fault: Fault,
}

impl RivalReader for FakeReader {
    fn point_read(&mut self, _: &[Value], _: &[ColumnId]) -> Result<Option<Vec<Value>>> {
        Err(Error::NotSupported("a fake"))
    }

    fn scan(
        &mut self,
        _columns: &[ColumnId],
        each: &mut dyn FnMut(&Batch) -> Result<()>,
    ) -> Result<u64> {
        let mut rows = 0;
        for (at, batch) in self.batches.iter().enumerate() {
            let mut batch = batch.clone();
            if at == 1 && self.fault == Fault::ChangedValue {
                let ColumnData::I64(numbers) = &mut batch.columns[1].data else {
                    panic!("the second column holds numbers");
                };
                numbers[7] += 1;
            }
            if at == 1 && self.fault == Fault::LostRow {
                batch.selection = Some((1..batch.rows as u16).collect());
            }
            rows += batch.selection.as_ref().map_or(batch.rows, Vec::len) as u64;
            each(&batch)?;
        }
        Ok(rows)
    }
}

/// Runs the gate's loop on `datasets`, sizing them in the fake rival alone. Every load is written
/// down as `profile run`.
fn run_fake(
    lab: &Lab,
    datasets: &[Entry],
    fault: Fault,
    loads: &Mutex<Vec<String>>,
) -> Result<Vec<RunRecord>> {
    let size = |run: &DatasetRun<'_>, gathered: &mut Gathered| {
        let profiles = |_: &str| -> Result<&'static [&'static str]> { Ok(&FAKE_PROFILES) };
        let open = |_: &str, opts: &RivalOpts| -> Result<Box<dyn Rival>> {
            let load = format!("{} {} {}", run.dataset.name(), opts.profile, run.run);
            loads.lock().unwrap().push(load);
            Ok(Box::new(FakeRival {
                profile: opts.profile.clone(),
                fault,
                batches: Vec::new(),
            }))
        };
        let rivals = size::Rivals {
            names: &["fake"],
            profiles: &profiles,
            open: &open,
        };
        size::measure_with(run, gathered, &rivals)
    };
    let nothing = |_: &DatasetRun<'_>, _: &mut Gathered| Ok(());
    let plan = Plan {
        datasets,
        size: &size,
        decode: &nothing,
        point_read: &nothing,
        judge: verdict::judge,
        keep_work: false,
    };
    let files = run_with(&lab.args(), &plan)?;
    files.iter().map(|file| RunRecord::read(file)).collect()
}

/// The numbers of a metric, one for each run.
fn runs_of(record: &RunRecord, name: &str, system: &str) -> Vec<f64> {
    let mut all = record.metrics.iter();
    let found = all.find(|m| m.name == name && m.system == system);
    let found = found.unwrap_or_else(|| panic!("no {name} of {system}: {record:?}"));
    found.runs.clone()
}

#[test]
fn a_rival_that_returns_one_changed_value_stops_the_run() {
    let cases = [
        (
            Fault::ChangedValue,
            "3000 rows counted 3000, handed over 3000 and held other values",
        ),
        (
            Fault::LostRow,
            "3000 rows counted 2999, handed over 2999 and held other values",
        ),
        (Fault::ShortLoad, "loading took 2999 of 3000 rows"),
    ];
    for (at, (fault, said)) in cases.into_iter().enumerate() {
        let lab = Lab::new(&format!("fault{at}"));
        let loads = Mutex::new(Vec::new());
        let found = run_fake(&lab, &[entry(SMALL)], fault, &loads);
        let Err(Error::InvalidArgument(why)) = found else {
            panic!("{found:?}");
        };
        assert!(why.contains("small: fake large: "), "{why}");
        assert!(why.contains(said), "{why}");
        assert_eq!(lab.results(), 0, "a finding writes no record");
        // It is a finding (contracts A8): no start on this commit gets past it.
        assert!(run_fake(&lab, &[entry(SMALL)], Fault::Nothing, &loads).is_err());
        assert_eq!(loads.into_inner().unwrap(), ["small large 1"]);
    }
}

#[test]
fn the_report_lists_a_rival_that_is_smaller_than_ours() {
    let lab = Lab::new("smaller");
    let loads = Mutex::new(Vec::new());
    let records = run_fake(&lab, &[entry(SMALL)], Fault::Nothing, &loads).unwrap();
    let report = markdown(&records, OURS).unwrap();
    let lose = report.split_once("\n## Where we lose\n").unwrap().1;
    let lose = lose.split("\n## ").next().unwrap();
    // The fake holds 3,000 rows in 100 bytes, which no table of ours does.
    for size in [
        "cold_bytes_with_index",
        "cold_bytes_with_index_and_filter",
        "hot_bytes",
    ] {
        let ours = runs_of(&records[0], size, OURS)[0];
        let line = format!(
            "- {size}: fake is better: median of the runs 100 against our {ours:.0} (bytes)."
        );
        assert!(lose.lines().any(|l| l == line), "{line}\n{lose}");
    }
    assert!(!lose.contains("Could not be compared"), "{lose}");
}

#[test]
fn run_1_keeps_the_smallest_profile_and_the_later_runs_load_only_that_one() {
    let lab = Lab::new("profiles");
    let loads = Mutex::new(Vec::new());
    let datasets = [
        entry(SMALL),
        entry(Small {
            name: "small-vectors",
            kind: Kind::Vectors,
        }),
    ];
    let records = run_fake(&lab, &datasets, Fault::Nothing, &loads).unwrap();
    let loads = loads.into_inner().unwrap();
    let of_small: Vec<&String> = loads.iter().filter(|l| l.starts_with("small ")).collect();
    let want = [
        "small large 1",
        "small small 1",
        "small small 2",
        "small small 3",
    ];
    assert_eq!(of_small, want);

    let small = &records[0];
    assert_eq!(small.settings["profile/fake"], "small");
    assert_eq!(small.settings["rival_bytes/fake/large"], "200");
    assert!(!small.settings.contains_key("rival_bytes/fake/small"));
    assert_eq!(runs_of(small, "rival_bytes", "fake"), [100.0; 3]);
    let systems: Vec<&str> = small.systems.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(systems, ["ours", "fake"]);
    assert_eq!(small.systems[1].settings["profile"], "small");
    assert_eq!(small.settings[KIND], "table");
    assert_eq!(small.settings[REAL], "false");
    assert!(small.settings[TARGET_FEATURES].starts_with(std::env::consts::ARCH));

    let vectors = &records[1];
    assert_eq!(vectors.settings[KIND], "vectors");
    let note = vectors.notes.join("\n");
    assert!(
        note.contains("no rule of gate 1 applies to vectors"),
        "{note}"
    );
    assert!(!small.notes.join("\n").contains("vectors"));
    let judged = verdict::judge(&records).unwrap();
    assert!(conditions(&judged, "small-vectors").is_empty());
    assert_eq!(conditions(&judged, "small").len(), 4);
}

/// Our size is the blocks, the long value blocks and the dictionaries, and beside the cold size
/// stand the index and then the filter.
#[test]
fn our_sizes_are_those_of_a_verified_table_with_index_and_filter_beside_them() {
    let lab = Lab::new("sizes");
    let records = run_fake(&lab, &[entry(SMALL)], Fault::Nothing, &Mutex::default()).unwrap();
    let ours = |name: &str| {
        let runs = runs_of(&records[0], name, OURS);
        assert_eq!(runs, [runs[0]; 3], "{name}");
        runs[0] as u64
    };
    let table = |temperature| -> Sizes {
        let spec = BlockSpec {
            temperature,
            ..BlockSpec::default()
        };
        assert_eq!(spec.target_bytes, 65_536);
        assert_eq!(spec.long_value_limit, 8_192);
        let mut table = OurTable::build(&SMALL, 1, Scale(1), spec).unwrap();
        table.verify().unwrap();
        table.sizes().unwrap()
    };
    let (cold, hot) = (table(Temperature::Cold), table(Temperature::Hot));
    assert!(cold.long_bytes > 0 && cold.blocks > 1, "{cold:?}");
    let total = |s: Sizes| s.block_bytes + s.long_bytes + s.dictionary_bytes;
    assert_eq!(ours("cold_bytes"), total(cold));
    assert_eq!(ours("hot_bytes"), total(hot));
    assert_eq!(
        ours("cold_bytes_with_index"),
        total(cold) + 24 * cold.blocks
    );
    // 10 bits for each of 3,000 keys.
    let filter = 3_750;
    let with_filter = ours("cold_bytes_with_index") + filter;
    assert_eq!(ours("cold_bytes_with_index_and_filter"), with_filter);
    assert_eq!(ours("internal_bytes"), cold.internal_bytes);
    assert_eq!(ours("hot_internal_bytes"), hot.internal_bytes);
}

/// Every named number of the three measurements, from every rival but PostgreSQL, which needs a
/// server. No speed and no size is compared with anything.
#[cfg(feature = "rivals")]
#[test]
fn a_dataset_goes_through_size_decode_and_point_read() {
    use bench::gate1::pointread;
    use bench::rivals;
    use std::time::Duration;

    let lab = Lab::new("rivals");
    let names: Vec<&str> = rivals::ALL
        .iter()
        .copied()
        .filter(|&name| name != "postgres")
        .collect();
    assert_eq!(names, ["rocksdb", "sqlite", "duckdb", "parquet"]);
    let size = |run: &DatasetRun<'_>, gathered: &mut Gathered| {
        let every = size::Rivals {
            names: &names,
            profiles: &rivals::profiles,
            open: &rivals::open,
        };
        size::measure_with(run, gathered, &every)
    };
    let short = decode::Timing {
        warm_up: Duration::from_millis(1),
        min_time: Duration::from_millis(5),
    };
    let decode =
        |run: &DatasetRun<'_>, gathered: &mut Gathered| decode::measure_with(run, gathered, &short);
    let point_read = |run: &DatasetRun<'_>, gathered: &mut Gathered| {
        pointread::measure_with(run, gathered, 2_000)
    };
    let datasets = [entry(SMALL)];
    let plan = Plan {
        datasets: &datasets,
        size: &size,
        decode: &decode,
        point_read: &point_read,
        judge: verdict::judge,
        keep_work: false,
    };
    let files = run_with(&lab.args(), &plan).unwrap();
    let record = RunRecord::read(&files[0]).unwrap();

    let mut wanted = vec![
        ("cold_bytes", OURS),
        ("hot_bytes", OURS),
        ("cold_bytes_with_index", OURS),
        ("cold_bytes_with_index_and_filter", OURS),
        ("internal_bytes", OURS),
        ("hot_internal_bytes", OURS),
        ("decode", OURS),
        ("decode", "parquet"),
        ("point_read", OURS),
        ("point_read_opened", OURS),
        ("point_read_with_long", OURS),
    ];
    wanted.extend(names.iter().map(|&name| ("rival_bytes", name)));
    for &(name, system) in &wanted {
        let runs = runs_of(&record, name, system);
        assert_eq!(runs.len(), 3, "{name} of {system}");
        assert!(runs.iter().all(|&run| run > 0.0), "{name} of {system}");
    }
    assert_eq!(record.metrics.len(), wanted.len());

    for &name in &names {
        let profiles = rivals::profiles(name).unwrap();
        let chosen = &record.settings[&format!("profile/{name}")];
        for &profile in profiles {
            let key = format!("rival_bytes/{name}/{profile}");
            assert_eq!(
                record.settings.contains_key(&key),
                profile != chosen,
                "{key}"
            );
        }
    }
    assert_eq!(record.systems.len(), 1 + names.len());
    for run in 1..=3 {
        let first = if run == 2 { "parquet" } else { OURS };
        assert_eq!(record.settings[&format!("decode/run{run}/first")], first);
        for &profile in rivals::profiles("parquet").unwrap() {
            let key = format!("decode/run{run}/parquet/{profile}");
            let speed = &record.settings[&key];
            assert!(speed.contains("bytes a second in batches of"), "{speed}");
            assert!(!speed.ends_with("unknown"), "{speed}");
        }
    }
    assert!(record.settings["decode_text"].contains("UTF-8"));
    let notes = record.notes.join("\n");
    assert!(notes.contains("smaller than 256 MB"), "{notes}");

    // Every rule has its number.
    let judged = verdict::judge(&[record]).unwrap();
    let small = conditions(&judged, "small");
    assert_eq!(small.len(), 4);
    assert!(small.iter().all(|c| c.measured.is_some()), "{small:?}");
}

/// `bench judge gate1` on files: what the verdict says is what the command says.
#[test]
fn the_judge_command_passes_and_fails_the_records_it_reads() {
    let lab = Lab::new("command");
    let judge = |name: &str, records: &[RunRecord]| {
        let dir = lab.dir.join(name);
        let files: Vec<PathBuf> = records.iter().map(|r| r.write(&dir).unwrap()).collect();
        let mut command = Command::new(env!("CARGO_BIN_EXE_bench"));
        let done = command
            .args(["judge", "gate1"])
            .args(files)
            .output()
            .unwrap();
        (
            done.status.success(),
            String::from_utf8(done.stdout).unwrap(),
        )
    };
    let (passed, text) = judge("pass", &records());
    assert!(passed && text.starts_with("gate 1: PASS\n"), "{text}");

    let mut failing = records();
    metric(of(&mut failing, "chat"), "point_read", OURS).runs = vec![20_000.0; 3];
    let (passed, text) = judge("fail", &failing);
    assert!(
        !passed && text.starts_with("gate 1: NOT A PASS\n"),
        "{text}"
    );
    assert_eq!(text.matches("FAIL").count(), 1, "{text}");
    assert!(text.contains("20000 against 20000 nanos"), "{text}");
}
