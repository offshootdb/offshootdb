//! The four rules of spec section 9 and their limits (M04-S4).
//!
//! The limits are the constants below. [`judge`] takes the records of a run and nothing else, so
//! no argument, setting of a run or environment variable reaches a limit. What it reads of a
//! record's settings are facts of the run: what its dataset holds and how the program was built.
//!
//! Every dataset that does not hold vectors must pass all four rules, each on the median of its
//! runs. A number that is not there fails its rule. A gate that cannot be judged, because a record
//! does not count or a dataset is missing, is not passed, whatever its numbers say.

use crate::compare::median;
use crate::record::{Metric, RunRecord};
use crate::report::OURS;
use crate::runs::{Condition, Verdict};
use base::Result;
use std::collections::BTreeSet;

/// The key of a record's settings that says what its dataset holds: `text`, `table` or `vectors`.
pub const KIND: &str = "dataset_kind";
/// The key that says whether the dataset is data from the world: `true` or `false`.
pub const REAL: &str = "dataset_real";
/// The key that says which processor features the program was built for.
pub const TARGET_FEATURES: &str = "target_features";

/// Spec section 9: "no more than 15% larger than Parquet with zstd level 3".
const PARQUET_SIZE_WORDS: &str = "no more than 15% larger than Parquet with zstd level 3";
/// At most this many times the smallest Parquet.
const PARQUET_SIZE_LIMIT: f64 = 1.15;

/// Spec section 9: "smaller than RocksDB with zstd".
const ROCKSDB_SIZE_WORDS: &str = "smaller than RocksDB with zstd";
/// Below this many times the smallest RocksDB. Equal is not smaller.
const ROCKSDB_SIZE_LIMIT: f64 = 1.0;

/// Spec section 9: "decodes at least 3x faster than Parquet with zstd".
const DECODE_WORDS: &str = "decodes at least 3x faster than Parquet with zstd";
/// At least this many times the speed of the fastest Parquet.
const DECODE_LIMIT: f64 = 3.0;

/// Spec section 9: "One row can be read from an in-memory hot block in under 20 microseconds".
const POINT_READ_WORDS: &str =
    "One row can be read from an in-memory hot block in under 20 microseconds";
/// Below this many nanoseconds at p99. The spec names no percentile, and p99 is the strict
/// reading.
const POINT_READ_LIMIT: f64 = 20_000.0;

/// The generated datasets that the gate cannot do without, and what each holds.
const GENERATED: [(&str, &str); 5] = [
    ("chat", "text"),
    ("toolcalls", "text"),
    ("orders", "table"),
    ("events", "table"),
    ("embeddings", "vectors"),
];
const KINDS: [&str; 3] = ["text", "table", "vectors"];

/// What gate 1 says about the records of a run.
pub fn judge(records: &[RunRecord]) -> Result<Verdict> {
    let judged = records.iter().filter(|r| kind(r) != Some("vectors"));
    Ok(Verdict {
        gate: "gate 1".to_owned(),
        conditions: judged.flat_map(rules).collect(),
        blocked: blocked(records),
    })
}

fn setting<'a>(record: &'a RunRecord, key: &str) -> Option<&'a str> {
    record.settings.get(key).map(String::as_str)
}

fn is_generated(record: &RunRecord) -> bool {
    setting(record, REAL) == Some("false")
}

/// What the dataset of a record holds. For a generated one this file says it, so that no record
/// can exempt `chat` from the rules by calling it vectors.
fn kind(record: &RunRecord) -> Option<&str> {
    let generated = GENERATED
        .iter()
        .find(|(name, _)| *name == record.dataset.name && is_generated(record));
    match generated {
        Some(&(_, kind)) => Some(kind),
        None => setting(record, KIND).filter(|kind| KINDS.contains(kind)),
    }
}

