//! A lookup and one value touch one batch of the columns they need and no byte of the others,
//! and a batch is decoded within the memory that `decoded_bytes` says.

#![cfg(feature = "count-touched")]

use base::keyenc::{encode_key, shortest_separator};
use base::{ColumnId, ColumnType, ColumnVector, Seq, TableId, Value, VarBytes};
use format::block::{BRANCH_COLUMN, EncodingId, OPERATION_COLUMN, SEQ_COLUMN, Temperature};
use format::encoding::by_id;
use format::encoding::column::{ColumnView, touched};
use format::header::{BlockParts, ColumnPart, assemble};
use format::reader::BlockReader;
use format::stats::column_stats;
use std::collections::BTreeSet;
use testkit::alloc::{CountingAlloc, measure};

#[global_allocator]
static ALLOCATOR: CountingAlloc = CountingAlloc;

const BATCHES: usize = 16;
const ROWS: usize = BATCHES * base::BATCH_ROWS;
/// Versions of each key. 1,024 is not a multiple of it, so most borders between batches fall
/// inside the versions of one key.
const VERSIONS: usize = 3;
/// The seqs of the versions of a key, newest first.
const SEQS: [u64; VERSIONS] = [30_000, 20_000, 10_000];

const FIRST_KEY: ColumnId = ColumnId(1);
const SECOND_KEY: ColumnId = ColumnId(2);
/// Columns outside the key.
const VALUES: [ColumnId; 5] = [
    ColumnId(3),
    ColumnId(4),
    ColumnId(5),
    ColumnId(6),
    ColumnId(7),
];

/// The key of the rows `VERSIONS * number` on, and what it encodes to.
fn key_of(number: usize) -> [Value; 2] {
    [
        Value::I32(number as i32 / 64),
        Value::Text(format!("name-{number:06}").into()),
    ]
}

fn lookup_key(row: usize) -> Vec<u8> {
    let mut out = 1u32.to_be_bytes().to_vec();
    encode_key(&key_of(row / VERSIONS), &[], &mut out).unwrap();
    out.extend_from_slice(&(!SEQS[row % VERSIONS]).to_be_bytes());
    out
}

fn part(
    id: ColumnId,
    ty: ColumnType,
    key_position: u8,
    encoding: EncodingId,
    value: impl Fn(usize) -> Value,
) -> ColumnPart {
    let mut values = ColumnVector::new(ty);
    for row in 0..ROWS {
        values.push(&value(row)).unwrap();
    }
    let mut data = Vec::new();
    by_id(encoding).unwrap().encode(&values, &mut data).unwrap();
    ColumnPart {
        id,
        ty,
        key_position,
        descending: false,
        encoding,
        stats: column_stats(ty, &values).unwrap(),
        data,
        long_values: Vec::new(),
    }
}

/// 16 batches and 10 columns in the encodings of a hot block.
fn block() -> Vec<u8> {
    use ColumnType as T;
    use EncodingId as E;
    let text = |row: usize| Value::Text(format!("a note about row {row}").into());
    let columns = vec![
        part(BRANCH_COLUMN, T::I32, 0, E::CONSTANT, |_| Value::I32(1)),
        part(SEQ_COLUMN, T::I64, 0, E::DICTIONARY, |row| {
            Value::I64(SEQS[row % VERSIONS] as i64)
        }),
        part(OPERATION_COLUMN, T::I16, 0, E::RUN_LENGTH, |_| {
            Value::I16(0)
        }),
        part(FIRST_KEY, T::I32, 1, E::FRAME, |row| {
            key_of(row / VERSIONS)[0].clone()
        }),
        part(SECOND_KEY, T::Text, 2, E::FSST, |row| {
            key_of(row / VERSIONS)[1].clone()
        }),
        part(VALUES[0], T::I64, 0, E::DELTA, |row| {
            Value::I64(1_000_000 + row as i64 * 7)
        }),
        part(VALUES[1], T::F64, 0, E::ALP, |row| {
            Value::F64(row as f64 / 100.0)
        }),
        part(VALUES[2], T::Text, 0, E::FSST, text),
        part(VALUES[3], T::I32, 0, E::BITPACKED, |row| {
            Value::I32((row % 1_000) as i32)
        }),
        part(VALUES[4], T::Text, 0, E::DICTIONARY, |row| {
            Value::Text(["red", "green", "blue"][row % 3].into())
        }),
    ];
    let mut batch_keys = VarBytes::new();
    batch_keys.push(&[]).unwrap();
    for batch in 1..BATCHES {
        let first = batch * base::BATCH_ROWS;
        let separator = shortest_separator(&lookup_key(first - 1), &lookup_key(first));
        batch_keys.push(&separator).unwrap();
    }
    let parts = BlockParts {
        table: TableId(1),
        schema_version: 1,
        temperature: Temperature::Hot,
        key_columns: 2,
        rows: ROWS as u32,
        min_seq: Seq(SEQS[VERSIONS - 1]),
        max_seq: Seq(SEQS[0]),
        deletes: 0,
        batch_keys,
        columns,
    };
    assemble(&parts, None).unwrap()
}

/// The slices of one column that the counter watches.
struct Watched<'a> {
    id: ColumnId,
    /// The whole column data.
    all: &'a [u8],
    shared: &'a [u8],
    batches: Vec<&'a [u8]>,
}

