//! `bench`: lists and starts the named runs, and reads their results.
//!
//! Exit codes: 0 done or passed, 1 a failure, 2 wrong use, 3 a verdict that is not a pass.
//! It works on the repository it is run in.

// bench is exempt from the ban of contracts A3.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use base::Error;
use bench::manifest::DatasetManifest;
use bench::progress::Progress;
use bench::record::{Machine, RunRecord, repo_root};
use bench::runs::{self, RunArgs, Verdict};
use bench::{compare, report};
use clap::{Parser, Subcommand};
use serde::Deserialize;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// What a rented server or a developer's computer says about itself. Never committed.
const THIS_MACHINE: &str = "lab/machine/this-machine.toml";
const FACTS: &str = "lab/machine/facts.json";
/// Where `dataset verify` looks without `this-machine.toml`.
const DATASET_FILES: &str = "lab/datasets/files";
const NOT_A_PASS: u8 = 3;

#[derive(Parser)]
#[command(name = "bench", about = "Measured runs and their results")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// The runs there are
    List,
    /// Start a run on this machine
    Run {
        name: String,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// The size of the data; each run has its own default
        #[arg(long)]
        scale: Option<u64>,
        /// Full runs, of which a gate needs at least 3
        #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u32).range(1..))]
        runs: u32,
        /// A small try, which never counts
        #[arg(long)]
        rehearsal: bool,
    },
    /// Result files as one Markdown report
    Report {
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// How far each metric moved between two result files
    Compare { before: PathBuf, after: PathBuf },
    /// What a run's gate says about result files
    Judge {
        name: String,
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Datasets
    #[command(subcommand)]
    Dataset(Dataset),
}

#[derive(Subcommand)]
enum Dataset {
    /// Check the files of an approved dataset against its manifest
    Verify { name: String },
}

/// Why a command did not finish.
enum Stop {
    Usage(String),
    Failed(Error),
}

impl From<Error> for Stop {
    fn from(error: Error) -> Stop {
        Stop::Failed(error)
    }
}

/// The keys of `this-machine.toml` that `bench` needs. The scripts read the others.
#[derive(Deserialize)]
struct ThisMachine {
    work_dir: PathBuf,
    datasets_dir: PathBuf,
    postgres_bin: PathBuf,
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(code) => code,
        Err(Stop::Usage(why)) => {
            eprintln!("bench: {why}");
            ExitCode::from(2)
        }
        Err(Stop::Failed(error)) => {
            eprintln!("bench: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(command: Command) -> Result<ExitCode, Stop> {
    match command {
        Command::List => {
            for run in runs::RUNS {
                println!("{:<10} {}", run.name, run.about);
            }
        }
        Command::Run {
            name,
            seed,
            scale,
            runs,
            rehearsal,
        } => {
            let def = find(&name)?;
            let root = repo_root(Path::new("."))?;
            let machine = this_machine(&root)?.ok_or_else(|| missing(&root, THIS_MACHINE))?;
            let facts = root.join(FACTS);
            let args = RunArgs {
                seed,
                scale,
                runs,
                rehearsal,
                work_dir: machine.work_dir,
                datasets_dir: machine.datasets_dir,
                out_dir: root.join("lab/results"),
                postgres_bin: machine.postgres_bin,
                machine: Machine::read(&facts)?,
            };
            Progress::check(&args)?;
            for file in (def.run)(&args)? {
                println!("{}", file.display());
            }
        }
        Command::Report { files } => {
            print!("{}", report::markdown(&read_all(&files)?, report::OURS)?);
        }
        Command::Compare { before, after } => {
            compare_files(&RunRecord::read(&before)?, &RunRecord::read(&after)?)?;
        }
        Command::Judge { name, files } => {
            let judge = find(&name)?
                .judge
                .ok_or_else(|| Stop::Usage(format!("run `{name}` has no gate to judge")))?;
            let verdict = judge(&read_all(&files)?)?;
            print!("{}", verdict_text(&verdict));
            if !verdict.passed() {
                return Ok(ExitCode::from(NOT_A_PASS));
            }
        }
        Command::Dataset(Dataset::Verify { name }) => {
            let root = repo_root(Path::new("."))?;
            let manifest = DatasetManifest::load(&name)?;
            let datasets = match this_machine(&root)? {
                Some(machine) => machine.datasets_dir,
                None => root.join(DATASET_FILES),
            };
            let files = manifest.verify(&datasets.join(&manifest.name))?;
            for file in &files {
                println!("{}", file.display());
            }
            println!("{name}: {} files match the manifest", files.len());
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn find(name: &str) -> Result<&'static runs::RunDef, Stop> {
    runs::find(name).ok_or_else(|| Stop::Usage(format!("no run `{name}`; `bench list` names them")))
}

/// `this-machine.toml`, with relative folders taken from the repository; `None` without one.
fn this_machine(root: &Path) -> Result<Option<ThisMachine>, Stop> {
    let path = root.join(THIS_MACHINE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(Stop::Failed(Error::Io {
                op: "read",
                path: path.display().to_string(),
                kind: e.kind(),
            }));
        }
    };
    let invalid =
        |why: &str| Stop::Failed(Error::InvalidArgument(format!("{}: {why}", path.display())));
    let mut machine: ThisMachine = toml::from_str(&text)
        .map_err(|_| invalid("work_dir, datasets_dir and postgres_bin must be set"))?;
    for dir in [
        &mut machine.work_dir,
        &mut machine.datasets_dir,
        &mut machine.postgres_bin,
    ] {
        if dir.as_os_str().is_empty() {
            return Err(invalid(
                "work_dir, datasets_dir and postgres_bin must not be empty",
            ));
        }
        *dir = root.join(dir.as_path());
    }
    Ok(Some(machine))
}

fn missing(root: &Path, file: &str) -> Stop {
    Stop::Failed(Error::InvalidArgument(format!(
        "{} is missing: a run needs this machine's facts (lab/README.md)",
        root.join(file).display()
    )))
}

fn read_all(files: &[PathBuf]) -> Result<Vec<RunRecord>, Stop> {
    let records = files.iter().map(|file| RunRecord::read(file));
    Ok(records.collect::<base::Result<_>>()?)
}

/// Every metric both files hold, by name and system.
fn compare_files(before: &RunRecord, after: &RunRecord) -> Result<(), Stop> {
    let mut compared = 0;
    for new in &after.metrics {
        let same = |old: &&bench::record::Metric| old.name == new.name && old.system == new.system;
        let Some(old) = before.metrics.iter().find(same) else {
            continue;
        };
        let c = compare::compare(old, new)?;
        let interval = match (c.low, c.high) {
            (Some(low), Some(high)) => format!(" ({low:.3} to {high:.3})"),
            _ => String::new(),
        };
        println!(
            "{} {}: {:?}, ratio {:.3}{interval}",
            new.system, new.name, c.change, c.ratio
        );
        compared += 1;
    }
    if compared == 0 {
        return Err(Stop::Failed(Error::InvalidArgument(
            "the two files share no metric".into(),
        )));
    }
    Ok(())
}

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
    use bench::runs::Condition;
    use clap::CommandFactory;

    #[test]
    fn the_command_line_is_well_formed() {
        Cli::command().debug_assert();
    }

    #[test]
    fn no_runs_is_wrong_use() {
        let parsed = Cli::try_parse_from(["bench", "run", "baseline", "--runs", "0"]);
        assert_eq!(parsed.err().map(|e| e.exit_code()), Some(2));
    }

    #[test]
    fn a_verdict_shows_every_condition_and_block() {
        let verdict = Verdict {
            gate: "gate 9".into(),
            conditions: vec![Condition {
                dataset: "chat".into(),
                rule: "size".into(),
                measured: None,
                limit: 1.5,
                unit: "bytes".into(),
                passed: false,
            }],
            blocked: vec!["no signature".into()],
        };
        let text = verdict_text(&verdict);
        assert!(text.starts_with("gate 9: NOT A PASS\n"), "{text}");
        assert!(
            text.contains("FAIL  chat  size: not measured against 1.5 bytes"),
            "{text}"
        );
        assert!(text.contains("blocked: no signature"), "{text}");
    }
}
