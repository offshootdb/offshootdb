//! Properties of the block reader: a lookup finds what a linear search finds, one value is what
//! its batch gives, and no changed byte behind a good checksum makes a read panic.

use base::keyenc::{encode_key, shortest_separator};
use base::{
    BranchId, ColumnData, ColumnDef, ColumnId, ColumnType, ColumnVector, DomainId, Error, KeyId,
    Result, Seq, TableId, TableSchema, Value, VarBytes,
};
use format::block::{
    BRANCH_COLUMN, EncodingId, OPERATION_COLUMN, Opener, RowMeta, RowOp, SEQ_COLUMN, Sealer,
    TAG_BYTES, Temperature,
};
use format::encoding::column::StorageClass;
use format::encoding::{all, by_id, takes};
use format::header::{BlockParts, ColumnPart, assemble};
use format::longvalue::{LongRef, LongValues, decode_long, encode_long};
use format::reader::BlockReader;
use format::stats::column_stats;
use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use testkit::{TestRng, for_each_seed, generate};

/// The seeds of a plain run, as many as `cargo xtask check` gives every test.
const SEEDS: u64 = 25;

const TABLE: TableId = TableId(1_000);

const TYPES: [ColumnType; 21] = [
    ColumnType::Bool,
    ColumnType::I16,
    ColumnType::I32,
    ColumnType::I64,
    ColumnType::F32,
    ColumnType::F64,
    ColumnType::Decimal {
        precision: 9,
        scale: 2,
    },
    ColumnType::Decimal {
        precision: 38,
        scale: 4,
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
    ColumnType::Vector { dims: 3 },
    ColumnType::HalfVector { dims: 5 },
    ColumnType::BitVector { bits: 20 },
];

/// Stands in for the sealer of M08, so that a test can make sealed blocks. THIS IS NOT
/// ENCRYPTION: it XORs the body with a counter stream and adds 16 bytes that anyone can compute.
struct TestSealer {
    nonces: AtomicU64,
}

impl TestSealer {
    fn new() -> TestSealer {
        TestSealer {
            nonces: AtomicU64::new(0),
        }
    }

    fn crypt(nonce: &[u8; 12], bytes: &mut [u8]) {
        for (at, byte) in bytes.iter_mut().enumerate() {
            *byte ^= nonce[at % 8].wrapping_add(at as u8).wrapping_mul(37) | 1;
        }
    }

    fn tag(nonce: &[u8; 12], aad: &[u8], body: &[u8]) -> [u8; TAG_BYTES] {
        let mut tag = [0u8; TAG_BYTES];
        for (at, byte) in nonce.iter().chain(aad).chain(body).enumerate() {
            let place = at % TAG_BYTES;
            tag[place] = tag[place].rotate_left(3) ^ byte;
        }
        tag
    }
}

impl Sealer for TestSealer {
    fn domain(&self) -> DomainId {
        DomainId(7)
    }

    fn key_id(&self) -> KeyId {
        KeyId(1)
    }

    fn next_nonce(&self) -> Result<[u8; 12]> {
        let mut nonce = [0; 12];
        nonce[..8].copy_from_slice(&self.nonces.fetch_add(1, Ordering::Relaxed).to_le_bytes());
        Ok(nonce)
    }

    fn seal(&self, nonce: &[u8; 12], aad: &[u8], body: &mut Vec<u8>) -> Result<()> {
        TestSealer::crypt(nonce, body);
        let tag = TestSealer::tag(nonce, aad, body);
        body.extend_from_slice(&tag);
        Ok(())
    }
}

impl Opener for TestSealer {
    fn open(
        &self,
        _domain: DomainId,
        _key_id: KeyId,
        nonce: &[u8; 12],
        aad: &[u8],
        body: &mut Vec<u8>,
    ) -> Result<()> {
        let wrong = || Error::Corrupt {
            what: "a tag that does not match",
            file: String::new(),
            offset: 0,
        };
        let len = body.len().checked_sub(TAG_BYTES).ok_or_else(wrong)?;
        if body[len..] != TestSealer::tag(nonce, aad, &body[..len]) {
            return Err(wrong());
        }
        body.truncate(len);
        TestSealer::crypt(nonce, body);
        Ok(())
    }
}

/// The chunk blocks of the long values of one block, one value after another.
#[derive(Default)]
struct Store {
    stored: Vec<u8>,
    sealed: bool,
}

impl LongValues for Store {
    fn read(&self, at: &LongRef, out: &mut Vec<u8>) -> Result<()> {
        let chunks = usize::try_from(at.offset)
            .ok()
            .and_then(|start| self.stored.get(start..))
            .and_then(|rest| rest.get(..at.stored_len as usize))
            .ok_or(Error::NotFound { what: "long value" })?;
        let sealer = TestSealer::new();
        let opener = self.sealed.then_some(&sealer as &dyn Opener);
        decode_long(chunks, opener, at, out)
    }
}

/// A place in a list of `len`.
fn index(rng: &mut TestRng, len: usize) -> usize {
    rng.below(len as u64) as usize
}

/// `rows` values of `ty`: constant, sorted, few, of runs or random, with or without nulls, none
/// of them long.
fn random_column(rng: &mut TestRng, ty: ColumnType, rows: usize) -> ColumnVector {
    let column = |id, ty, nullable| ColumnDef {
        id: ColumnId(id),
        ty,
        nullable,
        missing: None,
    };
    let schema = TableSchema {
        table: TABLE,
        version: 1,
        columns: vec![column(1, ColumnType::I32, false), column(2, ty, true)],
        key: vec![ColumnId(1)],
        key_desc: Vec::new(),
        domain_column: None,
        block_bytes: base::DEFAULT_BLOCK_BYTES,
    };
    let mut out = ColumnVector::new(ty);
    while out.len() < rows {
        let count = (rows - out.len()).min(base::BATCH_ROWS);
        let batch = generate::batch(rng, &schema, count);
        let values = &batch.columns[1];
        for row in 0..count {
            let value = match values.get(row).unwrap() {
                // The generator's rare value of 1 MB would be read a thousand times over.
                Value::Text(text) if text.len() > 4_096 => Value::Text("huge".into()),
                Value::Json(text) if text.len() > 4_096 => Value::Json("{}".into()),
                Value::Bytes(bytes) if bytes.len() > 4_096 => Value::Bytes([1].into()),
                value => value,
            };
            out.push(&value).unwrap();
        }
    }
    out
}

/// Brings random values within what an encoding holds: bit-packing has no number below zero,
/// and a frame of reference no batch of decimals that spans 2^64.
fn narrow(column: &mut ColumnVector, encoding: EncodingId) {
    let positive = encoding == EncodingId::BITPACKED;
    match &mut column.data {
        ColumnData::I16(values) if positive => {
            values.iter_mut().for_each(|v| *v = (*v).max(!*v));
        }
        ColumnData::I32(values) | ColumnData::Date(values) if positive => {
            values.iter_mut().for_each(|v| *v = (*v).max(!*v));
        }
        ColumnData::I64(values)
        | ColumnData::Time(values)
        | ColumnData::Timestamp(values)
        | ColumnData::TimestampTz(values)
            if positive =>
        {
            values.iter_mut().for_each(|v| *v = (*v).max(!*v));
        }
        ColumnData::Decimal(values) if encoding == EncodingId::FRAME => {
            values
                .iter_mut()
                .for_each(|v| *v %= 1_000_000_000_000_000_000);
        }
        _ => {}
    }
}

/// A column of one value, some of its rows null.
fn constant_column(rng: &mut TestRng, ty: ColumnType, rows: usize) -> ColumnVector {
    let value = loop {
        let one = random_column(rng, ty, 1).get(0).unwrap();
        if one != Value::Null {
            break one;
        }
    };
    let nulls = *rng.pick(&[0.0, 0.1, 1.0]);
    let mut out = ColumnVector::new(ty);
    for _ in 0..rows {
        let row = if rng.chance(nulls) {
            &Value::Null
        } else {
            &value
        };
        out.push(row).unwrap();
    }
    out
}

fn class_of(column: &ColumnVector) -> StorageClass {
    StorageClass::of(&column.data).unwrap()
}

fn encodings_of(class: StorageClass) -> Vec<EncodingId> {
    all()
        .iter()
        .map(|encoding| encoding.id())
        .filter(|&id| takes(id, class))
        .collect()
}

fn try_encode(id: EncodingId, column: &ColumnVector) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    by_id(id).unwrap().encode(column, &mut data).ok()?;
    Some(data)
}

