//! The size of each dataset, in our format and in every other database (M04-S4).
//!
//! Our size is the data blocks, the long value blocks behind them and the dictionaries of a table
//! that passed [`OurTable::verify`], once cold and once hot. Beside the cold size stand the same
//! bytes with what the engine will add and every rival already holds: an index entry for each
//! block, and then also a filter for each key (spec 6.3).
//!
//! Each rival loads the same rows, settles, hands them back in a full scan, whose row count and
//! fingerprint must be those of the rows, and says what it holds on disk. The first run of a
//! dataset loads every profile of a system and keeps the smallest; the later runs load that one
//! alone. A wrong row count or value is a finding, for a rival as for us.

use super::ours::{OurTable, Sizes};
use super::verdict::{KIND, REAL, TARGET_FEATURES};
use super::{DatasetRun, Gathered, decode};
use crate::baseline::Open;
use crate::record::SystemInfo;
use crate::report::OURS;
use crate::rivals::{self, RivalOpts};
use base::{ColumnId, Error, Result};
use datagen::Kind;
use datagen::fingerprint::Fingerprint;
use format::{BlockSpec, Temperature};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The index entry of one block (spec 6.3).
const INDEX_BYTES_PER_BLOCK: u64 = 24;
/// What a filter takes for each key (spec 6.3).
const FILTER_BITS_PER_KEY: u64 = 10;
/// The least memory a rival is given for caching, as in the run `baseline`.
const LEAST_CACHE_BYTES: u64 = 1 << 30;

/// The systems to size, and how one is asked. [`measure`] takes every rival; a test puts its own.
pub struct Rivals<'a> {
    pub names: &'a [&'a str],
    /// The profiles of a system, the default first.
    pub profiles: &'a dyn Fn(&str) -> Result<&'static [&'static str]>,
    pub open: &'a Open<'a>,
}

/// Sizes one dataset in every system.
pub fn measure(run: &DatasetRun<'_>, gathered: &mut Gathered) -> Result<()> {
    // This is the first measurement of a run: a build that cannot compare speeds stops here, and
    // not hours later.
    decode::equal_instructions()?;
    let every = Rivals {
        names: rivals::ALL,
        profiles: &rivals::profiles,
        open: &rivals::open,
    };
    measure_with(run, gathered, &every)
}

/// [`measure`] with the systems given, and without asking how the program was built.
pub fn measure_with(
    run: &DatasetRun<'_>,
    gathered: &mut Gathered,
    rivals: &Rivals<'_>,
) -> Result<()> {
    describe(run, gathered);
    // The rows first: a generator that is not written yet says so here.
    let input = Input::of(run)?;
    ours(run, gathered, &input)?;
    for &system in rivals.names {
        rival(run, gathered, rivals, system, &input)?;
    }
    Ok(())
}

/// What the record says of its dataset, of the build and of what the rivals were given. The
/// verdict reads the first three.
fn describe(run: &DatasetRun<'_>, gathered: &mut Gathered) {
    let kind = match run.dataset.kind() {
        Kind::Text => "text",
        Kind::Table => "table",
        Kind::Vectors => "vectors",
    };
    gathered.set(KIND, kind);
    gathered.set(REAL, &run.dataset.is_real().to_string());
    gathered.set(TARGET_FEATURES, &decode::target_features());
    gathered.set("rival_cache_bytes", &cache_bytes().to_string());
    gathered.set("rival_threads", &threads().to_string());
}

/// The rows that every system must hand back.
struct Input {
    rows: u64,
    fingerprint: Fingerprint,
}

impl Input {
    fn of(run: &DatasetRun<'_>) -> Result<Input> {
        let mut input = Input {
            rows: 0,
            fingerprint: Fingerprint::new(),
        };
        for batch in run.dataset.rows(run.seed, run.scale)? {
            let batch = batch?;
            input.rows += batch.rows as u64;
            input.fingerprint.add_batch(&batch)?;
        }
        Ok(input)
    }
}

