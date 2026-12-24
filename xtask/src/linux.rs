//! `cargo xtask linux`: run a command on Linux, here or in the local Lima machine.
//!
//! In the machine, build output and temporary files go to its own disk: direct I/O does not work
//! on the folder shared with the host.

use crate::{Outcome, Stop, require, run_status, verdict};
use std::path::Path;
use std::process::{Command, ExitCode, ExitStatus};

/// The machine of docs/decisions/M01-S1.md. `LINUX_VM` names another.
const MACHINE: &str = "dev";

/// Variables of a test run that follow the command into the machine.
pub const PASSED_ON: [&str; 6] = [
    "TEST_SEED",
    "TEST_SEEDS",
    "TEST_SEED_START",
    "TEST_TRACE",
    "KERNELS",
    "MEM_MB",
];

/// `$1` names the target folder; the rest is the command, each word kept as it is.
const SCRIPT: &str =
    r#"export CARGO_TARGET_DIR="$HOME/target-$1" TMPDIR=/var/tmp; shift; exec env -- "$@""#;

#[derive(clap::Args)]
pub struct Args {
    /// The command and its arguments
    #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
    command: Vec<String>,
}

/// 0 and 2 keep their meaning, "command not found" is wrong use, anything else failed.
fn outcome(status: ExitStatus) -> ExitCode {
    match status.code() {
        Some(2 | 127) => ExitCode::from(2),
        _ => verdict(status.success()),
    }
}

pub fn run(root: &Path, args: &Args) -> Outcome {
    forward(root, &args.command)
}

pub fn forward(root: &Path, command: &[String]) -> Outcome {
    if cfg!(target_os = "linux") {
        let (program, args) = command
            .split_first()
            .ok_or_else(|| Stop("no command".into()))?;
        let mut here = Command::new(program);
        here.args(args).current_dir(root);
        return Ok(outcome(run_status(&mut here)?));
    }
    let machine = std::env::var("LINUX_VM").unwrap_or_else(|_| MACHINE.into());
    require("limactl", &["--version"], "brew install lima")?;
    check_running(root, &machine)?;
    // Each checkout keeps its own build output, so two worktrees do not wait for each other.
    let folder: String = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c))
        .collect();
    let mut shell = Command::new("limactl");
    shell
        .args(["shell", "--workdir"])
        .arg(root)
        .args([&machine, "bash", "-lc", SCRIPT, "bash", &folder]);
    for name in PASSED_ON {
        if let Ok(value) = std::env::var(name) {
            shell.arg(format!("{name}={value}"));
        }
    }
    shell.args(command);
    Ok(outcome(run_status(&mut shell)?))
}

fn check_running(root: &Path, machine: &str) -> Result<(), Stop> {
    let listed = Command::new("limactl")
        .args(["list", "--format", "{{.Status}}", machine])
        .output()
        .map_err(|e| Stop(format!("cannot run limactl: {e}")))?;
    let status = String::from_utf8_lossy(&listed.stdout).trim().to_owned();
    if !listed.status.success() || status.is_empty() {
        let parent = root.parent().unwrap_or(root).display();
        return Err(Stop(format!(
            "there is no Linux machine {machine}; create it with: limactl create --name={machine} \
             --cpus=4 --memory=6 --disk=60 --mount=\"{parent}\":w template:ubuntu-24.04"
        )));
    }
    if status != "Running" {
        return Err(Stop(format!(
            "the Linux machine {machine} is {status}; start it with: limactl start {machine}"
        )));
    }
    Ok(())
}