/// The column in one of the encodings that take it, picked at random.
fn any_encoding(rng: &mut TestRng, column: &ColumnVector) -> (EncodingId, Vec<u8>) {
    let mut ids = encodings_of(class_of(column));
    loop {
        let at = index(rng, ids.len());
        let id = ids.swap_remove(at);
        if let Some(data) = try_encode(id, column) {
            return (id, data);
        }
    }
}

/// One column of a block to be built.
struct Col {
    id: ColumnId,
    ty: ColumnType,
    key_position: u8,
    descending: bool,
    /// Picked at random when there is none.
    encoding: Option<EncodingId>,
    values: ColumnVector,
    /// The rows whose values are stored as long values, rising.
    long: Vec<u32>,
}

impl Col {
    fn new(id: u32, ty: ColumnType, values: ColumnVector) -> Col {
        Col {
            id: ColumnId(id),
            ty,
            key_position: 0,
            descending: false,
            encoding: None,
            values,
            long: Vec::new(),
        }
    }

    fn part(
        &self,
        rng: &mut TestRng,
        store: &mut Store,
        sealer: Option<&dyn Sealer>,
    ) -> ColumnPart {
        let mut long_values = Vec::new();
        let mut stored = self.values.clone();
        if !self.long.is_empty() {
            stored = ColumnVector::new(self.ty);
            for row in 0..self.values.len() {
                let mut value = self.values.get(row).unwrap();
                if self.long.binary_search(&(row as u32)).is_ok() {
                    let bytes = match &value {
                        Value::Text(text) | Value::Json(text) => text.as_bytes(),
                        Value::Bytes(bytes) => bytes,
                        other => panic!("no long value: {other:?}"),
                    };
                    let temperature = *rng.pick(&[Temperature::Hot, Temperature::Cold]);
                    let reference = encode_long(
                        bytes,
                        self.id,
                        TABLE,
                        temperature,
                        sealer,
                        &mut store.stored,
                    )
                    .unwrap();
                    long_values.push((row as u32, reference));
                    value = match value {
                        Value::Text(_) => Value::Text("".into()),
                        Value::Json(_) => Value::Json("".into()),
                        _ => Value::Bytes([].into()),
                    };
                }
                stored.push(&value).unwrap();
            }
        }
        let (encoding, data) = match self.encoding {
            Some(id) => (id, try_encode(id, &stored).unwrap()),
            None => any_encoding(rng, &stored),
        };
        ColumnPart {
            id: self.id,
            ty: self.ty,
            key_position: self.key_position,
            descending: self.descending,
            encoding,
            stats: column_stats(self.ty, &self.values).unwrap(),
            data,
            long_values,
        }
    }
}

