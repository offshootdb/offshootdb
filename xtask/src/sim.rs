//! `cargo xtask sim`: more seeds of one crash suite, or the replay of one seed. The suite `x` is
//! the one file `crates/*/tests/crash_x.rs`.

use crate::cargo_out::{self, TestLog};
use crate::{Crate, Outcome, Stop, Workspace, cannot_run, check, fuzz, verdict};
use std::path::Path;

#[derive(clap::Args)]
#[command(group = clap::ArgGroup::new("which").required(true).args(["seeds", "seed"]))]
pub struct Args {
    /// The crash suite
    suite: String,
    /// Run this many seeds
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    seeds: Option<u64>,
    /// Replay this one seed and print its trace
    #[arg(long)]
    seed: Option<u64>,
    /// The first seed of --seeds
    #[arg(long, requires = "seeds")]
    start: Option<u64>,
}

/// Every crash suite with the crate that holds it.
pub fn all(ws: &Workspace) -> Vec<(String, &Crate)> {
    ws.crates
        .iter()
        .flat_map(|c| {
            c.tests("crash_").into_iter().map(move |file| {
                let suite = file.strip_prefix("crash_").unwrap_or(&file).to_owned();
                (suite, c)
            })
        })
        .collect()
}

pub fn find<'a>(ws: &'a Workspace, suite: &str) -> Result<&'a Crate, Stop> {
    let holders: Vec<&Crate> = all(ws)
        .into_iter()
        .filter(|(name, _)| name == suite)
        .map(|(_, krate)| krate)
        .collect();
    match holders.as_slice() {
        [one] => Ok(one),
        [] => Err(Stop(format!(
            "no crash suite {suite}: there is no crates/*/tests/crash_{suite}.rs"
        ))),
        many => {
            let names: Vec<&str> = many.iter().map(|c| c.name.as_str()).collect();
            Err(Stop(format!(
                "two crash suites are named {suite}: in {}",
                names.join(" and ")
            )))
        }
    }
}

pub fn run(root: &Path, args: &Args) -> Outcome {
    let ws = Workspace::load(root)?;
    let krate = find(&ws, &args.suite)?;
    let mut test = check::test_command(root, krate, &krate.check_features());
    test.args(["--test", &format!("crash_{}", args.suite)]);
    if let Some(seed) = args.seed {
        test.env_remove("TEST_SEEDS")
            .env("TEST_SEED", seed.to_string())
            .env("TEST_TRACE", "1");
        // One thread, so the traces of two tests do not mix and a replay reads the same.
        test.args(["--", "--nocapture", "--test-threads=1"]);
    }
    if let Some(seeds) = args.seeds {
        test.env("TEST_SEEDS", seeds.to_string());
    }
    if let Some(start) = args.start {
        test.env("TEST_SEED_START", start.to_string());
    }
    let mut log = TestLog::default();
    let status = cargo_out::run(&mut test, &mut log).map_err(|e| cannot_run(&test, &e))?;
    if !status.success() {
        println!(
            "sim {0} failed; replay one seed with: cargo xtask sim {0} --seed <n>",
            args.suite
        );
    } else if log.ran() == 0 {
        println!("sim {}: no test ran", args.suite);
    }
    Ok(verdict(status.success() && log.ran() > 0))
}

/// `cargo xtask nightly suites`.
pub fn print_suites(root: &Path) -> Outcome {
    let ws = Workspace::load(root)?;
    let mut names: Vec<String> = all(&ws).into_iter().map(|(suite, _)| suite).collect();
    names.sort();
    names.dedup();
    println!("{}", fuzz::json_list(&names)?);
    Ok(verdict(true))
}
