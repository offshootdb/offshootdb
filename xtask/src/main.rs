//! Developer commands (contracts A5). Built in M01-S7.

// xtask is exempt from the ban of contracts A3: it runs tools, reads files and times them.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

mod bench;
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
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "xtask", about = "Developer commands")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Format, clippy, tests, short fuzzing and the licence and name checks
    Check(Rest),
    /// More crash seeds, or the replay of one
    Sim(Rest),
    /// Real fuzzing, on nightly Rust
    Fuzz(Rest),
    /// One micro-benchmark
    Bench(Rest),
    /// Compare or add golden files
    Golden(Rest),
    /// Run a command in the local Linux machine
    Linux(Rest),
    /// One test inside 64 MB
    Mem64(Rest),
    /// The product name stays in one file
    Name(Rest),
    /// Check this plan's files and rebuild its page
    Plan(Rest),
    /// A run on the lab machine
    Lab(Rest),
}

#[derive(clap::Args)]
struct Rest {
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    args: Vec<String>,
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Check(rest) => check::run(&rest.args),
        Command::Sim(rest) => sim::run(&rest.args),
        Command::Fuzz(rest) => fuzz::run(&rest.args),
        Command::Bench(rest) => bench::run(&rest.args),
        Command::Golden(rest) => golden::run(&rest.args),
        Command::Linux(rest) => linux::run(&rest.args),
        Command::Mem64(rest) => mem64::run(&rest.args),
        Command::Name(rest) => name::run(&rest.args),
        Command::Plan(rest) => plan::run(&rest.args),
        Command::Lab(rest) => lab::run(&rest.args),
    }
}