fn internal(meta: &[RowMeta]) -> [Col; 3] {
    let column = |id: ColumnId, ty, values: Vec<Value>| {
        let mut column = ColumnVector::new(ty);
        for value in &values {
            column.push(value).unwrap();
        }
        Col::new(id.0, ty, column)
    };
    let branches = meta
        .iter()
        .map(|row| Value::I32(row.branch.0.cast_signed()));
    let seqs = meta.iter().map(|row| Value::I64(row.seq.0 as i64));
    let operations = meta.iter().map(|row| {
        Value::I16(match row.op {
            RowOp::Put => 0,
            RowOp::Delete => 1,
        })
    });
    [
        column(BRANCH_COLUMN, ColumnType::I32, branches.collect()),
        column(SEQ_COLUMN, ColumnType::I64, seqs.collect()),
        column(OPERATION_COLUMN, ColumnType::I16, operations.collect()),
    ]
}

/// The lookup key of a row (`docs/format.md` 4.5).
fn lookup_key(branch: u32, key: &[Value], desc: &[bool], seq: u64) -> Vec<u8> {
    let mut out = branch.to_be_bytes().to_vec();
    encode_key(key, desc, &mut out).unwrap();
    out.extend_from_slice(&(!seq).to_be_bytes());
    out
}

/// The block of rows that stand in the order of their lookup keys, `columns` behind the internal
/// ones. A batch key is the shortest separator or the whole first key of its batch.
fn build(
    rng: &mut TestRng,
    meta: &[RowMeta],
    lookups: &[Vec<u8>],
    columns: &[Col],
    sealer: Option<&dyn Sealer>,
) -> (Vec<u8>, Store) {
    let mut store = Store {
        stored: Vec::new(),
        sealed: sealer.is_some(),
    };
    let mut batch_keys = VarBytes::new();
    batch_keys.push(&[]).unwrap();
    for first in (base::BATCH_ROWS..meta.len()).step_by(base::BATCH_ROWS) {
        let (last, next) = (&lookups[first - 1], &lookups[first]);
        if rng.chance(0.5) {
            batch_keys.push(&shortest_separator(last, next)).unwrap();
        } else {
            batch_keys.push(next).unwrap();
        }
    }
    let internal = internal(meta);
    let columns: Vec<ColumnPart> = internal
        .iter()
        .chain(columns)
        .map(|column| column.part(rng, &mut store, sealer))
        .collect();
    let parts = BlockParts {
        table: TABLE,
        schema_version: 1,
        temperature: Temperature::Hot,
        key_columns: columns.iter().filter(|c| c.key_position > 0).count() as u16,
        rows: meta.len() as u32,
        min_seq: meta.iter().map(|row| row.seq).min().unwrap(),
        max_seq: meta.iter().map(|row| row.seq).max().unwrap(),
        deletes: meta.iter().filter(|row| row.op == RowOp::Delete).count() as u32,
        batch_keys,
        columns,
    };
    (assemble(&parts, sealer).unwrap(), store)
}

/// Branch, key and seq of a row.
type Version = (u32, Vec<Value>, u64);

/// A key of a table and the versions of its rows.
struct Keyed {
    desc: Vec<bool>,
    types: Vec<ColumnType>,
    /// Branch, key and seq of each row, in the order of the block.
    rows: Vec<Version>,
    lookups: Vec<Vec<u8>>,
}

impl Keyed {
    /// Puts the rows into the order of their lookup keys, each version once.
    fn new(types: Vec<ColumnType>, desc: Vec<bool>, rows: Vec<Version>) -> Keyed {
        let lookup = |row: Version| (lookup_key(row.0, &row.1, &desc, row.2), row);
        let mut keyed: Vec<_> = rows.into_iter().map(lookup).collect();
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        keyed.dedup_by(|a, b| a.0 == b.0);
        let (lookups, rows) = keyed.into_iter().unzip();
        Keyed {
            desc,
            types,
            rows,
            lookups,
        }
    }

