//! Developer commands (contracts A5): one set of checks for a slice, a pull request and the
//! nightly run.
//!
//! Exit codes: 0 passed, 1 a check failed, 2 wrong use or a missing tool.

// xtask is exempt from the ban of contracts A3: it runs tools, reads files and times them.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

mod bench;
mod cargo_out;
mod check;
mod fuzz;
mod golden;
mod lab;
mod linux;
mod mem64;
mod name;
mod plan;
mod sim;

use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

/// Variables that change what a test run covers. A check must not take them from the shell.
pub const TEST_KNOBS: [&str; 9] = [
    "TEST_SEED",
    "TEST_SEEDS",
    "TEST_SEED_START",
    "TEST_TRACE",
    "GOLDEN_WRITE",
    "FUZZ_INPUT",
    "PROPTEST_CASES",
    "LOOM_MAX_PREEMPTIONS",
    "LOOM_MAX_BRANCHES",
];

/// Why a command could not run at all: wrong use or a missing tool. Exit code 2.
#[derive(Debug)]
pub struct Stop(pub String);

pub type Outcome = Result<ExitCode, Stop>;

/// 0 when `ok`, else 1.
pub fn verdict(ok: bool) -> ExitCode {
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

#[derive(Parser)]
#[command(name = "xtask", about = "Developer commands")]
struct Cli {
    /// Work on another folder, for tests
    #[arg(long, global = true, hide = true, value_name = "DIR")]
    root: Option<PathBuf>,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Format, clippy, tests, short fuzzing and the licence and name checks
    Check(check::Args),
    /// More crash seeds, or the replay of one
    Sim(sim::Args),
    /// Real fuzzing, on nightly Rust
    Fuzz(fuzz::Args),
    /// One micro-benchmark
    Bench(bench::Args),
    /// Compare or add golden files
    Golden(golden::Args),
    /// Run a command in the local Linux machine
    Linux(linux::Args),
    /// One test inside 64 MB
    Mem64(mem64::Args),
    /// The product name stays in one file
    Name,
    /// Check this plan's files and rebuild its page
    Plan,
    /// A run on the lab machine
    Lab(lab::Args),
    /// What the nightly workflow runs
    #[command(subcommand, hide = true)]
    Nightly(Nightly),
}

#[derive(Subcommand)]
enum Nightly {
    /// The fuzz target groups, as a JSON list
    Groups,
    /// The crash suites, as a JSON list
    Suites,
    /// Real fuzzing of one group, the time split among its targets
    Fuzz {
        #[arg(long)]
        group: String,
        #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
        secs: u64,
    },
    /// The ignored tests
    Slow,
    /// The tests in the `miri` lists, under Miri
    Miri,
    /// All tests under AddressSanitizer
    Asan,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(Stop(why)) => {
            eprintln!("xtask: {why}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Outcome {
    let root = root_folder(cli.root)?;
    match cli.command {
        Commands::Check(args) => check::run(&root, &args),
        Commands::Sim(args) => sim::run(&root, &args),
        Commands::Fuzz(args) => fuzz::run(&root, &args),
        Commands::Bench(args) => bench::run(&root, &args),
        Commands::Golden(args) => golden::run(&root, &args),
        Commands::Linux(args) => linux::run(&root, &args),
        Commands::Mem64(args) => mem64::run(&root, &args),
        Commands::Name => name::run(&root),
        Commands::Plan => plan::run(&root),
        Commands::Lab(args) => lab::run(&root, &args),
        Commands::Nightly(Nightly::Groups) => fuzz::print_groups(&root),
        Commands::Nightly(Nightly::Suites) => sim::print_suites(&root),
        Commands::Nightly(Nightly::Fuzz { group, secs }) => fuzz::run_group(&root, &group, secs),
        Commands::Nightly(Nightly::Slow) => check::slow(&root),
        Commands::Nightly(Nightly::Miri) => check::miri(&root),
        Commands::Nightly(Nightly::Asan) => check::asan(&root),
    }
}

/// `--root`, or else the repository this program was built from.
fn root_folder(given: Option<PathBuf>) -> Result<PathBuf, Stop> {
    let root = match given {
        Some(dir) => dir,
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .ok_or_else(|| Stop("xtask has no parent folder".into()))?
            .to_path_buf(),
    };
    if !root.is_dir() {
        return Err(Stop(format!("{} is not a folder", root.display())));
    }
    std::path::absolute(&root).map_err(|e| Stop(format!("{}: {e}", root.display())))
}

/// One member of the workspace, with its `[package.metadata.check]` lists.
pub struct Crate {
    pub name: String,
    pub dir: PathBuf,
    pub features: Vec<String>,
    pub miri: Vec<String>,
    pub mem64: Vec<String>,
    /// The names in `[features]`.
    pub declared: Vec<String>,
}

impl Crate {
    /// The names of `tests/<prefix>*.rs` without `.rs`, sorted.
    pub fn tests(&self, prefix: &str) -> Vec<String> {
        rust_files(&self.dir.join("tests"))
            .into_iter()
            .filter(|name| name.starts_with(prefix))
            .collect()
    }

    /// The features a command on this crate turns on, as `crate/feature`.
    pub fn check_features(&self) -> Vec<String> {
        self.features
            .iter()
            .map(|feature| format!("{}/{feature}", self.name))
            .collect()
    }
}

/// The names of the `.rs` files directly in `dir`, without `.rs`, sorted.
pub fn rust_files(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            name.strip_suffix(".rs").map(str::to_owned)
        })
        .collect();
    names.sort();
    names
}

pub struct Workspace {
    pub root: PathBuf,
    pub crates: Vec<Crate>,
}

impl Workspace {
    pub fn load(root: &Path) -> Result<Workspace, Stop> {
        let top = read_table(&root.join("Cargo.toml"))?;
        let members = top
            .get("workspace")
            .and_then(|w| w.get("members"))
            .ok_or_else(|| Stop("Cargo.toml has no [workspace] members".into()))?;
        let mut crates = Vec::new();
        for member in strings(Some(members), "workspace.members")? {
            if member.contains('*') {
                return Err(Stop(format!("workspace member {member}: list each crate")));
            }
            let dir = root.join(&member);
            let manifest = read_table(&dir.join("Cargo.toml"))?;
            let name = manifest
                .get("package")
                .and_then(|p| p.get("name"))
                .and_then(|n| n.as_str())
                .ok_or_else(|| Stop(format!("{member}/Cargo.toml has no package name")))?;
            let check = manifest
                .get("package")
                .and_then(|p| p.get("metadata"))
                .and_then(|m| m.get("check"));
            let list = |key: &str| {
                let what = format!("{member}: package.metadata.check.{key}");
                strings(check.and_then(|c| c.get(key)), &what)
            };
            let declared = manifest
                .get("features")
                .and_then(|f| f.as_table())
                .map(|f| f.keys().cloned().collect())
                .unwrap_or_default();
            crates.push(Crate {
                name: name.to_owned(),
                features: list("features")?,
                miri: list("miri")?,
                mem64: list("mem64")?,
                declared,
                dir,
            });
        }
        Ok(Workspace {
            root: root.to_path_buf(),
            crates,
        })
    }

    pub fn get(&self, name: &str) -> Result<&Crate, Stop> {
        self.crates.iter().find(|c| c.name == name).ok_or_else(|| {
            let known: Vec<&str> = self.crates.iter().map(|c| c.name.as_str()).collect();
            Stop(format!(
                "no crate {name}; the workspace has {}",
                known.join(", ")
            ))
        })
    }
}

fn strings(value: Option<&toml::Value>, what: &str) -> Result<Vec<String>, Stop> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let wrong = || Stop(format!("{what} is not a list of strings"));
    value
        .as_array()
        .ok_or_else(wrong)?
        .iter()
        .map(|v| v.as_str().map(str::to_owned).ok_or_else(wrong))
        .collect()
}

