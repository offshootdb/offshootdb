//! `cargo xtask golden`: compare a crate's golden files, or add the files of a new version. A
//! golden file is never replaced.

use crate::cargo_out::{self, TestLog};
use crate::{Outcome, Stop, Workspace, cannot_run, check, git, verdict};
use std::path::Path;

#[derive(clap::Args)]
pub struct Args {
    /// The crate whose golden_* tests run
    #[arg(value_name = "CRATE")]
    krate: String,
    /// Compare new output with the stored files
    #[arg(long, required_unless_present = "write", conflicts_with = "write")]
    check: bool,
    /// Add the missing files under golden/v<N>/
    #[arg(long, value_name = "vN")]
    write: Option<String>,
}

/// The files under `folder` that git shows as changed or deleted, against the last commit and
/// against the merge base with origin/main.
fn changed(root: &Path, folder: &str) -> Result<Vec<String>, Stop> {
    let cannot_tell = || Stop("git cannot say whether a golden file was changed".into());
    let status = git(
        root,
        &[
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--",
            folder,
        ],
    )
    .ok_or_else(cannot_tell)?;
    let mut changed: Vec<String> = status
        .lines()
        .filter(|line| {
            line.get(..2)
                .is_some_and(|xy| xy.contains(['M', 'D', 'R', 'T', 'U']))
        })
        .map(str::to_owned)
        .collect();
    if let Some(base) = git(root, &["merge-base", "HEAD", "origin/main"]) {
        let diff = git(
            root,
            &["diff", "--name-status", "--no-renames", &base, "--", folder],
        )
        .ok_or_else(cannot_tell)?;
        changed.extend(
            diff.lines()
                .filter(|line| line.starts_with(['M', 'D', 'T']))
                .map(str::to_owned),
        );
    }
    Ok(changed)
}

pub fn run(root: &Path, args: &Args) -> Outcome {
    let ws = Workspace::load(root)?;
    let krate = ws.get(&args.krate)?;
    let files = krate.tests("golden_");
    if files.is_empty() {
        return Err(Stop(format!("{} has no tests/golden_*.rs", krate.name)));
    }
    let mut test = check::test_command(root, krate, &krate.check_features());
    for file in &files {
        test.args(["--test", file]);
    }
    if let Some(version) = &args.write {
        let digits = version.strip_prefix('v').unwrap_or_default();
        if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
            return Err(Stop(format!(
                "--write takes v1, v2 and so on, not {version}"
            )));
        }
        let folder = krate.dir.join("golden").join(version);
        let folder = folder
            .strip_prefix(root)
            .unwrap_or(&folder)
            .to_string_lossy()
            .into_owned();
        let changed = changed(root, &folder)?;
        if !changed.is_empty() {
            println!("golden files are never replaced; git shows in {folder}:");
            changed.iter().for_each(|line| println!("  {line}"));
            println!("GOLDEN WRITE REFUSED");
            return Ok(verdict(false));
        }
        test.env("GOLDEN_WRITE", version);
    }
    let mut log = TestLog::default();
    let status = cargo_out::run(&mut test, &mut log).map_err(|e| cannot_run(&test, &e))?;
    if status.success() && log.ran() == 0 {
        println!("golden {}: no test ran", krate.name);
    }
    Ok(verdict(status.success() && log.ran() > 0))
}
