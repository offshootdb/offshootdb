//! The scripts of `lab/machine`: their tests against a pretend machine, the shape of what
//! `facts.sh` writes, `shellcheck`, and on Linux the memory limit itself.

// Tests are exempt from the ban of contracts A3.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use bench::record::Machine;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn scripts() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lab/machine")
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// The files of `dir` that end in `.sh`, or every file when `all` is true.
fn files(dir: &Path, all: bool) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file() && (all || path.extension().is_some_and(|e| e == "sh")))
        .collect();
    found.sort();
    found
}

#[test]
fn the_scripts_pass_their_tests_on_the_pretend_machine() {
    let output = Command::new("bash")
        .arg(scripts().join("tests/run.sh"))
        .output()
        .unwrap();
    assert!(output.status.success(), "tests/run.sh:\n{}", text(&output));
}

/// Every name of every object in `value`, as a path such as `drives.model`.
fn names(value: &Value, at: &str, into: &mut BTreeSet<String>) {
    match value {
        Value::Object(fields) => {
            for (name, value) in fields {
                let path = format!("{at}.{name}");
                names(value, &path, into);
                into.insert(path);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| names(item, at, into)),
        _ => {}
    }
}

/// `tests/run.sh` checks that `facts.sh` writes this file. Here the file has to be a `Machine`,
/// so that a field renamed on either side fails.
#[test]
fn what_facts_sh_writes_is_a_machine() {
    let path = scripts().join("tests/fixtures/facts-expected.json");
    let written = fs::read_to_string(path).unwrap();
    let machine: Machine = serde_json::from_str(&written).unwrap();
    // A missing optional field reads as none, so the names are compared as well.
    let mut in_the_file = BTreeSet::new();
    names(
        &serde_json::from_str(&written).unwrap(),
        "",
        &mut in_the_file,
    );
    let mut in_the_type = BTreeSet::new();
    names(
        &serde_json::to_value(&machine).unwrap(),
        "",
        &mut in_the_type,
    );
    assert_eq!(in_the_file, in_the_type);
    // With all of these present, every name of `Drive` and `Fio` was compared too.
    assert!(!machine.drives.is_empty());
    assert!(machine.turbo.is_some());
    assert!(machine.fio.is_some());
}

#[test]
fn shellcheck_finds_nothing() {
    match Command::new("shellcheck").arg("--version").output() {
        Err(e) if e.kind() == ErrorKind::NotFound => {
            // Written to the handle itself, which the test harness does not capture.
            let _ = writeln!(
                std::io::stderr(),
                "SKIPPED shellcheck_finds_nothing: shellcheck is not installed"
            );
            return;
        }
        other => assert!(other.unwrap().status.success(), "shellcheck --version"),
    }
    let mut all = files(&scripts(), false);
    assert_eq!(all.len(), 5, "{all:?}");
    all.push(scripts().join("tests/run.sh"));
    all.extend(files(&scripts().join("tests/fixtures/bin"), true));
    let output = Command::new("shellcheck").args(&all).output().unwrap();
    assert!(output.status.success(), "{}", text(&output));
}

/// Needs a systemd user manager, as the lab user has after `setup.sh`.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs a Linux memory cgroup")]
fn a_program_that_touches_100_mb_is_killed_in_64_mb() {
    // `dd` reads into one buffer of the size of its block, which touches all of it.
    let run = |limit: &[&str]| {
        Command::new("bash")
            .arg(scripts().join("run-in-64m.sh"))
            .args(limit)
            .args([
                "--",
                "dd",
                "if=/dev/zero",
                "of=/dev/null",
                "bs=100M",
                "count=1",
            ])
            .output()
            .unwrap()
    };
    let killed = run(&[]);
    assert_eq!(killed.status.code(), Some(137), "{}", text(&killed));
    let report = text(&killed);
    assert!(report.contains(" oom_kill="), "{report}");
    assert!(!report.contains(" oom_kill=0"), "{report}");
    // With room for it, the same program ends well: the limit was what killed it.
    let fits = run(&["--mb", "256"]);
    assert_eq!(fits.status.code(), Some(0), "{}", text(&fits));
    assert!(text(&fits).contains(" oom_kill=0"), "{}", text(&fits));
}