    fn block(&self, rng: &mut TestRng) -> Vec<u8> {
        let meta: Vec<RowMeta> = self
            .rows
            .iter()
            .map(|&(branch, _, seq)| RowMeta {
                branch: BranchId(branch),
                seq: Seq(seq),
                op: if rng.chance(0.2) {
                    RowOp::Delete
                } else {
                    RowOp::Put
                },
            })
            .collect();
        let mut columns = Vec::new();
        for (place, &ty) in self.types.iter().enumerate() {
            let mut values = ColumnVector::new(ty);
            for row in &self.rows {
                values.push(&row.1[place]).unwrap();
            }
            let mut column = Col::new(10 + place as u32, ty, values);
            column.key_position = place as u8 + 1;
            column.descending = self.desc[place];
            columns.push(column);
        }
        // The columns of a block need not stand in the order of the key.
        columns.reverse();
        build(rng, &meta, &self.lookups, &columns, None).0
    }

    /// What a linear search over the rows says `find` must give.
    fn newest(&self, branch: u32, key: &[Value], max_seq: u64) -> Option<u32> {
        let wanted = lookup_key(branch, key, &self.desc, 0);
        let of_key = &wanted[..wanted.len() - 8];
        (0..self.rows.len())
            .filter(|&row| {
                let lookup = &self.lookups[row];
                &lookup[..lookup.len() - 8] == of_key && self.rows[row].2 <= max_seq
            })
            .max_by_key(|&row| self.rows[row].2)
            .map(|row| row as u32)
    }

    #[track_caller]
    fn check(&self, reader: &BlockReader<'_>, branch: u32, key: &[Value], max_seq: u64) {
        let found = reader.find(BranchId(branch), key, Seq(max_seq)).unwrap();
        assert_eq!(
            found,
            self.newest(branch, key, max_seq),
            "branch {branch}, key {key:?}, max_seq {max_seq}"
        );
    }
}

/// Distinct values of a key column, short enough that four of them make a key; one of them may
/// be null.
fn pool(rng: &mut TestRng, ty: ColumnType, size: usize) -> Vec<Value> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for _ in 0..size * 4 {
        let value = random_column(rng, ty, 1).get(0).unwrap();
        let mut bytes = Vec::new();
        encode_key(std::slice::from_ref(&value), &[], &mut bytes).unwrap();
        if bytes.len() <= 200 && seen.insert(bytes) {
            out.push(value);
        }
        if out.len() == size {
            break;
        }
    }
    out
}

/// The least and the greatest value of a type, or near it, and null.
fn ends(ty: ColumnType) -> [Value; 3] {
    let (low, high) = match ty {
        ColumnType::Bool => (Value::Bool(false), Value::Bool(true)),
        ColumnType::I16 => (Value::I16(i16::MIN), Value::I16(i16::MAX)),
        ColumnType::I32 => (Value::I32(i32::MIN), Value::I32(i32::MAX)),
        ColumnType::I64 => (Value::I64(i64::MIN), Value::I64(i64::MAX)),
        ColumnType::F32 => (Value::F32(f32::NEG_INFINITY), Value::F32(f32::NAN)),
        ColumnType::F64 => (Value::F64(f64::NEG_INFINITY), Value::F64(f64::NAN)),
        ColumnType::Date => (Value::Date(i32::MIN), Value::Date(i32::MAX)),
        ColumnType::Time => (Value::Time(0), Value::Time(86_400_000_000)),
        ColumnType::Timestamp => (Value::Timestamp(i64::MIN), Value::Timestamp(i64::MAX)),
        ColumnType::TimestampTz => (Value::TimestampTz(i64::MIN), Value::TimestampTz(i64::MAX)),
        ColumnType::Decimal { precision, .. } => {
            let most = 10i128.pow(u32::from(precision)) - 1;
            (Value::Decimal(-most), Value::Decimal(most))
        }
        ColumnType::Uuid => (Value::Uuid([0; 16]), Value::Uuid([0xFF; 16])),
        ColumnType::Text => (
            Value::Text("".into()),
            Value::Text("\u{10FFFF}\u{10FFFF}".into()),
        ),
        ColumnType::Bytes => (Value::Bytes([].into()), Value::Bytes([0xFF; 9].into())),
        _ => (Value::Null, Value::Null),
    };
    [low, high, Value::Null]
}

fn key_types() -> Vec<ColumnType> {
    TYPES.into_iter().filter(|ty| ty.can_be_key()).collect()
}

