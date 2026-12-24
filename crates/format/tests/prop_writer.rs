//! Properties of the block writer: what it writes reads back as what was pushed, in order, in
//! blocks of the target size, the same bytes each time, and a batch or a sealer that fails loses
//! nothing. The blocks are read with `open_block`, `BlockHeader::parse` and `by_id`.
//!
//! Every test holds [`shared`] but the memory test, which holds it alone: the counting allocator
//! counts the whole process.

use base::keyenc::encode_key;
use base::{
    Batch, BranchId, ColumnDef, ColumnId, ColumnType, ColumnVector, DomainId, Error, KeyId, Result,
    Seq, TableId, TableSchema, Value, VarBytes,
};
use format::block::{
    BlockSpec, EncodedBlock, EncodingId, Opener, RowBatch, RowMeta, RowOp, Sealer, Temperature,
};
use format::encoding::column::StorageClass;
use format::encoding::{by_id, candidates};
use format::header::{BlockHeader, open_block};
use format::longvalue::{decode_long, long_table_len, read_long_table};
use format::stats::column_stats;
use format::writer::BlockWriter;
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard};
use testkit::alloc::{CountingAlloc, measure};
use testkit::generate::{self, SchemaOptions};
use testkit::{TestRng, for_each_seed};

#[global_allocator]
static ALLOCATOR: CountingAlloc = CountingAlloc;

static ALONE: RwLock<()> = RwLock::new(());

fn shared() -> RwLockReadGuard<'static, ()> {
    ALONE.read().unwrap_or_else(PoisonError::into_inner)
}

const KIB: usize = 1 << 10;
const RAW_CAP: u64 = 4 << 20;
const ROW_CAP: u32 = 65_536;
const SEEDS: u64 = 25;

// Sealing that a test can make fail.

/// Not encryption: each byte XORed, and a tag of 16 bytes. `fails_in` nonces or seals from now,
/// one call fails.
#[derive(Default)]
struct Xor {
    nonces: AtomicU64,
    fails_in: AtomicU32,
}

impl Xor {
    fn failing(after: u32) -> Xor {
        Xor {
            nonces: AtomicU64::new(0),
            fails_in: AtomicU32::new(after + 1),
        }
    }

    fn call(&self) -> Result<()> {
        match self.fails_in.load(Relaxed) {
            0 => Ok(()),
            left => {
                self.fails_in.store(left - 1, Relaxed);
                if left == 1 {
                    Err(Error::NotSupported("the sealer of this test fails"))
                } else {
                    Ok(())
                }
            }
        }
    }
}

impl Sealer for Xor {
    fn domain(&self) -> DomainId {
        DomainId(7)
    }
    fn key_id(&self) -> KeyId {
        KeyId(9)
    }
    fn next_nonce(&self) -> Result<[u8; 12]> {
        self.call()?;
        let mut nonce = [0; 12];
        nonce[..8].copy_from_slice(&self.nonces.fetch_add(1, Relaxed).to_le_bytes());
        Ok(nonce)
    }
    fn seal(&self, nonce: &[u8; 12], _aad: &[u8], body: &mut Vec<u8>) -> Result<()> {
        self.call()?;
        body.iter_mut().for_each(|byte| *byte ^= nonce[0] ^ 0x5A);
        body.extend_from_slice(&[0xA5; 16]);
        Ok(())
    }
}

impl Opener for Xor {
    fn open(
        &self,
        _domain: DomainId,
        _key_id: KeyId,
        nonce: &[u8; 12],
        _aad: &[u8],
        body: &mut Vec<u8>,
    ) -> Result<()> {
        assert_eq!(body[body.len() - 16..], [0xA5; 16]);
        body.truncate(body.len() - 16);
        body.iter_mut().for_each(|byte| *byte ^= nonce[0] ^ 0x5A);
        Ok(())
    }
}

// Rows, as the test sees them.

#[derive(Clone, Debug)]
struct Row {
    meta: RowMeta,
    values: Vec<Value>,
}

fn key_at(schema: &TableSchema) -> Vec<usize> {
    schema
        .key
        .iter()
        .map(|&id| schema.columns.iter().position(|c| c.id == id).unwrap())
        .collect()
}

fn lookup_key(schema: &TableSchema, row: &Row) -> Vec<u8> {
    let values: Vec<Value> = key_at(schema)
        .into_iter()
        .map(|at| row.values[at].clone())
        .collect();
    let mut key = row.meta.branch.0.to_be_bytes().to_vec();
    encode_key(&values, &schema.key_desc, &mut key).unwrap();
    key.extend_from_slice(&(!row.meta.seq.0).to_be_bytes());
    key
}

/// What a block must give back for a row: a delete has nothing but its key.
fn expected(schema: &TableSchema, row: &Row) -> Row {
    let mut row = row.clone();
    if row.meta.op == RowOp::Delete {
        let key = key_at(schema);
        for (at, value) in row.values.iter_mut().enumerate() {
            if !key.contains(&at) {
                *value = Value::Null;
            }
        }
    }
    row
}

fn sort(schema: &TableSchema, rows: &mut [Row]) {
    rows.sort_by_cached_key(|row| lookup_key(schema, row));
}

/// `count` rows of generated values over three branches, a tenth of them deletes, sorted. Every
/// row has its own sequence number, so no two have one lookup key.
fn generated(rng: &mut TestRng, schema: &TableSchema, count: usize) -> Vec<Row> {
    let mut rows = Vec::with_capacity(count);
    while rows.len() < count {
        let batch = generate::batch(rng, schema, (count - rows.len()).min(1024));
        for at in 0..batch.rows {
            let meta = RowMeta {
                branch: BranchId(rng.below(3) as u32),
                seq: Seq(rows.len() as u64 * 8 + rng.below(8)),
                op: if rng.chance(0.1) {
                    RowOp::Delete
                } else {
                    RowOp::Put
                },
            };
            let values = batch.columns.iter().map(|c| c.get(at).unwrap()).collect();
            rows.push(Row { meta, values });
        }
    }
    sort(schema, &mut rows);
    rows
}

fn row_batch(schema: &TableSchema, rows: &[Row]) -> RowBatch {
    let columns = schema
        .columns
        .iter()
        .enumerate()
        .map(|(at, def)| {
            let mut column = ColumnVector::new(def.ty);
            for row in rows {
                column.push(&row.values[at]).unwrap();
            }
            column
        })
        .collect();
    RowBatch {
        meta: rows.iter().map(|row| row.meta).collect(),
        batch: Batch {
            rows: rows.len(),
            columns,
            selection: None,
        },
    }
}

/// Every row that is pending, made into blocks.
fn drain(writer: &mut BlockWriter, sealer: Option<&dyn Sealer>) -> Vec<EncodedBlock> {
    let mut blocks = Vec::new();
    while writer.pending_rows() > 0 {
        blocks.push(writer.finish(sealer).unwrap());
    }
    blocks
}