pub fn read_table(path: &Path) -> Result<toml::Table, Stop> {
    let text =
        std::fs::read_to_string(path).map_err(|e| Stop(format!("{}: {e}", path.display())))?;
    text.parse()
        .map_err(|e| Stop(format!("{}: {e}", path.display())))
}

/// A source file without its comment lines; empty when it cannot be read.
pub fn code_of(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let code: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect();
    code.join("\n")
}

/// `cargo`, run in `root`.
pub fn cargo(root: &Path) -> Command {
    let mut command = Command::new("cargo");
    command.current_dir(root);
    command
}

/// Adds `--features a,b` unless there are none.
pub fn add_features(command: &mut Command, features: &[String]) {
    if !features.is_empty() {
        command.arg("--features").arg(features.join(","));
    }
}

/// Runs a command with this program's own input and output.
pub fn run_status(command: &mut Command) -> Result<std::process::ExitStatus, Stop> {
    command.status().map_err(|e| cannot_run(command, &e))
}

pub fn cannot_run(command: &Command, error: &std::io::Error) -> Stop {
    Stop(format!(
        "cannot run {}: {error}",
        command.get_program().to_string_lossy()
    ))
}

/// Stops with the install command unless `program args...` succeeds.
pub fn require(program: &str, args: &[&str], install: &str) -> Result<(), Stop> {
    let found = Command::new(program)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if found {
        Ok(())
    } else {
        let what = [&[program], args].concat().join(" ");
        Err(Stop(format!(
            "`{what}` does not run; install it with: {install}"
        )))
    }
}

/// What `git args...` prints in `root`, or `None` when it fails.
pub fn git(root: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_owned()
    })
}
