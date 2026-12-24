//! Properties of the Tool calls dataset.

use base::keyenc::encode_key;
use base::{BATCH_ROWS, Batch, Value};
use datagen::fingerprint::Fingerprint;
use datagen::toolcalls::ToolCalls;
use datagen::{Dataset, Scale, raw_bytes};
use std::collections::BTreeMap;
use testkit::for_each_seed;

/// Seeds of the tests at `Scale(1)`, and of those at `Scale(8)`, which take longer each and run
/// no more however many are asked for.
const SEEDS: u64 = 25;
const LARGE_SEEDS: u64 = 3;

const MIB: u64 = 1 << 20;
/// 2026-01-01T00:00:00Z and 180 days, in microseconds since 2000-01-01.
const FIRST_START: i64 = 820_540_800_000_000;
const SPAN: i64 = 180 * 86_400_000_000;

/// Runs `check` on the first [`LARGE_SEEDS`] of the seeds the run was asked for: each makes 8 MiB,
/// which in a debug build is too much for all 25 seeds of `cargo xtask check`.
fn for_large_seeds(check: impl Fn(u64)) {
    let first = testkit::seeds(LARGE_SEEDS)[0];
    for_each_seed(LARGE_SEEDS, |seed| {
        if seed - first < LARGE_SEEDS {
            check(seed);
        }
    });
}

fn batches(seed: u64, scale: u64) -> Vec<Batch> {
    let rows = ToolCalls.rows(seed, Scale(scale)).unwrap();
    rows.map(Result::unwrap).collect()
}

fn fingerprint(batches: &[Batch]) -> u64 {
    let mut fingerprint = Fingerprint::new();
    for batch in batches {
        fingerprint.add_batch(batch).unwrap();
    }
    fingerprint.finish()
}

struct Call {
    tenant: i64,
    run: [u8; 16],
    step: i32,
    tool: String,
    status: String,
    started: i64,
    duration_ms: i32,
    arguments: String,
    result: String,
    error: Option<String>,
}

fn calls(seed: u64, scale: u64) -> Vec<Call> {
    let mut calls = Vec::new();
    for batch in batches(seed, scale) {
        for row in 0..batch.rows {
            let value = |column: usize| batch.columns[column].get(row).unwrap();
            let values = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9].map(value);
            let [
                Value::I64(tenant),
                Value::Uuid(run),
                Value::I32(step),
                Value::Text(tool),
                Value::Text(status),
                Value::TimestampTz(started),
                Value::I32(duration_ms),
                Value::Json(arguments),
                Value::Json(result),
                error,
            ] = values
            else {
                panic!("a row of other types: {values:?}");
            };
            calls.push(Call {
                tenant,
                run,
                step,
                tool: tool.into(),
                status: status.into(),
                started,
                duration_ms,
                arguments: arguments.into(),
                result: result.into(),
                error: match error {
                    Value::Null => None,
                    Value::Text(error) => Some(error.into()),
                    other => panic!("an error of another type: {other:?}"),
                },
            });
        }
    }
    calls
}

fn parse(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap_or_else(|error| panic!("{error} in {text}"))
}

/// How many arrays and objects lie in each other.
fn depth(value: &serde_json::Value) -> usize {
    match value {
        serde_json::Value::Array(entries) => 1 + entries.iter().map(depth).max().unwrap_or(0),
        serde_json::Value::Object(fields) => 1 + fields.values().map(depth).max().unwrap_or(0),
        _ => 0,
    }
}

/// The keys of the object that `text` holds, in the order they are written. No key is in another
/// place with the same spelling, as a quote inside a string is escaped.
fn top_keys(text: &str) -> Vec<String> {
    let serde_json::Value::Object(fields) = parse(text) else {
        panic!("not an object: {text}");
    };
    let mut keys: Vec<_> = fields
        .keys()
        .map(|key| (text.find(&format!("\"{key}\":")).unwrap(), key.clone()))
        .collect();
    keys.sort();
    keys.into_iter().map(|(_, key)| key).collect()
}

/// `part` of `whole` is from `least` to `most` in 1,000.
#[track_caller]
fn assert_share(what: &str, part: usize, whole: usize, least: usize, most: usize) {
    assert!(
        part * 1_000 >= whole * least && part * 1_000 <= whole * most,
        "{what}: {part} of {whole}, not from {least} to {most} in 1,000"
    );
}

