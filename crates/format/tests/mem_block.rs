//! The heap that writing blocks and reading damaged ones takes (contracts A4 and B2).

#[path = "support/seal.rs"]
mod seal;

use base::{
    BATCH_ROWS, Batch, ColumnDef, ColumnId, ColumnType, ColumnVector, Error, MAIN, Result, Seq,
    TableId, TableSchema, Value,
};
use format::block::MAX_BATCH_BYTES;
use format::longvalue::decode_long;
use format::{
    BlockReader, BlockSpec, BlockWriter, LongRef, LongValues, RowBatch, RowMeta, RowOp, Sealer,
    Temperature, frame_block, open_block,
};
use seal::TestSealer;
use std::cell::Cell;
use std::sync::{Arc, Mutex, PoisonError};
use testkit::alloc::{CountingAlloc, measure};
use testkit::{TestRng, for_each_seed, generate, golden, seeds};

#[global_allocator]
static ALLOCATOR: CountingAlloc = CountingAlloc;

/// The counts are of the whole process, so one test runs at a time.
static ALONE: Mutex<()> = Mutex::new(());

/// The seeds of one run, which share the blocks and the copies.
const SEEDS: u64 = 25;
const BLOCKS: usize = 200;
const COPIES: usize = 5_000;

const TYPES: [ColumnType; 20] = [
    ColumnType::Bool,
    ColumnType::I16,
    ColumnType::I32,
    ColumnType::I64,
    ColumnType::F32,
    ColumnType::F64,
    ColumnType::Decimal {
        precision: 38,
        scale: 6,
    },
    ColumnType::Numeric,
    ColumnType::Date,
    ColumnType::Time,
    ColumnType::Timestamp,
    ColumnType::TimestampTz,
    ColumnType::Interval,
    ColumnType::Uuid,
    ColumnType::Text,
    ColumnType::Bytes,
    ColumnType::Json,
    ColumnType::Vector { dims: 64 },
    ColumnType::HalfVector { dims: 7 },
    ColumnType::BitVector { bits: 19 },
];

/// The columns of the tables of a key and six other columns, the types taking turns.
fn schema(table: usize) -> TableSchema {
    let column = |id, ty, nullable| ColumnDef {
        id: ColumnId(id),
        ty,
        nullable,
        missing: None,
    };
    let mut columns = vec![column(1, ColumnType::I64, false)];
    columns.extend((0..6).map(|i| column(2 + i as u32, TYPES[(table * 6 + i) % 20], true)));
    TableSchema {
        table: TableId(1),
        version: 1,
        columns,
        key: vec![ColumnId(1)],
        key_desc: Vec::new(),
        domain_column: None,
        block_bytes: 65_536,
    }
}

/// `batches` batches of generated rows whose key counts up, so that they are in order.
fn input(rng: &mut TestRng, schema: &TableSchema, batches: usize) -> Vec<RowBatch> {
    (0..batches)
        .map(|batch| {
            let mut generated = generate::batch(rng, schema, BATCH_ROWS);
            let first = (batch * BATCH_ROWS) as i64;
            let mut key = ColumnVector::new(ColumnType::I64);
            for row in first..first + BATCH_ROWS as i64 {
                key.push(&Value::I64(row)).unwrap();
            }
            generated.columns[0] = key;
            let meta = (first..first + BATCH_ROWS as i64)
                .map(|row| RowMeta {
                    branch: MAIN,
                    seq: Seq(row as u64 + 1),
                    op: RowOp::Put,
                })
                .collect();
            RowBatch {
                meta,
                batch: Batch {
                    rows: BATCH_ROWS,
                    columns: generated.columns,
                    selection: None,
                },
            }
        })
        .collect()
}

/// Writes all of `input` and returns the blocks made and the largest `memory_bytes` seen.
fn write(
    schema: Arc<TableSchema>,
    spec: BlockSpec,
    input: &[RowBatch],
    sealer: Option<&dyn Sealer>,
) -> (usize, usize) {
    let mut writer = BlockWriter::new(schema, spec);
    let (mut blocks, mut reported) = (0, 0);
    let mut finish = |writer: &mut BlockWriter, reported: &mut usize| {
        *reported = writer.memory_bytes().max(*reported);
        drop(writer.finish(sealer).unwrap());
        blocks += 1;
    };
    for batch in input {
        writer.push(batch).unwrap();
        reported = writer.memory_bytes().max(reported);
        while writer.is_full() {
            finish(&mut writer, &mut reported);
        }
    }
    while writer.pending_rows() > 0 {
        finish(&mut writer, &mut reported);
    }
    (blocks, reported)
}

