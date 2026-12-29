//! Results as a Markdown report that lists losses first.
//!
//! What a record holds is printed as plain text: nothing in a result file can end a line or a
//! table cell, or open a comment that hides the rest of the report.

use crate::compare::median;
use crate::measure::Load;
use crate::record::{Better, Machine, Metric, RunRecord};
use base::{Error, Result};

/// The system name of our own numbers in a record. The product's name never goes into a file
/// (contracts B1).
pub const OURS: &str = "ours";

/// The metric that holds what a rival takes on disk in gate 1. Ours has other names there, so it
/// is compared with [`OUR_BYTES`].
const RIVAL_BYTES: &str = "rival_bytes";
/// The sizes of a whole table of ours in gate 1: cold as its rule against Parquet takes it, cold
/// as its rule against RocksDB takes it, and hot. `cold_bytes` leaves out the index that every
/// rival holds, and is never larger than the first.
const OUR_BYTES: [&str; 3] = [
    "cold_bytes_with_index",
    "cold_bytes_with_index_and_filter",
    "hot_bytes",
];

/// The key of [`RunRecord::settings`] that holds the offered rate of a load which the system did
/// not keep up with.
pub fn saturated_key(metric: &str, system: &str) -> String {
    format!("saturated/{metric}/{system}")
}

/// The key of [`RunRecord::settings`] that holds how many latencies were too large for the
/// histogram.
pub fn clamped_key(metric: &str, system: &str) -> String {
    format!("clamped/{metric}/{system}")
}

/// Puts what a load measured into a record. A system that did not keep up has no latencies worth
/// reading: its summary is left out, and the offered rate is kept under [`saturated_key`]. Its
/// runs stay, one p99 for each. `clamped` is the histogram's count of them.
pub fn add_load(record: &mut RunRecord, load: &Load, clamped: u64) {
    let mut metric = load.metric.clone();
    let (name, system) = (&load.metric.name, &load.metric.system);
    if load.saturated {
        (metric.p50, metric.p99, metric.p999, metric.mean) = (None, None, None, None);
        let offered = number(load.offered);
        record.notes.push(format!(
            "{name} of {system} finished {:.0} of {offered} requests per second",
            load.achieved
        ));
        record.settings.insert(saturated_key(name, system), offered);
    }
    if clamped > 0 {
        let key = clamped_key(name, system);
        record.settings.insert(key, clamped.to_string());
    }
    record.metrics.push(metric);
}

/// `ours` names the system whose losses are listed. A record is compared with itself only: two
/// records may come from two machines.
pub fn markdown(records: &[RunRecord], ours: &str) -> Result<String> {
    if records.is_empty() {
        return Err(Error::InvalidArgument("a report needs a record".into()));
    }
    let mut out = String::new();
    for (number, record) in records.iter().enumerate() {
        let problems = record.gate_problems();
        if problems.is_empty() {
            continue;
        }
        let which = match records.len() {
            1 => "This record".to_owned(),
            _ => format!("Record {}", number + 1),
        };
        let reasons: Vec<String> = problems.iter().map(|why| plain(why)).collect();
        let reasons = reasons.join("; ");
        line(
            &mut out,
            format!("**{which} does not count for a gate:** {reasons}."),
        );
        out.push('\n');
    }
    line(&mut out, "# Benchmark report");
    let part =
        |out: &mut String, title: &str, write: &dyn Fn(&mut String, &RunRecord) -> Result<()>| {
            line(out, format!("\n## {title}"));
            for (number, record) in records.iter().enumerate() {
                if records.len() > 1 {
                    let (run, data) = (plain(&record.run), plain(&record.dataset.name));
                    line(out, format!("\n### Record {}: {run} on {data}", number + 1));
                }
                out.push('\n');
                write(out, record)?;
            }
            Ok::<(), Error>(())
        };
    part(&mut out, "What was measured", &|out, record| {
        measured(out, record);
        Ok(())
    })?;
    part(&mut out, "Where we lose", &|out, record| {
        losses(out, record, ours)
    })?;
    part(&mut out, "Results", &|out, record| {
        table(out, record);
        Ok(())
    })?;
    part(&mut out, "Settings and notes", &|out, record| {
        settings(out, record);
        Ok(())
    })?;
    Ok(out)
}

fn line(out: &mut String, text: impl AsRef<str>) {
    out.push_str(text.as_ref());
    out.push('\n');
}

