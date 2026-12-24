//! The store's record decoder under the quick fuzz runner. Each run is in a child process, with
//! a folder of its own as the workspace: no failing input lands in the real one.

// Tests start processes, read variables and make folders (contracts A3).
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

mod planted;

use planted::store::{Bug, Next, next_record};
use planted::{caught, clean};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use testkit::fuzzrun::quick;

/// Set in a child, to the bug to fuzz with.
const CHILD: &str = "FUZZ_PLANTED_CHILD";

static INPUTS: AtomicUsize = AtomicUsize::new(0);

/// Decodes the bytes as the records of a log, as `open` does.
fn decode(data: &[u8], bug: Bug) {
    INPUTS.fetch_add(1, SeqCst);
    let mut at = 0;
    while let Next::Record(_, _, used) = next_record(&data[at..], bug) {
        at += used;
    }
}

fn correct(data: &[u8]) {
    decode(data, Bug::None);
}

fn off_by_one(data: &[u8]) {
    decode(data, Bug::DecoderOffByOne);
}

/// In a child: fuzzes and gives true. In the test itself: false.
fn is_the_child() -> bool {
    match std::env::var(CHILD).as_deref() {
        Ok("None") => quick("correct_decoder", correct),
        Ok("DecoderOffByOne") => quick("planted_decoder", off_by_one),
        _ => return false,
    }
    println!("decoded {} inputs", INPUTS.load(SeqCst));
    true
}

/// Runs the current test again as a child that fuzzes, and panics with what the runner said
/// when it fails.
fn in_a_child(bug: Bug, _: u64) {
    // It looks like a workspace to the runner. A failing input stays, for the printed line.
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("fuzz-planted");
    std::fs::create_dir_all(root.join("fuzz")).unwrap();
    std::fs::write(root.join("fuzz/Cargo.toml"), "").unwrap();
    let thread = std::thread::current();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([thread.name().unwrap(), "--exact", "--nocapture"])
        .env("CARGO_MANIFEST_DIR", &root)
        .env(CHILD, format!("{bug:?}"))
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        let all = format!("{out}\n{}", String::from_utf8_lossy(&output.stderr));
        let starts = ["fuzz target", "input: ", "FUZZ_INPUT="];
        let said: Vec<&str> = all
            .lines()
            .filter(|line| starts.iter().any(|start| line.starts_with(start)))
            .collect();
        panic!("{}", said.join("\n"));
    }
    // With `FUZZ_INPUT` the child runs that one file.
    if std::env::var_os("FUZZ_INPUT").is_none() {
        assert!(out.contains("decoded 20000 inputs"), "not all ran:\n{out}");
    }
}

#[test]
fn decoder_off_by_one_is_caught() {
    if is_the_child() {
        return;
    }
    let (_, message) = caught(1, Bug::DecoderOffByOne, in_a_child);
    let panicked = "fuzz target planted_decoder panicked";
    assert!(message.starts_with(panicked), "{message}");
    assert!(message.contains("out of range"), "{message}");
}

#[test]
fn the_correct_decoder_survives_20000_inputs() {
    if is_the_child() {
        return;
    }
    clean(1, in_a_child);
}