fn blocks_of(
    schema: &TableSchema,
    spec: BlockSpec,
    rows: &[Row],
    sealer: Option<&dyn Sealer>,
) -> Vec<EncodedBlock> {
    let mut writer = BlockWriter::new(Arc::new(schema.clone()), spec);
    for part in rows.chunks(1024) {
        writer.push(&row_batch(schema, part)).unwrap();
    }
    drain(&mut writer, sealer)
}

// Reading a block back.

fn header_of(block: &EncodedBlock, opener: Option<&dyn Opener>) -> (BlockHeader, Vec<u8>) {
    let mut scratch = Vec::new();
    let data = &block.bytes[..block.stats.block_len as usize];
    let open = open_block(data, opener, &mut scratch).unwrap();
    assert_eq!(open.header.stored_len, block.stats.block_len);
    let header = BlockHeader::parse(open.body, open.header.header_len).unwrap();
    let body = open.body.to_vec();
    (header, body)
}

fn long_value(ty: ColumnType, bytes: Vec<u8>) -> Value {
    match ty {
        ColumnType::Text => Value::Text(String::from_utf8(bytes).unwrap().into()),
        ColumnType::Json => Value::Json(String::from_utf8(bytes).unwrap().into()),
        ColumnType::Bytes => Value::Bytes(bytes.into()),
        ColumnType::Numeric => Value::Numeric(bytes.into()),
        other => panic!("a long value of {other:?}"),
    }
}

/// The header and the rows of a block, long values and all.
fn read(block: &EncodedBlock, opener: Option<&dyn Opener>) -> (BlockHeader, Vec<Row>) {
    let (header, body) = header_of(block, opener);
    let long = &block.bytes[block.stats.block_len as usize..];
    let mut long_read = 0;
    let count = header.rows as usize;
    let mut columns = Vec::new();
    for desc in &header.columns {
        let data = &body[desc.offset as usize..(desc.offset + desc.length) as usize];
        let encoding = by_id(desc.encoding).unwrap();
        let mut values = Vec::with_capacity(count);
        for batch in 0..header.batches() {
            let mut out = ColumnVector::new(desc.ty);
            encoding.decode_batch(data, batch, &mut out).unwrap();
            values.extend((0..out.len()).map(|row| out.get(row).unwrap()));
        }
        assert_eq!(values.len(), count);
        if desc.long_values > 0 {
            let at = ((desc.offset + desc.length) as usize).next_multiple_of(8);
            let table = &body[at..at + long_table_len(desc.long_values as usize)];
            let refs = read_long_table(table, desc.long_values, header.rows, desc.id, header.table);
            for (row, reference) in refs.unwrap() {
                // One behind another, in column then row order.
                assert_eq!(reference.offset, long_read);
                long_read += u64::from(reference.stored_len);
                let stored = &long[reference.offset as usize..long_read as usize];
                let mut value = Vec::new();
                decode_long(stored, opener, &reference, &mut value).unwrap();
                let empty = long_value(desc.ty, Vec::new());
                if desc.ty != ColumnType::Numeric {
                    assert_eq!(values[row as usize], empty);
                }
                values[row as usize] = long_value(desc.ty, value);
            }
        }
        columns.push(values);
    }
    assert_eq!(long_read, long.len() as u64);

    let rows = (0..count)
        .map(|row| {
            let number = |column: usize| match columns[column][row] {
                Value::I32(v) => u64::from(v.cast_unsigned()),
                Value::I64(v) => v.cast_unsigned(),
                Value::I16(v) => u64::from(v.cast_unsigned()),
                ref other => panic!("an internal column holds {other:?}"),
            };
            Row {
                meta: RowMeta {
                    branch: BranchId(number(0) as u32),
                    seq: Seq(number(1)),
                    op: match number(2) {
                        0 => RowOp::Put,
                        _ => RowOp::Delete,
                    },
                },
                values: columns[3..].iter().map(|c| c[row].clone()).collect(),
            }
        })
        .collect();
    (header, rows)
}

/// Checks the blocks against the rows that were pushed: every row, in order, bit for bit, and
/// what the header and the statistics say about each block.
fn check(schema: &TableSchema, rows: &[Row], blocks: &[EncodedBlock], opener: Option<&dyn Opener>) {
    let mut rest = rows;
    for block in blocks {
        let (header, read) = read(block, opener);
        let count = header.rows as usize;
        assert!(
            count <= rest.len(),
            "{count} rows where {} are left",
            rest.len()
        );
        let (pushed, later) = rest.split_at(count);
        rest = later;
        let wanted: Vec<Row> = pushed.iter().map(|row| expected(schema, row)).collect();
        for (at, (read, wanted)) in read.iter().zip(&wanted).enumerate() {
            assert_eq!(read.meta, wanted.meta, "row {at}");
            for (column, (read, wanted)) in read.values.iter().zip(&wanted.values).enumerate() {
                assert!(
                    read.same_bits(wanted),
                    "row {at}, column {column}: {read:?} for {wanted:?}"
                );
            }
        }

        let keys: Vec<Vec<u8>> = wanted.iter().map(|row| lookup_key(schema, row)).collect();
        let stats = &block.stats;
        assert_eq!(stats.rows, header.rows);
        assert_eq!(
            (&stats.first_key, &stats.last_key),
            (&keys[0], &keys[count - 1])
        );
        let seqs = wanted.iter().map(|row| row.meta.seq);
        assert_eq!(stats.min_seq, seqs.clone().min().unwrap());
        assert_eq!(stats.max_seq, seqs.max().unwrap());
        assert_eq!(
            (header.min_seq, header.max_seq),
            (stats.min_seq, stats.max_seq)
        );
        let deletes = wanted.iter().filter(|r| r.meta.op == RowOp::Delete).count();
        assert_eq!(
            (stats.deletes, header.deletes),
            (deletes as u32, deletes as u32)
        );
        assert_eq!(header.table, schema.table);
        assert_eq!(header.schema_version, schema.version);
        assert_eq!(usize::from(header.key_columns), schema.key.len());

        // Each batch key is above the batch before and at most the first key of its own.
        for batch in 1..header.batches() {
            let entry = header.batch_keys.get(batch).unwrap();
            let start = batch * 1024;
            assert!(keys[start - 1].as_slice() < entry && entry <= keys[start].as_slice());
        }

        // The statistics are those of the real values.
        let descs = header.columns[3..].iter().zip(&schema.columns);
        for (at, (desc, def)) in descs.enumerate() {
            assert_eq!(desc.id, def.id);
            let position = schema.key.iter().position(|&id| id == def.id);
            assert_eq!(
                usize::from(desc.key_position),
                position.map_or(0, |p| p + 1)
            );
            let descending = position.and_then(|p| schema.key_desc.get(p)) == Some(&true);
            assert_eq!(desc.descending, descending, "column {at}");
            let mut column = ColumnVector::new(def.ty);
            wanted
                .iter()
                .for_each(|r| column.push(&r.values[at]).unwrap());
            assert_eq!(
                desc.stats,
                column_stats(def.ty, &column).unwrap(),
                "column {at}"
            );
            let size = &stats.columns[3 + at];
            assert_eq!((size.id, size.encoding), (def.id, desc.encoding));
            assert_eq!(size.nulls, desc.stats.nulls);
        }
        let long: u32 = header.columns.iter().map(|c| c.long_values).sum();
        assert_eq!(stats.long_values, long);
        let raw: u64 = stats.columns.iter().map(|c| c.raw_bytes).sum();
        assert_eq!(stats.raw_bytes, raw);
    }
    assert!(rest.is_empty(), "{} rows were not written", rest.len());
}

