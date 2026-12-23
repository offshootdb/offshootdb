//! The simulated disk against a small model of what a crash must keep, and proof that it does
//! lose what a real crash may lose.

#![cfg(feature = "sim")]
// Tests are exempt from the ban of contracts A3: they read `TEST_SEED`.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use env::{AlignedBuf, DbPath, DiskFile, Env, Faults, OpenOpts, ReadReq, Sim};
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::test_runner::{RngSeed, TestCaseError, TestRunner};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const DIRS: [&str; 3] = ["", "a", "b"];
const PATHS: [&str; 6] = ["x", "y", "a/x", "a/y", "b/x", "b/y"];
/// The first sector of a file holds its number, written and synced when the file is made. Later
/// writes and truncates stay past it, so a file is known by its number under any name.
const HEADER: usize = 512;

fn path(name: &str) -> DbPath {
    DbPath::new(name).unwrap()
}

fn folder(name: &str) -> DbPath {
    if name.is_empty() {
        DbPath::root()
    } else {
        path(name)
    }
}

fn parent(name: &str) -> &str {
    name.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn open(env: &Env, name: &str, create: bool) -> Arc<dyn DiskFile> {
    let opts = OpenOpts {
        create,
        write: true,
        direct: false,
    };
    env.disk.open(&path(name), opts).unwrap()
}

fn read_all(file: &Arc<dyn DiskFile>) -> Vec<u8> {
    let len = file.len().unwrap() as usize;
    let buf = AlignedBuf::zeroed(len).unwrap();
    let mut done = file.read_many(vec![ReadReq { offset: 0, buf }]).unwrap();
    done.remove(0).buf.to_vec()
}

#[derive(Clone, Debug)]
enum Op {
    Create(usize),
    Write {
        to: usize,
        offset: usize,
        len: usize,
    },
    Truncate {
        of: usize,
        len: usize,
    },
    Sync(usize),
    Rename {
        from: usize,
        to: usize,
    },
    Remove(usize),
    SyncDir(usize),
    Crash,
}

fn ops() -> impl Strategy<Value = Vec<Op>> {
    let file = || 0..PATHS.len();
    let op = prop_oneof![
        3 => file().prop_map(Op::Create),
        6 => (file(), HEADER..5_000usize, 1..2_500usize)
            .prop_map(|(to, offset, len)| Op::Write { to, offset, len }),
        2 => (file(), HEADER..7_000usize).prop_map(|(of, len)| Op::Truncate { of, len }),
        3 => file().prop_map(Op::Sync),
        3 => (file(), file()).prop_map(|(from, to)| Op::Rename { from, to }),
        1 => file().prop_map(Op::Remove),
        2 => (0..DIRS.len()).prop_map(Op::SyncDir),
        1 => Just(Op::Crash),
    ];
    vec(op, 1..60)
}

#[derive(Clone)]
enum Change {
    Write { offset: usize, data: Vec<u8> },
    Truncate(usize),
}

#[derive(Clone, Default)]
struct File {
    /// As of the last sync.
    synced: Vec<u8>,
    /// What was done since.
    since: Vec<Change>,
    /// What reads see now.
    current: Vec<u8>,
}

impl File {
    fn holding(bytes: Vec<u8>) -> File {
        File {
            synced: bytes.clone(),
            since: Vec::new(),
            current: bytes,
        }
    }

    fn change(&mut self, change: Change) {
        match &change {
            Change::Write { offset, data } => {
                let end = offset + data.len();
                self.current.resize(self.current.len().max(end), 0);
                self.current[*offset..end].copy_from_slice(data);
            }
            Change::Truncate(len) => self.current.resize(*len, 0),
        }
        self.since.push(change);
    }

    /// Whether `found` is something a crash may leave of this file.
    fn check_crashed(&self, found: &[u8]) -> Result<(), String> {
        // No crash cuts below this: the synced length, or a later truncate that was smaller.
        let mut kept = self.synced.len();
        let mut longest = self.synced.len();
        for change in &self.since {
            match change {
                Change::Write { offset, data } => longest = longest.max(offset + data.len()),
                Change::Truncate(len) => {
                    kept = kept.min(*len);
                    longest = longest.max(*len);
                }
            }
        }
        if found.len() < kept || found.len() > longest {
            return Err(format!(
                "length {} is not in {kept}..={longest}",
                found.len()
            ));
        }
        // What was written since the sync, at each place.
        let mut written: Vec<Vec<u8>> = vec![Vec::new(); longest];
        for change in &self.since {
            if let Change::Write { offset, data } = change {
                for (at, byte) in (*offset..).zip(data) {
                    written[at].push(*byte);
                }
            }
        }
        for (at, &byte) in found.iter().enumerate() {
            let synced = self.synced.get(at).copied();
            let untouched = at < kept && written[at].is_empty();
            let possible = if untouched {
                synced == Some(byte)
            } else {
                byte == 0 || synced == Some(byte) || written[at].contains(&byte)
            };
            if !possible {
                return Err(format!(
                    "byte {byte} at {at}, synced {synced:?}, untouched {untouched}"
                ));
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct Model {
    files: BTreeMap<u64, File>,
    names: BTreeMap<&'static str, u64>,
    /// For each name, what a crash may leave under it: what was there at the last folder sync, and
    /// everything that was there since.
    possible: BTreeMap<&'static str, BTreeSet<Option<u64>>>,
    /// Files whose name a folder sync has kept, and that were not removed or replaced since. A
    /// crash leaves each one under some name.
    kept: BTreeSet<u64>,
    last_file: u64,
    last_write: u64,
}

impl Model {
    fn bind(&mut self, name: &'static str, file: Option<u64>) {
        match file {
            Some(file) => self.names.insert(name, file),
            None => self.names.remove(name),
        };
        // Before its first binding a name was durably absent.
        let possible = self.possible.entry(name);
        possible
            .or_insert_with(|| BTreeSet::from([None]))
            .insert(file);
    }

    fn apply(&mut self, env: &Env, op: &Op) {
        match *op {
            Op::Create(at) => {
                let name = PATHS[at];
                if self.names.contains_key(name) {
                    return;
                }
                self.last_file += 1;
                let mut header = vec![0; HEADER];
                header[..8].copy_from_slice(&self.last_file.to_le_bytes());
                let file = open(env, name, true);
                file.write_at(0, &header).unwrap();
                file.sync_data().unwrap();
                self.files.insert(self.last_file, File::holding(header));
                self.bind(name, Some(self.last_file));
            }
            Op::Write { to, offset, len } => {
                let Some(&number) = self.names.get(PATHS[to]) else {
                    return;
                };
                // Never zero, and different from write to write and place to place.
                self.last_write += 1;
                let data: Vec<u8> = (offset..offset + len)
                    .map(|at| ((self.last_write * 31 + at as u64) % 251 + 1) as u8)
                    .collect();
                open(env, PATHS[to], false)
                    .write_at(offset as u64, &data)
                    .unwrap();
                let file = self.files.get_mut(&number).unwrap();
                file.change(Change::Write { offset, data });
            }
            Op::Truncate { of, len } => {
                let Some(&number) = self.names.get(PATHS[of]) else {
                    return;
                };
                open(env, PATHS[of], false).truncate(len as u64).unwrap();
                let file = self.files.get_mut(&number).unwrap();
                if len != file.current.len() {
                    file.change(Change::Truncate(len));
                }
            }
            Op::Sync(at) => {
                let Some(&number) = self.names.get(PATHS[at]) else {
                    return;
                };
                open(env, PATHS[at], false).sync_data().unwrap();
                let file = self.files.get_mut(&number).unwrap();
                *file = File::holding(std::mem::take(&mut file.current));
            }
            Op::Rename { from, to } => {
                let (from, to) = (PATHS[from], PATHS[to]);
                let Some(&number) = self.names.get(from) else {
                    return;
                };
                env.disk.rename(&path(from), &path(to)).unwrap();
                if from == to {
                    return;
                }
                if let Some(&replaced) = self.names.get(to) {
                    self.kept.remove(&replaced);
                }
                self.bind(to, Some(number));
                self.bind(from, None);
            }
            Op::Remove(at) => {
                let name = PATHS[at];
                let Some(&number) = self.names.get(name) else {
                    return;
                };
                env.disk.remove(&path(name)).unwrap();
                self.kept.remove(&number);
                self.bind(name, None);
            }
            Op::SyncDir(at) => {
                let dir = DIRS[at];
                env.disk.sync_dir(&folder(dir)).unwrap();
                for name in PATHS.iter().filter(|name| parent(name) == dir) {
                    let now = self.names.get(name).copied();
                    self.possible.insert(name, BTreeSet::from([now]));
                    self.kept.extend(now);
                }
            }
            Op::Crash => unreachable!("the caller crashes"),
        }
    }

    /// Reads see every write, synced or not.
    fn check_running(&self, env: &Env) -> Result<(), String> {
        for name in PATHS {
            if let Some(number) = self.names.get(name) {
                let found = read_all(&open(env, name, false));
                if found != self.files[number].current {
                    return Err(format!("{name} does not read as written"));
                }
            }
        }
        for dir in DIRS {
            let listed: Vec<String> = env
                .disk
                .list(&folder(dir))
                .unwrap()
                .into_iter()
                .map(|entry| entry.name)
                .collect();
            let expected: Vec<&str> = PATHS
                .iter()
                .filter(|name| parent(name) == dir && self.names.contains_key(*name))
                .map(|name| name.rsplit_once('/').map_or(*name, |(_, last)| last))
                .collect();
            if listed != expected {
                return Err(format!("{dir:?} lists {listed:?}, not {expected:?}"));
            }
        }
        Ok(())
    }

    /// Checks what the crash left and takes it as the new state, all of it durable.
    fn check_crashed(&mut self, env: &Env) -> Result<(), String> {
        let mut names = BTreeMap::new();
        let mut files = BTreeMap::new();
        for name in PATHS {
            let listed = env.disk.list(&folder(parent(name))).unwrap();
            let last = name.rsplit_once('/').map_or(name, |(_, last)| last);
            let found = listed.iter().any(|entry| entry.name == last).then(|| {
                let bytes = read_all(&open(env, name, false));
                let number = u64::from_le_bytes(bytes[..8].try_into().unwrap());
                (number, bytes)
            });
            let number = found.as_ref().map(|(number, _)| *number);
            let allowed = self.possible.get(name);
            if !allowed.map_or(number.is_none(), |allowed| allowed.contains(&number)) {
                return Err(format!("{name} holds file {number:?}, not in {allowed:?}"));
            }
            if let Some((number, bytes)) = found {
                self.files[&number]
                    .check_crashed(&bytes)
                    .map_err(|why| format!("{name}, file {number}: {why}"))?;
                if files.insert(number, File::holding(bytes)).is_some() {
                    return Err(format!("file {number} is under two names"));
                }
                names.insert(name, number);
            }
        }
        if let Some(lost) = self.kept.iter().find(|file| !files.contains_key(file)) {
            return Err(format!("file {lost} had a synced name and is gone"));
        }
        self.possible = names
            .iter()
            .map(|(name, number)| (*name, BTreeSet::from([Some(*number)])))
            .collect();
        self.kept = files.keys().copied().collect();
        self.names = names;
        self.files = files;
        Ok(())
    }
}

fn check(seed: u64, faults: Faults, ops: &[Op]) -> Result<(), String> {
    let mut sim = Sim::new(seed, faults);
    let mut env = sim.env();
    for dir in &DIRS[1..] {
        env.disk.create_dir(&path(dir)).unwrap();
    }
    env.disk.sync_dir(&DbPath::root()).unwrap();
    let mut model = Model::default();
    // Every run ends in a crash, and one straight after another is checked too.
    for op in ops.iter().chain([&Op::Crash, &Op::Crash]) {
        if let Op::Crash = op {
            model.check_running(&env)?;
            sim = sim.crash();
            env = sim.env();
            model.check_crashed(&env)?;
        } else {
            model.apply(&env, op);
        }
    }
    Ok(())
}

/// Runs `cases` random cases from the seed in `TEST_SEED`, 1 by default.
fn run_cases(test: &str, faults: Faults) {
    let seed = std::env::var("TEST_SEED").map_or(1, |seed| {
        seed.parse::<u64>().expect("TEST_SEED is a number")
    });
    let mut runner = TestRunner::new(ProptestConfig {
        cases: 1_000,
        rng_seed: RngSeed::Fixed(seed),
        failure_persistence: None,
        ..ProptestConfig::default()
    });
    let outcome = runner.run(&(any::<u64>(), ops()), |(sim_seed, ops)| {
        check(sim_seed, faults, &ops).map_err(TestCaseError::fail)
    });
    if let Err(error) = outcome {
        panic!(
            "{error}\nreplay: TEST_SEED={seed} cargo test -p env --features sim \
             --test prop_sim_disk {test} -- --exact --nocapture"
        );
    }
}

#[test]
fn what_was_synced_survives_every_crash() {
    run_cases("what_was_synced_survives_every_crash", Faults::crashes());
}

/// Each crash fault alone loses no synced byte either.
#[test]
fn what_was_synced_survives_each_fault_alone() {
    let one = |set: fn(&mut Faults)| {
        let mut faults = Faults::none();
        set(&mut faults);
        run_cases("what_was_synced_survives_each_fault_alone", faults);
    };
    one(|faults| faults.torn_writes = true);
    one(|faults| faults.reorder_unsynced = true);
    one(|faults| faults.drop_unsynced = true);
    one(|faults| faults.lost_renames = true);
}

#[derive(Debug, Default)]
struct Seen {
    write_vanished: u32,
    write_torn: u32,
    later_kept_earlier_lost: u32,
    rename_lost: u32,
    rename_kept_data_lost: u32,
}

/// Over 200 seeds every kind of loss happens, and no synced byte is ever lost.
#[test]
fn a_crash_loses_all_that_a_real_one_may() {
    let mut seen = Seen::default();
    for seed in 0..200 {
        let sim = Sim::new(seed, Faults::crashes());
        let env = sim.env();
        let data = open(&env, "data", true);
        data.write_at(0, &[1; 4096]).unwrap();
        data.sync_data().unwrap();
        let moved = open(&env, "before", true);
        moved.write_at(0, &[1; 1024]).unwrap();
        moved.sync_data().unwrap();
        env.disk.sync_dir(&DbPath::root()).unwrap();

        // Two writes of two sectors each, a rename, and a write to the renamed file.
        data.write_at(0, &[2; 1024]).unwrap();
        data.write_at(2048, &[3; 1024]).unwrap();
        env.disk.rename(&path("before"), &path("after")).unwrap();
        moved.write_at(0, &[4; 512]).unwrap();

        let next = sim.crash();
        let after = next.env();
        let names: Vec<String> = after
            .disk
            .list(&DbPath::root())
            .unwrap()
            .into_iter()
            .map(|entry| entry.name)
            .collect();

        let bytes = read_all(&open(&after, "data", false));
        assert_eq!(bytes.len(), 4096, "seed {seed}");
        assert_eq!(bytes[1024..2048], [1; 1024], "seed {seed}: synced bytes");
        assert_eq!(bytes[3072..], [1; 1024], "seed {seed}: synced bytes");
        let sectors = |at: usize, new: u8| {
            [at, at + 512].map(|start| {
                let sector = &bytes[start..start + 512];
                let fresh = sector == [new; 512];
                assert!(fresh || sector == [1; 512], "seed {seed}: at {start}");
                fresh
            })
        };
        let (first, second) = (sectors(0, 2), sectors(2048, 3));
        seen.write_vanished += u32::from(first == [false; 2]);
        seen.write_torn += u32::from(first[0] != first[1]);
        seen.later_kept_earlier_lost += u32::from(first == [false; 2] && second == [true; 2]);

        // The name was synced, so the file is under one of its names.
        let lost = names.contains(&"before".to_owned());
        assert_ne!(lost, names.contains(&"after".to_owned()), "seed {seed}");
        let bytes = read_all(&open(&after, if lost { "before" } else { "after" }, false));
        assert_eq!(bytes[512..], [1; 512], "seed {seed}: synced bytes");
        seen.rename_lost += u32::from(lost);
        seen.rename_kept_data_lost += u32::from(!lost && bytes[..512] == [1; 512]);
    }
    println!("over 200 seeds: {seen:?}");
    assert!(seen.write_vanished > 0, "{seen:?}");
    assert!(seen.write_torn > 0, "{seen:?}");
    assert!(seen.later_kept_earlier_lost > 0, "{seen:?}");
    assert!(seen.rename_lost > 0, "{seen:?}");
    assert!(seen.rename_kept_data_lost > 0, "{seen:?}");
}
