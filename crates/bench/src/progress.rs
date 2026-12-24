//! Finished parts of a run are kept, so that a stop never costs finished work and nobody can
//! measure a number again because it was bad (contracts A8).
//!
//! Everything lies in `<work_dir>/progress/`: one file per part in the folder of its run, and the
//! findings in `findings/`. A file is written beside, synced and renamed.

use crate::manifest::hex;
use crate::record::{
    Machine, create_dir_durably, git_state, io_error, offset_of, read_capped, sync_dir, utc_now,
    write_new, write_temp,
};
use crate::runs::RunArgs;
use aws_lc_rs::digest::{SHA256, digest};
use base::{Error, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const FINDINGS: &str = "findings";
/// A state file holds histograms, never a whole dataset.
const MAX_STATE_BYTES: u64 = 256 << 20;

/// Under which a saved part counts. A part saved under any other key is not used.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    run: String,
    commit: String,
    machine: Machine,
    seed: u64,
    scale: Option<u64>,
    settings: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    key: Key,
    part: String,
    /// How often the part was begun. More than once: it was stopped.
    starts: u32,
    /// How often a later start took the saved value.
    reused: u32,
    done: bool,
    value: Json,
}

#[derive(Serialize)]
struct Finding<'a> {
    run: &'a str,
    commit: &'a str,
    seed: u64,
    found_utc: String,
    text: &'a str,
}

/// Runs `f` once for each part, in order, and returns their values. A part that was finished
/// before, under the same commit, machine, seed, scale and settings, is not measured again: its
/// saved value is returned. A part that was interrupted starts from its own beginning. A dirty
/// tree saves nothing and reuses nothing. After a finding no part starts.
pub fn each_part<T: Serialize + DeserializeOwned>(
    args: &RunArgs,
    run: &str,
    parts: &[String],
    f: &mut dyn FnMut(&str) -> Result<T>,
) -> Result<Vec<T>> {
    check_run_name(run)?;
    let mut seen = BTreeSet::new();
    if !parts.iter().all(|part| seen.insert(part)) {
        return Err(Error::InvalidArgument(format!(
            "run {run} names a part twice"
        )));
    }
    let git = git_state(&args.out_dir)?;
    let key = (!git.dirty).then(|| Key::new(run, &git.commit, args));
    let dir = run_dir(args, run);
    if key.is_some() {
        create_dir_durably(&dir)?;
    }
    let mut values = Vec::with_capacity(parts.len());
    for part in parts {
        check_findings(&args.work_dir, &git.commit)?;
        values.push(match &key {
            Some(key) => saved_or_measured(&dir, key, part, f)?,
            None => f(part)?,
        });
    }
    // A finding of the last part must not end in a record that looks fine.
    check_findings(&args.work_dir, &git.commit)?;
    Ok(values)
}

/// What a run keeps beside its parts.
pub struct Progress;

impl Progress {
    /// Saves a finding: a lost commit, a wrong answer, a killed server. No start on this commit
    /// goes past it, of this run or any other, and nothing but a new commit clears it.
    pub fn finding(args: &RunArgs, run: &str, text: &str) -> Result<()> {
        check_run_name(run)?;
        let git = git_state(&args.out_dir)?;
        let finding = Finding {
            run,
            commit: &git.commit,
            seed: args.seed,
            found_utc: utc_now()?,
            text,
        };
        let json = serde_json::to_vec_pretty(&finding)
            .map_err(|_| Error::InvalidArgument("the finding does not fit JSON".into()))?;
        let dir = args.work_dir.join("progress").join(FINDINGS);
        create_dir_durably(&dir)?;
        write_new(&dir, &git.commit, &json)?;
        Ok(())
    }

    /// Fails when a finding is recorded for this commit.
    pub fn check(args: &RunArgs) -> Result<()> {
        let git = git_state(&args.out_dir)?;
        check_findings(&args.work_dir, &git.commit)
    }

    /// The notes a record holds about stops: which parts were begun more than once, and which
    /// were taken from an earlier start.
    pub fn stops(args: &RunArgs, run: &str) -> Result<Vec<String>> {
        check_run_name(run)?;
        let git = git_state(&args.out_dir)?;
        if git.dirty {
            return Ok(Vec::new());
        }
        let key = Key::new(run, &git.commit, args);
        let prefix = format!("{}-", key.id()?);
        let dir = run_dir(args, run);
        let mut notes = Vec::new();
        for name in file_names(&dir)? {
            if !name.starts_with(&prefix) || !name.ends_with(".json") {
                continue;
            }
            let Some(state) = read_state(&dir.join(name))? else {
                continue;
            };
            if state.starts > 1 {
                notes.push(format!(
                    "part `{}` was begun {} times: it was stopped",
                    state.part, state.starts
                ));
            }
            if state.reused > 0 {
                notes.push(format!(
                    "part `{}` was taken from saved progress",
                    state.part
                ));
            }
        }
        notes.sort();
        Ok(notes)
    }
}