/// CI runs this on three platforms: the rows are the same on each.
#[test]
fn the_rows_of_seeds_1_2_and_3_never_change() {
    let found = [1, 2, 3].map(|seed| format!("{:016x}", fingerprint(&batches(seed, 1))));
    // Recorded from this code. A change here changes every result measured on this dataset.
    let recorded = ["4a2ec9aeec64d7ec", "23bad60f293d1b6a", "06124f5c8abc598d"];
    assert_eq!(found, recorded);
}

#[test]
fn a_seed_gives_the_same_batches_again_and_another_seed_others() {
    for_each_seed(SEEDS, |seed| {
        let first = batches(seed, 1);
        assert!(first == batches(seed, 1), "two runs of one seed differ");
        assert_ne!(fingerprint(&first), fingerprint(&batches(seed + 1, 1)));
    });
}

#[test]
fn keys_rise_and_every_batch_but_the_last_is_full() {
    let schema = ToolCalls.schema();
    for_each_seed(SEEDS, |seed| {
        // Three MiB, as one holds less than a batch.
        let batches = batches(seed, 3);
        let (last, full) = batches.split_last().unwrap();
        assert!(!full.is_empty());
        assert!(full.iter().all(|batch| batch.rows == BATCH_ROWS));
        assert!((1..=BATCH_ROWS).contains(&last.rows));
        let (mut before, mut key) = (Vec::new(), Vec::new());
        for batch in &batches {
            assert_eq!(batch.selection, None);
            for (def, column) in schema.columns.iter().zip(&batch.columns) {
                assert_eq!(column.len(), batch.rows);
                assert!(def.nullable || column.validity.is_none());
            }
            for row in 0..batch.rows {
                let values: Vec<_> = (0..3)
                    .map(|column| batch.columns[column].get(row).unwrap())
                    .collect();
                key.clear();
                encode_key(&values, &[], &mut key).unwrap();
                assert!(before < key, "row {row} does not rise: {values:?}");
                std::mem::swap(&mut before, &mut key);
            }
        }
    });
}

#[test]
fn the_raw_size_is_within_20_percent_of_the_scale() {
    let check = |seed, scale| {
        let bytes: u64 = batches(seed, scale).iter().map(raw_bytes).sum();
        assert!(
            (scale * MIB * 4 / 5..=scale * MIB * 6 / 5).contains(&bytes),
            "{bytes} raw bytes at scale {scale}"
        );
    };
    for_each_seed(SEEDS, |seed| check(seed, 1));
    for_large_seeds(|seed| check(seed, 8));
}

#[test]
fn every_value_is_compact_json_and_only_a_failed_call_has_an_error() {
    for_large_seeds(|seed| {
        let calls = calls(seed, 8);
        let mut keys: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for call in &calls {
            for text in [&call.arguments, &call.result] {
                let value = parse(text);
                // Written again without spaces it is as long, so it has none.
                assert_eq!(value.to_string().len(), text.len(), "{text}");
                assert!(depth(&value) <= 4, "{text}");
            }
            let written = top_keys(&call.arguments);
            let first = keys.entry(&call.tool).or_insert_with(|| written.clone());
            assert_eq!(*first, written, "the keys of {}", call.tool);
            assert_eq!(call.error.is_none(), call.status == "ok", "{}", call.status);
        }
        assert_eq!(keys.len(), 30, "a tool was never called");
        assert!(calls.iter().any(|call| call.result.len() > 32 * 1024));
    });
}