/// Random keys of 1 to 4 columns with mixed directions on a few branches, most with a few
/// versions and some with more than a batch holds.
fn random_keyed(rng: &mut TestRng) -> Keyed {
    let count = 1 + index(rng, 4);
    let types: Vec<ColumnType> = (0..count).map(|_| *rng.pick(&key_types())).collect();
    let desc: Vec<bool> = (0..count).map(|_| rng.chance(0.5)).collect();
    let pools: Vec<Vec<Value>> = types
        .iter()
        .map(|&ty| {
            let size = 1 + index(rng, 24);
            pool(rng, ty, size)
        })
        .collect();
    let branches: Vec<u32> = (0..1 + index(rng, 4))
        .map(|_| *rng.pick(&[1, 2, 7, 1 << 30, 0x8000_0000, u32::MAX - 1]))
        .collect();
    let target = match rng.below(8) {
        0 => 1 + index(rng, 8),
        1 => 1_024 + index(rng, 3),
        _ => 1_500 + index(rng, 3_500),
    };
    let highest = *rng.pick(&[64, 100_000, i64::MAX as u64]);
    let mut rows = Vec::new();
    while rows.len() < target {
        let branch = *rng.pick(&branches);
        let key: Vec<Value> = pools.iter().map(|pool| rng.pick(pool).clone()).collect();
        let versions = match rng.below(100) {
            0 => 1_000 + index(rng, 1_100),
            1..=5 => 20 + index(rng, 200),
            _ => 1 + index(rng, 5),
        };
        for _ in 0..versions.min(target - rows.len()) {
            rows.push((branch, key.clone(), 1 + rng.below(highest)));
        }
        // Few keys and few seqs may not fill the target.
        if rng.chance(0.002) {
            break;
        }
    }
    Keyed::new(types, desc, rows)
}

#[test]
fn a_lookup_finds_what_a_linear_search_finds() {
    for_each_seed(SEEDS, |seed| {
        let mut rng = TestRng::new(seed);
        let keyed = random_keyed(&mut rng);
        let block = keyed.block(&mut rng);
        let mut scratch = Vec::new();
        let reader = BlockReader::open(&block, None, &mut scratch).unwrap();
        let rows = keyed.rows.len();

        // Rows at the borders of the batches, at both ends and at random.
        let mut picked: Vec<usize> = (0..rows)
            .step_by(base::BATCH_ROWS)
            .flat_map(|first| [first, first + 1, first.saturating_sub(1)])
            .filter(|&row| row < rows)
            .chain([rows - 1])
            .collect();
        picked.extend((0..40).map(|_| index(&mut rng, rows)));

        for row in picked {
            let (branch, key, seq) = &keyed.rows[row];
            let (branch, seq) = (*branch, *seq);
            for max_seq in [seq - 1, seq, seq + 1, 0, u64::MAX] {
                keyed.check(&reader, branch, key, max_seq);
            }
            // A branch that may hold the key or not, and one that holds nothing.
            keyed.check(&reader, branch.wrapping_add(1), key, seq);
            keyed.check(&reader, branch.wrapping_sub(1), key, u64::MAX);

            // A key between those of the block: one column takes another value.
            let place = index(&mut rng, key.len());
            let mut other = key.clone();
            other[place] = random_column(&mut rng, keyed.types[place], 1)
                .get(0)
                .unwrap();
            let mut bytes = Vec::new();
            encode_key(&other, &keyed.desc, &mut bytes).unwrap();
            if bytes.len() <= base::MAX_KEY_BYTES {
                keyed.check(&reader, branch, &other, seq);
                keyed.check(&reader, branch, &other, u64::MAX);
            }
        }

        // Below the first key and above the last.
        let branches = [0, keyed.rows[0].0, keyed.rows[rows - 1].0, u32::MAX];
        for end in 0..3 {
            let key: Vec<Value> = keyed
                .types
                .iter()
                .map(|&ty| ends(ty)[end].clone())
                .collect();
            for branch in branches {
                keyed.check(&reader, branch, &key, u64::MAX);
                keyed.check(&reader, branch, &key, 0);
            }
        }
    });
}

/// Keys 0 to 699, one row each, with the versions of key 500 in front of them all but in the
/// middle of the block: rows `1_024 - before` on.
fn keyed_around_the_border(before: usize, versions: usize) -> Keyed {
    let mut rows = Vec::new();
    for key in 0..1_024 - before {
        rows.push((1, vec![Value::I32(key as i32)], 10));
    }
    for version in 0..versions {
        rows.push((1, vec![Value::I32(5_000)], 1_000 * (version as u64 + 1)));
    }
    for key in 0..600 {
        rows.push((1, vec![Value::I32(6_000 + key)], 10));
    }
    Keyed::new(vec![ColumnType::I32], vec![false], rows)
}

#[test]
fn versions_of_one_key_span_two_batches() {
    for_each_seed(SEEDS, |seed| {
        let mut rng = TestRng::new(seed);
        // Eight versions, the newest first: 8_000 down to 1_000, four on each side.
        let keyed = keyed_around_the_border(4, 8);
        let key = [Value::I32(5_000)];
        assert_eq!(keyed.rows[1_024].2, 4_000);
        let block = keyed.block(&mut rng);
        let mut scratch = Vec::new();
        let reader = BlockReader::open(&block, None, &mut scratch).unwrap();
        for max_seq in (0..=9_000).step_by(500).chain([999, 4_999, u64::MAX]) {
            keyed.check(&reader, 1, &key, max_seq);
        }
        // The first version that 4_999 may see is row 0 of the next batch. With the shortest
        // separator as its batch key the lookup searches the batch before it, to its end.
        assert_eq!(keyed.newest(1, &key, 4_999), Some(1_024));
        let target = lookup_key(1, &key, &[false], 4_999);
        let separator = shortest_separator(&keyed.lookups[1_023], &keyed.lookups[1_024]);
        assert!(keyed.lookups[1_023] < target && target < separator);

        // The key ends with the batch: nothing below its oldest version, and the next batch
        // starts with another key.
        let keyed = keyed_around_the_border(8, 8);
        let block = keyed.block(&mut rng);
        let mut scratch = Vec::new();
        let reader = BlockReader::open(&block, None, &mut scratch).unwrap();
        keyed.check(&reader, 1, &key, 999);
        keyed.check(&reader, 1, &key, 1_000);
        keyed.check(&reader, 1, &[Value::I32(5_001)], u64::MAX);
        keyed.check(&reader, 1, &[Value::I32(6_000)], u64::MAX);
    });
}