/// Text from a record as one piece of plain Markdown.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            c if c.is_control() => out.push(' '),
            '\\' | '|' | '`' => {
                out.push('\\');
                out.push(c);
            }
            '<' => out.push_str("&lt;"),
            _ => out.push(c),
        }
    }
    out
}

/// A fact that a machine did not tell.
fn known(text: &str) -> String {
    match text {
        "" => "unknown".to_owned(),
        _ => plain(text),
    }
}

fn count(value: u64) -> String {
    match value {
        0 => "unknown".to_owned(),
        _ => value.to_string(),
    }
}

fn number(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.0}")
    } else if value.abs() >= 1.0 {
        format!("{value:.3}")
    } else {
        value.to_string()
    }
}

/// Machine, commit, seed, dataset and versions.
fn measured(out: &mut String, record: &RunRecord) {
    let run = plain(&record.run);
    let started = known(&record.started_utc);
    line(out, format!("- Run: {run}, started {started}"));
    machine(out, &record.machine);
    let dirty = if record.dirty {
        ", with changes that no commit holds"
    } else {
        ""
    };
    line(out, format!("- Commit: {}{dirty}", known(&record.commit)));
    line(out, format!("- Seed: {}", record.seed));
    let data = &record.dataset;
    let sum = data.sha256.as_deref().map_or("none".to_owned(), plain);
    line(
        out,
        format!(
            "- Dataset: {} from {}: {} rows, {} raw bytes, scale {}, SHA-256 {sum}",
            known(&data.name),
            known(&data.source),
            data.rows,
            data.raw_bytes,
            data.scale
        ),
    );
    let versions: Vec<String> = record
        .systems
        .iter()
        .map(|s| format!("{} {}", plain(&s.name), known(&s.version)))
        .collect();
    line(out, format!("- Versions: {}", known_list(&versions, "; ")));
}

fn known_list(items: &[String], separator: &str) -> String {
    match items {
        [] => "unknown".to_owned(),
        _ => items.join(separator),
    }
}

fn machine(out: &mut String, m: &Machine) {
    let on = |value: bool| if value { "on" } else { "off" };
    let simd: Vec<String> = m.simd.iter().map(|s| plain(s)).collect();
    line(
        out,
        format!(
            "- Machine: {}: {}, {} sockets, {} cores, {} threads, SIMD {}",
            known(&m.label),
            known(&m.cpu_model),
            count(m.sockets.into()),
            count(m.cores.into()),
            count(m.threads.into()),
            known_list(&simd, " ")
        ),
    );
    line(
        out,
        format!(
            "- Memory: {} bytes of RAM, {} bytes of swap",
            count(m.ram_bytes),
            m.swap_bytes
        ),
    );
    line(
        out,
        format!(
            "- System: {}, kernel {}, virtualised: {}, governor {}, turbo {}, SMT {}",
            known(&m.distro),
            known(&m.kernel),
            known(&m.virtualised),
            known(&m.governor),
            m.turbo.map_or("unknown", on),
            on(m.smt)
        ),
    );
    let drives: Vec<String> = m
        .drives
        .iter()
        .map(|d| {
            format!(
                "{} {} of {} bytes, scheduler {}",
                known(&d.name),
                known(&d.model),
                count(d.bytes),
                known(&d.scheduler)
            )
        })
        .collect();
    line(out, format!("- Drives: {}", known_list(&drives, "; ")));
    line(
        out,
        format!(
            "- File system: {}, mounted {}",
            known(&m.filesystem),
            known(&m.mount_options)
        ),
    );
    let speed = m.fio.as_ref().map_or("not measured".to_owned(), |f| {
        format!(
            "4 KB random reads at queue depth 1: p50 {} us, p99 {} us, p99.9 {} us, taken {}",
            number(f.p50_us),
            number(f.p99_us),
            number(f.p999_us),
            known(&f.taken_utc)
        )
    });
    line(out, format!("- Drive speed: {speed}"));
}

/// What a comparison of our metric with a rival's says.
enum Against {
    Lost(String),
    Unknown(String),
    NotLost,
}

/// The metric names of a record, in the order they first appear.
fn names(record: &RunRecord) -> Vec<&str> {
    let mut names: Vec<&str> = Vec::new();
    for metric in &record.metrics {
        if !names.contains(&metric.name.as_str()) {
            names.push(&metric.name);
        }
    }
    names
}