/// Our table of the dataset, verified. Rows that do not come back are a wrong answer of ours.
pub(super) fn verified(
    run: &DatasetRun<'_>,
    gathered: &mut Gathered,
    temperature: Temperature,
) -> Result<OurTable> {
    let spec = BlockSpec {
        temperature,
        ..BlockSpec::default()
    };
    let mut table = OurTable::build(run.dataset, run.seed, run.scale, spec)?;
    if let Err(error) = table.verify() {
        if matches!(error, Error::Corrupt { .. }) {
            gathered.wrong_answer("our table did not give back the rows that went in");
        }
        return Err(error);
    }
    Ok(table)
}

/// Our sizes, cold and hot.
fn ours(run: &DatasetRun<'_>, gathered: &mut Gathered, input: &Input) -> Result<()> {
    // One table at a time.
    let cold = verified(run, gathered, Temperature::Cold)?.sizes()?;
    let hot = verified(run, gathered, Temperature::Hot)?.sizes()?;
    if (cold.keys, hot.keys) != (input.rows, input.rows) {
        return Err(Error::InvalidArgument(format!(
            "the dataset gave {} rows, then {} and then {}",
            input.rows, cold.keys, hot.keys
        )));
    }
    let total = |s: Sizes| s.block_bytes + s.long_bytes + s.dictionary_bytes;
    let with_index = total(cold) + INDEX_BYTES_PER_BLOCK * cold.blocks;
    let with_filter = with_index + (FILTER_BITS_PER_KEY * cold.keys).div_ceil(8);
    for (metric, bytes) in [
        ("cold_bytes", total(cold)),
        ("hot_bytes", total(hot)),
        ("cold_bytes_with_index", with_index),
        ("cold_bytes_with_index_and_filter", with_filter),
        ("internal_bytes", cold.internal_bytes),
        ("hot_internal_bytes", hot.internal_bytes),
    ] {
        gathered.add_value(metric, OURS, "bytes", bytes as f64);
    }
    gathered.set("our_cold_blocks", &cold.blocks.to_string());
    gathered.set("our_hot_blocks", &hot.blocks.to_string());
    gathered.set("our_keys", &cold.keys.to_string());
    if run.run == 1 {
        let spec = BlockSpec::default();
        let settings = [
            ("block_bytes", spec.target_bytes),
            ("long_value_limit", spec.long_value_limit),
        ];
        gathered.add_system(SystemInfo {
            name: OURS.to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            settings: BTreeMap::from(settings.map(|(k, v)| (k.to_owned(), v.to_string()))),
        });
    }
    if run.dataset.kind() == Kind::Vectors {
        // The line of the report for a dataset that no rule covers.
        gathered.note(&format!(
            "{}: sizes only, and no rule of gate 1 applies to vectors: ours is {} bytes cold and \
             {} bytes hot, and each rival's is under rival_bytes",
            run.dataset.name(),
            total(cold),
            total(hot)
        ));
    }
    Ok(())
}

/// What one profile of a system holds.
struct Sized {
    profile: String,
    bytes: u64,
    system: SystemInfo,
}

/// The size of the smallest profile of one system, which the first run chooses.
fn rival(
    run: &DatasetRun<'_>,
    gathered: &mut Gathered,
    rivals: &Rivals<'_>,
    system: &str,
    input: &Input,
) -> Result<()> {
    let chosen = format!("profile/{system}");
    let profiles: Vec<String> = if run.run == 1 {
        let all = (rivals.profiles)(system)?;
        all.iter().map(|&profile| profile.to_owned()).collect()
    } else {
        let chosen = gathered.get(&chosen).ok_or_else(|| {
            Error::InvalidArgument(format!(
                "run {} was not told which profile of {system} run 1 chose",
                run.run
            ))
        })?;
        vec![chosen.to_owned()]
    };
    let mut sized = Vec::with_capacity(profiles.len());
    for profile in profiles {
        sized.push(load_and_size(
            run, gathered, rivals, system, profile, input,
        )?);
    }
    // The first of equal ones, so the default wins a tie.
    let smallest = sized.iter().enumerate().min_by_key(|(_, one)| one.bytes);
    let Some((smallest, _)) = smallest else {
        return Err(Error::InvalidArgument(format!("{system} has no profile")));
    };
    let smallest = sized.remove(smallest);
    gathered.add_value("rival_bytes", system, "bytes", smallest.bytes as f64);
    if run.run == 1 {
        gathered.set(&chosen, &smallest.profile);
        for rejected in &sized {
            let key = format!("rival_bytes/{system}/{}", rejected.profile);
            gathered.set(&key, &rejected.bytes.to_string());
        }
        gathered.add_system(smallest.system);
    }
    Ok(())
}

