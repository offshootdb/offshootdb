//! `cargo xtask fuzz`: real fuzzing on nightly Rust, and which targets there are. The targets are
//! the `[[bin]]`s of `fuzz/Cargo.toml`.

use crate::{Crate, Outcome, Stop, Workspace, code_of, read_table, require, run_status, verdict};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

/// libFuzzer's memory limit in MB, and its time limit for one input in seconds.
const RSS_LIMIT_MB: u64 = 2048;
const INPUT_TIMEOUT_SECS: u64 = 10;
const FUZZ_INSTALL: &str = "cargo install --locked cargo-fuzz --version 0.13.2";

#[derive(clap::Args)]
pub struct Args {
    /// The target to fuzz
    #[arg(required_unless_present = "list", requires = "secs")]
    target: Option<String>,
    /// How long to fuzz
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    secs: Option<u64>,
    /// Print the targets
    #[arg(long, conflicts_with_all = ["target", "secs"])]
    list: bool,
}

pub fn targets(root: &Path) -> Result<Vec<String>, Stop> {
    let manifest = root.join("fuzz/Cargo.toml");
    if !manifest.is_file() {
        return Ok(Vec::new());
    }
    let table = read_table(&manifest)?;
    let bins = table.get("bin").and_then(|b| b.as_array());
    Ok(bins
        .into_iter()
        .flatten()
        .filter_map(|bin| bin.get("name")?.as_str().map(str::to_owned))
        .collect())
}

pub fn check_target(targets: &[String], name: &str) -> Result<(), Stop> {
    if targets.iter().any(|t| t == name) {
        return Ok(());
    }
    Err(Stop(format!(
        "no fuzz target {name}; fuzz/Cargo.toml has {}",
        targets.join(", ")
    )))
}

fn has_word(code: &str, word: &str) -> bool {
    code.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|w| w == word)
}

/// The crates whose `tests/fuzz_quick.rs` names the target.
pub fn quick_crates<'a>(ws: &'a Workspace, target: &str) -> Vec<&'a Crate> {
    ws.crates
        .iter()
        .filter(|c| has_word(&code_of(&c.dir.join("tests/fuzz_quick.rs")), target))
        .collect()
}

/// The targets of each group: a group is the crate whose `src/fuzz.rs` holds the function.
fn groups(ws: &Workspace) -> Result<BTreeMap<String, Vec<String>>, Stop> {
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for target in targets(&ws.root)? {
        let function = format!("fn {target}(");
        let group = ws
            .crates
            .iter()
            .find(|c| code_of(&c.dir.join("src/fuzz.rs")).contains(&function))
            .map_or("other", |c| c.name.as_str());
        groups.entry(group.to_owned()).or_default().push(target);
    }
    Ok(groups)
}

/// A JSON list of plain names, for the workflow's matrix.
pub fn json_list(names: &[String]) -> Result<String, Stop> {
    let plain = |n: &&String| {
        n.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    };
    if let Some(odd) = names.iter().find(|n| !plain(n)) {
        return Err(Stop(format!("{odd:?} is not a plain name")));
    }
    let quoted: Vec<String> = names.iter().map(|n| format!("\"{n}\"")).collect();
    Ok(format!("[{}]", quoted.join(",")))
}

/// `cargo xtask nightly groups`.
pub fn print_groups(root: &Path) -> Outcome {
    let ws = Workspace::load(root)?;
    let names: Vec<String> = groups(&ws)?.into_keys().collect();
    println!("{}", json_list(&names)?);
    Ok(verdict(true))
}

/// Drops what `cargo run` hands to its children and would override another toolchain's choice.
fn leave_toolchain(command: &mut Command) {
    for variable in [
        "RUSTUP_TOOLCHAIN",
        "RUSTUP_TOOLCHAIN_SOURCE",
        "CARGO",
        "RUSTC",
        "RUSTDOC",
    ] {
        command.env_remove(variable);
    }
}

/// `cargo` of the dated nightly, run in `root`.
pub fn nightly_cargo(root: &Path, channel: &str) -> Command {
    let mut command = Command::new("rustup");
    command.args(["run", channel, "cargo"]).current_dir(root);
    leave_toolchain(&mut command);
    command
}

/// The nightly that `fuzz/rust-toolchain.toml` pins, if it is installed.
pub fn require_nightly(root: &Path) -> Result<String, Stop> {
    let table = read_table(&root.join("fuzz/rust-toolchain.toml"))?;
    let channel = table
        .get("toolchain")
        .and_then(|t| t.get("channel"))
        .and_then(|c| c.as_str())
        .ok_or_else(|| Stop("fuzz/rust-toolchain.toml names no channel".into()))?;
    let installed = Command::new("rustup")
        .args(["toolchain", "list"])
        .output()
        .map_err(|e| Stop(format!("rustup does not run ({e}); see https://rustup.rs")))?;
    let installed = String::from_utf8_lossy(&installed.stdout);
    if !installed.lines().any(|line| line.starts_with(channel)) {
        return Err(Stop(format!(
            "{channel} is missing; install it with: rustup toolchain install {channel} --component miri,rust-src"
        )));
    }
    Ok(channel.to_owned())
}

fn require_tools(root: &Path) -> Result<(), Stop> {
    require_nightly(root)?;
    require("cargo", &["fuzz", "--version"], FUZZ_INSTALL)
}

fn fuzz_one(root: &Path, target: &str, secs: u64) -> Result<bool, Stop> {
    let mut command = Command::new("cargo");
    command
        .current_dir(root.join("fuzz"))
        .args(["fuzz", "run", target, "--"])
        .arg(format!("-max_total_time={secs}"))
        .arg(format!("-rss_limit_mb={RSS_LIMIT_MB}"))
        .arg(format!("-timeout={INPUT_TIMEOUT_SECS}"));
    leave_toolchain(&mut command);
    Ok(run_status(&mut command)?.success())
}

pub fn run(root: &Path, args: &Args) -> Outcome {
    let targets = targets(root)?;
    let (Some(target), Some(secs)) = (&args.target, args.secs) else {
        targets.iter().for_each(|t| println!("{t}"));
        return Ok(verdict(true));
    };
    check_target(&targets, target)?;
    require_tools(root)?;
    Ok(verdict(fuzz_one(root, target, secs)?))
}

/// `cargo xtask nightly fuzz`: every target of the group, the time split among them.
pub fn run_group(root: &Path, group: &str, secs: u64) -> Outcome {
    let ws = Workspace::load(root)?;
    let groups = groups(&ws)?;
    let Some(targets) = groups.get(group) else {
        return Err(Stop(format!("no fuzz target group {group}")));
    };
    require_tools(root)?;
    let each = (secs / targets.len() as u64).max(1);
    let mut failed = Vec::new();
    for target in targets {
        println!("\n== fuzz {target} for {each} seconds");
        if !fuzz_one(root, target, each)? {
            failed.push(target.as_str());
        }
    }
    if failed.is_empty() {
        println!("FUZZ PASSED");
    } else {
        println!("FUZZ FAILED: {}", failed.join(", "));
    }
    Ok(verdict(failed.is_empty()))
}
