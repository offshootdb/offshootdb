//! `cargo xtask plan`. Built in M01-S7.

use std::process::ExitCode;

pub fn run(args: &[String]) -> ExitCode {
    let _ = args;
    eprintln!("xtask plan is not built yet: M01-S7 builds it");
    ExitCode::from(2)
}