fn spec(target: usize, temperature: Temperature, long_value_limit: u32) -> BlockSpec {
    BlockSpec {
        target_bytes: target as u32,
        temperature,
        long_value_limit,
    }
}

// The properties.

#[test]
fn the_rows_of_all_blocks_are_the_rows_pushed() {
    let _shared = shared();
    let (blocks_seen, long_seen, mixed_seen) = (Cell::new(0), Cell::new(0), Cell::new(0));
    for_each_seed(SEEDS, |seed| {
        let mut rng = TestRng::new(seed);
        let options = SchemaOptions {
            max_columns: 10,
            max_key_columns: 3,
        };
        let schema = generate::schema(&mut rng, &options);
        if schema.key_desc.contains(&true) && schema.key_desc.contains(&false) {
            mixed_seen.set(mixed_seen.get() + 1);
        }
        let count = 1 + rng.below(3_000) as usize;
        let rows = generated(&mut rng, &schema, count);
        let target = *rng.pick(&[4 * KIB, 16 * KIB, 64 * KIB]);
        let limit = *rng.pick(&[256, 1_024, 8_192]);
        let sealed = rng.chance(0.3);
        for temperature in [Temperature::Hot, Temperature::Cold] {
            let sealer = Xor::default();
            let seals: Option<&dyn Sealer> = if sealed { Some(&sealer) } else { None };
            let opens: Option<&dyn Opener> = if sealed { Some(&sealer) } else { None };
            // Batches of any size, with a block taken when the writer says it is full.
            let mut writer =
                BlockWriter::new(Arc::new(schema.clone()), spec(target, temperature, limit));
            let mut blocks = Vec::new();
            let mut left = rows.as_slice();
            while !left.is_empty() {
                let size = (1 + rng.below(700) as usize).min(left.len());
                writer.push(&row_batch(&schema, &left[..size])).unwrap();
                left = &left[size..];
                if writer.is_full() {
                    blocks.push(writer.finish(seals).unwrap());
                }
            }
            blocks.extend(drain(&mut writer, seals));
            check(&schema, &rows, &blocks, opens);
            blocks_seen.set(blocks_seen.get() + blocks.len());
            let long: u32 = blocks.iter().map(|b| b.stats.long_values).sum();
            long_seen.set(long_seen.get() + long);
        }
    });
    if testkit::seeds(SEEDS).len() >= SEEDS as usize {
        assert!(blocks_seen.get() > 100 && long_seen.get() > 0 && mixed_seen.get() > 0);
    }
}

/// The bytes a row puts into its data block before encoding: a long value is its reference.
fn row_size(schema: &TableSchema, row: &Row, limit: usize) -> usize {
    let key = key_at(schema);
    let values = expected(schema, row).values;
    let sizes = schema.columns.iter().zip(&values).enumerate();
    14 + sizes
        .map(
            |(at, (def, value))| match StorageClass::of_type(def.ty).unwrap().stored_width() {
                Some(width) => width,
                None => {
                    let len = match value {
                        Value::Text(v) | Value::Json(v) => v.len(),
                        Value::Bytes(v) | Value::Numeric(v) => v.len(),
                        _ => 0,
                    };
                    if len > limit && !key.contains(&at) {
                        24
                    } else {
                        len
                    }
                }
            },
        )
        .sum::<usize>()
}

/// A block is at a cap when it holds 65,536 rows, or when the next row would take it past 4 MiB
/// of raw data.
fn at_a_cap(block: &EncodedBlock, next: &Row, schema: &TableSchema) -> bool {
    let next: usize = expected(schema, next)
        .values
        .iter()
        .zip(&schema.columns)
        .map(
            |(value, def)| match StorageClass::of_type(def.ty).unwrap().stored_width() {
                Some(width) => width,
                None => match value {
                    Value::Text(v) | Value::Json(v) => v.len(),
                    Value::Bytes(v) | Value::Numeric(v) => v.len(),
                    _ => 0,
                },
            },
        )
        .sum();
    block.stats.rows == ROW_CAP || block.stats.raw_bytes + 14 + next as u64 > RAW_CAP
}

/// Every block but the last is within 5% of the target, unless it is at a cap or holds, or stops
/// in front of, a row over 5% of the target. Gives how many blocks were held to it.
fn check_sizes(
    schema: &TableSchema,
    rows: &[Row],
    blocks: &[EncodedBlock],
    spec: BlockSpec,
) -> usize {
    let target = spec.target_bytes as usize;
    let limit = spec.long_value_limit as usize;
    let mut start = 0;
    let mut held = 0;
    for (number, block) in blocks.iter().enumerate() {
        let end = start + block.stats.rows as usize;
        let len = block.stats.block_len as usize;
        if number + 1 < blocks.len() {
            let big = rows[start..=end]
                .iter()
                .any(|row| row_size(schema, row, limit) > target / 20);
            if !big && !at_a_cap(block, &rows[end], schema) {
                assert!(
                    (target * 95..=target * 105).contains(&(len * 100)),
                    "block {number} of {}, {} rows: {len} bytes for a target of {target}",
                    blocks.len(),
                    block.stats.rows
                );
                held += 1;
            }
        }
        start = end;
    }
    held
}

/// Generated rows in blocks, as the size property makes them: the seed picks the target.
fn blocks_of_seed(seed: u64) -> (TableSchema, Vec<Row>, BlockSpec, Vec<EncodedBlock>) {
    let mut rng = TestRng::new(seed);
    let target = [16 * KIB, 64 * KIB, 256 * KIB][(seed % 3) as usize];
    let options = SchemaOptions {
        max_columns: 8,
        max_key_columns: 3,
    };
    let schema = generate::schema(&mut rng, &options);
    let count = [6_000, 12_000, 30_000][(seed % 3) as usize];
    let rows = generated(&mut rng, &schema, count);
    let spec = spec(target, Temperature::Hot, 8_192);
    let blocks = blocks_of(&schema, spec, &rows, None);
    (schema, rows, spec, blocks)
}

