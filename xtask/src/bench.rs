//! `cargo xtask bench`: one criterion group, compared with a saved run. The numbers compare two
//! versions on one machine and nothing more (contracts A8).

use crate::{
    Crate, Outcome, Stop, Workspace, add_features, cannot_run, cargo, code_of, git, run_status,
    rust_files, verdict,
};
use std::path::Path;
use std::process::{Command, Stdio};

/// The saved run that a plain `bench <name>` compares with.
const BASELINE: &str = "before";

#[derive(clap::Args)]
pub struct Args {
    /// A criterion group in one of crates/*/benches/*.rs
    name: String,
    /// Save the result under this name instead of comparing
    #[arg(long, value_name = "BASELINE")]
    save: Option<String>,
}

fn plain(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// The one crate and bench file with `benchmark_group("<name>")`.
fn find<'a>(ws: &'a Workspace, name: &str) -> Result<(&'a Crate, String), Stop> {
    let call = format!("benchmark_group(\"{name}\")");
    let mut found = Vec::new();
    for krate in &ws.crates {
        let benches = krate.dir.join("benches");
        for file in rust_files(&benches) {
            let code = code_of(&benches.join(format!("{file}.rs")));
            let packed: String = code.chars().filter(|c| !c.is_whitespace()).collect();
            if packed.contains(&call) {
                found.push((krate, file));
            }
        }
    }
    if found.len() > 1 {
        let files: Vec<String> = found
            .iter()
            .map(|(c, f)| format!("{}/benches/{f}.rs", c.name))
            .collect();
        return Err(Stop(format!(
            "bench group {name} is in {}; names must be unique",
            files.join(" and ")
        )));
    }
    found.pop().ok_or_else(|| {
        Stop(format!(
            "no bench group {name}: no crates/*/benches/*.rs calls benchmark_group(\"{name}\")"
        ))
    })
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (output.status.success() && !text.is_empty()).then_some(text)
}

/// The value of the first `key : value` line of a file under /proc.
fn proc_value(file: &str, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    let line = text.lines().find(|l| l.starts_with(key))?;
    Some(line.split_once(':')?.1.trim().to_owned())
}

fn machine() -> String {
    let (cpu, memory) = if cfg!(target_os = "macos") {
        let bytes = output("sysctl", &["-n", "hw.memsize"]).and_then(|b| b.parse::<u64>().ok());
        (
            output("sysctl", &["-n", "machdep.cpu.brand_string"]),
            bytes.map(|b| format!("{} GiB", b >> 30)),
        )
    } else {
        (
            proc_value("/proc/cpuinfo", "model name"),
            proc_value("/proc/meminfo", "MemTotal"),
        )
    };
    let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
    format!(
        "{}, {cores} cores, {}",
        cpu.unwrap_or_else(|| "unnamed CPU".into()),
        memory.unwrap_or_else(|| "unknown memory".into())
    )
}

fn print_conditions(root: &Path) {
    let system = output("uname", &["-srm"]).unwrap_or_else(|| "unknown".into());
    let commit = git(root, &["rev-parse", "HEAD"]).unwrap_or_else(|| "unknown".into());
    let dirty = match git(root, &["status", "--porcelain"]) {
        Some(changes) if changes.is_empty() => "no",
        Some(_) => "yes",
        None => "unknown",
    };
    println!("machine: {}", machine());
    println!("system:  {system}");
    println!("commit:  {commit}");
    println!("dirty:   {dirty}");
}

pub fn run(root: &Path, args: &Args) -> Outcome {
    let ws = Workspace::load(root)?;
    if !plain(&args.name) || !args.save.as_deref().is_none_or(plain) {
        return Err(Stop("names hold letters, digits, - and _ only".into()));
    }
    let (krate, file) = find(&ws, &args.name)?;
    print_conditions(root);
    // Criterion's filter is a regular expression over `group/function/value`.
    let filter = format!("^{}(/|$)", args.name);
    let bench = || {
        let mut command = cargo(root);
        command.args(["bench", "-p", &krate.name]);
        add_features(&mut command, &krate.check_features());
        command.args(["--bench", &file, "--", &filter]);
        command
    };

    // A group without benchmarks would end well while measuring nothing.
    let mut list = bench();
    let listed = list
        .arg("--list")
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| cannot_run(&list, &e))?;
    if !listed.status.success() {
        return Ok(verdict(false));
    }
    let listed = String::from_utf8_lossy(&listed.stdout);
    if !listed.lines().any(|line| line.ends_with(": benchmark")) {
        println!("bench {}: the group holds no benchmark", args.name);
        return Ok(verdict(false));
    }

    let mut command = bench();
    match &args.save {
        Some(name) => command.args(["--save-baseline", name]),
        None => command.args(["--baseline-lenient", BASELINE]),
    };
    Ok(verdict(run_status(&mut command)?.success()))
}