impl Key {
    fn new(run: &str, commit: &str, args: &RunArgs) -> Key {
        let mut machine = args.machine.clone();
        // A measurement, not a fact of the machine: it differs each time it is taken.
        machine.fio = None;
        // The kernel may name NVMe drives in another order after a restart.
        for drive in &mut machine.drives {
            drive.name.clear();
        }
        machine.drives.sort_by(|a, b| {
            (&a.model, a.bytes, &a.scheduler).cmp(&(&b.model, b.bytes, &b.scheduler))
        });
        let build = format!(
            "debug={} avx2={} avx512f={}",
            cfg!(debug_assertions),
            cfg!(target_feature = "avx2"),
            cfg!(target_feature = "avx512f")
        );
        let settings = [
            ("runs", args.runs.to_string()),
            ("rehearsal", args.rehearsal.to_string()),
            ("datasets_dir", args.datasets_dir.display().to_string()),
            ("postgres_bin", args.postgres_bin.display().to_string()),
            ("build", build),
        ];
        Key {
            run: run.to_owned(),
            commit: commit.to_owned(),
            machine,
            seed: args.seed,
            scale: args.scale,
            settings: settings.map(|(k, v)| (k.to_owned(), v)).into(),
        }
    }

    /// A short name for the key, for file names. The file itself holds the whole key.
    fn id(&self) -> Result<String> {
        let json = serde_json::to_vec(self)
            .map_err(|_| Error::InvalidArgument("the machine facts do not fit JSON".into()))?;
        Ok(short_hash(&json))
    }
}

fn saved_or_measured<T: Serialize + DeserializeOwned>(
    dir: &Path,
    key: &Key,
    part: &str,
    f: &mut dyn FnMut(&str) -> Result<T>,
) -> Result<T> {
    let path = dir.join(format!(
        "{}-{}.json",
        key.id()?,
        short_hash(part.as_bytes())
    ));
    let corrupt = || Error::Corrupt {
        what: "progress state",
        file: path.display().to_string(),
        offset: 0,
    };
    let mut state = match read_state(&path)? {
        Some(state) if state.key == *key && state.part == part => state,
        Some(_) => return Err(corrupt()),
        None => State {
            key: key.clone(),
            part: part.to_owned(),
            starts: 0,
            reused: 0,
            done: false,
            value: Json::Null,
        },
    };
    if state.done {
        state.reused = state.reused.saturating_add(1);
        write_state(dir, &path, &state)?;
        return T::deserialize(state.value).map_err(|_| corrupt());
    }
    state.starts = state.starts.saturating_add(1);
    write_state(dir, &path, &state)?;
    let value = f(part)?;
    let unfit = || Error::InvalidArgument(format!("part `{part}` has a value JSON cannot hold"));
    state.value = serde_json::to_value(&value).map_err(|_| unfit())?;
    state.done = true;
    // What is returned is what a later start would read, so both give the same record. JSON
    // turns NaN into null, which fails here and not after the next stop.
    let saved = T::deserialize(&state.value).map_err(|_| unfit())?;
    write_state(dir, &path, &state)?;
    Ok(saved)
}

fn read_state(path: &Path) -> Result<Option<State>> {
    let bytes = match read_capped(path, MAX_STATE_BYTES) {
        Ok(bytes) => bytes,
        Err(Error::Io {
            kind: ErrorKind::NotFound,
            ..
        }) => return Ok(None),
        Err(e) => return Err(e),
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|e| Error::Corrupt {
            what: "progress state",
            file: path.display().to_string(),
            offset: offset_of(&bytes, e.line(), e.column()),
        })
}

fn write_state(dir: &Path, path: &Path, state: &State) -> Result<()> {
    let json = serde_json::to_vec(state)
        .map_err(|_| Error::InvalidArgument("the progress state does not fit JSON".into()))?;
    let temp = write_temp(dir, &json)?;
    fs::rename(&temp, path).map_err(|e| io_error("rename", path, &e))?;
    sync_dir(dir)
}

fn check_findings(work_dir: &Path, commit: &str) -> Result<()> {
    let dir = work_dir.join("progress").join(FINDINGS);
    let found = file_names(&dir)?
        .into_iter()
        .find(|name| name.starts_with(commit) && name.ends_with(".json"));
    match found {
        None => Ok(()),
        Some(name) => Err(Error::InvalidArgument(format!(
            "a finding is recorded for this commit in {}: only a new commit clears it",
            dir.join(name).display()
        ))),
    }
}

/// The names in `dir`; none when there is no such folder.
fn file_names(dir: &Path) -> Result<Vec<String>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_error("list", dir, &e)),
    };
    entries
        .map(|entry| {
            let entry = entry.map_err(|e| io_error("list", dir, &e))?;
            Ok(entry.file_name().to_string_lossy().into_owned())
        })
        .collect()
}

fn run_dir(args: &RunArgs, run: &str) -> PathBuf {
    args.work_dir.join("progress").join(run)
}

fn short_hash(bytes: &[u8]) -> String {
    hex(digest(&SHA256, bytes)
        .as_ref()
        .get(..12)
        .unwrap_or_default())
}

/// A run's name becomes a folder.
fn check_run_name(run: &str) -> Result<()> {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    if run.is_empty() || run == FINDINGS || !run.bytes().all(plain) {
        return Err(Error::InvalidArgument(
            "a run's name has only a-z, 0-9 and `-`, and is not `findings`".into(),
        ));
    }
    Ok(())
}