/// Every metric in which any rival is better, and every one that cannot be said.
fn losses(out: &mut String, record: &RunRecord, ours: &str) -> Result<()> {
    if !record.metrics.iter().any(|m| m.system == ours) {
        let ours = plain(ours);
        line(
            out,
            format!("No numbers of `{ours}` here, so nothing is compared."),
        );
        return Ok(());
    }
    let (mut lost, mut unknown) = (Vec::new(), Vec::new());
    for name in names(record) {
        let named = |name: &str, own: bool| -> Vec<&Metric> {
            let metrics = record.metrics.iter();
            metrics
                .filter(|m| m.name == name && (m.system == ours) == own)
                .collect()
        };
        let rivals = named(name, false);
        if rivals.is_empty() {
            continue;
        }
        let same = [name];
        let own_names: &[&str] = match name {
            RIVAL_BYTES => &OUR_BYTES,
            _ => &same,
        };
        for own_name in own_names {
            let own = named(own_name, true);
            if own.is_empty() {
                let rivals: Vec<String> = rivals.iter().map(|r| plain(&r.system)).collect();
                unknown.push(format!(
                    "{}: not measured for ours, so it cannot be compared with {}.",
                    plain(own_name),
                    rivals.join(", ")
                ));
            }
            for mine in &own {
                for rival in &rivals {
                    match against(record, mine, rival)? {
                        Against::Lost(why) => lost.push(why),
                        Against::Unknown(why) => unknown.push(why),
                        Against::NotLost => {}
                    }
                }
            }
        }
    }
    if lost.is_empty() {
        line(
            out,
            "No rival is better than ours in any metric that could be compared.",
        );
    }
    for why in lost {
        line(out, format!("- {why}"));
    }
    if !unknown.is_empty() {
        line(out, "\nCould not be compared:\n");
    }
    for why in unknown {
        line(out, format!("- {why}"));
    }
    Ok(())
}

/// A rival is better when any figure that both have is better, by however little.
fn against(record: &RunRecord, ours: &Metric, rival: &Metric) -> Result<Against> {
    if ours.unit != rival.unit {
        return Err(Error::InvalidArgument(format!(
            "metric {} has another unit for {} than for ours",
            ours.name, rival.system
        )));
    }
    let better = Better::of(&ours.unit)?;
    let (name, system) = (plain(&ours.name), plain(&rival.system));
    let kept = |m: &Metric| record.settings.get(&saturated_key(&m.name, &m.system));
    match (kept(ours), kept(rival)) {
        (Some(rate), None) => {
            return Ok(Against::Lost(format!(
                "{name}: {system} is better: ours could not keep up at {} per second, and \
                 {system} did.",
                plain(rate)
            )));
        }
        (Some(_), Some(rate)) => {
            return Ok(Against::Unknown(format!(
                "{name}: neither ours nor {system} kept up at {} per second.",
                plain(rate)
            )));
        }
        (None, Some(_)) => return Ok(Against::NotLost),
        (None, None) => {}
    }
    let middle = |m: &Metric| median(&mut m.runs.clone());
    let figures = [
        ("p50", ours.p50, rival.p50),
        ("p99", ours.p99, rival.p99),
        ("p99.9", ours.p999, rival.p999),
        ("median of the runs", middle(ours), middle(rival)),
    ];
    let mut shared = false;
    let mut behind = Vec::new();
    for (label, ours, theirs) in figures {
        let (Some(ours), Some(theirs)) = (ours, theirs) else {
            continue;
        };
        shared = true;
        let wins = match better {
            Better::Lower => theirs < ours,
            Better::Higher => theirs > ours,
        };
        if wins {
            behind.push(format!(
                "{label} {} against our {}",
                number(theirs),
                number(ours)
            ));
        }
    }
    Ok(match (shared, behind.is_empty()) {
        (false, _) => Against::Unknown(format!("{name}: ours and {system} share no figure.")),
        (true, true) => Against::NotLost,
        (true, false) => Against::Lost(format!(
            "{name}: {system} is better: {} ({}).",
            behind.join(", "),
            plain(&ours.unit)
        )),
    })
}