/// A dictionary that goes over 4,096 entries just above the target: tries in proportion to one
/// side overshoot the jump every time, and the rows that fit lie below it.
#[test]
fn seed_11_finds_the_rows_that_fit_below_a_jump() {
    let _shared = shared();
    let (schema, rows, spec, blocks) = blocks_of_seed(11);
    assert_eq!(check_sizes(&schema, &rows, &blocks, spec), 1);
}

/// Generated rows can move the size of a block by more than the 10% between the bounds with one
/// row more: a dictionary goes over 4,096 entries, or a column stops being constant. So only the
/// upper bound holds for them.
#[test]
fn no_block_of_generated_rows_is_over_105_percent_of_the_target() {
    let _shared = shared();
    for_each_seed(SEEDS, |seed| {
        let (_, _, spec, blocks) = blocks_of_seed(seed);
        for (number, block) in blocks.iter().enumerate() {
            let (rows, len) = (block.stats.rows, block.stats.block_len);
            assert!(
                rows == 1 || u64::from(len) * 100 <= u64::from(spec.target_bytes) * 105,
                "block {number} of {}, {rows} rows: {len} bytes for a target of {}",
                blocks.len(),
                spec.target_bytes
            );
        }
    });
}

/// Rows whose block grows evenly with their number, in blocks: a key, and values that no
/// encoding shortens much, so that every row adds about the same bytes. The seed picks the
/// target, as for generated rows.
fn even_blocks_of_seed(seed: u64) -> (TableSchema, Vec<Row>, BlockSpec, Vec<EncodedBlock>) {
    let mut rng = TestRng::new(seed);
    let target = [16 * KIB, 64 * KIB, 256 * KIB][(seed % 3) as usize];
    let count = [6_000, 12_000, 30_000][(seed % 3) as usize];
    let types = [
        ColumnType::I64,
        ColumnType::Uuid,
        ColumnType::Bytes,
        ColumnType::Text,
    ];
    let mut schema = pair(*rng.pick(&types));
    for id in 3..3 + rng.below(5) as u32 {
        let mut column = schema.columns[1].clone();
        column.id = ColumnId(id);
        column.ty = *rng.pick(&types);
        column.nullable = rng.chance(0.5);
        schema.columns.push(column);
    }
    schema.key_desc = vec![rng.chance(0.5)];
    let mut rows: Vec<Row> = (0..count)
        .map(|at| {
            let mut values = vec![Value::I64(at)];
            for column in &schema.columns[1..] {
                let null = column.nullable && rng.chance(0.1);
                let len = rng.below(48) as usize;
                values.push(match column.ty {
                    _ if null => Value::Null,
                    ColumnType::I64 => Value::I64(rng.next_u64().cast_signed()),
                    ColumnType::Uuid => {
                        let mut uuid = [0; 16];
                        uuid.copy_from_slice(&rng.bytes(16));
                        Value::Uuid(uuid)
                    }
                    ColumnType::Bytes => Value::Bytes(rng.bytes(len).into()),
                    _ => {
                        let letters: String = (0..len)
                            .map(|_| (b'!' + rng.below(94) as u8) as char)
                            .collect();
                        text(letters)
                    }
                });
            }
            let meta = RowMeta {
                branch: BranchId(rng.below(3) as u32),
                seq: Seq(at as u64 * 8 + rng.below(8)),
                op: if rng.chance(0.1) {
                    RowOp::Delete
                } else {
                    RowOp::Put
                },
            };
            Row { meta, values }
        })
        .collect();
    sort(&schema, &mut rows);
    let spec = spec(target, Temperature::Hot, 8_192);
    let blocks = blocks_of(&schema, spec, &rows, None);
    (schema, rows, spec, blocks)
}

#[test]
fn every_block_but_the_last_is_within_5_percent_of_the_target() {
    let _shared = shared();
    let held = Cell::new(0);
    for_each_seed(SEEDS, |seed| {
        let (schema, rows, spec, blocks) = even_blocks_of_seed(seed);
        held.set(held.get() + check_sizes(&schema, &rows, &blocks, spec));
    });
    if testkit::seeds(SEEDS).len() >= SEEDS as usize {
        assert!(
            held.get() >= 40,
            "only {} blocks were held to the rule",
            held.get()
        );
    }
}

#[test]
fn equal_input_gives_equal_bytes_and_a_hot_block_has_no_zstd() {
    let _shared = shared();
    let zstd = [EncodingId::ZSTD, EncodingId::ZSTD_DICT];
    let cold_zstd = Cell::new(0);
    for_each_seed(SEEDS, |seed| {
        let mut rng = TestRng::new(seed);
        let schema = generate::schema(&mut rng, &SchemaOptions::default());
        let count = 1 + rng.below(3_000) as usize;
        let rows = generated(&mut rng, &schema, count);
        for temperature in [Temperature::Hot, Temperature::Cold] {
            let spec = spec(16 * KIB, temperature, 1_024);
            let (first, second) = (Xor::default(), Xor::default());
            let one = blocks_of(&schema, spec, &rows, Some(&first));
            let two = blocks_of(&schema, spec, &rows, Some(&second));
            assert_eq!(one.len(), two.len());
            for (one, two) in one.iter().zip(&two) {
                assert!(one.bytes == two.bytes, "the bytes of two runs differ");
                assert_eq!(one.stats, two.stats);
            }
            let used = one
                .iter()
                .flat_map(|block| header_of(block, Some(&first)).0.columns)
                .filter(|column| zstd.contains(&column.encoding))
                .count();
            match temperature {
                Temperature::Hot => assert_eq!(used, 0),
                Temperature::Cold => cold_zstd.set(cold_zstd.get() + used),
            }
        }
    });
    if testkit::seeds(SEEDS).len() >= SEEDS as usize {
        assert!(cold_zstd.get() > 0, "no cold block used zstd");
    }
}

// The picks.

/// A table of a key and one value column.
fn pair(ty: ColumnType) -> TableSchema {
    let column = |id, ty, nullable| ColumnDef {
        id: ColumnId(id),
        ty,
        nullable,
        missing: None,
    };
    TableSchema {
        table: TableId(5),
        version: 1,
        columns: vec![column(1, ColumnType::I64, false), column(2, ty, true)],
        key: vec![ColumnId(1)],
        key_desc: Vec::new(),
        domain_column: None,
        block_bytes: 65_536,
    }
}

/// Puts with the keys `0..`, the value of row `at` being `value(at)`.
fn pairs(count: usize, mut value: impl FnMut(usize) -> Value) -> Vec<Row> {
    (0..count)
        .map(|at| Row {
            meta: RowMeta {
                branch: BranchId(0),
                seq: Seq(1),
                op: RowOp::Put,
            },
            values: vec![Value::I64(at as i64), value(at)],
        })
        .collect()
}

fn text(value: impl Into<String>) -> Value {
    Value::Text(value.into().into_boxed_str())
}

const WORDS: [&str; 16] = [
    "account", "balance", "branch", "commit", "the", "of", "a", "order", "shipped", "pending",
    "customer", "from", "to", "paid", "invoice", "note",
];

