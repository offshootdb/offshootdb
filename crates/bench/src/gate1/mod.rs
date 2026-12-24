//! The run `gate1`: size, decode speed and single row reads of our format beside the other
//! databases (spec section 9), on the five generated datasets and every approved real one.
//!
//! In each full run each dataset is sized, and unless it holds vectors, decoded and read one row
//! at a time. One run of one dataset is one part of [`each_part`], so a stop costs that part and
//! no more. A part gives back a [`Gathered`], and its settings go on to the later runs of the same
//! dataset: what run 1 chooses, the others are told. The records, one for each dataset, are
//! written when every part is done, so a run that fails writes none.
//!
//! The work folder of a part is `<work_dir>/gate1/<dataset>-run<n>`, empty when the part begins
//! and removed when it ends, unless the environment has `KEEP_WORK=1`.

pub mod decode;
pub mod ours;
pub mod pointread;
pub mod questions;
pub mod size;
pub mod verdict;

use crate::latency::{Buckets, Histogram};
use crate::manifest::DatasetManifest;
use crate::progress::{Progress, each_part};
use crate::record::{DatasetInfo, Metric, RunRecord, SystemInfo};
use crate::record::{create_dir_durably, io_error, repo_root};
use crate::report;
use crate::runs::{Judge, RunArgs, Verdict};
use crate::source;
use base::{Error, Result};
use datagen::{Dataset, Kind, Scale, raw_bytes, synthetic};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub const RUN: &str = "gate1";
/// MiB of raw data in each generated dataset, without `--scale`.
const SCALE: u64 = 1_000;

/// What a measurement of one run of one dataset is given.
pub struct DatasetRun<'a> {
    pub dataset: &'a dyn Dataset,
    pub seed: u64,
    pub scale: Scale,
    /// From 1.
    pub run: u32,
    /// An empty folder of this part.
    pub work_dir: &'a Path,
    pub postgres_bin: &'a Path,
}

/// What the measurements of one run of one dataset found. Saved progress keeps it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gathered {
    values: Vec<Single>,
    latencies: Vec<Latencies>,
    systems: Vec<SystemInfo>,
    notes: Vec<String>,
    /// Those of the earlier runs of the dataset, and those set in this one.
    settings: BTreeMap<String, String>,
    /// Counted in the first run.
    rows: u64,
    raw_bytes: u64,
    #[serde(skip)]
    wrong: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Single {
    metric: String,
    system: String,
    unit: String,
    value: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Latencies {
    metric: String,
    system: String,
    buckets: Buckets,
}

impl Gathered {
    /// The value of a metric in this run. The unit is one that [`crate::record::Better`] knows.
    pub fn add_value(&mut self, metric: &str, system: &str, unit: &str, value: f64) {
        self.values.push(Single {
            metric: metric.to_owned(),
            system: system.to_owned(),
            unit: unit.to_owned(),
            value,
        });
    }

    /// The latencies of a metric in this run, in nanoseconds.
    pub fn add_latency(&mut self, metric: &str, system: &str, histogram: &Histogram) {
        self.latencies.push(Latencies {
            metric: metric.to_owned(),
            system: system.to_owned(),
            buckets: histogram.buckets(),
        });
    }

    pub fn add_system(&mut self, system: SystemInfo) {
        self.systems.push(system);
    }

    pub fn note(&mut self, text: &str) {
        self.notes.push(text.to_owned());
    }

    /// A setting of the record. The later runs of this dataset see it, too.
    pub fn set(&mut self, key: &str, value: &str) {
        self.settings.insert(key.to_owned(), value.to_owned());
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.settings.get(key).map(String::as_str)
    }

    /// A system gave a wrong answer (contracts A8): the run records a finding and stops, and no
    /// start on this commit goes past it. `what` names counts, never values.
    pub fn wrong_answer(&mut self, what: &str) {
        self.wrong = Some(what.to_owned());
    }
}

/// A measurement of one run of one dataset.
pub type Measure<'a> = dyn Fn(&DatasetRun<'_>, &mut Gathered) -> Result<()> + 'a;

