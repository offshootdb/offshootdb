//! `cargo xtask name`: the product name is in no Rust file but `branding.rs` (contracts B1).

use crate::{Outcome, Stop, verdict};
use base::branding::BINARY_NAME;
use std::path::{Path, PathBuf};

const ONLY_HERE: &str = "crates/base/src/branding.rs";

fn walk(dir: &Path, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            let name = entry.file_name();
            // `target` holds build output; a folder with its own `.git` is another checkout.
            if name == "target" || name == ".git" || path.join(".git").exists() {
                continue;
            }
            walk(&path, found)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
    Ok(())
}

/// `file:line` for every line that holds the name, in any case of letters.
pub fn find(root: &Path) -> Result<Vec<String>, Stop> {
    let cannot = |path: &Path, e: std::io::Error| Stop(format!("{}: {e}", path.display()));
    let mut files = Vec::new();
    walk(root, &mut files).map_err(|e| cannot(root, e))?;
    files.sort();
    let name = BINARY_NAME.to_lowercase();
    let mut found = Vec::new();
    for file in files {
        let short = file.strip_prefix(root).unwrap_or(&file);
        if short == Path::new(ONLY_HERE) {
            continue;
        }
        let bytes = std::fs::read(&file).map_err(|e| cannot(&file, e))?;
        for (number, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
            if line.to_lowercase().contains(&name) {
                found.push(format!("{}:{}", short.display(), number + 1));
            }
        }
    }
    Ok(found)
}

pub fn print(found: &[String]) {
    for place in found {
        println!("{place}: holds the product name, which only {ONLY_HERE} may");
    }
}

pub fn run(root: &Path) -> Outcome {
    let found = find(root)?;
    print(&found);
    Ok(verdict(found.is_empty()))
}