fn sentence(rng: &mut TestRng, words: u64) -> String {
    let words: Vec<&str> = (0..words).map(|_| *rng.pick(&WORDS)).collect();
    words.join(" ")
}

/// Twenty shapes of a column of 20,000 rows.
fn shapes() -> Vec<(&'static str, ColumnType, Vec<Row>)> {
    const ROWS: usize = 20_000;
    let rng = &mut TestRng::new(0x5EED);
    let decimal = ColumnType::Decimal {
        precision: 38,
        scale: 2,
    };
    let mut shapes: Vec<(&'static str, ColumnType, Vec<Row>)> = Vec::new();
    let mut add = |name, ty, value: &mut dyn FnMut(usize) -> Value| {
        shapes.push((name, ty, pairs(ROWS, value)));
    };
    use ColumnType as T;
    add("i64 constant", T::I64, &mut |_| Value::I64(42));
    add("i64 rising", T::I64, &mut |at| {
        Value::I64(1_000_000 + at as i64)
    });
    add("i64 random", T::I64, &mut |_| {
        Value::I64(rng.next_u64().cast_signed())
    });
    add("i64 small range", T::I64, &mut |_| {
        Value::I64(5_000 + rng.below(1_000) as i64)
    });
    let mut time = 1_700_000_000_000_000;
    add("timestamps with gaps", T::Timestamp, &mut |_| {
        time += rng.below(2_000_000) as i64;
        Value::Timestamp(time)
    });
    add("i32 runs", T::I32, &mut |at| {
        Value::I32((at / 500) as i32 * 7919)
    });
    let few: Vec<i64> = (0..5).map(|_| rng.next_u64().cast_signed()).collect();
    add("i64 of 5 values", T::I64, &mut |_| {
        Value::I64(*rng.pick(&few))
    });
    add("i32 with outliers", T::I32, &mut |_| {
        let value = if rng.chance(0.01) {
            rng.next_u64() as i32
        } else {
            rng.below(100) as i32
        };
        Value::I32(value)
    });
    add("i16 half null", T::I16, &mut |at| {
        if at % 2 == 0 {
            Value::Null
        } else {
            Value::I16(rng.below(10) as i16)
        }
    });
    add("bool random", T::Bool, &mut |_| {
        Value::Bool(rng.chance(0.5))
    });
    add("bool nearly all true", T::Bool, &mut |at| {
        Value::Bool(at % 4_999 != 0)
    });
    add("f64 cents", T::F64, &mut |_| {
        Value::F64(rng.below(1_000_000) as f64 / 100.0)
    });
    add("f64 random bits", T::F64, &mut |_| {
        Value::F64(f64::from_bits(rng.next_u64()))
    });
    add("f32 of 16 values", T::F32, &mut |_| {
        Value::F32(rng.below(16) as f32 * 0.25)
    });
    add("decimal prices", decimal, &mut |_| {
        Value::Decimal(i128::from(rng.below(10_000_000)))
    });
    add("text of 8 values", T::Text, &mut |_| {
        text(WORDS[rng.below(8) as usize])
    });
    add("text sentences", T::Text, &mut |_| {
        let words = 3 + rng.below(12);
        text(sentence(rng, words))
    });
    add("text ids, mostly null", T::Text, &mut |at| {
        if at % 16 == 0 {
            text(format!("user-{at:08}"))
        } else {
            Value::Null
        }
    });
    add("bytes random", T::Bytes, &mut |_| {
        let len = rng.below(48) as usize;
        Value::Bytes(rng.bytes(len).into())
    });
    add("uuid random", T::Uuid, &mut |_| {
        let mut uuid = [0; 16];
        uuid.copy_from_slice(&rng.bytes(16));
        Value::Uuid(uuid)
    });
    shapes
}

#[test]
fn the_kept_encoding_is_within_5_percent_of_the_best_on_20_shapes() {
    let _shared = shared();
    let shapes = shapes();
    assert_eq!(shapes.len(), 20);
    let mut worse = Vec::new();
    for (name, ty, rows) in shapes {
        let schema = pair(ty);
        let class = StorageClass::of_type(ty).unwrap();
        for temperature in [Temperature::Hot, Temperature::Cold] {
            // All rows in one block, so that the candidates have the same column to encode.
            let mut writer =
                BlockWriter::new(Arc::new(schema.clone()), spec(1 << 20, temperature, 8_192));
            writer.push(&row_batch(&schema, &rows)).unwrap();
            let block = writer.finish(None).unwrap();
            assert_eq!(block.stats.rows as usize, rows.len(), "{name}");
            let kept = block.stats.columns[4].stored_bytes as usize;

            let column = row_batch(&schema, &rows).batch.columns.remove(1);
            let (best, id) = candidates(class, temperature)
                .iter()
                .filter_map(|&id| {
                    let mut data = Vec::new();
                    by_id(id).unwrap().encode(&column, &mut data).ok()?;
                    Some((data.len(), id))
                })
                .min_by_key(|&(len, _)| len)
                .unwrap();
            if kept * 100 > best * 105 {
                let used = block.stats.columns[4].encoding;
                worse.push(format!(
                    "{name}, {temperature:?}: encoding {} takes {kept}, encoding {} {best}",
                    used.0, id.0
                ));
            }
        }
    }
    assert!(worse.is_empty(), "{worse:#?}");
}

// The cases of their own.

/// The rows of a small table: a key, a text that may be null and an integer that may not.
fn account_schema() -> TableSchema {
    let column = |id, ty, nullable| ColumnDef {
        id: ColumnId(id),
        ty,
        nullable,
        missing: None,
    };
    TableSchema {
        table: TableId(9),
        version: 3,
        columns: vec![
            column(1, ColumnType::I64, false),
            column(2, ColumnType::Text, true),
            column(4, ColumnType::I32, false),
        ],
        key: vec![ColumnId(1)],
        key_desc: Vec::new(),
        domain_column: None,
        block_bytes: 65_536,
    }
}

fn account(key: i64, seq: u64, note: Value) -> Row {
    Row {
        meta: RowMeta {
            branch: BranchId(1),
            seq: Seq(seq),
            op: RowOp::Put,
        },
        values: vec![Value::I64(key), note, Value::I32(key as i32)],
    }
}

#[test]
fn a_refused_batch_changes_nothing() {
    let _shared = shared();
    let schema = account_schema();
    let mut writer = BlockWriter::new(
        Arc::new(schema.clone()),
        spec(64 * KIB, Temperature::Hot, 8_192),
    );
    let good = |key| account(key, 5, text("fine"));
    let mut pushed = vec![good(10), good(11)];
    writer.push(&row_batch(&schema, &pushed)).unwrap();

    let refused = |writer: &mut BlockWriter, case: &str, batch: RowBatch| {
        let before = (writer.pending_rows(), writer.memory_bytes());
        let result = writer.push(&batch);
        assert!(
            matches!(result, Err(Error::InvalidArgument(_))),
            "{case}: {result:?}"
        );
        assert_eq!(
            (writer.pending_rows(), writer.memory_bytes()),
            before,
            "{case}"
        );
    };
    // A good row in front of the bad one must not get in either.
    let bad = |last: Row| row_batch(&schema, &[good(20), last]);
    refused(&mut writer, "unsorted rows", bad(good(19)));
    refused(&mut writer, "equal keys", bad(good(20)));
    refused(
        &mut writer,
        "an older version first",
        bad(account(20, 6, Value::Null)),
    );
    refused(
        &mut writer,
        "at the last row pushed",
        row_batch(&schema, &[good(11)]),
    );
    refused(
        &mut writer,
        "before the last row pushed",
        row_batch(&schema, &[good(3)]),
    );

    let mut batch = bad(good(21));
    let mut wrong = ColumnVector::new(ColumnType::I64);
    wrong.push(&Value::I64(1)).unwrap();
    wrong.push(&Value::I64(1)).unwrap();
    batch.batch.columns[2] = wrong;
    refused(&mut writer, "a wrong type", batch);

    let mut batch = bad(good(21));
    batch.batch.columns.pop();
    refused(&mut writer, "a column too few", batch);

    let mut batch = bad(good(21));
    batch.batch.columns[2] = row_batch(&schema, &[good(1)]).batch.columns.remove(2);
    refused(&mut writer, "a short column", batch);

    let mut batch = bad(good(21));
    batch.batch.selection = Some(vec![0]);
    refused(&mut writer, "a selection", batch);

    let mut batch = bad(good(21));
    batch.meta.pop();
    refused(&mut writer, "a row without internal columns", batch);

    let mut last = good(21);
    last.values[2] = Value::Null;
    refused(&mut writer, "a null in a required column", bad(last));

    let mut last = good(21);
    last.meta.seq = Seq(1 << 63);
    refused(&mut writer, "a sequence number of 2^63", bad(last));

    let mut batch = bad(good(21));
    batch.batch.columns[1].data = base::ColumnData::Text(VarBytes {
        offsets: vec![0, 1, 2],
        bytes: vec![b'a', 0xFF],
    });
    refused(&mut writer, "text that is not UTF-8", batch);

    let mut batch = bad(good(21));
    batch.batch.columns[1].data = base::ColumnData::Text(VarBytes {
        offsets: vec![0, 1, 9],
        bytes: vec![b'a', b'b'],
    });
    refused(&mut writer, "offsets past the bytes", batch);

    // The writer goes on working, with a null where one is allowed.
    let more = vec![account(12, 4, Value::Null), good(13)];
    writer.push(&row_batch(&schema, &more)).unwrap();
    pushed.extend(more);
    let blocks = drain(&mut writer, None);
    check(&schema, &pushed, &blocks, None);
    // Rows that are written still come before the ones to come.
    refused(&mut writer, "after finish", row_batch(&schema, &[good(13)]));
    writer.push(&row_batch(&schema, &[good(14)])).unwrap();
    assert_eq!(
        writer.finish(None).map(|block| block.stats.rows),
        Ok(1),
        "the writer works on"
    );
    assert!(matches!(
        writer.finish(None),
        Err(Error::InvalidArgument(_))
    ));
}

#[test]
fn values_are_held_to_their_types_and_limits() {
    let _shared = shared();
    let schema = pair(ColumnType::Decimal {
        precision: 3,
        scale: 0,
    });
    let writer = || BlockWriter::new(Arc::new(schema.clone()), BlockSpec::default());
    let row = |v| pairs(1, |_| Value::Decimal(v));
    assert_eq!(writer().push(&row_batch(&schema, &row(-999))), Ok(()));
    let over = writer().push(&row_batch(&schema, &row(1_000)));
    assert!(matches!(over, Err(Error::InvalidArgument(_))), "{over:?}");

    let schema = pair(ColumnType::Numeric);
    let rows = pairs(1, |_| Value::Numeric([0x40, 0x80].into()));
    let result = BlockWriter::new(Arc::new(schema.clone()), BlockSpec::default())
        .push(&row_batch(&schema, &rows));
    assert!(
        matches!(result, Err(Error::InvalidArgument(_))),
        "{result:?}"
    );

    // A key of 2,704 bytes is the longest: a marker, the text, and two bytes that end it.
    let mut schema = pair(ColumnType::Text);
    schema.key = vec![ColumnId(2)];
    schema.columns[1].nullable = false;
    let mut writer = BlockWriter::new(Arc::new(schema.clone()), BlockSpec::default());
    let keyed = |len| pairs(1, |_| text("k".repeat(len)));
    let over = writer.push(&row_batch(&schema, &keyed(2_702)));
    assert!(matches!(over, Err(Error::InvalidArgument(_))), "{over:?}");
    let longest = keyed(2_701);
    assert_eq!(writer.push(&row_batch(&schema, &longest)), Ok(()));
    let blocks = drain(&mut writer, None);
    // A key column is never a long value.
    assert_eq!(blocks[0].stats.long_values, 0);
    check(&schema, &longest, &blocks, None);
}

#[test]
fn a_bad_spec_or_schema_is_reported_by_the_first_push() {
    let _shared = shared();
    let schema = account_schema();
    let rows = [account(1, 1, Value::Null)];
    let mut reserved = schema.clone();
    reserved.columns[2].id = ColumnId(0xFFFF_FFF0);
    let mut no_key = schema.clone();
    no_key.key.clear();
    let wide = BlockSpec::default();
    let many_keys = {
        let mut schema = schema.clone();
        schema.columns = (0..256)
            .map(|id| ColumnDef {
                id: ColumnId(id),
                ty: ColumnType::Bool,
                nullable: false,
                missing: None,
            })
            .collect();
        schema.key = (0..256).map(ColumnId).collect();
        schema
    };
    let cases = [
        (
            "a small target",
            schema.clone(),
            spec(4_095, Temperature::Hot, 8_192),
        ),
        (
            "a large target",
            schema.clone(),
            spec((1 << 20) + 1, Temperature::Hot, 8_192),
        ),
        (
            "a small limit",
            schema.clone(),
            spec(4_096, Temperature::Hot, 255),
        ),
        (
            "a large limit",
            schema.clone(),
            spec(4_096, Temperature::Hot, 65_537),
        ),
        ("a reserved id", reserved, wide),
        ("no key", no_key, wide),
        ("256 key columns", many_keys, wide),
    ];
    for (case, bad, spec) in cases {
        let mut writer = BlockWriter::new(Arc::new(bad.clone()), spec);
        let batch = if bad.columns.len() == 3 {
            row_batch(&schema, &rows)
        } else {
            let values = vec![Value::Bool(true); bad.columns.len()];
            let row = Row {
                meta: rows[0].meta,
                values,
            };
            row_batch(&bad, &[row])
        };
        for _ in 0..2 {
            let result = writer.push(&batch);
            assert!(
                matches!(result, Err(Error::InvalidArgument(_))),
                "{case}: {result:?}"
            );
        }
        assert_eq!(writer.pending_rows(), 0, "{case}");
        assert!(!writer.is_full(), "{case}");
    }
}

#[test]
fn one_row_makes_a_block() {
    let _shared = shared();
    let schema = account_schema();
    let rows = [account(1, 1, text("alone"))];
    let blocks = blocks_of(&schema, BlockSpec::default(), &rows, None);
    assert_eq!(blocks.len(), 1);
    check(&schema, &rows, &blocks, None);
}

#[test]
fn a_row_of_300_kb_gets_a_block_of_its_own() {
    let _shared = shared();
    // Five vectors of 64,000 bytes, which no encoding makes small.
    let mut schema = pair(ColumnType::Vector { dims: 16_000 });
    for id in 3..=6 {
        let mut column = schema.columns[1].clone();
        column.id = ColumnId(id);
        schema.columns.push(column);
    }
    let mut rng = TestRng::new(1);
    // A null vector takes its 64,000 bytes while it is pending, so more than ten small rows on a
    // side would end their block at 4 MiB of raw data.
    let rows: Vec<Row> = pairs(21, |_| Value::Null)
        .into_iter()
        .enumerate()
        .map(|(at, mut row)| {
            row.values.resize(6, Value::Null);
            if at == 10 {
                for value in &mut row.values[1..] {
                    let numbers = (0..16_000)
                        .map(|_| f32::from_bits(rng.next_u64() as u32))
                        .collect();
                    *value = Value::Vector(numbers);
                }
            }
            row
        })
        .collect();
    let spec = spec(64 * KIB, Temperature::Hot, 8_192);
    let blocks = blocks_of(&schema, spec, &rows, None);
    check(&schema, &rows, &blocks, None);
    let sizes: Vec<(u32, u32)> = blocks
        .iter()
        .map(|b| (b.stats.rows, b.stats.block_len))
        .collect();
    let big: Vec<&(u32, u32)> = sizes.iter().filter(|(_, len)| *len > 300_000).collect();
    assert!(matches!(big.as_slice(), [(1, _)]), "{sizes:?}");

    // The same value in a text goes to long value blocks, and the data block stays small.
    let schema = account_schema();
    let rows = [account(1, 1, text("x".repeat(300 * KIB)))];
    let blocks = blocks_of(&schema, spec, &rows, None);
    check(&schema, &rows, &blocks, None);
    assert_eq!(blocks[0].stats.long_values, 1);
    assert!(blocks[0].stats.block_len < 1_024);
}

#[test]
fn a_row_that_no_block_holds_stays_pending() {
    let _shared = shared();
    // 270 vectors of 64,000 bytes are over 16 MiB.
    let mut schema = pair(ColumnType::Vector { dims: 16_000 });
    for id in 3..=271 {
        let mut column = schema.columns[1].clone();
        column.id = ColumnId(id);
        schema.columns.push(column);
    }
    let mut rng = TestRng::new(2);
    let numbers: Box<[f32]> = (0..16_000)
        .map(|_| f32::from_bits(rng.next_u64() as u32))
        .collect();
    let mut row = pairs(1, |_| Value::Null).remove(0);
    row.values.truncate(1);
    row.values.resize(271, Value::Vector(numbers));
    let mut writer = BlockWriter::new(Arc::new(schema.clone()), BlockSpec::default());
    writer.push(&row_batch(&schema, &[row])).unwrap();
    for _ in 0..2 {
        let result = writer.finish(None);
        assert!(
            matches!(result, Err(Error::InvalidArgument(_))),
            "{result:?}"
        );
        assert_eq!(writer.pending_rows(), 1);
    }
}

#[test]
fn a_delete_in_a_table_without_nullable_columns_keeps_its_key() {
    let _shared = shared();
    let mut schema = account_schema();
    schema.columns[1].nullable = false;
    let mut rows = vec![
        account(1, 9, text("gone")),
        account(1, 3, text("here")),
        account(2, 3, text("here too")),
    ];
    rows[0].meta.op = RowOp::Delete;
    let blocks = blocks_of(&schema, BlockSpec::default(), &rows, None);
    check(&schema, &rows, &blocks, None);
    let (header, read) = read(&blocks[0], None);
    assert_eq!(read[0].values, [Value::I64(1), Value::Null, Value::Null]);
    assert_eq!((header.deletes, header.columns[4].stats.nulls), (1, 1));
}

#[test]
fn blocks_of_one_repeated_value_close_at_the_caps() {
    let _shared = shared();
    // One key and one value, 200,000 versions, the newest first.
    let versions = |value: Value, count: u64| -> Vec<Row> {
        (0..count)
            .map(|at| {
                let mut row = account(7, count - at, value.clone());
                row.values[2] = Value::I32(1);
                row
            })
            .collect()
    };
    let schema = account_schema();
    let rows = versions(text("x"), 200_000);
    let mut writer = BlockWriter::new(Arc::new(schema.clone()), BlockSpec::default());
    let mut blocks = Vec::new();
    for part in rows.chunks(1_024) {
        writer.push(&row_batch(&schema, part)).unwrap();
        if writer.is_full() {
            blocks.push(writer.finish(None).unwrap());
        }
    }
    blocks.extend(drain(&mut writer, None));
    let counts: Vec<u32> = blocks.iter().map(|b| b.stats.rows).collect();
    assert_eq!(counts, [ROW_CAP, ROW_CAP, ROW_CAP, 3_392]);
    check(&schema, &rows, &blocks, None);

    // The same with 1 KB a value: the raw data stops a block first.
    let rows = versions(text("y".repeat(KIB)), 10_000);
    let blocks = blocks_of(&schema, BlockSpec::default(), &rows, None);
    check(&schema, &rows, &blocks, None);
    assert_eq!(blocks.len(), 3);
    for pair in blocks.windows(2) {
        let raw = pair[0].stats.raw_bytes;
        let row = raw / u64::from(pair[0].stats.rows);
        assert!(raw <= RAW_CAP && raw + row > RAW_CAP, "{raw}");
    }
}

#[test]
fn a_sealer_that_fails_once_loses_nothing() {
    let _shared = shared();
    let schema = account_schema();
    let mut rows: Vec<Row> = (0..500).map(|key| account(key, 1, text("short"))).collect();
    rows[100] = account(100, 1, text("long ".repeat(4_000)));
    rows[400] = account(400, 1, text("also long ".repeat(3_000)));
    // Every call of the first finish fails once: two long values and the data block, a nonce and
    // a seal each.
    for failing in 0..6 {
        let sealer = Xor::failing(failing);
        let mut writer = BlockWriter::new(
            Arc::new(schema.clone()),
            spec(64 * KIB, Temperature::Hot, 8_192),
        );
        writer.push(&row_batch(&schema, &rows)).unwrap();
        let result = writer.finish(Some(&sealer));
        assert!(
            matches!(result, Err(Error::NotSupported(_))),
            "call {failing}: {result:?}"
        );
        assert_eq!(writer.pending_rows(), rows.len());
        let blocks = drain(&mut writer, Some(&sealer));
        check(&schema, &rows, &blocks, Some(&sealer));
    }
}

#[test]
fn a_20_kb_text_next_to_short_ones_is_stored_outside() {
    let _shared = shared();
    let schema = account_schema();
    let long = "z".repeat(20 * KIB);
    let rows = [
        account(1, 1, text("a")),
        account(2, 1, text(long.clone())),
        account(3, 1, text("m".repeat(8_192))),
        account(4, 1, Value::Null),
    ];
    for temperature in [Temperature::Hot, Temperature::Cold] {
        let blocks = blocks_of(&schema, spec(64 * KIB, temperature, 8_192), &rows, None);
        assert_eq!(blocks.len(), 1);
        check(&schema, &rows, &blocks, None);
        let (header, _) = read(&blocks[0], None);
        let notes = &header.columns[4];
        assert_eq!((notes.long_values, blocks[0].stats.long_values), (1, 1));
        // The statistics are of the text, not of the empty value in its place.
        assert_eq!(notes.stats.max.unwrap().as_bytes()[..15], [b'z'; 15]);
        let size = &blocks[0].stats.columns[4];
        assert_eq!(size.raw_bytes, (1 + long.len() + 8_192) as u64);
        assert!(size.stored_bytes < 10_000);
    }
}

#[test]
fn padding_is_what_the_short_last_batch_adds() {
    let _shared = shared();
    // Ten bits a value without order, under keys that rise by one.
    let mut rng = TestRng::new(3);
    let schema = pair(ColumnType::I64);
    let mut rows = |count| pairs(count, |_| Value::I64(rng.below(1_024) as i64));
    let padding = |rows: &[Row]| {
        let blocks = blocks_of(&schema, spec(1 << 20, Temperature::Hot, 8_192), rows, None);
        let (header, _) = read(&blocks[0], None);
        assert_eq!(blocks.len(), 1);
        assert_eq!(header.columns[3].encoding, EncodingId::DELTA);
        assert_eq!(header.columns[4].encoding, EncodingId::BITPACKED);
        blocks[0].stats.padding_bytes
    };
    assert_eq!(padding(&rows(2_048)), 0);
    // 24 padded slots: of 10 bits each in the values, and of 1 bit each in the keys, whose deltas
    // are all one but for the zeros that the padding adds.
    assert_eq!(padding(&rows(1_000)), 30 + 3);
}

// Memory.

/// `memory_bytes` is at least what the writer holds plus what `finish` takes. zstd allocates its
/// contexts and its dictionary trainer itself, which the counter does not see.
#[test]
fn memory_bytes_bounds_what_finish_takes() {
    let _alone = ALONE.write().unwrap_or_else(PoisonError::into_inner);
    let mut rng = TestRng::new(4);
    let numbers = |rng: &mut TestRng, columns: u32, ty: ColumnType| {
        let mut schema = pair(ty);
        for id in 3..2 + columns {
            let mut column = schema.columns[1].clone();
            column.id = ColumnId(id);
            schema.columns.push(column);
        }
        let rows: Vec<Row> = pairs(8_000, |_| Value::Null)
            .into_iter()
            .map(|mut row| {
                row.values.truncate(1);
                row.values.resize_with(1 + columns as usize, || match ty {
                    ColumnType::F64 => Value::F64(rng.below(100_000) as f64 / 100.0),
                    _ => Value::I64(rng.below(1 << 40) as i64),
                });
                row
            })
            .collect();
        (schema, rows)
    };
    let mut cases = vec![
        ("40 integer columns", numbers(&mut rng, 40, ColumnType::I64)),
        ("8 float columns", numbers(&mut rng, 8, ColumnType::F64)),
    ];
    let text_case = |rows: Vec<Row>| (pair(ColumnType::Text), rows);
    cases.push((
        "text sentences",
        text_case(pairs(30_000, |_| text(sentence(&mut rng, 20)))),
    ));
    cases.push((
        "text of few values",
        text_case(pairs(65_536, |_| text(*rng.pick(&WORDS)))),
    ));
    cases.push((
        "long values",
        text_case(pairs(150, |_| text(sentence(&mut rng, 4_000)))),
    ));
    cases.push((
        "short texts",
        text_case(pairs(2_000, |at| text(format!("item {at}")))),
    ));
    // A value in every 16th row: the sample that the picker takes is most of the column.
    cases.push((
        "sparse texts",
        text_case(pairs(60_000, |at| match at % 16 {
            0 => text(sentence(&mut rng, 20)),
            _ => Value::Null,
        })),
    ));
    cases.push((
        "vectors",
        (
            pair(ColumnType::Vector { dims: 768 }),
            pairs(2_000, |_| {
                Value::Vector((0..768).map(|_| rng.below(1_000) as f32 / 8.0).collect())
            }),
        ),
    ));
    cases.push((
        "random bytes",
        (
            pair(ColumnType::Bytes),
            pairs(4_096, |_| Value::Bytes(rng.bytes(1_000).into())),
        ),
    ));
    cases.push((
        "three values of 1 MiB",
        (
            pair(ColumnType::Bytes),
            pairs(3, |_| Value::Bytes(rng.bytes(1 << 20).into())),
        ),
    ));
    cases.push(("one row", text_case(pairs(1, |_| text("x")))));

    let settings = [
        (64 * KIB, Temperature::Hot),
        (64 * KIB, Temperature::Cold),
        // The largest target, so that finish tries as many rows as it ever takes.
        (1 << 20, Temperature::Hot),
        (1 << 20, Temperature::Cold),
    ];
    for (name, (schema, rows)) in cases {
        for (target, temperature) in settings {
            let batches: Vec<RowBatch> =
                rows.chunks(1_024).map(|r| row_batch(&schema, r)).collect();
            let schema = Arc::new(schema.clone());
            let spec = spec(target, temperature, 8_192);
            let (mut writer, held) = measure(|| {
                let mut writer = BlockWriter::new(schema.clone(), spec);
                batches.iter().for_each(|b| writer.push(b).unwrap());
                writer
            });
            let mut blocks = 0;
            while writer.pending_rows() > 0 && blocks < 3 {
                let bound = writer.memory_bytes();
                let sealer = Xor::default();
                let (block, used) = measure(|| writer.finish(Some(&sealer)).unwrap());
                let taken = held.current + used.peak;
                assert!(
                    taken <= bound,
                    "{name}, {target}, {temperature:?}, block {blocks}: {taken} bytes over {bound}"
                );
                println!(
                    "{name}, {target}, {temperature:?}: {} rows, held {}, finish {}, bound {bound}",
                    block.stats.rows, held.current, used.peak
                );
                blocks += 1;
            }
        }
    }
}