/// One dataset to measure.
pub struct Entry {
    pub dataset: Box<dyn Dataset>,
    pub scale: Scale,
    /// Where its rows come from, for the record.
    pub source: String,
    pub sha256: Option<String>,
}

/// What gate 1 measures. [`run`] takes the datasets of the repository and the measurements of
/// this folder; a test puts its own.
pub struct Plan<'a> {
    pub datasets: &'a [Entry],
    pub size: &'a Measure<'a>,
    /// Neither this nor `point_read` is asked about vectors.
    pub decode: &'a Measure<'a>,
    pub point_read: &'a Measure<'a>,
    pub judge: Judge,
    /// Whether the work folders stay.
    pub keep_work: bool,
}

/// Returns the result files it wrote.
pub fn run(args: &RunArgs) -> Result<Vec<PathBuf>> {
    let datasets = datasets(args)?;
    let plan = Plan {
        datasets: &datasets,
        size: &size::measure,
        decode: &decode::measure,
        point_read: &pointread::measure,
        judge: verdict::judge,
        keep_work: std::env::var_os("KEEP_WORK").is_some_and(|value| value == "1"),
    };
    run_with(args, &plan)
}

/// The five generated datasets at the scale asked for, then every manifest of `lab/datasets`,
/// whole, or in a rehearsal cut to the same scale.
fn datasets(args: &RunArgs) -> Result<Vec<Entry>> {
    let scale = Scale(args.scale.unwrap_or(SCALE));
    if scale.0 == 0 {
        return Err(Error::InvalidArgument(
            "gate1 needs a scale of 1 or more".into(),
        ));
    }
    let generated = synthetic().into_iter().map(|dataset| Entry {
        dataset,
        scale,
        source: "generated by datagen".to_owned(),
        sha256: None,
    });
    let mut entries: Vec<Entry> = generated.collect();
    let manifests = repo_root(&args.out_dir)?.join("lab/datasets");
    for name in manifest_names(&manifests)? {
        let manifest = DatasetManifest::load_from(&manifests, &name)?;
        let dir = args.datasets_dir.join(&manifest.name);
        let dataset = source::open_real(&manifest, &dir)?;
        let (source, sha256) = source::origin(&manifest);
        entries.push(Entry {
            dataset,
            scale: if args.rehearsal { scale } else { Scale(0) },
            source,
            sha256: Some(sha256),
        });
    }
    Ok(entries)
}