fn watch<'a>(block: &'a [u8], reader: &BlockReader<'_>) -> Vec<Watched<'a>> {
    let columns = &reader.header().columns;
    columns
        .iter()
        .map(|column| {
            // The body of a block that is not sealed follows its open header.
            let start = 64 + column.offset as usize;
            let all = &block[start..start + column.length as usize];
            let view = ColumnView::parse(all).unwrap();
            let batches = (0..BATCHES).map(|batch| view.batch(batch).unwrap());
            Watched {
                id: column.id,
                all,
                shared: view.shared(),
                batches: batches.collect(),
            }
        })
        .collect()
}

/// Which batches of a column were handed out. Panics when bytes outside them and the shared
/// part were.
fn touched_batches(column: &Watched<'_>) -> BTreeSet<usize> {
    let mut batches = BTreeSet::new();
    let mut counted = touched::within(column.shared);
    for (number, batch) in column.batches.iter().enumerate() {
        let bytes = touched::within(batch);
        if bytes > 0 {
            batches.insert(number);
        }
        counted += bytes;
    }
    assert_eq!(
        touched::within(column.all),
        counted,
        "column {}: bytes outside its batches and shared part",
        column.id.0
    );
    batches
}

/// What a lookup and a read handed out of one column.
struct Handed {
    id: ColumnId,
    batches: BTreeSet<usize>,
    /// All bytes, those of the shared part among them.
    bytes: usize,
}

/// Looks a version up and reads one of its values, and says what was handed out.
fn look_up(
    reader: &BlockReader<'_>,
    watched: &[Watched<'_>],
    number: usize,
    max_seq: u64,
    row: usize,
    wanted: ColumnId,
) -> Vec<Handed> {
    touched::reset();
    let found = reader
        .find(base::BranchId(1), &key_of(number), Seq(max_seq))
        .unwrap();
    assert_eq!(found, Some(row as u32), "key {number}, max_seq {max_seq}");
    reader.read_value(wanted, row as u32).unwrap();
    let handed: Vec<Handed> = watched
        .iter()
        .map(|column| Handed {
            id: column.id,
            batches: touched_batches(column),
            bytes: touched::within(column.all),
        })
        .collect();
    // Nothing is handed out from outside the columns.
    let inside: usize = handed.iter().map(|column| column.bytes).sum();
    assert_eq!(touched::total(), inside);
    handed
}

#[test]
fn a_lookup_and_one_value_touch_one_batch_of_what_they_need() {
    let block = block();
    let mut scratch = Vec::new();
    let reader = BlockReader::open(&block, None, &mut scratch).unwrap();
    assert_eq!(reader.header().batches(), BATCHES);
    assert_eq!(reader.header().columns.len(), 10);
    let watched = watch(&block, &reader);
    let looked_up = [BRANCH_COLUMN, SEQ_COLUMN, FIRST_KEY, SECOND_KEY];

    // The first and last rows, rows on both sides of every border, and rows inside batches.
    let mut rows: Vec<usize> = (0..BATCHES)
        .flat_map(|batch| {
            let first = batch * base::BATCH_ROWS;
            [first, first + 1, first + 500, first + base::BATCH_ROWS - 1]
        })
        .collect();
    rows.sort_unstable();
    let mut over_a_border = 0;
    for row in rows {
        let (number, version) = (row / VERSIONS, row % VERSIONS);
        let batch = row / base::BATCH_ROWS;
        // The version itself, and a seq between it and the newer version before it: the lookup
        // of the latter starts in the batch before when the row is the first of its batch.
        let mut seqs = vec![SEQS[version]];
        if version > 0 {
            seqs.push(SEQS[version] + 5_000);
        }
        for max_seq in seqs {
            let wanted = VALUES[row % VALUES.len()];
            let handed = look_up(&reader, &watched, number, max_seq, row, wanted);
            let on_border = row % base::BATCH_ROWS == 0 && batch > 0;
            for Handed { id, batches, bytes } in handed {
                if looked_up.contains(&id) {
                    // The batch of the row, and on a border at most the one before it.
                    let most: BTreeSet<usize> = if on_border {
                        [batch - 1, batch].into()
                    } else {
                        [batch].into()
                    };
                    assert!(
                        batches.is_subset(&most),
                        "row {row}, column {}: batches {batches:?}",
                        id.0
                    );
                    // The branch is one value for all rows, which lies in the shared part.
                    if id != BRANCH_COLUMN {
                        assert!(batches.contains(&batch), "row {row}, column {}", id.0);
                        over_a_border += usize::from(batches.len() == 2);
                    }
                } else if id == wanted {
                    assert_eq!(batches, [batch].into(), "row {row}, column {}", id.0);
                } else {
                    // Not even the shared part.
                    assert_eq!(bytes, 0, "row {row}, column {}", id.0);
                }
            }
        }
    }
    // Some of the lookups did search the batch before the row's.
    assert!(over_a_border > 0);

    // The memory that a batch takes at any moment stays within what was said beforehand.
    for column in &watched {
        for batch in [0, BATCHES - 1] {
            let ty = reader.header().column(column.id).unwrap().ty;
            let bound = reader.decoded_bytes(column.id, batch).unwrap();
            let mut warm = ColumnVector::new(ty);
            reader.read_batch(column.id, batch, &mut warm).unwrap();
            // The counter of touched bytes allocates too, so it is emptied.
            touched::reset();
            let (out, took) = measure(|| {
                let mut out = ColumnVector::new(ty);
                reader.read_batch(column.id, batch, &mut out).unwrap();
                out
            });
            assert_eq!(out, warm);
            assert!(
                took.peak <= bound,
                "column {}, batch {batch}: {} bytes taken, {bound} said",
                column.id.0,
                took.peak
            );
        }
    }
}