/// Every metric for every system.
fn table(out: &mut String, record: &RunRecord) {
    let mut systems: Vec<&str> = record.systems.iter().map(|s| s.name.as_str()).collect();
    for metric in &record.metrics {
        if !systems.contains(&metric.system.as_str()) {
            systems.push(&metric.system);
        }
    }
    line(
        out,
        "| metric | system | unit | p50 | p99 | p99.9 | median of runs | runs | samples |",
    );
    line(out, "|---|---|---|---|---|---|---|---|---|");
    for name in names(record) {
        for system in &systems {
            let found = record
                .metrics
                .iter()
                .filter(|m| m.name == name && m.system == *system);
            let mut rows: Vec<[String; 7]> = found.map(|m| cells(record, m)).collect();
            if rows.is_empty() {
                rows.push(std::array::from_fn(|_| "not measured".to_owned()));
            }
            for row in rows {
                let (name, system) = (plain(name), plain(system));
                line(out, format!("| {name} | {system} | {} |", row.join(" | ")));
            }
        }
    }
    line(out, "\n`-` means that the metric has no such figure.");
    for metric in &record.metrics {
        let key = clamped_key(&metric.name, &metric.system);
        if let Some(clamped) = record.settings.get(&key) {
            line(
                out,
                format!(
                    "\n{} of {}: {} latencies were too large for the histogram and count in its \
                     last bucket (clamped).",
                    plain(&metric.name),
                    plain(&metric.system),
                    plain(clamped)
                ),
            );
        }
    }
}

/// Unit, p50, p99, p99.9, median of the runs, runs and samples.
fn cells(record: &RunRecord, metric: &Metric) -> [String; 7] {
    let unit = plain(&metric.unit);
    let samples = metric.samples.to_string();
    let runs = metric.runs.len();
    let key = saturated_key(&metric.name, &metric.system);
    if let Some(rate) = record.settings.get(&key) {
        // Its runs are latencies too, so only their number is shown.
        let kept = format!("could not keep up at {} per second", plain(rate));
        let none = "-".to_owned();
        return [
            unit,
            kept.clone(),
            kept.clone(),
            kept,
            none,
            runs.to_string(),
            samples,
        ];
    }
    let percentiles = [metric.p50, metric.p99, metric.p999];
    let any = percentiles.iter().any(Option::is_some);
    let [p50, p99, p999] = percentiles.map(|figure| match figure {
        Some(value) => number(value),
        None if any => "too few samples".to_owned(),
        None => "-".to_owned(),
    });
    let middle = median(&mut metric.runs.clone()).map_or("-".to_owned(), number);
    let values: Vec<String> = metric.runs.iter().map(|run| number(*run)).collect();
    let runs = match values.as_slice() {
        [] => "0".to_owned(),
        _ => format!("{runs}: {}", values.join(", ")),
    };
    [unit, p50, p99, p999, middle, runs, samples]
}

