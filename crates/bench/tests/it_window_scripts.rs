//! The scripts of the rental windows and of the long run: their tests against pretend machines,
//! and `shellcheck`.

// Tests are exempt from the ban of contracts A3.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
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
fn the_window_scripts_pass_their_tests_on_pretend_machines() {
    let tests = files(&repo().join("lab/window/tests"), false);
    assert!(!tests.is_empty(), "lab/window/tests holds no script");
    for script in tests {
        let output = Command::new("bash").arg(&script).output().unwrap();
        assert!(
            output.status.success(),
            "{}:\n{}",
            script.display(),
            text(&output)
        );
    }
}

#[test]
fn shellcheck_finds_nothing_in_the_window_scripts() {
    match Command::new("shellcheck").arg("--version").output() {
        Err(e) if e.kind() == ErrorKind::NotFound => {
            // Written to the handle itself, which the test harness does not capture.
            let _ = writeln!(
                std::io::stderr(),
                "SKIPPED shellcheck_finds_nothing_in_the_window_scripts: shellcheck is not installed"
            );
            return;
        }
        other => assert!(other.unwrap().status.success(), "shellcheck --version"),
    }
    let window = repo().join("lab/window");
    let mut all = files(&window, false);
    assert!(!all.is_empty(), "lab/window holds no script");
    all.extend(files(&window.join("tests"), false));
    all.extend(files(&window.join("tests/fixtures"), false));
    for fakes in ["remote", "machine", "tools"] {
        all.extend(files(&window.join("tests/fixtures").join(fakes), true));
    }
    all.push(repo().join("lab/long-run/run.sh"));
    // From the repository, with paths as `source=` lines name them, so that shellcheck follows.
    let all = all.iter().map(|path| path.strip_prefix(repo()).unwrap());
    let output = Command::new("shellcheck")
        .args(all)
        .current_dir(repo())
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", text(&output));
}