/// Every type in every encoding that takes it, open and sealed, in the order that the seeds
/// share them.
fn cases() -> Vec<(ColumnType, EncodingId, bool)> {
    let mut cases = Vec::new();
    for sealed in [false, true] {
        for ty in TYPES {
            for id in encodings_of(class_of(&ColumnVector::new(ty))) {
                cases.push((ty, id, sealed));
            }
        }
    }
    cases
}

/// A column of `ty` that `id` takes, with long values for some of them.
fn column_for(rng: &mut TestRng, ty: ColumnType, id: EncodingId, rows: usize) -> Col {
    let values = (0..20)
        .map(|_| {
            if id == EncodingId::CONSTANT {
                return constant_column(rng, ty, rows);
            }
            let mut column = random_column(rng, ty, rows);
            narrow(&mut column, id);
            column
        })
        .find(|values| try_encode(id, values).is_some())
        .unwrap_or_else(|| panic!("no column of {ty:?} that {id:?} takes"));
    let mut column = Col::new(1, ty, values);
    column.encoding = Some(id);

    let holds_long = matches!(ty, ColumnType::Text | ColumnType::Bytes | ColumnType::Json);
    if holds_long && id != EncodingId::CONSTANT && rng.chance(0.5) {
        let mut long = BTreeSet::new();
        for _ in 0..1 + index(rng, 5) {
            let row = index(rng, rows);
            if !column.values.is_null(row) {
                long.insert(row as u32);
            }
        }
        // Each long value is longer than what a block would hold.
        let mut values = ColumnVector::new(ty);
        for row in 0..rows {
            let mut value = column.values.get(row).unwrap();
            if long.contains(&(row as u32)) {
                let len = 1 + index(rng, 40_000);
                let text: String = (0..len / 2)
                    .map(|i| if i % 7 == 0 { 'é' } else { 'x' })
                    .collect();
                value = match ty {
                    ColumnType::Text => Value::Text(format!("{text}{row}").into()),
                    ColumnType::Json => Value::Json(format!("\"{text}\"").into()),
                    _ => Value::Bytes(rng.bytes(len).into()),
                };
            }
            values.push(&value).unwrap();
        }
        column.values = values;
        column.long = long.into_iter().collect();
    }
    column
}

#[test]
fn one_value_is_what_its_batch_gives() {
    for_each_seed(SEEDS, |seed| {
        let mut rng = TestRng::new(seed);
        let share = cases()
            .into_iter()
            .skip((seed % SEEDS) as usize)
            .step_by(SEEDS as usize);
        for (ty, id, sealed) in share {
            let mut rows = *rng.pick(&[1, 7, 1_023, 1_024, 1_025, 2_500]);
            if id == EncodingId::ZSTD_DICT {
                // Its dictionary needs more than a batch.
                rows = rows.max(1_025);
            }
            let column = column_for(&mut rng, ty, id, rows);
            let case = format!("{ty:?} in {id:?}, {rows} rows, sealed {sealed}");

            let keys: Vec<Value> = (0..rows).map(|row| Value::I32(row as i32)).collect();
            let mut key = ColumnVector::new(ColumnType::I32);
            keys.iter().for_each(|value| key.push(value).unwrap());
            let mut key = Col::new(2, ColumnType::I32, key);
            key.key_position = 1;
            let meta: Vec<RowMeta> = (0..rows)
                .map(|row| RowMeta {
                    branch: BranchId(1),
                    seq: Seq(rng.below(1 << 40)),
                    // A delete has no value.
                    op: if column.values.is_null(row) && rng.chance(0.5) {
                        RowOp::Delete
                    } else {
                        RowOp::Put
                    },
                })
                .collect();
            let lookups: Vec<Vec<u8>> = (0..rows)
                .map(|row| lookup_key(1, &keys[row..=row], &[false], meta[row].seq.0))
                .collect();

            let sealer = TestSealer::new();
            let columns = [key, column];
            let (block, store) = build(
                &mut rng,
                &meta,
                &lookups,
                &columns,
                sealed.then_some(&sealer as &dyn Sealer),
            );
            let written = &columns[1].values;
            let mut batched = ColumnVector::new(ty);
            let mut scratch = Vec::new();
            let opener = sealed.then_some(&sealer as &dyn Opener);
            let reader = BlockReader::open(&block, opener, &mut scratch)
                .unwrap()
                .with_long_values(&store);
            assert_eq!(reader.header().rows as usize, rows, "{case}");

            let mut read_meta = Vec::new();
            let mut all_meta = Vec::new();
            for batch in 0..reader.header().batches() {
                reader.read_meta(batch, &mut read_meta).unwrap();
                all_meta.extend_from_slice(&read_meta);
                let bound = reader.decoded_bytes(ColumnId(1), batch).unwrap();
                let mut out = ColumnVector::new(ty);
                reader.read_batch(ColumnId(1), batch, &mut out).unwrap();
                assert!(
                    out.heap_bytes() <= bound,
                    "{case}: {} bytes decoded, {bound} said",
                    out.heap_bytes()
                );
                for row in 0..out.len() {
                    batched.push(&out.get(row).unwrap()).unwrap();
                }
            }
            assert_eq!(all_meta, meta, "{case}");
            assert_eq!(batched.len(), rows, "{case}");
            for row in 0..rows {
                let alone = reader.read_value(ColumnId(1), row as u32).unwrap();
                let in_batch = batched.get(row).unwrap();
                assert!(
                    alone.same_bits(&in_batch),
                    "{case}, row {row}: {alone:?} alone, {in_batch:?} in its batch"
                );
                let value = written.get(row).unwrap();
                assert!(
                    alone.same_bits(&value),
                    "{case}, row {row}: {alone:?} read, {value:?} written"
                );
            }
        }
    });
}

