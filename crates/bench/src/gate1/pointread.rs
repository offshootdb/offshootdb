//! Reads of single rows from hot blocks in memory (M04-S4).
//!
//! The keys of a run are drawn before any is read: rows of the table, each as likely as any other,
//! and with each the block that holds it, since finding the block is the index's work. Each read is
//! timed alone:
//!
//! - `point_read` opens the block, which checks its checksum, finds the key and reads every column,
//!   a long value as its pointer;
//! - `point_read_opened` does the same in blocks that are open already, as from a warm cache;
//! - `point_read_with_long` also gets the long values of the row.

use super::ours::{Field, OurTable};
use super::{DatasetRun, Gathered, size};
use crate::latency::Histogram;
use crate::report::OURS;
use base::{Error, Result, Value};
use datagen::rng::DataRng;
use format::Temperature;
use std::hint::black_box;
use std::time::Instant;

/// How many rows each run reads.
pub const READS: usize = 1_000_000;
/// Below this, the processor's caches may hold much of the table.
const CACHE_MAY_HELP_BELOW: u64 = 256 << 20;

/// A block, and a key that it holds.
type Wanted = (usize, Vec<Value>);
/// The columns of a row, when the key was found.
type Row = Option<Vec<Field>>;

/// Times reads of single rows of one dataset.
pub fn measure(run: &DatasetRun<'_>, gathered: &mut Gathered) -> Result<()> {
    measure_with(run, gathered, READS)
}

/// [`measure`] with `reads` rows.
pub fn measure_with(run: &DatasetRun<'_>, gathered: &mut Gathered, reads: usize) -> Result<()> {
    let table = size::verified(run, gathered, Temperature::Hot)?;
    let sizes = table.sizes()?;
    if sizes.block_bytes + sizes.long_bytes < CACHE_MAY_HELP_BELOW {
        gathered.note(
            "point_read: all blocks together are smaller than 256 MB, so the processor cache may \
             help",
        );
    }
    if table.rows() == 0 {
        gathered.note("point_read: the dataset has no rows, so none was read");
        return Ok(());
    }
    gathered.set("point_read_reads", &reads.to_string());
    let keys = draw(&table, run, reads)?;
    let places = key_places(&table);

    let checked = time(gathered, &keys, &places, |block, key| {
        table.read_in_block(block, key)
    })?;
    gathered.add_latency("point_read", OURS, &checked);

    let mut scratches: Vec<Vec<u8>> = vec![Vec::new(); table.blocks()];
    let readers = scratches.iter_mut().enumerate();
    let readers: Vec<_> = readers
        .map(|(block, scratch)| table.open(block, scratch))
        .collect::<Result<_>>()?;
    let opened = time(gathered, &keys, &places, |block, key| {
        let reader = readers
            .get(block)
            .ok_or(Error::NotFound { what: "block" })?;
        table.read_row(reader, key)
    })?;
    gathered.add_latency("point_read_opened", OURS, &opened);
    drop(readers);

    let with_long = time(gathered, &keys, &places, |block, key| {
        let row = table.read_in_block(block, key)?;
        for field in row.iter().flatten() {
            if let Field::Long(at) = field {
                black_box(table.read_long(block, at)?);
            }
        }
        Ok(row)
    })?;
    gathered.add_latency("point_read_with_long", OURS, &with_long);
    Ok(())
}

/// `reads` keys of rows of the table, in the order they will be read, each drawn alone from all
/// rows, with its block. The same seed and run give the same keys.
fn draw(table: &OurTable, run: &DatasetRun<'_>, reads: usize) -> Result<Vec<Wanted>> {
    let mut rng = DataRng::new(run.seed, "gate1 point read", u64::from(run.run));
    let mut rows: Vec<(u64, usize)> = (0..reads).map(|at| (rng.below(table.rows()), at)).collect();
    // In the order of the table, so that each block is opened once.
    rows.sort_unstable();
    let place = |row: u64| table.block_of(row).ok_or(Error::NotFound { what: "row" });
    let mut keys: Vec<Wanted> = vec![(0, Vec::new()); reads];
    let mut scratch = Vec::new();
    let mut rows = rows.into_iter().peekable();
    while let Some(&(first, _)) = rows.peek() {
        let (block, _) = place(first)?;
        let reader = table.open(block, &mut scratch)?;
        while let Some(&(row, at)) = rows.peek() {
            let (of_row, in_block) = place(row)?;
            if of_row != block {
                break;
            }
            if let Some(key) = keys.get_mut(at) {
                *key = (block, table.key_of(&reader, in_block)?);
            }
            rows.next();
        }
    }
    Ok(keys)
}

/// Where the columns of the key stand in a row.
fn key_places(table: &OurTable) -> Vec<usize> {
    let schema = table.schema();
    let place = |id| schema.columns.iter().position(|c| c.id == id);
    schema.key.iter().filter_map(|&id| place(id)).collect()
}

/// Times `read` for each key: the read until the row is in a black box, and then the freeing of
/// the row, which a caller pays too. Between the two, with the clock stopped, the row is checked to
/// be the one of the key.
fn time(
    gathered: &mut Gathered,
    keys: &[Wanted],
    places: &[usize],
    mut read: impl FnMut(usize, &[Value]) -> Result<Row>,
) -> Result<Histogram> {
    let mut latencies = Histogram::new();
    for (block, key) in keys {
        let started = Instant::now();
        let row = black_box(read(*block, key)?);
        let reading = started.elapsed();
        let right = is_row_of(&row, key, places);
        let started = Instant::now();
        drop(row);
        let took = reading + started.elapsed();
        latencies.record(u64::try_from(took.as_nanos()).unwrap_or(u64::MAX));
        if !right {
            let wrong = "a point read of our table did not give the row of its key";
            gathered.wrong_answer(wrong);
            return Err(Error::InvalidArgument(wrong.to_owned()));
        }
    }
    Ok(latencies)
}

fn is_row_of(row: &Row, key: &[Value], places: &[usize]) -> bool {
    row.as_ref().is_some_and(|fields| {
        places.iter().zip(key).all(|(&at, wanted)| {
            matches!(fields.get(at), Some(Field::Value(found)) if found.same_bits(wanted))
        })
    })
}