/// The names of the `.toml` files of a folder, in order; none when there is no folder.
fn manifest_names(dir: &Path) -> Result<Vec<String>> {
    let listing = match std::fs::read_dir(dir) {
        Ok(listing) => listing,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_error("list", dir, &e)),
    };
    let mut names = Vec::new();
    for entry in listing {
        let path = entry.map_err(|e| io_error("list", dir, &e))?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "toml")
            && let Some(name) = path.file_stem().and_then(|stem| stem.to_str())
        {
            names.push(name.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

/// [`run`] as `plan` says. Writes one record for each dataset, then prints the report and the
/// verdict.
pub fn run_with(args: &RunArgs, plan: &Plan<'_>) -> Result<Vec<PathBuf>> {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    let mut names = BTreeSet::new();
    for entry in plan.datasets {
        let name = entry.dataset.name();
        if name.is_empty() || !name.bytes().all(plain) || !names.insert(name) {
            return Err(Error::InvalidArgument(
                "each dataset of gate1 needs a name of its own of a-z, 0-9 and `-`".into(),
            ));
        }
    }
    if args.runs == 0 || plan.datasets.is_empty() {
        return Err(Error::InvalidArgument(
            "gate1 needs at least 1 run and 1 dataset".into(),
        ));
    }
    let start = RunRecord::start(RUN, args)?;

    // What each dataset gathered, run by run.
    let mut gathered: Vec<Vec<Gathered>> = plan.datasets.iter().map(|_| Vec::new()).collect();
    for run in 1..=args.runs {
        for (entry, runs) in plan.datasets.iter().zip(&mut gathered) {
            let part = format!("{}-run{run}", entry.dataset.name());
            let settings = runs.last().map(|g| g.settings.clone()).unwrap_or_default();
            let found = each_part(args, RUN, &[part], &mut |part| {
                measure_part(args, plan, entry, run, part, &settings)
            })?;
            runs.extend(found);
        }
    }

    let stops = Progress::stops(args, RUN)?;
    let records = plan.datasets.iter().zip(&gathered);
    let records = records
        .map(|(entry, runs)| record(&start, entry, runs, &stops))
        .collect::<Result<Vec<_>>>()?;
    let dir = args.out_dir.join(RUN);
    let files = records
        .iter()
        .map(|record| record.write(&dir))
        .collect::<Result<Vec<_>>>()?;
    println!("{}", report::markdown(&records, report::OURS)?);
    println!("{}", verdict_text(&(plan.judge)(&records)?));
    Ok(files)
}

/// One run of one dataset.
fn measure_part(
    args: &RunArgs,
    plan: &Plan<'_>,
    entry: &Entry,
    run: u32,
    part: &str,
    settings: &BTreeMap<String, String>,
) -> Result<Gathered> {
    let dir = args.work_dir.join(RUN).join(part);
    remove(&dir)?;
    create_dir_durably(&dir)?;
    let mut gathered = Gathered {
        settings: settings.clone(),
        ..Gathered::default()
    };
    let dataset_run = DatasetRun {
        dataset: entry.dataset.as_ref(),
        seed: args.seed,
        scale: entry.scale,
        run,
        work_dir: &dir,
        postgres_bin: &args.postgres_bin,
    };
    let measured = measure_dataset(plan, &dataset_run, &mut gathered);
    if let Some(wrong) = &gathered.wrong {
        let text = format!("{}: {wrong}", entry.dataset.name());
        Progress::finding(args, RUN, &text)?;
        return Err(Error::InvalidArgument(format!("{RUN}: {text}")));
    }
    let removed = if plan.keep_work { Ok(()) } else { remove(&dir) };
    measured.and(removed)?;
    Ok(gathered)
}

fn measure_dataset(plan: &Plan<'_>, run: &DatasetRun<'_>, gathered: &mut Gathered) -> Result<()> {
    let mut measures = vec![plan.size];
    if run.dataset.kind() != Kind::Vectors {
        measures.extend([plan.decode, plan.point_read]);
    }
    for measure in measures {
        measure(run, gathered)?;
        // Nothing is measured after a wrong answer.
        if gathered.wrong.is_some() {
            return Ok(());
        }
    }
    if run.run == 1 {
        for batch in run.dataset.rows(run.seed, run.scale)? {
            let batch = batch?;
            gathered.rows += batch.rows as u64;
            gathered.raw_bytes += raw_bytes(&batch);
        }
    }
    Ok(())
}

fn remove(dir: &Path) -> Result<()> {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io_error("remove", dir, &e)),
    }
}

/// The record of a dataset from what its runs gathered.
fn record(
    start: &RunRecord,
    entry: &Entry,
    runs: &[Gathered],
    stops: &[String],
) -> Result<RunRecord> {
    let mut record = start.clone();
    record.dataset = DatasetInfo {
        name: entry.dataset.name().to_owned(),
        source: entry.source.clone(),
        rows: runs.first().map_or(0, |g| g.rows),
        raw_bytes: runs.first().map_or(0, |g| g.raw_bytes),
        scale: entry.scale.0,
        sha256: entry.sha256.clone(),
    };
    for gathered in runs {
        for system in &gathered.systems {
            if !record.systems.contains(system) {
                record.systems.push(system.clone());
            }
        }
        for note in &gathered.notes {
            if !record.notes.contains(note) {
                record.notes.push(note.clone());
            }
        }
    }
    // The last run has the settings of all of them. Those of the record itself stay.
    for (key, value) in runs.last().iter().flat_map(|g| &g.settings) {
        let settings = &mut record.settings;
        settings.entry(key.clone()).or_insert_with(|| value.clone());
    }
    add_values(&mut record, runs)?;
    add_latencies(&mut record, runs)?;
    record.notes.extend_from_slice(stops);
    Ok(record)
}