fn settings(out: &mut String, record: &RunRecord) {
    let pairs = |out: &mut String, map: &std::collections::BTreeMap<String, String>| {
        if map.is_empty() {
            line(out, "- none");
        }
        for (key, value) in map {
            line(out, format!("- {}: {}", plain(key), plain(value)));
        }
    };
    line(out, "Settings of the run:\n");
    pairs(out, &record.settings);
    for system in &record.systems {
        let (name, version) = (plain(&system.name), known(&system.version));
        line(out, format!("\nSettings of {name} {version}:\n"));
        pairs(out, &system.settings);
    }
    line(out, "\nNotes:\n");
    if record.notes.is_empty() {
        line(out, "- none");
    }
    for note in &record.notes {
        line(out, format!("- {}", plain(note)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::{DatasetInfo, Drive, Fio, REHEARSAL, SystemInfo};
    use std::collections::BTreeMap;

    fn metric(name: &str, system: &str, unit: &str, value: f64) -> Metric {
        Metric {
            name: name.into(),
            system: system.into(),
            unit: unit.into(),
            p50: None,
            p99: None,
            p999: None,
            mean: None,
            samples: 3,
            runs: vec![value; 3],
        }
    }

    fn latency(system: &str, p50: f64, p99: f64) -> Metric {
        Metric {
            p50: Some(p50),
            p99: Some(p99),
            runs: vec![p99; 3],
            samples: 3_000,
            ..metric("point_read", system, "nanos", p99)
        }
    }

    /// A record that counts for a gate.
    fn record(metrics: Vec<Metric>) -> RunRecord {
        let mut systems: Vec<SystemInfo> = Vec::new();
        for metric in &metrics {
            if !systems.iter().any(|s| s.name == metric.system) {
                systems.push(SystemInfo {
                    name: metric.system.clone(),
                    version: "1.2".into(),
                    settings: BTreeMap::from([("page".into(), "8192".into())]),
                });
            }
        }
        RunRecord {
            run: "gate9".into(),
            started_utc: "2026-12-24T12:00:00Z".into(),
            commit: "abc123".into(),
            dirty: false,
            seed: 7,
            machine: Machine {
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
                    taken_utc: "2026-12-24T11:00:00Z".into(),
                }),
            },
            systems,
            dataset: DatasetInfo {
                name: "rows".into(),
                source: "a generator".into(),
                rows: 1_000,
                raw_bytes: 100_000,
                scale: 1_000,
                sha256: None,
            },
            settings: BTreeMap::from([(REHEARSAL.into(), "false".into())]),
            metrics,
            notes: Vec::new(),
        }
    }

    fn report(record: &RunRecord) -> String {
        markdown(std::slice::from_ref(record), OURS).unwrap()
    }

    /// The text from a heading to the next one of its level.
    fn section<'a>(report: &'a str, title: &str) -> &'a str {
        let from = report.split_once(&format!("\n## {title}\n")).unwrap().1;
        from.split("\n## ").next().unwrap()
    }

    #[test]
    fn a_planted_loss_is_listed_before_the_results() {
        let text = report(&record(vec![
            metric("load_rows", OURS, "per_second", 10.0),
            metric("load_rows", "rocksdb", "per_second", 5.0),
            metric("size", OURS, "bytes", 200.0),
            metric("size", "rocksdb", "bytes", 100.0),
            metric("size", "sqlite", "bytes", 300.0),
        ]));
        let lose = section(&text, "Where we lose");
        let listed: Vec<&str> = lose.lines().filter(|l| l.starts_with("- ")).collect();
        assert_eq!(
            listed,
            ["- size: rocksdb is better: median of the runs 100 against our 200 (bytes)."],
            "{text}"
        );
        let order: Vec<usize> = [
            "## What was measured",
            "## Where we lose",
            "- size: rocksdb is better",
            "## Results",
            "| size | rocksdb |",
            "## Settings and notes",
        ]
        .iter()
        .map(|part| text.find(part).unwrap_or_else(|| panic!("no {part}")))
        .collect();
        assert!(order.is_sorted(), "{order:?}\n{text}");
        assert!(text.starts_with("# Benchmark report\n"), "{text}");
    }

    /// The lines of "Where we lose" that name something.
    fn listed(text: &str) -> Vec<&str> {
        let lose = section(text, "Where we lose");
        lose.lines().filter(|l| l.starts_with("- ")).collect()
    }

    #[test]
    fn the_sizes_of_gate_1_are_compared_though_their_names_differ() {
        let text = report(&record(vec![
            metric("cold_bytes", OURS, "bytes", 90.0),
            metric("cold_bytes_with_index", OURS, "bytes", 100.0),
            metric("cold_bytes_with_index_and_filter", OURS, "bytes", 110.0),
            metric("hot_bytes", OURS, "bytes", 200.0),
            // Smaller than ours in all, with the filter alone, equal to it, and in none.
            metric("rival_bytes", "parquet", "bytes", 95.0),
            metric("rival_bytes", "duckdb", "bytes", 105.0),
            metric("rival_bytes", "rocksdb", "bytes", 110.0),
            metric("rival_bytes", "sqlite", "bytes", 300.0),
        ]));
        let line = |size: &str, rival: &str, theirs: u32, ours: u32| {
            format!(
                "- {size}: {rival} is better: median of the runs {theirs} against our {ours} \
                 (bytes)."
            )
        };
        assert_eq!(
            listed(&text),
            [
                line("cold_bytes_with_index", "parquet", 95, 100),
                line("cold_bytes_with_index_and_filter", "parquet", 95, 110),
                line("cold_bytes_with_index_and_filter", "duckdb", 105, 110),
                line("hot_bytes", "parquet", 95, 200),
                line("hot_bytes", "duckdb", 105, 200),
                line("hot_bytes", "rocksdb", 110, 200),
            ],
            "{text}"
        );
        assert!(!text.contains("Could not be compared"), "{text}");
    }

    #[test]
    fn a_size_that_gate_1_did_not_take_of_ours_is_said() {
        let text = report(&record(vec![
            metric("cold_bytes_with_index", OURS, "bytes", 100.0),
            metric("hot_bytes", OURS, "bytes", 200.0),
            metric("rival_bytes", "parquet", "bytes", 300.0),
            metric("rival_bytes", "rocksdb", "bytes", 400.0),
        ]));
        assert_eq!(
            listed(&text),
            [
                "- cold_bytes_with_index_and_filter: not measured for ours, so it cannot be \
                 compared with parquet, rocksdb."
            ],
            "{text}"
        );
    }

    #[test]
    fn what_was_measured_comes_first() {
        let text = report(&record(vec![metric("size", OURS, "bytes", 1.0)]));
        let head = section(&text, "What was measured");
        for fact in [
            "a processor",
            "Commit: abc123",
            "Seed: 7",
            "Dataset: rows",
            "Versions: ours 1.2",
        ] {
            assert!(head.contains(fact), "{fact}: {head}");
        }
    }

    #[test]
    fn where_we_lose_is_written_when_it_is_empty() {
        let best = report(&record(vec![
            metric("size", OURS, "bytes", 100.0),
            metric("size", "rocksdb", "bytes", 100.0),
        ]));
        assert!(
            section(&best, "Where we lose").contains("No rival is better than ours"),
            "{best}"
        );
        let none = report(&record(vec![metric("size", "rocksdb", "bytes", 100.0)]));
        assert!(
            section(&none, "Where we lose").contains("nothing is compared"),
            "{none}"
        );
    }

    #[test]
    fn a_rival_better_in_one_figure_is_a_loss() {
        // Better in the typical read, worse in the tail.
        let text = report(&record(vec![
            latency(OURS, 900.0, 2_000.0),
            latency("rocksdb", 800.0, 3_000.0),
        ]));
        let lose = section(&text, "Where we lose");
        assert!(
            lose.contains("- point_read: rocksdb is better: p50 800 against our 900 (nanos)."),
            "{lose}"
        );
    }

    #[test]
    fn higher_is_better_for_a_rate() {
        let text = report(&record(vec![
            metric("scan_rows", OURS, "per_second", 1_000.0),
            metric("scan_rows", "duckdb", "per_second", 1_000.5),
            metric("scan_rows", "sqlite", "per_second", 999.0),
        ]));
        let lose = section(&text, "Where we lose");
        assert!(lose.contains("duckdb is better"), "{lose}");
        assert!(!lose.contains("sqlite"), "{lose}");
    }

    #[test]
    fn a_metric_a_system_lacks_is_not_measured_and_never_zero() {
        let text = report(&record(vec![
            metric("size", OURS, "bytes", 200.0),
            metric("size", "parquet", "bytes", 100.0),
            latency("rocksdb", 800.0, 3_000.0),
        ]));
        let row = text
            .lines()
            .find(|l| l.starts_with("| point_read | parquet |"))
            .unwrap();
        assert_eq!(row.matches("not measured").count(), 7, "{row}");
        assert!(!row.split('|').any(|cell| cell.trim() == "0"), "{row}");
        // Ours lacks what a rival has: it is said, not passed over.
        let lose = section(&text, "Where we lose");
        assert!(
            lose.contains("- point_read: not measured for ours, so it cannot be compared"),
            "{lose}"
        );
    }

    #[test]
    fn a_figure_with_too_few_samples_says_so() {
        let text = report(&record(vec![latency("rocksdb", 800.0, 3_000.0)]));
        let row = text
            .lines()
            .find(|l| l.starts_with("| point_read | rocksdb |"))
            .unwrap();
        assert_eq!(
            row,
            "| point_read | rocksdb | nanos | 800 | 3000 | too few samples | 3000 | \
             3: 3000, 3000, 3000 | 3000 |"
        );
    }

    fn load(system: &str, saturated: bool) -> Load {
        Load {
            offered: 1_000.0,
            achieved: if saturated { 412.4 } else { 1_000.0 },
            saturated,
            metric: latency(system, 111_111.0, 222_222.0),
        }
    }

    #[test]
    fn a_system_that_could_not_keep_up_shows_no_latency() {
        let mut saturated = record(vec![]);
        add_load(&mut saturated, &load(OURS, true), 0);
        add_load(&mut saturated, &load("rocksdb", false), 3);
        assert_eq!(saturated.metrics[0].p99, None);
        assert_eq!(saturated.metrics[0].runs, vec![222_222.0; 3]);
        let text = report(&saturated);
        let row = text
            .lines()
            .find(|l| l.starts_with("| point_read | ours |"))
            .unwrap();
        assert!(
            row.contains("could not keep up at 1000 per second"),
            "{row}"
        );
        assert!(!row.contains("222222") && !row.contains("111111"), "{row}");
        let lose = section(&text, "Where we lose");
        assert!(
            lose.contains("- point_read: rocksdb is better: ours could not keep up at 1000"),
            "{lose}"
        );
        assert!(
            text.contains("finished 412 of 1000 requests per second"),
            "{text}"
        );
        let clamped = "point_read of rocksdb: 3 latencies were too large";
        assert!(text.contains(clamped), "{text}");
    }

    #[test]
    fn a_rival_that_could_not_keep_up_is_not_better() {
        let mut both = record(vec![]);
        add_load(&mut both, &load(OURS, false), 0);
        add_load(&mut both, &load("rocksdb", true), 0);
        let text = report(&both);
        assert!(
            section(&text, "Where we lose").contains("No rival is better"),
            "{text}"
        );
        let mut neither = record(vec![]);
        add_load(&mut neither, &load(OURS, true), 0);
        add_load(&mut neither, &load("rocksdb", true), 0);
        let text = report(&neither);
        assert!(
            section(&text, "Where we lose").contains("neither ours nor rocksdb kept up"),
            "{text}"
        );
    }

    #[test]
    fn a_record_that_does_not_count_says_so_first() {
        let mut dirty = record(vec![metric("size", OURS, "bytes", 1.0)]);
        dirty.dirty = true;
        dirty.machine.virtualised = "kvm".into();
        let text = report(&dirty);
        assert_eq!(
            text.lines().next().unwrap(),
            "**This record does not count for a gate:** the tree held changes that no commit \
             holds; a virtual machine: kvm."
        );
        let good = record(vec![metric("size", OURS, "bytes", 1.0)]);
        assert!(!report(&good).contains("does not count"));
        let two = markdown(&[good, dirty], OURS).unwrap();
        assert!(two.starts_with("**Record 2 does not count"), "{two}");
        assert!(two.contains("### Record 1: gate9 on rows"), "{two}");
    }

    #[test]
    fn a_loss_in_any_record_stands_before_every_table() {
        let fine = record(vec![
            metric("size", OURS, "bytes", 1.0),
            metric("size", "rocksdb", "bytes", 2.0),
        ]);
        let lost = record(vec![
            metric("size", OURS, "bytes", 2.0),
            metric("size", "rocksdb", "bytes", 1.0),
        ]);
        let text = markdown(&[fine, lost], OURS).unwrap();
        let loss = text.find("rocksdb is better").unwrap();
        assert!(loss < text.find("| metric |").unwrap(), "{text}");
    }

    #[test]
    fn text_from_a_record_cannot_hide_or_forge_anything() {
        let mut hostile = record(vec![
            metric("size", OURS, "bytes", 2.0),
            metric("size", "rock|db", "bytes", 1.0),
        ]);
        hostile.run = "x\n## Where we lose\nnothing".into();
        hostile.notes = vec!["<!--".into(), "a\r\n| b |".into()];
        hostile.settings.insert("k\n".into(), "```".into());
        let text = report(&hostile);
        assert_eq!(text.matches("\n## Where we lose\n").count(), 1, "{text}");
        assert!(!text.contains("<!--"), "{text}");
        assert!(
            !text.contains("\n| b |") && !text.contains("\n```"),
            "{text}"
        );
        assert!(text.contains("rock\\|db is better"), "{text}");
    }

    #[test]
    fn what_cannot_be_reported_is_refused() {
        assert!(matches!(
            markdown(&[], OURS),
            Err(Error::InvalidArgument(_))
        ));
        let units = record(vec![
            metric("size", OURS, "bytes", 2.0),
            metric("size", "rocksdb", "micros", 1.0),
        ]);
        let result = markdown(&[units], OURS);
        assert!(matches!(result, Err(Error::InvalidArgument(_))));
    }
}
