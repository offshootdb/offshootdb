//! Golden files that can be added and never replaced (contracts A4).
//!
//! A crate keeps them in `golden/v<version>/`. `GOLDEN_WRITE=v<version>` adds the missing files
//! of that version. A file that exists is never written again, so new code must read old bytes.

use crate::seeds::variable;
use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};

/// The bytes of hex shown from each side of a difference.
const SHOWN: usize = 32;

/// Compares `bytes` with `<crate_dir>/golden/v<version>/<name>` and panics on a difference or a
/// missing file. With `GOLDEN_WRITE=v<version>` a missing file is written instead.
pub fn check(crate_dir: impl AsRef<Path>, version: u16, name: &str, bytes: &[u8]) {
    let path = file(crate_dir.as_ref(), version, name);
    let write = writing(version);
    if write && add(&path, bytes) {
        return;
    }
    let golden = match std::fs::read(&path) {
        Ok(golden) => golden,
        Err(error) if error.kind() == ErrorKind::NotFound => panic!(
            "golden file {} is missing; GOLDEN_WRITE=v{version} writes it",
            path.display()
        ),
        Err(error) => panic!("cannot read golden file {}: {error}", path.display()),
    };
    if golden == bytes {
        return;
    }
    let refused = if write {
        "golden files are never replaced: "
    } else {
        ""
    };
    panic!(
        "{refused}golden file {} {}",
        path.display(),
        difference(&golden, bytes)
    );
}

/// The bytes of a golden file, for a test that reads old bytes.
pub fn read(crate_dir: impl AsRef<Path>, version: u16, name: &str) -> Vec<u8> {
    let path = file(crate_dir.as_ref(), version, name);
    std::fs::read(&path)
        .unwrap_or_else(|error| panic!("cannot read golden file {}: {error}", path.display()))
}

/// The names of the golden files of a version, sorted. Panics when there is no such folder, so
/// that a test over an empty list cannot pass by mistake.
pub fn list(crate_dir: impl AsRef<Path>, version: u16) -> Vec<String> {
    let dir = folder(crate_dir.as_ref(), version);
    let fail = |error| -> ! { panic!("cannot list golden files in {}: {error}", dir.display()) };
    let mut names = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap_or_else(|error| fail(error)) {
        let entry = entry.unwrap_or_else(|error| fail(error));
        let name = entry.file_name();
        // Names that `check` refuses, such as `.DS_Store`, are not golden files.
        if let Some(name) = name.to_str()
            && allowed(name)
            && entry.path().is_file()
        {
            names.push(name.to_owned());
        }
    }
    names.sort();
    names
}

fn folder(crate_dir: &Path, version: u16) -> PathBuf {
    crate_dir.join("golden").join(format!("v{version}"))
}

fn file(crate_dir: &Path, version: u16, name: &str) -> PathBuf {
    assert!(allowed(name), "{name:?} is not a golden file name");
    folder(crate_dir, version).join(name)
}

fn allowed(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains('/') && !name.contains("..")
}

/// Whether `GOLDEN_WRITE` asks for this version.
fn writing(version: u16) -> bool {
    let Some(value) = variable("GOLDEN_WRITE") else {
        return false;
    };
    let asked = value
        .strip_prefix('v')
        .and_then(|number| number.parse::<u16>().ok());
    match asked {
        Some(asked) => asked == version,
        None => panic!("GOLDEN_WRITE must look like v1, got {value:?}"),
    }
}

/// Writes a file that does not exist yet. False when there is one already.
fn add(path: &Path, bytes: &[u8]) -> bool {
    let fail = |error: std::io::Error| -> ! {
        panic!("cannot write golden file {}: {error}", path.display())
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).unwrap_or_else(|error| fail(error));
    }
    let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => return false,
        Err(error) => fail(error),
    };
    if let Err(error) = file.write_all(bytes) {
        // Half a golden file could never be written again.
        let _ = std::fs::remove_file(path);
        fail(error);
    }
    true
}

/// Where two different byte strings first differ, with the bytes around it.
fn difference(golden: &[u8], new: &[u8]) -> String {
    let same = golden.iter().zip(new).take_while(|(a, b)| a == b).count();
    let from = same.saturating_sub(SHOWN / 2);
    format!(
        "differs at offset {same} (golden {} bytes, new {} bytes)\n\
         from offset {from}:\n  golden: {}\n  new:    {}",
        golden.len(),
        new.len(),
        hex(golden, from),
        hex(new, from)
    )
}

fn hex(bytes: &[u8], from: usize) -> String {
    let mut text = String::new();
    for byte in bytes.iter().skip(from).take(SHOWN) {
        // Writing to a string cannot fail.
        let _ = write!(text, "{byte:02x} ");
    }
    text.pop();
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_difference_shows_32_bytes_around_its_first_offset() {
        let golden: Vec<u8> = (0..100).collect();
        let mut new = golden.clone();
        new[50] = 0xFF;
        let text = difference(&golden, &new);
        assert!(text.starts_with("differs at offset 50 (golden 100 bytes, new 100 bytes)"));
        assert!(text.contains("from offset 34:\n  golden: 22 23"), "{text}");
        assert!(text.contains(" 32 33 "), "{text}");
        assert!(text.ends_with(" 40 41"), "{text}");
        let lines: Vec<&str> = text.lines().skip(2).collect();
        assert_eq!(lines[0].split_whitespace().count(), 33);
        assert_eq!(lines[1].split_whitespace().count(), 33);
    }

    #[test]
    fn a_shorter_or_longer_file_differs_where_one_ends() {
        let text = difference(&[1, 2, 3], &[1, 2]);
        assert!(text.starts_with("differs at offset 2 (golden 3 bytes, new 2 bytes)"));
        assert!(
            text.ends_with("golden: 01 02 03\n  new:    01 02"),
            "{text}"
        );
        assert!(difference(&[], &[9]).starts_with("differs at offset 0"));
    }

    #[test]
    fn names_that_leave_the_folder_are_refused() {
        for name in ["", ".", "..", "a/b", "/a", "../a", "a..b", ".hidden"] {
            assert!(!allowed(name), "{name:?}");
        }
        for name in ["keys.txt", "block-1", "a.b.c"] {
            assert!(allowed(name), "{name:?}");
        }
    }
}