/// Loads one profile into a folder of its own, checks what it hands back and takes its size.
fn load_and_size(
    run: &DatasetRun<'_>,
    gathered: &mut Gathered,
    rivals: &Rivals<'_>,
    system: &str,
    profile: String,
    input: &Input,
) -> Result<Sized> {
    let dir = run.work_dir.join(format!("{system}-{profile}"));
    let mut rival = (rivals.open)(system, &options(run, dir, &profile))?;
    let schema = run.dataset.schema();
    let mut rows = run.dataset.rows(run.seed, run.scale)?;
    let loaded = rival.load(&schema, &mut rows)?;
    if loaded != input.rows {
        let rows = input.rows;
        let what = format!("{system} {profile}: loading took {loaded} of {rows} rows");
        return wrong(gathered, what);
    }
    rival.settle()?;
    let columns: Vec<ColumnId> = schema.columns.iter().map(|c| c.id).collect();
    let (mut handed, mut output) = (0, Fingerprint::new());
    let scanned = rival.reader()?.scan(&columns, &mut |batch| {
        handed += batch.selection.as_ref().map_or(batch.rows, Vec::len) as u64;
        output.add_batch(batch)
    })?;
    let same = output == input.fingerprint;
    if (scanned, handed) != (input.rows, input.rows) || !same {
        let values = if same { "the same" } else { "other" };
        let rows = input.rows;
        let what = format!(
            "{system} {profile}: a full scan of {rows} rows counted {scanned}, handed over \
             {handed} and held {values} values"
        );
        return wrong(gathered, what);
    }
    Ok(Sized {
        bytes: rival.size_on_disk()?,
        system: SystemInfo {
            name: system.to_owned(),
            version: rival.version()?,
            settings: rival.settings()?,
        },
        profile,
    })
}

/// A system gave a wrong answer: the run records a finding and stops. `what` names counts, never
/// values.
fn wrong<T>(gathered: &mut Gathered, what: String) -> Result<T> {
    gathered.wrong_answer(&what);
    Err(Error::InvalidArgument(what))
}

/// What every rival is opened with.
pub(super) fn options(run: &DatasetRun<'_>, dir: PathBuf, profile: &str) -> RivalOpts {
    RivalOpts {
        dir,
        profile: profile.to_owned(),
        cache_bytes: cache_bytes(),
        threads: threads(),
        postgres_bin: run.postgres_bin.to_path_buf(),
    }
}

fn cache_bytes() -> u64 {
    cache_bytes_of(&std::fs::read_to_string("/proc/meminfo").unwrap_or_default())
}

/// What a rival may keep in memory, on a machine that says this of itself in `/proc/meminfo`: a
/// quarter of its memory, and never less than 1 GiB, which is what the run `baseline` gives. A
/// system that says nothing, as a Mac, gets the 1 GiB.
pub fn cache_bytes_of(meminfo: &str) -> u64 {
    let total = meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))
        .and_then(|rest| rest.split_whitespace().next()?.parse::<u64>().ok());
    (total.unwrap_or(0).saturating_mul(1024) / 4).max(LEAST_CACHE_BYTES)
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
}