/// A metric of a system must come once in a run, and in one unit.
fn twice(metric: &str, system: &str) -> Error {
    Error::InvalidArgument(format!(
        "{RUN}: {metric} of {system} came twice in a run, or in two units"
    ))
}

/// One metric for each metric and system with single values: one number for each run.
fn add_values(record: &mut RunRecord, runs: &[Gathered]) -> Result<()> {
    let first_new = record.metrics.len();
    for (run, gathered) in runs.iter().enumerate() {
        for single in &gathered.values {
            let (name, system) = (&single.metric, &single.system);
            let new = record.metrics.split_at_mut(first_new).1.iter_mut();
            let found = new
                .into_iter()
                .find(|m| m.name == *name && m.system == *system);
            match found {
                Some(metric) if metric.unit == single.unit && metric.runs.len() <= run => {
                    metric.runs.push(single.value);
                    metric.samples += 1;
                }
                Some(_) => return Err(twice(name, system)),
                None => record.metrics.push(Metric {
                    name: name.clone(),
                    system: system.clone(),
                    unit: single.unit.clone(),
                    p50: None,
                    p99: None,
                    p999: None,
                    mean: None,
                    samples: 1,
                    runs: vec![single.value],
                }),
            }
        }
    }
    Ok(())
}

/// One metric for each metric and system with latencies: the percentiles over all runs, and the
/// p99 of each run.
fn add_latencies(record: &mut RunRecord, runs: &[Gathered]) -> Result<()> {
    let mut merged: Vec<(&str, &str, Histogram, Vec<f64>, usize)> = Vec::new();
    for (run, gathered) in runs.iter().enumerate() {
        for latencies in &gathered.latencies {
            let (name, system) = (latencies.metric.as_str(), latencies.system.as_str());
            let histogram = Histogram::from_buckets(&latencies.buckets)?;
            let at = merged.iter().position(|m| m.0 == name && m.1 == system);
            let at = at.unwrap_or_else(|| {
                merged.push((name, system, Histogram::new(), Vec::new(), 0));
                merged.len() - 1
            });
            let Some((_, _, all, p99s, next_run)) = merged.get_mut(at) else {
                continue;
            };
            if *next_run > run {
                return Err(twice(name, system));
            }
            *next_run = run + 1;
            all.merge(&histogram);
            p99s.extend(histogram.quantile(0.99).map(|ns| ns as f64));
        }
    }
    for (name, system, all, p99s, _) in merged {
        let clamped = all.buckets().clamped;
        if clamped > 0 {
            let key = report::clamped_key(name, system);
            record.settings.insert(key, clamped.to_string());
        }
        let figure = |q| all.quantile(q).map(|ns| ns as f64);
        record.metrics.push(Metric {
            name: name.to_owned(),
            system: system.to_owned(),
            unit: "nanos".to_owned(),
            p50: figure(0.5),
            p99: figure(0.99),
            p999: figure(0.999),
            mean: all.mean(),
            samples: all.count(),
            runs: p99s,
        });
    }
    Ok(())
}