/// Makes the checksum good over the `stored_len` the block states, when it can be.
fn repair(block: &mut [u8]) {
    let stored_len = u32::from_le_bytes(block[16..20].try_into().unwrap()) as usize;
    if (64..=block.len()).contains(&stored_len) {
        block[20..24].fill(0);
        let checksum = kernels::crc::crc32c(0, &block[..stored_len]);
        block[20..24].copy_from_slice(&checksum.to_le_bytes());
    }
}

/// A block with keys of two columns, long values and a few other columns of any type.
struct Small {
    block: Vec<u8>,
    store: Store,
    /// Branches and keys that are in the block.
    queries: Vec<(u32, Vec<Value>)>,
}

/// A column of `rows` rows, of a type that `encoding` takes and in that encoding.
fn column_in(rng: &mut TestRng, encoding: EncodingId, rows: usize) -> Col {
    let types: Vec<ColumnType> = TYPES
        .into_iter()
        .filter(|&ty| takes(encoding, class_of(&ColumnVector::new(ty))))
        .collect();
    let ty = *rng.pick(&types);
    let mut column = column_for(rng, ty, encoding, rows);
    // A long value belongs to its column, whose id is not yet set.
    column.long.clear();
    column
}

/// A block of `rows` rows with a column of long values, a column in `encoding` and one in any
/// encoding.
fn small_block(rng: &mut TestRng, rows: usize, encoding: EncodingId) -> Small {
    let types = vec![ColumnType::I32, ColumnType::Text];
    let pools: [Vec<Value>; 2] = [
        (0..6).map(Value::I32).collect(),
        ["", "a", "ab", "b", "é"]
            .map(|text| Value::Text(text.into()))
            .to_vec(),
    ];
    let versions = (0..rows)
        .map(|_| {
            let branch = *rng.pick(&[1, 2, u32::MAX]);
            let key = pools.iter().map(|pool| rng.pick(pool).clone()).collect();
            (branch, key, 1 + rng.below(1 << 20))
        })
        .collect();
    let keyed = Keyed::new(types, vec![false, true], versions);
    let rows = keyed.rows.len();
    let meta: Vec<RowMeta> = keyed
        .rows
        .iter()
        .map(|&(branch, _, seq)| RowMeta {
            branch: BranchId(branch),
            seq: Seq(seq),
            op: RowOp::Put,
        })
        .collect();

    let mut columns = Vec::new();
    for (place, &ty) in keyed.types.iter().enumerate() {
        let mut values = ColumnVector::new(ty);
        for row in &keyed.rows {
            values.push(&row.1[place]).unwrap();
        }
        let mut column = Col::new(10 + place as u32, ty, values);
        column.key_position = place as u8 + 1;
        column.descending = keyed.desc[place];
        columns.push(column);
    }
    let mut text = ColumnVector::new(ColumnType::Text);
    let mut long = Vec::new();
    for row in 0..rows {
        let value = if row % 17 == 3 {
            long.push(row as u32);
            Value::Text("long value ".repeat(20).into())
        } else {
            Value::Text(format!("value {}", row % 5).into())
        };
        text.push(&value).unwrap();
    }
    let mut text = Col::new(20, ColumnType::Text, text);
    text.long = long;
    columns.push(text);
    let choices: Vec<EncodingId> = all()
        .iter()
        .map(|encoding| encoding.id())
        .filter(|&id| id != EncodingId::ZSTD_DICT)
        .collect();
    let any = *rng.pick(&choices);
    for (id, encoding) in [(21, encoding), (22, any)] {
        let mut column = column_in(rng, encoding, rows);
        column.id = ColumnId(id);
        columns.push(column);
    }

    let (block, store) = build(rng, &meta, &keyed.lookups, &columns, None);
    let mut queries: Vec<(u32, Vec<Value>)> = [0, rows / 2, rows - 1]
        .iter()
        .map(|&row| (keyed.rows[row].0, keyed.rows[row].1.clone()))
        .collect();
    queries.push((3, vec![Value::I32(0), Value::Text("absent".into())]));
    Small {
        block,
        store,
        queries,
    }
}