#[test]
fn writing_takes_no_more_than_memory_bytes_says() {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let share = BLOCKS.div_ceil(seeds(SEEDS).len());
    let all = Cell::new(0);
    for_each_seed(SEEDS, |seed| {
        let mut blocks = 0;
        for table in 0.. {
            if blocks >= share {
                break;
            }
            let mut rng = TestRng::new(seed * 1_000 + table as u64);
            let which = seed as usize + table;
            let schema = schema(which);
            let input = input(&mut rng, &schema, 4);
            let schema = Arc::new(schema);
            let spec = BlockSpec {
                target_bytes: [16 << 10, 64 << 10, 256 << 10][which % 3],
                temperature: if which.is_multiple_of(2) {
                    Temperature::Cold
                } else {
                    Temperature::Hot
                },
                long_value_limit: 8_192,
            };
            let sealer = TestSealer::default();
            let sealer = (which / 2 % 2 == 1).then_some(&sealer as &dyn Sealer);
            let ((made, reported), heap) = measure(|| write(schema.clone(), spec, &input, sealer));
            assert!(
                heap.peak <= reported + (256 << 10),
                "table {table}: a peak of {} bytes, {reported} reported",
                heap.peak
            );
            blocks += made;
        }
        all.set(all.get() + blocks);
    });
    let all = all.get();
    println!("{all} blocks written");
    assert!(seeds(SEEDS).len() == 1 || all >= BLOCKS, "{all} blocks");
}

// ---------------------------------------------------------------------------------------------
// Damaged blocks.

fn stored_len(block: &[u8]) -> usize {
    u32::from_le_bytes(*block[16..].first_chunk().unwrap()) as usize
}

/// Puts `len` back as `stored_len` and makes the checksum good again.
fn repair(block: &mut [u8], len: usize) {
    block[16..20].copy_from_slice(&(len as u32).to_le_bytes());
    block[20..24].fill(0);
    let checksum = kernels::crc::crc32c(0, &block[..len]);
    block[20..24].copy_from_slice(&checksum.to_le_bytes());
}

/// Changes one to four places of `bytes`, most of them among the first `head` bytes or near the
/// places of `starts`, where the lengths and counts are.
fn damage(rng: &mut TestRng, bytes: &mut [u8], head: usize, starts: &[usize]) {
    for _ in 0..1 + rng.below(4) {
        let at = match rng.below(4) {
            0 => rng.below(head.min(bytes.len()) as u64) as usize,
            1 | 2 if !starts.is_empty() => *rng.pick(starts) + rng.below(40) as usize,
            _ => rng.below(bytes.len() as u64) as usize,
        };
        let at = at.min(bytes.len() - 1);
        match rng.below(4) {
            0 => bytes[at] ^= 1 << rng.below(8),
            1 => bytes[at] = rng.next_u64() as u8,
            // A length or a count as large or as small as it gets.
            2 => bytes[at..].iter_mut().take(4).for_each(|b| *b = 0xFF),
            _ => bytes[at..].iter_mut().take(4).for_each(|b| *b = 0),
        }
    }
}

/// A golden file: its data block, and the long value blocks behind it.
struct Golden {
    name: String,
    bytes: Vec<u8>,
    /// The places in the body where column data starts, of a sealed block too.
    starts: Vec<usize>,
}

fn goldens() -> Vec<Golden> {
    let crate_dir = env!("CARGO_MANIFEST_DIR");
    golden::list(crate_dir, 1)
        .into_iter()
        .filter(|file| file.ends_with(".blk"))
        .map(|name| {
            let bytes = golden::read(crate_dir, 1, &name);
            let sealer = TestSealer::default();
            let mut scratch = Vec::new();
            let reader = BlockReader::open(&bytes, Some(&sealer), &mut scratch).unwrap();
            let columns = &reader.header().columns;
            let starts = columns.iter().map(|c| c.offset as usize).collect();
            Golden {
                name,
                bytes,
                starts,
            }
        })
        .collect()
}