/// Why the gate cannot be judged; empty when nothing stands in the way.
fn blocked(records: &[RunRecord]) -> Vec<String> {
    let mut blocked = Vec::new();
    let mut names = BTreeSet::new();
    for record in records {
        let name = &record.dataset.name;
        let mut problem = |why: String| blocked.push(format!("{name}: {why}"));
        record.gate_problems().into_iter().for_each(&mut problem);
        if record.run != super::RUN {
            problem(format!("a record of the run `{}`", record.run));
        }
        if !names.insert(name) {
            problem("there is more than one record of this dataset".to_owned());
        }
        if setting(record, KIND).is_none() || setting(record, KIND) != kind(record) {
            problem("it does not say rightly what kind of data it holds".to_owned());
        }
        if !matches!(setting(record, REAL), Some("true" | "false")) {
            problem("it does not say whether its data is real".to_owned());
        }
        if setting(record, TARGET_FEATURES).is_none_or(str::is_empty) {
            problem("it does not say which processor features it was built for".to_owned());
        }
    }
    if let Some(first) = records.first() {
        if records.iter().any(|r| r.commit != first.commit) {
            blocked.push("the records come from different commits".to_owned());
        }
        if records.iter().any(|r| r.machine != first.machine) {
            blocked.push("the records come from different machines".to_owned());
        }
        if records.iter().any(|r| r.seed != first.seed) {
            blocked.push("the records come from different seeds".to_owned());
        }
    }
    for (name, _) in GENERATED {
        let mut found = records.iter().filter(|r| is_generated(r));
        if !found.any(|r| r.dataset.name == name) {
            blocked.push(format!("the generated dataset {name} is missing"));
        }
    }
    for wanted in ["text", "table"] {
        let mut real = records.iter().filter(|r| setting(r, REAL) == Some("true"));
        if !real.any(|r| kind(r) == Some(wanted)) {
            blocked.push(format!("there is no real {wanted} dataset"));
        }
    }
    blocked
}

/// The one metric of this name and system, in this unit.
fn metric<'a>(record: &'a RunRecord, name: &str, system: &str, unit: &str) -> Option<&'a Metric> {
    let mut same = record
        .metrics
        .iter()
        .filter(|m| m.name == name && m.system == system);
    match (same.next(), same.next()) {
        (Some(metric), None) if metric.unit == unit => Some(metric),
        _ => None,
    }
}

/// The median over the runs; `None` when the metric is not there, or holds what no measurement
/// gives.
fn middle(record: &RunRecord, name: &str, system: &str, unit: &str) -> Option<f64> {
    let mut runs = metric(record, name, system, unit)?.runs.clone();
    if !runs.iter().all(|run| run.is_finite() && *run > 0.0) {
        return None;
    }
    median(&mut runs)
}

/// Ours as a multiple of the rival's.
fn times(ours: Option<f64>, rival: Option<f64>) -> Option<f64> {
    Some(ours? / rival?)
}

/// One rule on one dataset.
struct Rule {
    words: String,
    measured: Option<f64>,
    limit: f64,
    unit: &'static str,
    /// Whether what was measured is within the limit.
    within: fn(f64, f64) -> bool,
}

/// The four rules on one dataset.
fn rules(record: &RunRecord) -> [Condition; 4] {
    let size = |name: &str| middle(record, name, OURS, "bytes");
    let rival = |system: &str| middle(record, "rival_bytes", system, "bytes");
    let speed = |system: &str| middle(record, "decode", system, "bytes_per_second");
    let typical = metric(record, "point_read", OURS, "nanos").and_then(|m| m.p50);
    let typical = typical.map_or_else(|| "not measured".to_owned(), |ns| format!("{ns} ns"));
    let rules = [
        Rule {
            words: format!("cold format: {PARQUET_SIZE_WORDS}"),
            measured: times(size("cold_bytes_with_index"), rival("parquet")),
            limit: PARQUET_SIZE_LIMIT,
            unit: "times the smallest Parquet",
            within: |measured, limit| measured <= limit,
        },
        Rule {
            words: format!("cold format: {ROCKSDB_SIZE_WORDS}"),
            measured: times(size("cold_bytes_with_index_and_filter"), rival("rocksdb")),
            limit: ROCKSDB_SIZE_LIMIT,
            unit: "times the smallest RocksDB",
            within: |measured, limit| measured < limit,
        },
        Rule {
            words: format!("hot format: {DECODE_WORDS}"),
            measured: times(speed(OURS), speed("parquet")),
            limit: DECODE_LIMIT,
            unit: "times the fastest Parquet",
            within: |measured, limit| measured >= limit,
        },
        Rule {
            words: format!("{POINT_READ_WORDS} (at p99; p50 {typical})"),
            measured: middle(record, "point_read", OURS, "nanos"),
            limit: POINT_READ_LIMIT,
            unit: "nanos",
            within: |measured, limit| measured < limit,
        },
    ];
    rules.map(|rule| Condition {
        dataset: record.dataset.name.clone(),
        passed: rule.measured.is_some_and(|m| (rule.within)(m, rule.limit)),
        rule: rule.words,
        measured: rule.measured,
        limit: rule.limit,
        unit: rule.unit.to_owned(),
    })
}
