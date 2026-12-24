//! Opening a large log takes little memory. The real disk, so that only the store's own memory
//! and the disk's are counted: the simulator's trace would grow with every read.

// Tests are exempt from the ban of contracts A3: they remove the folders they made.
#![allow(clippy::disallowed_methods)]

mod planted;

use env::{DbPath, Env, OpenOpts};
use planted::store::{Bug, CounterStore, encode, header};
use planted::{budget, caught, clean};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use testkit::TestRng;
use testkit::alloc::{CountingAlloc, measure};

#[global_allocator]
static ALLOCATOR: CountingAlloc = CountingAlloc;

const SEEDS: u64 = 3;
const LOG_BYTES: usize = 8 << 20;
/// The most heap that opening may take.
const LIMIT: usize = 256 * 1024;

/// One test at a time: what a second one allocates would be counted too.
fn alone() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A data folder, removed afterwards.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writes a log of 8 MB of adds of 1 to eight counters, and gives how many there are.
fn write_log(env: &Env, seed: u64) -> i64 {
    let mut rng = TestRng::new(seed);
    // Records of 19 to 278 bytes, so that they lie across the reads in many ways.
    let names: Vec<String> = (0..8).map(|i| "n".repeat(1 + i * 37)).collect();
    let mut log = header().to_vec();
    let mut records = 0;
    while log.len() < LOG_BYTES {
        encode(rng.pick(&names), 1, &mut log).unwrap();
        records += 1;
    }
    let opts = OpenOpts {
        create: true,
        write: true,
        direct: false,
    };
    let path = DbPath::new("counters.log").unwrap();
    let file = env.disk.open(&path, opts).unwrap();
    file.write_at(0, &log).unwrap();
    file.sync_data().unwrap();
    records
}

fn open_stays_small(bug: Bug, seed: u64) {
    let name = format!("mem-planted-{}-{seed}", std::process::id());
    let folder = Folder(PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name));
    let env = Env::real(&folder.0).unwrap();
    let records = write_log(&env, seed);
    let budget = budget();

    let (store, heap) = measure(|| CounterStore::open(&env, &budget, bug).unwrap());

    let peak = heap.peak;
    assert!(peak < LIMIT, "open took {peak} bytes, the limit is {LIMIT}");
    let read: i64 = store.counters().values().sum();
    assert_eq!(read, records, "not the whole log was read");
}

#[test]
fn read_past_budget_is_caught() {
    let _alone = alone();
    let (_, message) = caught(SEEDS, Bug::ReadPastBudget, open_stays_small);
    assert!(message.starts_with("open took"), "{message}");
}

#[test]
fn opening_an_8_mb_log_stays_under_256_kb() {
    let _alone = alone();
    clean(SEEDS, open_stays_small);
}