#[test]
fn statuses_sizes_and_tools_come_as_often_as_written() {
    for_large_seeds(|seed| {
        let calls = calls(seed, 8);
        let of = |status: &str| calls.iter().filter(|c| c.status == status).count();
        let (ok, error, timeout) = (of("ok"), of("error"), of("timeout"));
        assert_eq!(ok + error + timeout, calls.len());
        assert_share("ok", ok, calls.len(), 900, 940);
        assert_share("error", error, calls.len(), 45, 75);
        assert_share("timeout", timeout, calls.len(), 10, 30);
        for call in &calls {
            match call.status.as_str() {
                "timeout" => assert!(call.duration_ms >= 30_000, "{}", call.duration_ms),
                _ => assert!((1..=45_000).contains(&call.duration_ms)),
            }
        }

        // Of each 100 calls exactly 90, 9 and 1.
        let sized = |from: usize, to: usize| {
            let results = calls.iter().map(|call| call.result.len());
            results.filter(|&len| from <= len && len < to).count()
        };
        let hundreds = calls.len() / 100;
        assert_eq!(calls.len() % 100, 0);
        assert_eq!(sized(0, 2 * 1024), 90 * hundreds);
        assert_eq!(sized(2 * 1024, 32 * 1024), 9 * hundreds);
        assert_eq!(sized(32 * 1024, 200 * 1024), hundreds);

        let mut tools = BTreeMap::new();
        for call in &calls {
            *tools.entry(call.tool.as_str()).or_insert(0) += 1;
        }
        // The first of 30 ranks has 1 in H(30), about 4.0, of the calls, the second half that.
        assert_share("search", tools["search"], calls.len(), 220, 280);
        assert_share("read_file", tools["read_file"], calls.len(), 105, 145);
        assert!(tools.values().all(|&count| count <= tools["search"]));
    });
}

#[test]
fn a_log_is_one_string_of_lines_with_a_time_a_level_a_path_and_a_message() {
    for_large_seeds(|seed| {
        let calls = calls(seed, 8);
        let logs = calls.iter().filter(|call| call.result.len() >= 32 * 1024);
        for call in logs {
            let serde_json::Value::String(log) = parse(&call.result) else {
                panic!("a long result that is not a string");
            };
            assert!(log.ends_with('\n'));
            for line in log.lines() {
                let mut parts = line.splitn(4, ' ');
                let time = parts.next().unwrap();
                assert!(time.len() == 24 && time.ends_with('Z'), "{line}");
                let level = parts.next().unwrap();
                assert!(
                    ["DEBUG", "INFO", "WARN", "ERROR"].contains(&level),
                    "{line}"
                );
                assert!(parts.next().unwrap().starts_with("/srv/"), "{line}");
                assert!(!parts.next().unwrap().is_empty(), "{line}");
            }
        }
    });
}

#[test]
fn runs_count_their_steps_from_0_and_go_forward_in_time() {
    for_large_seeds(|seed| {
        let calls = calls(seed, 8);
        let runs: Vec<_> = calls
            .chunk_by(|a, b| (a.tenant, a.run) == (b.tenant, b.run))
            .collect();
        for run in &runs {
            let first = &run[0];
            assert!((1..=50).contains(&first.tenant), "{}", first.tenant);
            assert!((1..=80).contains(&run.len()), "{} steps", run.len());
            assert!(
                (FIRST_START..FIRST_START + SPAN).contains(&first.started),
                "starts at {}",
                first.started
            );
            // 2000-01-01 is 946,684,800,000 ms after 1970.
            let ms = first.started / 1_000 + 946_684_800_000;
            assert_eq!(first.run[..6], ms.to_be_bytes()[2..]);
            assert_eq!((first.run[6] >> 4, first.run[8] >> 6), (7, 0b10));
            for (i, call) in run.iter().enumerate() {
                assert_eq!(call.step, i as i32, "a gap in a run");
            }
            for pair in run.windows(2) {
                let ended = pair[0].started + i64::from(pair[0].duration_ms) * 1_000;
                let think = pair[1].started - ended;
                assert!((100_000..=5_000_000).contains(&think), "{think} us between");
            }
        }
        let mut lengths: Vec<_> = runs.iter().map(|run| run.len()).collect();
        lengths.sort_unstable();
        let median = lengths[lengths.len() / 2];
        assert!((6..=10).contains(&median), "a median of {median} steps");
    });
}

#[test]
fn about_10_rows_are_written_in_a_tick_of_the_clock() {
    let schema = ToolCalls.schema();
    for scale in [1, 8] {
        let clock = ToolCalls.clock(Scale(scale)).unwrap();
        let column = schema.columns.iter().find(|c| c.id == clock.column);
        assert_eq!(column.unwrap().ty, base::ColumnType::TimestampTz);
        assert_eq!(clock.start_micros, FIRST_START);
        let rows: usize = batches(1, scale).iter().map(|batch| batch.rows).sum();
        let per_tick = rows as i64 / (SPAN / clock.tick_micros);
        assert!((9..=11).contains(&per_tick), "{per_tick} rows in a tick");
    }
}
