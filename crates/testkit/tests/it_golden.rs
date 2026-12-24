//! Golden files: written once, never replaced, and compared byte for byte.

// Tests start processes, read variables and use files (contracts A3).
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::panic::catch_unwind;
use std::path::{Path, PathBuf};
use std::process::Command;
use testkit::golden::{check, list, read};

/// Set in a child process to the folder it writes into.
const WRITE_IN: &str = "IT_GOLDEN_WRITE_IN";
/// Set in a child process to the byte at offset 40 of what it writes.
const BYTE: &str = "IT_GOLDEN_BYTE";

/// A folder for one test, empty at the start.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn sample(byte: u8) -> Vec<u8> {
    let mut bytes: Vec<u8> = (0..100).collect();
    bytes[40] = byte;
    bytes
}

fn message(run: impl FnOnce() + std::panic::UnwindSafe) -> String {
    let panic = catch_unwind(run).expect_err("nothing failed");
    match panic.downcast::<String>() {
        Ok(text) => *text,
        Err(panic) => (*panic.downcast::<&str>().unwrap()).to_owned(),
    }
}

#[test]
fn a_golden_file_is_written_once_and_never_replaced() {
    // The child: one check, under the GOLDEN_WRITE the parent chose.
    if let Some(dir) = std::env::var_os(WRITE_IN) {
        let byte = std::env::var(BYTE).unwrap().parse().unwrap();
        check(dir, 1, "sample.bin", &sample(byte));
        return;
    }
    let dir = scratch("golden-once");
    let run = |golden_write: &str, byte: u8| {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "a_golden_file_is_written_once_and_never_replaced",
                "--exact",
                "--nocapture",
            ])
            .env(WRITE_IN, &dir)
            .env(BYTE, byte.to_string())
            .env("GOLDEN_WRITE", golden_write)
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&output.stdout).into_owned();
        (
            output.status.success(),
            out + &String::from_utf8_lossy(&output.stderr),
        )
    };
    let file = dir.join("golden/v1/sample.bin");

    // Writing another version leaves a missing file missing.
    let (passed, output) = run("v2", 40);
    assert!(!passed && output.contains("is missing"), "{output}");
    assert!(!file.exists());

    let (passed, output) = run("v1", 40);
    assert!(passed && output.contains("1 passed"), "{output}");
    assert_eq!(std::fs::read(&file).unwrap(), sample(40));

    let (passed, output) = run("v1", 40);
    assert!(passed, "the same bytes again: {output}");

    let (passed, output) = run("v1", 41);
    assert!(
        !passed && output.contains("golden files are never replaced"),
        "{output}"
    );
    assert_eq!(std::fs::read(&file).unwrap(), sample(40));

    let (passed, output) = run("1", 40);
    assert!(!passed && output.contains("must look like v1"), "{output}");
}

#[test]
fn one_changed_byte_is_reported_at_its_offset() {
    let dir = scratch("golden-changed");
    std::fs::create_dir_all(dir.join("golden/v3")).unwrap();
    std::fs::write(dir.join("golden/v3/sample.bin"), sample(40)).unwrap();
    check(&dir, 3, "sample.bin", &sample(40));
    let text = message(|| check(&dir, 3, "sample.bin", &sample(0xAA)));
    assert!(text.contains("differs at offset 40"), "{text}");
    assert!(text.contains("golden: 18 19"), "{text}");
    assert!(text.contains(" 27 28 29 "), "{text}");
    assert!(text.contains(" 27 aa 29 "), "{text}");
    assert!(!text.contains("never replaced"), "{text}");
}

#[test]
fn a_missing_file_fails() {
    let dir = scratch("golden-missing");
    let text = message(|| check(&dir, 1, "nothing", b"x"));
    assert!(text.contains("is missing"), "{text}");
    assert!(!dir.join("golden").exists());
    assert!(message(|| drop(read(&dir, 1, "nothing"))).contains("cannot read"));
    assert!(message(|| drop(list(&dir, 1))).contains("cannot list"));
}

#[test]
fn old_files_are_listed_and_read() {
    let dir = scratch("golden-list");
    let folder = dir.join("golden/v1");
    std::fs::create_dir_all(folder.join("a-folder")).unwrap();
    for name in ["b.bin", "a.bin", ".DS_Store"] {
        std::fs::write(folder.join(name), name).unwrap();
    }
    assert_eq!(list(&dir, 1), ["a.bin", "b.bin"]);
    assert_eq!(read(&dir, 1, "a.bin"), b"a.bin");
}

#[test]
fn names_with_a_path_are_refused() {
    let dir = scratch("golden-names");
    for name in ["../up", "a/b", "..", ""] {
        for text in [
            message(|| check(&dir, 1, name, b"x")),
            message(|| drop(read(&dir, 1, name))),
        ] {
            assert!(
                text.contains("is not a golden file name"),
                "{name:?}: {text}"
            );
        }
    }
}