/// Every read there is, as far as the block lets one go. With `only`, those that read the data
/// of the column at that place.
fn exercise(bytes: &[u8], store: &Store, queries: &[(u32, Vec<Value>)], only: Option<usize>) {
    let mut scratch = Vec::new();
    let Ok(reader) = BlockReader::open(bytes, None, &mut scratch) else {
        return;
    };
    let reader = reader.with_long_values(store);
    let header = reader.header();
    let rows = header.rows;
    let columns = || {
        let at = |place| only.is_none_or(|only| only == place);
        let places = header.columns.iter().enumerate();
        places.filter_map(move |(place, column)| at(place).then_some(column))
    };
    // The internal columns and the key are what a lookup and `read_meta` read.
    let internal = [BRANCH_COLUMN, SEQ_COLUMN, OPERATION_COLUMN];
    let looked_up = columns().any(|c| c.key_position > 0 || internal.contains(&c.id));

    let mut meta = Vec::new();
    for batch in 0..=header.batches().min(2) {
        if looked_up && reader.read_meta(batch, &mut meta).is_err() {
            assert!(meta.is_empty());
        }
        for column in columns() {
            let mut out = ColumnVector::new(column.ty);
            let bound = reader.decoded_bytes(column.id, batch);
            match reader.read_batch(column.id, batch, &mut out) {
                Ok(()) => {
                    let held = out.heap_bytes();
                    assert!(
                        bound.as_ref().is_ok_and(|&bound| held <= bound),
                        "column {}: {held} bytes decoded, {bound:?} said",
                        column.id.0
                    );
                }
                Err(_) => assert!(out.is_empty(), "half a batch after an error"),
            }
        }
    }
    for column in columns() {
        for row in [0, 3, rows / 2, rows.saturating_sub(1), rows] {
            let _ = reader.read_value(column.id, row);
            let _ = reader.long_ref(column.id, row);
        }
    }
    if !looked_up {
        return;
    }
    for (branch, key) in queries {
        for max_seq in [1 << 19, u64::MAX] {
            if let Ok(Some(row)) = reader.find(BranchId(*branch), key, Seq(max_seq)) {
                assert!(row < rows);
            }
        }
    }
}

/// Changes the byte at each of `places` in turn, two ways, and reads the block.
fn change_each(rng: &mut TestRng, small: &Small, places: impl Iterator<Item = usize>) {
    // Where the data of each column starts in the block, in the order of the columns.
    let mut scratch = Vec::new();
    let reader = BlockReader::open(&small.block, None, &mut scratch).unwrap();
    let columns = &reader.header().columns;
    let starts: Vec<usize> = columns.iter().map(|c| 64 + c.offset as usize).collect();
    assert!(starts.is_sorted());

    let mut block = small.block.clone();
    for place in places {
        // A byte of the headers may change any read, one of a column only that column's.
        let only = starts
            .partition_point(|&start| start <= place)
            .checked_sub(1);
        let was = block[place];
        let flipped = was ^ (1 << rng.below(8));
        let random = rng.next_u64() as u8;
        let other = *rng.pick(&[0, 0xFF, was.wrapping_add(1), random]);
        for byte in [flipped, other] {
            if byte == was {
                continue;
            }
            block.copy_from_slice(&small.block);
            block[place] = byte;
            repair(&mut block);
            let read = catch_unwind(AssertUnwindSafe(|| {
                exercise(&block, &small.store, &small.queries, only);
            }));
            assert!(
                read.is_ok(),
                "panic with byte {place} of {} changed from {was:#04x} to {byte:#04x}",
                block.len()
            );
        }
        block.copy_from_slice(&small.block);
    }
}

#[test]
fn a_changed_byte_behind_a_good_checksum_never_panics() {
    for_each_seed(SEEDS, |seed| {
        let mut rng = TestRng::new(seed);
        // The seeds give the block each encoding in turn. The dictionary of zstd needs more
        // than a batch, which the large block below has.
        let ids: Vec<EncodingId> = all()
            .iter()
            .map(|encoding| encoding.id())
            .filter(|&id| id != EncodingId::ZSTD_DICT)
            .collect();
        let encoding = ids[seed as usize % ids.len()];
        let small = small_block(&mut rng, 12, encoding);
        exercise(&small.block, &small.store, &small.queries, None);
        let every = 0..small.block.len();
        change_each(&mut rng, &small, every);

        // Two batches, so that batch keys and the offsets of batches are read: some places.
        if seed % 5 == 0 {
            let small = small_block(&mut rng, 1_100, EncodingId::ZSTD_DICT);
            exercise(&small.block, &small.store, &small.queries, None);
            let len = small.block.len();
            let places: Vec<usize> = (0..150).map(|_| index(&mut rng, len)).collect();
            change_each(&mut rng, &small, places.into_iter());
        }
    });
}
