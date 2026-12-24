//! Gate 1's measurements and verdict: each rule at its limit, what blocks the gate and what is not
//! there, on records made by hand; and the measurements themselves.

// Tests are exempt from the ban of contracts A3.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use base::Error;
use bench::gate1::verdict::{KIND, REAL, TARGET_FEATURES};
use bench::gate1::{decode, size};
use bench::record::{DatasetInfo, Drive, Fio, Machine, Metric, REHEARSAL, RunRecord};
use bench::runs::{self, Condition, Verdict};
use std::collections::BTreeMap;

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
fn a_rival_may_cache_a_quarter_of_the_memory_and_at_least_1_gib() {
    let meminfo = |kib: u64| format!("MemTotal:       {kib} kB\nMemFree:  1 kB\n");
    assert_eq!(size::cache_bytes_of(&meminfo(64 << 20)), 16 << 30);
    assert_eq!(size::cache_bytes_of(&meminfo(4 << 20)), 1 << 30);
    assert_eq!(size::cache_bytes_of(&meminfo(1 << 20)), 1 << 30);
    assert_eq!(size::cache_bytes_of(""), 1 << 30);
}
