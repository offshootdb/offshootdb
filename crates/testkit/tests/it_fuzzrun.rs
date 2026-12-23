//! The fuzz runner: a planted panic and a planted endless loop are found, written and replayed
//! by the printed line.

// Tests start processes, read variables and use files (contracts A3).
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
use testkit::fuzzrun::quick;

/// Set in a child process: the test then fuzzes its planted target.
const PLANT: &str = "IT_FUZZRUN_PLANT";

fn planted() -> bool {
    std::env::var_os(PLANT).is_some()
}

/// A folder that looks like a workspace to the runner, so that nothing lands in the real one.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("fuzz")).unwrap();
    std::fs::write(dir.join("fuzz/Cargo.toml"), "").unwrap();
    dir
}

/// This test binary again, running one test with `root` as its workspace.
fn child(test: &str, root: &Path) -> Output {
    Command::new(std::env::current_exe().unwrap())
        .args([test, "--exact", "--nocapture"])
        .env("CARGO_MANIFEST_DIR", root)
        .env(PLANT, "1")
        .env_remove("FUZZ_INPUT")
        .output()
        .unwrap()
}

/// A printed line as a person would paste it.
fn paste(line: &str) -> Output {
    Command::new("sh")
        .args(["-c", line])
        .env(PLANT, "1")
        .output()
        .unwrap()
}

fn text(output: &Output) -> String {
    let out = String::from_utf8_lossy(&output.stdout);
    let err = String::from_utf8_lossy(&output.stderr);
    format!("{out}\n{err}")
}

/// The replay line of a failed run and the input it names, checked against each other.
fn failure(output: &str, root: &Path, target: &str, test: &str) -> (String, Vec<u8>) {
    let line = output.lines().find(|line| line.starts_with("FUZZ_INPUT="));
    let line = line.unwrap_or_else(|| panic!("no replay line in:\n{output}"));
    let path = output.lines().find_map(|line| line.strip_prefix("input: "));
    let path = Path::new(path.unwrap_or_else(|| panic!("no input path in:\n{output}")));
    assert_eq!(path.parent(), Some(&*root.join("target/fuzz-failures")));
    let name = path.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with(&format!("{target}-")), "{name}");
    let end = format!(" cargo test -p testkit --test it_fuzzrun {test} -- --exact --nocapture");
    assert!(
        line.contains(path.to_str().unwrap()) && line.ends_with(&end),
        "{line}"
    );
    (line.to_owned(), std::fs::read(path).unwrap())
}

fn panics_on_byte_three(data: &[u8]) {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, SeqCst) + 1;
    assert!(data.get(3) != Some(&0xFF), "planted, on call {call}");
}

fn loops_on_byte_three(data: &[u8]) {
    if data.get(3) == Some(&0xFF) {
        loop {
            std::hint::spin_loop();
        }
    }
}

#[test]
fn a_planted_panic_is_found_written_and_replayed() {
    let test = "a_planted_panic_is_found_written_and_replayed";
    if planted() {
        quick("planted_panic", panics_on_byte_three);
        return;
    }
    let root = scratch("fuzz-panic");
    let first = child(test, &root);
    let output = text(&first);
    assert!(!first.status.success(), "{output}");
    assert!(
        output.contains("fuzz target planted_panic panicked: planted"),
        "{output}"
    );
    let (line, input) = failure(&output, &root, "planted_panic", test);
    assert_eq!(input.get(3), Some(&0xFF));

    // The line runs that one input, and writes no second copy of it.
    let again = paste(&line);
    let replayed = text(&again);
    assert!(!again.status.success(), "{replayed}");
    assert!(replayed.contains("planted, on call 1\n"), "{replayed}");
    assert!(replayed.contains(&line), "{replayed}");
}

#[test]
fn a_planted_endless_loop_is_reported_as_a_hang() {
    let test = "a_planted_endless_loop_is_reported_as_a_hang";
    if planted() {
        quick("planted_hang", loops_on_byte_three);
        return;
    }
    let root = scratch("fuzz-hang");
    let first = child(test, &root);
    let output = text(&first);
    assert_eq!(first.status.code(), Some(101), "{output}");
    assert!(
        output.contains("fuzz target planted_hang: a hang"),
        "{output}"
    );
    let (line, input) = failure(&output, &root, "planted_hang", test);
    assert_eq!(input.get(3), Some(&0xFF));

    // Without `--nocapture` the report must still come out of the dying process.
    let again = paste(&line.replace(" --nocapture", ""));
    let replayed = text(&again);
    assert!(!again.status.success(), "{replayed}");
    assert!(replayed.contains("a hang"), "{replayed}");
}

static CALLS: AtomicUsize = AtomicUsize::new(0);
static DIGEST: AtomicU64 = AtomicU64::new(0);
static LONGEST: AtomicUsize = AtomicUsize::new(0);
static FIRST: AtomicU64 = AtomicU64::new(0);

/// Notes how many inputs it was given, which came first and what they all were.
fn records(data: &[u8]) {
    let call = CALLS.fetch_add(1, SeqCst);
    if call < 2 {
        let start = data.first().map_or(0, |&b| u64::from(b));
        FIRST.fetch_add(start << (8 * call), SeqCst);
    }
    LONGEST.fetch_max(data.len(), SeqCst);
    let mut digest = DIGEST.load(SeqCst).rotate_left(5) ^ data.len() as u64;
    for &byte in data {
        digest = digest.rotate_left(8) ^ u64::from(byte);
    }
    DIGEST.store(digest, SeqCst);
}

#[test]
fn the_corpus_comes_first_and_then_20_000_fixed_inputs() {
    let test = "the_corpus_comes_first_and_then_20_000_fixed_inputs";
    if planted() {
        quick("records", records);
        println!(
            "calls {} first {:x} longest {} digest {}",
            CALLS.load(SeqCst),
            FIRST.load(SeqCst),
            LONGEST.load(SeqCst),
            DIGEST.load(SeqCst)
        );
        return;
    }
    let summary = |root: &Path| {
        let output = child(test, root);
        let output = text(&output);
        let line = output.lines().find_map(|l| l.split_once("calls "));
        line.unwrap_or_else(|| panic!("{output}")).1.to_owned()
    };

    // No corpus folder at all.
    let empty = scratch("fuzz-empty");
    let without = summary(&empty);
    assert!(without.starts_with("20000 first "), "{without}");
    assert_eq!(summary(&empty), without, "the inputs changed between runs");

    // Two corpus files, replayed in the order of their names.
    let root = scratch("fuzz-corpus");
    let corpus = root.join("fuzz/corpus/records");
    std::fs::create_dir_all(corpus.join("a-folder")).unwrap();
    std::fs::write(corpus.join("b"), [0x22; 100]).unwrap();
    std::fs::write(corpus.join("a"), [0x11]).unwrap();
    let with = summary(&root);
    assert!(with.starts_with("20002 first 2211 "), "{with}");
    assert!(
        !root.join("target").exists(),
        "a passing run writes nothing"
    );

    let longest: usize = with.split(' ').nth(4).unwrap().parse().unwrap();
    assert!((32 * 1024..=64 * 1024).contains(&longest), "{with}");
}