/// A verdict as `bench judge` prints it.
fn verdict_text(verdict: &Verdict) -> String {
    let outcome = if verdict.passed() {
        "PASS"
    } else {
        "NOT A PASS"
    };
    let mut text = format!("{}: {outcome}\n", verdict.gate);
    for c in &verdict.conditions {
        let measured = c
            .measured
            .map_or_else(|| "not measured".to_owned(), |m| m.to_string());
        let mark = if c.passed { "pass" } else { "FAIL" };
        text.push_str(&format!(
            "  {mark}  {}  {}: {measured} against {} {}\n",
            c.dataset, c.rule, c.limit, c.unit
        ));
    }
    for why in &verdict.blocked {
        text.push_str(&format!("  blocked: {why}\n"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// A repository of one commit whose `lab/results` a run may write to.
    struct Lab {
        dir: PathBuf,
    }

    impl Lab {
        fn new(name: &str) -> Lab {
            let id = std::process::id();
            let dir = std::env::temp_dir().join(format!("bench-gate1-{id}-{name}"));
            remove(&dir).unwrap();
            create_dir_durably(&dir.join("lab/datasets")).unwrap();
            let lab = Lab { dir };
            std::fs::write(lab.dir.join("README"), "a repository for one test\n").unwrap();
            lab.git(&["init", "--quiet"]);
            lab.commit();
            lab
        }

        fn commit(&self) {
            self.git(&["add", "-A"]);
            self.git(&[
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@localhost",
                "commit",
                "--quiet",
                "-m",
                "start",
            ]);
        }

        fn git(&self, args: &[&str]) {
            let mut command = Command::new("git");
            // A hook or a rebase names its own repository here.
            for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
                command.env_remove(name);
            }
            let status = command.arg("-C").arg(&self.dir).args(args).status();
            assert!(status.unwrap().success(), "git {args:?}");
        }

        fn args(&self) -> RunArgs {
            RunArgs {
                seed: 1,
                scale: Some(1),
                runs: 3,
                work_dir: self.dir.join("work"),
                datasets_dir: self.dir.join("data"),
                out_dir: self.dir.join("lab/results"),
                ..RunArgs::default()
            }
        }
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn gate1_returns_not_supported_and_writes_no_result() {
        let lab = Lab::new("stub");
        let def = crate::runs::find(RUN).unwrap();
        let result = (def.run)(&lab.args());
        assert_eq!(result, Err(Error::NotSupported("M04-S4")));
        assert!(!lab.dir.join("lab/results").exists());
    }

    #[test]
    fn an_approved_manifest_is_opened_before_anything_is_measured() {
        let lab = Lab::new("manifest");
        let manifest = "\
            name = \"small\"\n\
            kind = \"table\"\n\
            licence = \"CC0\"\n\
            licence_url = \"https://example.org/small\"\n\
            approved_by = \"someone\"\n\
            approved_on = \"2026-12-25\"\n\
            rows = 1\n\
            key = [\"#row\"]\n\
            [[files]]\n\
            url = \"https://example.org/small.parquet\"\n\
            file = \"small.parquet\"\n\
            sha256 = \"0000000000000000000000000000000000000000000000000000000000000000\"\n\
            bytes = 1\n\
            [[columns]]\n\
            source = \"a\"\n\
            name = \"a\"\n\
            type = \"i64\"\n\
            nullable = false\n";
        std::fs::write(lab.dir.join("lab/datasets/small.toml"), manifest).unwrap();
        lab.commit();
        let result = run(&lab.args());
        // The data file is not there, so a build with the Parquet reader fails at opening it.
        #[cfg(feature = "rivals")]
        assert!(
            matches!(&result, Err(Error::Io { op: "open", path, .. }) if path.ends_with("small.parquet")),
            "{result:?}"
        );
        #[cfg(not(feature = "rivals"))]
        assert_eq!(result, Err(Error::NotSupported("M04-S3")));
        assert!(!lab.dir.join("work").exists(), "nothing was begun");
    }

    #[test]
    fn a_scale_of_zero_is_refused() {
        let lab = Lab::new("zero");
        let args = RunArgs {
            scale: Some(0),
            ..lab.args()
        };
        let result = run(&args);
        assert!(
            matches!(result, Err(Error::InvalidArgument(_))),
            "{result:?}"
        );
    }
}
