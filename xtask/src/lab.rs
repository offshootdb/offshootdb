//! `cargo xtask lab`: a measured run on the lab machine, which is the only place for one
//! (contracts A8).

use crate::{Outcome, Stop, cargo, run_status, verdict};
use std::path::Path;
use std::process::ExitCode;

/// Made on the lab machine only, from the example M02 adds. It never enters the repository.
const MACHINE_FILE: &str = "lab/machine/this-machine.toml";

#[derive(clap::Args)]
pub struct Args {
    /// The run, for example `baseline`
    run: String,
    /// More flags for `bench run`
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    flags: Vec<String>,
}

pub fn run(root: &Path, args: &Args) -> Outcome {
    if !root.join(MACHINE_FILE).is_file() {
        return Err(Stop(format!(
            "{MACHINE_FILE} is missing: lab runs are for the lab machine (M02 sets it up)"
        )));
    }
    let mut command = cargo(root);
    command
        .args([
            "run",
            "--release",
            "-p",
            "bench",
            "--features",
            "rivals",
            "--",
            "run",
        ])
        .arg(&args.run)
        .args(&args.flags);
    let status = run_status(&mut command)?;
    // `bench` also exits 3 for a verdict that is not a pass; here that is a failed check.
    Ok(match status.code() {
        Some(2) => ExitCode::from(2),
        _ => verdict(status.success()),
    })
}