/// A damaged copy whose checksums are good, so that the damage is seen only by what reads the
/// content. The body of a sealed block is changed before it is sealed again.
fn damaged(rng: &mut TestRng, golden: &Golden) -> Vec<u8> {
    let len = stored_len(&golden.bytes);
    let sealer = TestSealer::default();
    let mut scratch = Vec::new();
    let open = open_block(&golden.bytes, Some(&sealer), &mut scratch).unwrap();
    let header_len = open.header.header_len as usize;
    let mut copy = if open.header.is_sealed() {
        let mut body = open.body.to_vec();
        damage(rng, &mut body, header_len, &golden.starts);
        let mut block = frame_block(
            open.header.kind,
            open.header.temperature(),
            open.header.header_len,
            &body,
            Some(&sealer),
        )
        .unwrap();
        block.extend_from_slice(&golden.bytes[len..]);
        block
    } else {
        let mut copy = golden.bytes.clone();
        let starts: Vec<usize> = golden.starts.iter().map(|&at| 64 + at).collect();
        damage(rng, &mut copy[..len], 64 + header_len, &starts);
        repair(&mut copy, len);
        copy
    };
    // Now and then a long value block is damaged too.
    let mut at = stored_len(&copy);
    while at + 64 <= copy.len() {
        let chunk = stored_len(&copy[at..]);
        if rng.chance(0.2) {
            damage(rng, &mut copy[at..at + chunk], 96, &[]);
            repair(&mut copy[at..], chunk);
        }
        at += chunk;
    }
    copy
}

struct Behind<'a>(&'a [u8]);

impl LongValues for Behind<'_> {
    fn read(&self, at: &LongRef, out: &mut Vec<u8>) -> Result<()> {
        let blocks = usize::try_from(at.offset)
            .ok()
            .and_then(|from| self.0.get(from..))
            .and_then(|rest| rest.get(..at.stored_len as usize))
            .ok_or(Error::NotFound { what: "long value" })?;
        decode_long(blocks, Some(&TestSealer::default()), at, out)
    }
}

/// Everything a reader gives of a block, one batch of one column at a time. Whether it opened.
fn read_all(bytes: &[u8]) -> bool {
    let sealer = TestSealer::default();
    let behind = Behind(bytes.get(stored_len(bytes)..).unwrap_or_default());
    let mut scratch = Vec::new();
    let Ok(reader) = BlockReader::open(bytes, Some(&sealer), &mut scratch) else {
        return false;
    };
    let reader = reader.with_long_values(&behind);
    let header = reader.header();
    let mut meta = Vec::new();
    for batch in 0..header.batches() {
        let _ = reader.read_meta(batch, &mut meta);
        for column in &header.columns {
            let mut out = ColumnVector::new(column.ty);
            let _ = reader.read_batch(column.id, batch, &mut out);
            let _ = reader.decoded_bytes(column.id, batch);
        }
    }
    let rows = header.rows;
    let mut key = vec![Value::Null; usize::from(header.key_columns)];
    for column in &header.columns {
        for row in [0, rows / 2, rows - 1] {
            let value = reader.read_value(column.id, row);
            let _ = reader.long_ref(column.id, row);
            let place = usize::from(column.key_position).checked_sub(1);
            if let (Some(slot), Ok(value)) = (place.and_then(|p| key.get_mut(p)), value) {
                *slot = value;
            }
        }
    }
    let _ = reader.find(MAIN, &key, Seq(u64::MAX >> 1));
    true
}

#[test]
fn reading_a_damaged_block_takes_no_more_than_two_batches() {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let goldens = goldens();
    assert!(!goldens.is_empty());
    let share = COPIES.div_ceil(seeds(SEEDS).len());
    let bound = 2 * MAX_BATCH_BYTES + (1 << 20);
    let (opened, copies, largest) = (Cell::new(0), Cell::new(0), Cell::new(0));
    for_each_seed(SEEDS, |seed| {
        for copy in 0..share {
            let mut rng = TestRng::new(seed * 1_000_000 + copy as u64);
            let golden = &goldens[(seed as usize + copy) % goldens.len()];
            let bytes = damaged(&mut rng, golden);
            // With this feature, which only tests use, every slice a reader hands out is noted
            // in a list that grows until it is cleared. That list is not the reader's memory.
            #[cfg(feature = "count-touched")]
            format::encoding::column::touched::reset();
            let (read, heap) = measure(|| read_all(&bytes));
            assert!(
                heap.peak < bound,
                "copy {copy} of {}: a peak of {} bytes",
                golden.name,
                heap.peak
            );
            opened.set(opened.get() + usize::from(read));
            copies.set(copies.get() + 1);
            largest.set(heap.peak.max(largest.get()));
        }
    });
    let (opened, copies, largest) = (opened.get(), copies.get(), largest.get());
    println!("{copies} damaged copies, {opened} opened, a peak of at most {largest} bytes");
    assert!(copies >= COPIES);
    assert!(4 * opened > copies, "{opened} of {copies} copies opened");
}
