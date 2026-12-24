//! A tiny durable store of named counters with a switch for each classic mistake, each one branch
//! on [`Bug`]. It shows that the test tools find them (M01-S8). It is not a part of the engine.
//!
//! `counters.log` is little-endian. Header: magic (8), version u16, two zeros, FNV-1a 32 of those
//! 12 bytes. Record: name length u16, name, by i64, FNV-1a 64 of the record before it.

use base::{Budget, BudgetLine, Error, Reservation, Result};
use env::{AlignedBuf, DbPath, DiskFile, Env, OpenOpts, ReadReq};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const LOG: &str = "counters.log";
const NEW: &str = "counters.new";
const MAGIC: [u8; 8] = *b"counters";
const VERSION: u16 = 1;
const HEADER: usize = 16;
const MAX_NAME: usize = 4096; // so that one record is never a large allocation
const MAX_RECORD: usize = 2 + MAX_NAME + 8 + 8;
const STEP: usize = 4096; // how much of the log `open` reads at a time
const ENTRY_BYTES: u64 = 64; // what a counter costs the budget, besides its name
const CREATE: OpenOpts = OpenOpts {
    create: true,
    write: true,
    direct: false,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bug {
    None,
    SkipSync,        // `add` returns before the sync
    SkipDirSync,     // `compact` leaves out the folder sync after the rename
    AcceptTorn,      // the checksum of a record is not checked
    IgnoreSyncError, // a failed sync counts as a good one
    ReadPastBudget,  // `open` reads the whole log at once, without a reservation
    DecoderOffByOne, // the decoder reads one byte past the record
    LostUpdate,      // after a compaction, an add to the empty name is dropped
}

pub struct CounterStore {
    env: Env,
    bug: Bug,
    state: Mutex<State>,
}

struct State {
    file: Arc<dyn DiskFile>,
    end: u64, // where the next record goes
    counters: BTreeMap<String, i64>,
    held: Reservation, // what the counters hold of the budget
    failed: bool,      // a sync failed, so what the disk holds is unknown: nothing more is written
    compacted: bool,
}

impl State {
    fn writable(&self) -> Result<()> {
        if self.failed {
            let why = "a sync failed: reopen the store";
            return Err(Error::ReadOnly { why });
        }
        Ok(())
    }

    /// The value of a counter after adding `by`.
    fn sum(&self, name: &str, by: i64) -> Result<i64> {
        let now = self.counters.get(name).copied().unwrap_or(0);
        now.checked_add(by)
            .ok_or_else(|| Error::InvalidArgument("the counter would overflow".into()))
    }

    /// Takes the budget for a counter before it is there.
    fn reserve(&mut self, name: &str) -> Result<()> {
        if !self.counters.contains_key(name) {
            self.held.grow(ENTRY_BYTES + name.len() as u64)?;
        }
        Ok(())
    }

    /// Takes what a sync said. A failure stops all writing.
    fn sync(&mut self, bug: Bug, result: Result<()>) -> Result<()> {
        let result = match result {
            Err(Error::SyncFailed { .. }) if bug == Bug::IgnoreSyncError => Ok(()),
            other => other,
        };
        self.failed |= result.is_err();
        result
    }
}

impl CounterStore {
    /// Opens the log, making it when it is missing. The log is read up to its first bad record,
    /// and cut there.
    pub fn open(env: &Env, budget: &Arc<Budget>, bug: Bug) -> Result<CounterStore> {
        let file = env.disk.open(&DbPath::new(LOG)?, CREATE)?;
        let len = file.len()?;
        // A crash while the log was made can leave it short or zero. Nothing was acknowledged.
        let header_only = len == HEADER as u64 && read(&file, 0, HEADER)?.iter().all(|&b| b == 0);
        if len < HEADER as u64 || header_only {
            file.write_at(0, &header())?;
        }
        let mut state = State {
            held: budget.try_reserve(BudgetLine::Query, 0)?,
            end: HEADER as u64,
            counters: BTreeMap::new(),
            failed: false,
            compacted: false,
            file,
        };
        // Also for a log that was there: an earlier run may have died before these.
        state.sync(bug, state.file.sync_data())?;
        state.sync(bug, env.disk.sync_dir(&DbPath::root()))?;
        if *read(&state.file, 0, HEADER)? != header() {
            let (what, file, offset) = ("counter log header", LOG.into(), 0);
            return Err(Error::Corrupt { what, file, offset });
        }

        let len = state.file.len()? as usize;
        // The read buffer, and one that holds the rest of a record and the next step.
        let buffers = (STEP + MAX_RECORD + STEP) as u64;
        let (step, _buffers) = match bug {
            Bug::ReadPastBudget => (len, None),
            _ => (STEP, Some(budget.try_reserve(BudgetLine::Query, buffers)?)),
        };
        let mut pending = Vec::with_capacity(MAX_RECORD + step.min(len));
        let (mut read_to, mut at) = (HEADER, 0);
        loop {
            match next_record(&pending[at..], bug) {
                Next::Record(name, by, used) => {
                    let value = state.sum(name, by)?;
                    state.reserve(name)?;
                    state.counters.insert(name.to_owned(), value);
                    state.end += used as u64;
                    at += used;
                }
                Next::More if read_to < len => {
                    pending.drain(..at);
                    at = 0;
                    let next = step.min(len - read_to);
                    pending.extend_from_slice(&read(&state.file, read_to, next)?);
                    read_to += next;
                }
                // The end of the log, or its first bad record.
                Next::More | Next::Bad => break,
            }
        }
        state.file.truncate(state.end)?;
        state.sync(bug, state.file.sync_data())?;
        let (env, state) = (env.clone(), Mutex::new(state));
        Ok(CounterStore { env, bug, state })
    }

    /// Adds to a counter and gives its new value. `Ok` means the add is durable.
    pub fn add(&self, name: &str, by: i64) -> Result<i64> {
        let mut state = self.lock();
        state.writable()?;
        let value = state.sum(name, by)?;
        if self.bug == Bug::LostUpdate && state.compacted && name.is_empty() {
            return Ok(value);
        }
        let mut record = Vec::new();
        encode(name, by, &mut record)?;
        state.reserve(name)?;
        state.file.write_at(state.end, &record)?;
        if self.bug != Bug::SkipSync {
            let synced = state.file.sync_data();
            state.sync(self.bug, synced)?;
        }
        state.end += record.len() as u64;
        state.counters.insert(name.to_owned(), value);
        Ok(value)
    }

    pub fn get(&self, name: &str) -> i64 {
        self.lock().counters.get(name).copied().unwrap_or(0)
    }

    /// Every counter there is, so that a check also sees one that nothing added.
    pub fn counters(&self) -> BTreeMap<String, i64> {
        self.lock().counters.clone()
    }

    /// Writes one record per counter to a new file and puts it in the place of the log.
    pub fn compact(&self) -> Result<()> {
        let mut state = self.lock();
        state.writable()?;
        let (new, log) = (DbPath::new(NEW)?, DbPath::new(LOG)?);
        let file = self.env.disk.open(&new, CREATE)?;
        // A crash may have left a longer one, whose records would be read after these.
        file.truncate(0)?;
        file.write_at(0, &header())?;
        let mut end = HEADER as u64;
        let mut record = Vec::new();
        for (name, value) in &state.counters {
            record.clear();
            encode(name, *value, &mut record)?;
            file.write_at(end, &record)?;
            end += record.len() as u64;
        }
        state.sync(self.bug, file.sync_data())?;
        self.env.disk.rename(&new, &log)?;
        (state.file, state.end) = (file, end);
        // Without this a crash may undo the rename, and with it every later add.
        if self.bug != Bug::SkipDirSync {
            state.sync(self.bug, self.env.disk.sync_dir(&DbPath::root()))?;
        }
        state.compacted = true;
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn read(file: &Arc<dyn DiskFile>, offset: usize, len: usize) -> Result<AlignedBuf> {
    let buf = AlignedBuf::zeroed(len)?;
    let offset = offset as u64;
    let mut done = file.read_many(vec![ReadReq { offset, buf }])?;
    let read = done.pop().ok_or(Error::NotFound { what: "read" })?;
    Ok(read.buf)
}

pub fn header() -> [u8; HEADER] {
    let mut header = [0; HEADER];
    header[..8].copy_from_slice(&MAGIC);
    header[8..10].copy_from_slice(&VERSION.to_le_bytes());
    let sum = fnv1a_32(&header[..12]);
    header[12..].copy_from_slice(&sum.to_le_bytes());
    header
}

/// Appends one record to `out`.
pub fn encode(name: &str, by: i64, out: &mut Vec<u8>) -> Result<()> {
    let len = u16::try_from(name.len())
        .ok()
        .filter(|&len| usize::from(len) <= MAX_NAME)
        .ok_or_else(|| Error::InvalidArgument("a counter name is over 4,096 bytes".into()))?;
    let start = out.len();
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(&by.to_le_bytes());
    let sum = fnv1a_64(&out[start..]);
    out.extend_from_slice(&sum.to_le_bytes());
    Ok(())
}

/// What the start of some bytes of the log holds.
pub enum Next<'a> {
    Record(&'a str, i64, usize), // name, by and the length of the record
    More,                        // not yet a whole record
    Bad,                         // nothing that `encode` wrote
}

pub fn next_record(bytes: &[u8], bug: Bug) -> Next<'_> {
    let Some(&len) = bytes.first_chunk::<2>() else {
        return Next::More;
    };
    let len = usize::from(u16::from_le_bytes(len));
    if len > MAX_NAME {
        return Next::Bad;
    }
    let used = 2 + len + 8 + 8;
    let Some(record) = bytes.get(..used) else {
        return Next::More;
    };
    match decode(record, bug) {
        Some((name, by)) => Next::Record(name, by, used),
        None => Next::Bad,
    }
}

/// One whole record, or `None` when its checksum or its name is wrong.
fn decode(record: &[u8], bug: Bug) -> Option<(&str, i64)> {
    let sum_at = record.len() - 8;
    // DecoderOffByOne ends the checksum one byte past the record.
    let sum_end = record.len() + usize::from(bug == Bug::DecoderOffByOne);
    let stored = u64::from_le_bytes(record[sum_at..sum_end].try_into().ok()?);
    if bug != Bug::AcceptTorn && stored != fnv1a_64(&record[..sum_at]) {
        return None;
    }
    let (name, by) = record.get(2..sum_at)?.split_last_chunk::<8>()?;
    Some((std::str::from_utf8(name).ok()?, i64::from_le_bytes(*by)))
}

// FNV-1a (Fowler, Noll and Vo).
fn fnv1a_32(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811C_9DC5, |hash, &byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xCBF2_9CE4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3)
    })
}
