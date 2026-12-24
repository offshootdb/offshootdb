//! Properties of the headers, the checksum, the statistics and the long value blocks: random
//! parts come back, no flipped bit goes unnoticed, every min and max holds for its column, and a
//! long value survives being cut into chunks.

use base::{ColumnId, ColumnType, ColumnVector, DomainId, Error, KeyId, Result, Seq, TableId};
use base::{MAX_COLUMNS, MAX_KEY_BYTES, Value, VarBytes};
use format::block::{
    BRANCH_COLUMN, EncodingId, KIND_LONG_VALUE, LONG_CHUNK_BYTES, OPEN_HEADER_BYTES,
    OPERATION_COLUMN, Opener, SEQ_COLUMN, Sealer, TAG_BYTES, Temperature,
};
use format::encoding::column::StorageClass;
use format::encoding::takes;
use format::header::{BlockHeader, BlockParts, ColumnPart, assemble, open_block};
use format::longvalue::{
    Codec, LongRef, decode_long, encode_long, encode_long_with, long_table_len, read_long_table,
};
use format::stats::{Bound, ColumnStats, column_stats};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};
use testkit::{TestRng, for_each_seed};

/// Stands in for the sealer of M08, so that a test can make sealed blocks. THIS IS NOT
/// ENCRYPTION: it XORs the body with a counter stream and adds 16 bytes that anyone can compute.
struct TestSealer {
    key: u64,
    /// Nonces given out.
    nonces: AtomicU64,
    /// Nonces after which it fails.
    limit: u64,
}

impl TestSealer {
    fn new(key: u64) -> TestSealer {
        TestSealer {
            key,
            nonces: AtomicU64::new(0),
            limit: u64::MAX,
        }
    }

    fn crypt(&self, nonce: &[u8; 12], bytes: &mut [u8]) {
        for (counter, chunk) in bytes.chunks_mut(8).enumerate() {
            let mut mixed = hash(self.key ^ counter as u64, &[nonce]);
            mixed = (mixed ^ (mixed >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            for (byte, stream) in chunk.iter_mut().zip(mixed.to_le_bytes()) {
                *byte ^= stream;
            }
        }
    }

    /// A change to any one byte of what goes in changes both halves.
    fn tag(&self, nonce: &[u8; 12], aad: &[u8], body: &[u8]) -> [u8; TAG_BYTES] {
        let mut tag = [0; TAG_BYTES];
        for (half, start) in tag.chunks_mut(8).zip([self.key, !self.key]) {
            half.copy_from_slice(&hash(start, &[nonce, aad, body]).to_le_bytes());
        }
        tag
    }
}

/// FNV-1a over the parts, from `start`.
fn hash(start: u64, parts: &[&[u8]]) -> u64 {
    parts
        .iter()
        .flat_map(|part| part.iter())
        .fold(start ^ 0xCBF2_9CE4_8422_2325, |hash, &byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3)
        })
}

impl Sealer for TestSealer {
    fn domain(&self) -> DomainId {
        DomainId(7)
    }

    fn key_id(&self) -> KeyId {
        KeyId(self.key as u32 | 1)
    }

    fn next_nonce(&self) -> Result<[u8; 12]> {
        let number = self.nonces.fetch_add(1, Ordering::Relaxed);
        if number >= self.limit {
            return Err(Error::ShuttingDown);
        }
        let mut nonce = [0; 12];
        nonce[..8].copy_from_slice(&number.to_le_bytes());
        Ok(nonce)
    }

    fn seal(&self, nonce: &[u8; 12], aad: &[u8], body: &mut Vec<u8>) -> Result<()> {
        self.crypt(nonce, body);
        let tag = self.tag(nonce, aad, body);
        body.extend_from_slice(&tag);
        Ok(())
    }
}

impl Opener for TestSealer {
    fn open(
        &self,
        domain: DomainId,
        key_id: KeyId,
        nonce: &[u8; 12],
        aad: &[u8],
        body: &mut Vec<u8>,
    ) -> Result<()> {
        let wrong = || Error::Corrupt {
            what: "a tag that does not match",
            file: String::new(),
            offset: 0,
        };
        let at = body.len().checked_sub(TAG_BYTES).ok_or_else(wrong)?;
        let tag = body.split_off(at);
        if (domain, key_id) != (self.domain(), self.key_id()) || tag != self.tag(nonce, aad, body) {
            return Err(wrong());
        }
        self.crypt(nonce, body);
        Ok(())
    }
}

fn opener(sealer: Option<&TestSealer>) -> Option<&dyn Opener> {
    sealer.map(|sealer| sealer as &dyn Opener)
}

fn sealer_of(sealer: Option<&TestSealer>) -> Option<&dyn Sealer> {
    sealer.map(|sealer| sealer as &dyn Sealer)
}

fn temperature(rng: &mut TestRng) -> Temperature {
    *rng.pick(&[Temperature::Hot, Temperature::Cold])
}

/// A type of any tag, with any parameter.
fn random_type(rng: &mut TestRng) -> ColumnType {
    use ColumnType as T;
    let precision = rng.range(1, 39) as u8;
    let scale = rng.below(u64::from(precision) + 1) as u8;
    let dims = rng.range(1, 65_536) as u16;
    let bits = rng.range(1, 67_108_865) as u32;
    *rng.pick(&[
        T::Bool,
        T::I16,
        T::I32,
        T::I64,
        T::F32,
        T::F64,
        T::Decimal { precision, scale },
        T::Numeric,
        T::Date,
        T::Time,
        T::Timestamp,
        T::TimestampTz,
        T::Interval,
        T::Uuid,
        T::Text,
        T::Bytes,
        T::Json,
        T::Vector { dims },
        T::HalfVector { dims },
        T::BitVector { bits },
    ])
}

/// The types that have a min and a max.
fn has_bounds(ty: ColumnType) -> bool {
    use ColumnType as T;
    !matches!(
        ty,
        T::Numeric
            | T::Json
            | T::Interval
            | T::Vector { .. }
            | T::HalfVector { .. }
            | T::BitVector { .. }
    )
}

/// An integer of `bits` bits, often an end of the range or near zero.
fn integer(rng: &mut TestRng, bits: u32) -> i128 {
    let shift = 128 - bits;
    let smallest = i128::MIN >> shift;
    let largest = i128::MAX >> shift;
    match rng.below(8) {
        0 => smallest,
        1 => largest,
        2 => 0,
        3 => -1,
        4 => rng.below(5) as i128,
        _ => {
            let any = u128::from(rng.next_u64()) << 64 | u128::from(rng.next_u64());
            (any as i128) >> shift
        }
    }
}

fn float(rng: &mut TestRng) -> f64 {
    let any = f64::from_bits(rng.next_u64());
    *rng.pick(&[
        f64::NAN,
        -f64::NAN,
        0.0,
        -0.0,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MIN_POSITIVE,
        -1.5,
        1.5,
        any,
    ])
}

/// Text of 0 to 40 bytes with letters of one to three bytes, so that a cut may fall inside one.
fn text(rng: &mut TestRng) -> String {
    let len = *rng.pick(&[0usize, 1, 15, 16, 17, 40]);
    let mut text = String::new();
    while text.len() < len {
        let letter = *rng.pick(&['a', 'a', 'a', 'b', 'z', 'é', '€']);
        if text.len() + letter.len_utf8() <= len {
            text.push(letter);
        }
    }
    text
}

/// Bytes of the same lengths, often 0xFF, which no cut can raise.
fn bytes(rng: &mut TestRng) -> Vec<u8> {
    let len = *rng.pick(&[0usize, 1, 15, 16, 17, 40]);
    let mut bytes = vec![0xFF; len];
    // All 0xFF, 0xFF but for one byte, or a few kinds of byte.
    match rng.below(3) {
        0 => {}
        1 if len > 0 => bytes[rng.below(len as u64) as usize] = 0x61,
        _ => bytes.fill_with(|| *rng.pick(&[0x00, 0x61, 0xFE, 0xFF])),
    }
    bytes
}

/// A value of a type that has a min and a max.
fn random_value(rng: &mut TestRng, ty: ColumnType) -> Value {
    use ColumnType as T;
    match ty {
        T::Bool => Value::Bool(rng.chance(0.5)),
        T::I16 => Value::I16(integer(rng, 16) as i16),
        T::I32 => Value::I32(integer(rng, 32) as i32),
        T::Date => Value::Date(integer(rng, 32) as i32),
        T::I64 => Value::I64(integer(rng, 64) as i64),
        T::Time => Value::Time(integer(rng, 64) as i64),
        T::Timestamp => Value::Timestamp(integer(rng, 64) as i64),
        T::TimestampTz => Value::TimestampTz(integer(rng, 64) as i64),
        T::Decimal { .. } => Value::Decimal(integer(rng, 128)),
        T::F32 => Value::F32(float(rng) as f32),
        T::F64 => Value::F64(float(rng)),
        T::Uuid => {
            let mut id = [*rng.pick(&[0x00, 0x7F, 0xFF]); 16];
            if rng.chance(0.7) {
                id.copy_from_slice(&rng.bytes(16));
            }
            Value::Uuid(id)
        }
        T::Text => Value::Text(text(rng).into()),
        T::Bytes => Value::Bytes(bytes(rng).into()),
        other => panic!("{other:?} has no min and max"),
    }
}

/// A column of `rows` values, a share of them null.
fn random_column(rng: &mut TestRng, ty: ColumnType, rows: usize) -> (ColumnVector, Vec<Value>) {
    let nulls = *rng.pick(&[0.0, 0.0, 0.3, 1.0]);
    let values: Vec<Value> = (0..rows)
        .map(|_| {
            if rng.chance(nulls) {
                Value::Null
            } else {
                random_value(rng, ty)
            }
        })
        .collect();
    let mut column = ColumnVector::new(ty);
    for value in &values {
        column.push(value).unwrap();
    }
    (column, values)
}

/// What a value or a bound compares as.
#[derive(Clone, Debug, PartialEq, PartialOrd)]
enum Order {
    Number(i128),
    Float(f64),
    Bytes(Vec<u8>),
}

fn order_of(value: &Value) -> Order {
    match value {
        Value::Bool(v) => Order::Number(i128::from(*v)),
        Value::I16(v) => Order::Number(i128::from(*v)),
        Value::I32(v) | Value::Date(v) => Order::Number(i128::from(*v)),
        Value::I64(v) | Value::Time(v) | Value::Timestamp(v) | Value::TimestampTz(v) => {
            Order::Number(i128::from(*v))
        }
        Value::Decimal(v) => Order::Number(*v),
        Value::F32(v) => Order::Float(f64::from(*v)),
        Value::F64(v) => Order::Float(*v),
        Value::Uuid(v) => Order::Bytes(v.to_vec()),
        Value::Text(v) => Order::Bytes(v.as_bytes().to_vec()),
        Value::Bytes(v) => Order::Bytes(v.to_vec()),
        other => panic!("{other:?} has no order"),
    }
}

fn order_of_bound(ty: ColumnType, bound: &Bound) -> Order {
    use ColumnType as T;
    let stored = bound.as_bytes();
    let number = || {
        let negative = stored.last().is_some_and(|&byte| byte & 0x80 != 0);
        let mut all = [if negative { 0xFF } else { 0 }; 16];
        all[..stored.len()].copy_from_slice(stored);
        Order::Number(i128::from_le_bytes(all))
    };
    match ty {
        T::Bool => Order::Number(i128::from(stored[0])),
        T::F32 => Order::Float(f32::from_le_bytes(stored.try_into().unwrap()).into()),
        T::F64 => Order::Float(f64::from_le_bytes(stored.try_into().unwrap())),
        T::Uuid | T::Text | T::Bytes => Order::Bytes(stored.to_vec()),
        _ => number(),
    }
}

fn check_stats(ty: ColumnType, stats: &ColumnStats, values: &[Value]) {
    let nulls = values.iter().filter(|&value| *value == Value::Null).count();
    assert_eq!(stats.nulls as usize, nulls, "{ty:?}");
    let present = values.iter().filter(|&value| *value != Value::Null);
    let is_nan = |order: &Order| matches!(order, Order::Float(v) if v.is_nan());
    let all: Vec<Order> = present.map(order_of).collect();
    assert_eq!(stats.has_nan, all.iter().any(is_nan), "{ty:?} {values:?}");
    let numbers: Vec<&Order> = all.iter().filter(|&order| !is_nan(order)).collect();
    let (Some(min), false) = (stats.min, numbers.is_empty()) else {
        assert_eq!((stats.min, stats.max), (None, None), "{ty:?} {values:?}");
        assert!(numbers.is_empty(), "no min for {values:?}");
        return;
    };

    let low = order_of_bound(ty, &min);
    for value in &numbers {
        assert!(low <= **value, "{ty:?}: min {low:?} above {value:?}");
    }
    let mut bounds = vec![min];
    if let Some(max) = stats.max {
        let high = order_of_bound(ty, &max);
        for value in &numbers {
            assert!(**value <= high, "{ty:?}: max {high:?} below {value:?}");
        }
        bounds.push(max);
    } else {
        // Only a largest value longer than 16 bytes that starts with 16 of 0xFF leaves none.
        let longest = numbers.iter().any(
            |&value| matches!(value, Order::Bytes(v) if v.len() > 16 && v.starts_with(&[0xFF; 16])),
        );
        assert!(longest, "no max for {values:?}");
    }
    for bound in bounds {
        assert_eq!(bound.bytes[usize::from(bound.len)..].iter().sum::<u8>(), 0);
        let stored = order_of_bound(ty, &bound);
        // Exact means a value of the column, and the only bounds that are not are cut ones.
        if bound.exact {
            assert!(
                numbers.contains(&&stored),
                "{ty:?}: {stored:?} of {values:?}"
            );
        } else {
            assert!(matches!(ty, ColumnType::Text | ColumnType::Bytes), "{ty:?}");
        }
    }
    // A cut happens only where a value is longer than a bound.
    if let Order::Bytes(_) = low {
        let long = |value: &&Order| matches!(value, Order::Bytes(v) if v.len() > 16);
        let smallest = numbers
            .iter()
            .copied()
            .fold(numbers[0], |a, b| if b < a { b } else { a });
        let largest = numbers
            .iter()
            .copied()
            .fold(numbers[0], |a, b| if b > a { b } else { a });
        assert_eq!(min.exact, !long(&smallest), "{values:?}");
        if let Some(max) = stats.max {
            assert_eq!(max.exact, !long(&largest), "{values:?}");
        }
    }
}

#[test]
fn min_and_max_hold_for_every_value_of_every_type() {
    for_each_seed(400, |seed| {
        let mut rng = TestRng::new(seed);
        let mut ty = random_type(&mut rng);
        while !has_bounds(ty) {
            ty = random_type(&mut rng);
        }
        // Every seed also tries the types that are cut.
        for ty in [ty, ColumnType::Text, ColumnType::Bytes, ColumnType::F64] {
            let rows = rng.range(1, 40) as usize;
            let (column, values) = random_column(&mut rng, ty, rows);
            check_stats(ty, &column_stats(ty, &column).unwrap(), &values);
        }
    });
}

#[test]
fn types_without_an_order_have_no_min_or_max() {
    use ColumnType as T;
    for ty in [
        T::Numeric,
        T::Json,
        T::Interval,
        T::Vector { dims: 2 },
        T::HalfVector { dims: 2 },
        T::BitVector { bits: 9 },
    ] {
        let mut column = ColumnVector::new(ty);
        column.push(&Value::Null).unwrap();
        let value = match ty {
            T::Numeric => Value::Numeric([1, 2, 3].into()),
            T::Json => Value::Json("{}".into()),
            T::Interval => Value::Interval {
                months: 1,
                days: 2,
                micros: 3,
            },
            T::Vector { .. } => Value::Vector([f32::NAN, 1.0].into()),
            T::HalfVector { .. } => Value::HalfVector([1, 2].into()),
            _ => Value::BitVector([1, 1].into()),
        };
        column.push(&value).unwrap();
        let stats = column_stats(ty, &column).unwrap();
        assert_eq!(
            stats,
            ColumnStats {
                nulls: 1,
                ..ColumnStats::default()
            },
            "{ty:?}"
        );
    }
}

/// The shape of a block to make.
#[derive(Clone, Copy)]
struct Shape {
    rows: u32,
    key_columns: usize,
    value_columns: usize,
    /// The most bytes of one column's data.
    data: u64,
}

fn random_shape(rng: &mut TestRng) -> Shape {
    let rows = match rng.below(4) {
        0 => *rng.pick(&[1, 2, 1_023, 1_024, 1_025, 65_536]),
        _ => rng.range(1, 5_000) as u32,
    };
    Shape {
        rows,
        key_columns: rng.range(1, 5) as usize,
        value_columns: rng.below(7) as usize,
        data: 200,
    }
}

/// Parts that make a block, of anything the format allows: the column data is noise, which no
/// header looks at.
fn random_parts(rng: &mut TestRng, shape: Shape) -> BlockParts {
    let rows = shape.rows;
    let table = TableId(rng.next_u64() as u32);
    let deletes = if rng.chance(0.5) {
        rng.below(u64::from(rows) + 1) as u32
    } else {
        0
    };

    // The places in the key, in any order among the other columns.
    let mut places: Vec<u8> = (1..=shape.key_columns).map(|place| place as u8).collect();
    places.resize(shape.key_columns + shape.value_columns, 0);
    for index in (1..places.len()).rev() {
        places.swap(index, rng.below(index as u64 + 1) as usize);
    }
    let mut ids = BTreeSet::new();
    while ids.len() < places.len() {
        ids.insert(rng.below(u64::from(BRANCH_COLUMN.0)) as u32);
    }
    let internal = [
        (BRANCH_COLUMN, ColumnType::I32, 0),
        (SEQ_COLUMN, ColumnType::I64, 0),
        (OPERATION_COLUMN, ColumnType::I16, 0),
    ];
    let others = ids.iter().zip(&places).map(|(&id, &place)| {
        let mut ty = random_type(rng);
        while place > 0 && !ty.can_be_key() {
            ty = random_type(rng);
        }
        (ColumnId(id), ty, place)
    });
    let columns: Vec<_> = internal
        .into_iter()
        .chain(others.collect::<Vec<_>>())
        .collect();

    let mut long_at = 0;
    let columns = columns
        .into_iter()
        .enumerate()
        .map(|(index, (id, ty, key_position))| {
            let class = StorageClass::of_type(ty).unwrap();
            let fitting: Vec<EncodingId> = (1..=14)
                .map(EncodingId)
                .filter(|&encoding| takes(encoding, class))
                .collect();
            // A delete is null in every column outside the key.
            let fewest = if index >= 3 && key_position == 0 {
                deletes
            } else {
                0
            };
            let nulls = match rng.below(4) {
                _ if index < 3 => 0,
                0 => rows,
                1 => rng.range(u64::from(fewest), u64::from(rows) + 1) as u32,
                _ => fewest,
            };
            let mut stats = if has_bounds(ty) && nulls < rows {
                let values = rng.range(1, 6) as usize;
                let (column, _) = random_column(rng, ty, values);
                column_stats(ty, &column).unwrap()
            } else {
                ColumnStats::default()
            };
            stats.nulls = nulls;

            let mut long_values = Vec::new();
            let room = (rows - nulls).min(12);
            if class == StorageClass::Bytes && key_position == 0 && room > 0 && rng.chance(0.5) {
                let count = rng.range(1, u64::from(room) + 1) as usize;
                let mut at_rows = BTreeSet::new();
                while at_rows.len() < count {
                    at_rows.insert(rng.below(u64::from(rows)) as u32);
                }
                for row in at_rows {
                    let value_len = rng.range(1, 3 << 20) as u32;
                    let chunks = value_len.div_ceil(LONG_CHUNK_BYTES as u32);
                    let reference = LongRef {
                        offset: long_at,
                        stored_len: value_len + 112 * chunks,
                        value_len,
                        chunks: chunks as u16,
                        column: id,
                        table,
                    };
                    long_at += u64::from(reference.stored_len);
                    long_values.push((row, reference));
                }
            }
            let len = rng.below(shape.data + 1) as usize;
            ColumnPart {
                id,
                ty,
                key_position,
                descending: key_position > 0 && rng.chance(0.5),
                encoding: *rng.pick(&fitting),
                stats,
                data: rng.bytes(len),
                long_values,
            }
        })
        .collect();

    let mut batch_keys = VarBytes::new();
    batch_keys.push(&[]).unwrap();
    for _ in 1..rows.div_ceil(1_024) {
        let len = match rng.below(8) {
            0 => 4 + MAX_KEY_BYTES + 8,
            _ => rng.range(1, 30) as usize,
        };
        batch_keys.push(&rng.bytes(len)).unwrap();
    }
    let seqs = (rng.next_u64() >> 1, rng.next_u64() >> 1);
    BlockParts {
        table,
        schema_version: rng.next_u64() as u32,
        temperature: temperature(rng),
        key_columns: shape.key_columns as u16,
        rows,
        min_seq: Seq(seqs.0.min(seqs.1)),
        max_seq: Seq(seqs.0.max(seqs.1)),
        deletes,
        batch_keys,
        columns,
    }
}

/// Everything a header promises, whatever bytes it was read from.
fn check_limits(header: &BlockHeader, body_len: usize) {
    assert!((1..=65_536).contains(&header.rows));
    assert!((4..=MAX_COLUMNS + 3).contains(&header.columns.len()));
    assert!(header.min_seq <= header.max_seq && header.max_seq.0 <= i64::MAX as u64);
    assert!(header.deletes <= header.rows);
    assert_eq!(header.body_len as usize, body_len);

    let keys = &header.batch_keys;
    assert_eq!(keys.len(), header.batches());
    assert_eq!(keys.offsets.first(), Some(&0));
    assert!(keys.offsets.is_sorted());
    assert_eq!(keys.offsets.last(), Some(&(keys.bytes.len() as u32)));
    assert_eq!(keys.get(0), Some(&[][..]));
    for batch in 0..keys.len() {
        assert!(keys.get(batch).unwrap().len() <= 4 + MAX_KEY_BYTES + 8);
    }

    let ids: BTreeSet<ColumnId> = header.columns.iter().map(|column| column.id).collect();
    assert_eq!(ids.len(), header.columns.len(), "an id stands twice");
    let internal = [BRANCH_COLUMN, SEQ_COLUMN, OPERATION_COLUMN];
    for (column, id) in header.columns.iter().zip(internal) {
        assert_eq!(
            (column.id, column.key_position, column.stats.nulls),
            (id, 0, 0)
        );
    }
    let mut places: Vec<u8> = header
        .columns
        .iter()
        .map(|column| column.key_position)
        .filter(|&place| place > 0)
        .collect();
    places.sort_unstable();
    let key_columns = usize::from(header.key_columns);
    assert!((1..=255).contains(&key_columns));
    assert!(places.iter().map(|&p| usize::from(p)).eq(1..=key_columns));

    let mut end = 0;
    for column in &header.columns {
        assert!(column.key_position > 0 || !column.descending);
        assert!(column.offset % 8 == 0 && column.offset as usize >= end);
        end = column.offset as usize + column.length as usize;
        if column.long_values > 0 {
            end = end.next_multiple_of(8) + long_table_len(column.long_values as usize);
        }
        assert!(end <= body_len);
        assert!(column.stats.nulls <= header.rows);
        assert!(column.long_values <= header.rows - column.stats.nulls);
        for bound in [column.stats.min, column.stats.max].into_iter().flatten() {
            assert!(bound.len <= 16);
        }
    }
}

/// Makes a block of the parts, reads it back and compares all of it.
fn round_trip(parts: &BlockParts, sealer: Option<&TestSealer>) {
    let block = assemble(parts, sealer_of(sealer)).unwrap();
    let mut scratch = Vec::new();
    let opened = open_block(&block, opener(sealer), &mut scratch).unwrap();
    let open = opened.header;
    assert_eq!(open.kind, 1);
    assert_eq!(open.stored_len as usize, block.len());
    assert_eq!(open.temperature(), parts.temperature);
    assert_eq!(open.is_sealed(), sealer.is_some());
    let tag = if sealer.is_some() { TAG_BYTES } else { 0 };
    let body = opened.body;
    assert_eq!(block.len(), OPEN_HEADER_BYTES + body.len() + tag);
    match sealer {
        Some(sealer) => assert_eq!(
            (open.domain, open.key_id),
            (sealer.domain(), sealer.key_id())
        ),
        None => assert_eq!((open.domain, open.key_id), (DomainId(0), KeyId(0))),
    }

    let header = BlockHeader::parse(body, open.header_len).unwrap();
    check_limits(&header, body.len());
    assert_eq!(
        (header.rows, header.table, header.schema_version),
        (parts.rows, parts.table, parts.schema_version)
    );
    assert_eq!(
        (header.min_seq, header.max_seq, header.deletes),
        (parts.min_seq, parts.max_seq, parts.deletes)
    );
    assert_eq!(header.key_columns, parts.key_columns);
    assert_eq!(header.batch_keys, parts.batch_keys);
    assert_eq!(
        open.header_len as usize,
        64 + 64 * parts.columns.len() + 4 * (header.batches() + 1) + parts.batch_keys.bytes.len()
    );
    assert_eq!(header.columns.len(), parts.columns.len());

    // What is not a header, data or a table is a gap, and gaps are zero.
    let mut gaps = body.to_vec();
    gaps[..open.header_len as usize].fill(0);
    for (desc, part) in header.columns.iter().zip(&parts.columns) {
        assert_eq!(
            (desc.id, desc.ty, desc.key_position, desc.descending),
            (part.id, part.ty, part.key_position, part.descending)
        );
        assert_eq!((desc.encoding, desc.stats), (part.encoding, part.stats));
        assert_eq!(desc.long_values as usize, part.long_values.len());
        let data = desc.offset as usize..desc.offset as usize + desc.length as usize;
        assert_eq!(body[data.clone()], part.data);
        gaps[data.clone()].fill(0);
        if desc.long_values > 0 {
            let at = data.end.next_multiple_of(8);
            let table = at..at + long_table_len(part.long_values.len());
            let read = read_long_table(
                &body[table.clone()],
                desc.long_values,
                header.rows,
                desc.id,
                header.table,
            )
            .unwrap();
            assert_eq!(read, part.long_values);
            gaps[table].fill(0);
        }
    }
    assert!(gaps.iter().all(|&byte| byte == 0), "a gap is not zero");
}

#[test]
fn random_parts_survive_assemble_open_and_parse() {
    for_each_seed(200, |seed| {
        let mut rng = TestRng::new(seed);
        let shape = random_shape(&mut rng);
        let parts = random_parts(&mut rng, shape);
        round_trip(&parts, None);
        round_trip(&parts, Some(&TestSealer::new(rng.next_u64())));
        assert_eq!(
            assemble(&parts, None).unwrap(),
            assemble(&parts, None).unwrap()
        );
    });
}

#[test]
fn a_block_at_the_limits_comes_back() {
    for_each_seed(1, |seed| {
        let mut rng = TestRng::new(seed);
        let shape = Shape {
            rows: 65_536,
            key_columns: 255,
            value_columns: MAX_COLUMNS - 255,
            data: 24,
        };
        let parts = random_parts(&mut rng, shape);
        assert_eq!(parts.columns.len(), 1_603);
        round_trip(&parts, None);
    });
}

/// A block small enough to flip every bit of, with a long value table and often two batches.
fn small_block(rng: &mut TestRng, sealer: Option<&TestSealer>) -> Vec<u8> {
    let shape = Shape {
        rows: *rng.pick(&[3, 1_500]),
        key_columns: 1,
        value_columns: 2,
        data: 40,
    };
    let mut parts = random_parts(rng, shape);
    // One column of text with a long value.
    let at = parts
        .columns
        .iter()
        .position(|c| c.key_position == 0 && c.id < BRANCH_COLUMN);
    let part = &mut parts.columns[at.unwrap()];
    part.ty = ColumnType::Text;
    part.encoding = EncodingId::PLAIN;
    part.stats = ColumnStats {
        min: Some(Bound {
            bytes: *b"a\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0",
            len: 1,
            exact: true,
        }),
        max: None,
        has_nan: false,
        nulls: parts.deletes.min(parts.rows - 1),
    };
    parts.deletes = part.stats.nulls;
    part.long_values = vec![(
        parts.rows - 1,
        LongRef {
            offset: 0,
            stored_len: 9_096,
            value_len: 9_000,
            chunks: 1,
            column: part.id,
            table: parts.table,
        },
    )];
    for part in &mut parts.columns {
        if part.key_position == 0 && part.id < BRANCH_COLUMN {
            part.stats.nulls = part.stats.nulls.max(parts.deletes);
            if part.stats.nulls == parts.rows {
                (part.stats.min, part.stats.max, part.stats.has_nan) = (None, None, false);
            }
        }
    }
    assemble(&parts, sealer_of(sealer)).unwrap()
}

/// The block with one bit flipped.
fn flipped(block: &[u8], bit: usize) -> Vec<u8> {
    let mut flipped = block.to_vec();
    flipped[bit / 8] ^= 1 << (bit % 8);
    flipped
}

/// Makes the checksum good over the `stored_len` the block states, when it can be.
fn repair(block: &mut [u8]) {
    let stored_len = u32::from_le_bytes(block[16..20].try_into().unwrap()) as usize;
    if (OPEN_HEADER_BYTES..=block.len()).contains(&stored_len) {
        block[20..24].fill(0);
        let checksum = kernels::crc::crc32c(0, &block[..stored_len]);
        block[20..24].copy_from_slice(&checksum.to_le_bytes());
    }
}

#[test]
fn every_flipped_bit_is_an_error_to_open() {
    for_each_seed(4, |seed| {
        let mut rng = TestRng::new(seed);
        let sealer = TestSealer::new(rng.next_u64());
        for sealer in [None, Some(&sealer)] {
            let block = small_block(&mut rng, sealer);
            let mut scratch = Vec::new();
            open_block(&block, opener(sealer), &mut scratch).unwrap();
            for bit in 0..8 * block.len() {
                let damaged = flipped(&block, bit);
                assert!(
                    open_block(&damaged, opener(sealer), &mut scratch).is_err(),
                    "bit {bit} of {} went unnoticed, sealed: {}",
                    block.len(),
                    sealer.is_some()
                );
            }
        }
    });
}

#[test]
fn a_flipped_bit_behind_a_good_checksum_gives_an_error_or_a_header_within_the_limits() {
    for_each_seed(4, |seed| {
        let mut rng = TestRng::new(seed);
        let block = small_block(&mut rng, None);
        let (mut accepted, mut refused) = (0, 0);
        for bit in 0..8 * block.len() {
            let mut damaged = flipped(&block, bit);
            repair(&mut damaged);
            let mut scratch = Vec::new();
            let Ok(opened) = open_block(&damaged, None, &mut scratch) else {
                refused += 1;
                continue;
            };
            match BlockHeader::parse(opened.body, opened.header.header_len) {
                Ok(header) => {
                    check_limits(&header, opened.body.len());
                    accepted += 1;
                }
                Err(Error::Corrupt { offset, .. }) => {
                    assert!(offset <= damaged.len() as u64, "bit {bit}: at {offset}");
                    refused += 1;
                }
                Err(Error::NotSupported(_)) => refused += 1,
                Err(other) => panic!("bit {bit}: {other}"),
            }
        }
        // Both ways were taken, or the test reaches nothing.
        assert!(accepted > 0 && refused > 0, "{accepted} {refused}");

        // A sealed block holds its tag over the header and the body.
        let sealer = TestSealer::new(rng.next_u64());
        let block = small_block(&mut rng, Some(&sealer));
        for bit in 0..8 * block.len() {
            let mut damaged = flipped(&block, bit);
            repair(&mut damaged);
            // A flipped checksum is put right again.
            if damaged != block {
                let mut scratch = Vec::new();
                let opened = open_block(&damaged, opener(Some(&sealer)), &mut scratch);
                assert!(opened.is_err(), "bit {bit} of a sealed block");
            }
        }
    });
}

#[test]
fn a_body_with_any_bytes_changed_never_panics() {
    for_each_seed(20, |seed| {
        let mut rng = TestRng::new(seed);
        let block = small_block(&mut rng, None);
        let body = &block[OPEN_HEADER_BYTES..];
        let header_len = u32::from_le_bytes(block[12..16].try_into().unwrap());
        for _ in 0..500 {
            let mut damaged = body.to_vec();
            for _ in 0..rng.range(1, 9) {
                let at = rng.below(damaged.len() as u64) as usize;
                let any = rng.next_u64() as u8;
                damaged[at] = *rng.pick(&[0, 1, 0x7F, 0xFF, any]);
            }
            damaged.truncate(match rng.below(4) {
                0 => rng.below(damaged.len() as u64) as usize,
                _ => damaged.len(),
            });
            if let Ok(header) = BlockHeader::parse(&damaged, header_len) {
                check_limits(&header, damaged.len());
            }
        }
    });
}

const COLUMN: ColumnId = ColumnId(2);
const TABLE: TableId = TableId(1_000);

/// The chunk blocks of a long value, one by one.
fn chunks_of(mut stored: &[u8]) -> Vec<&[u8]> {
    let mut chunks = Vec::new();
    while !stored.is_empty() {
        let len = u32::from_le_bytes(stored[16..20].try_into().unwrap()) as usize;
        let (chunk, rest) = stored.split_at(len);
        chunks.push(chunk);
        stored = rest;
    }
    chunks
}

fn decoded(stored: &[u8], sealer: Option<&TestSealer>, at: &LongRef) -> Result<Vec<u8>> {
    let mut out = vec![1, 2, 3];
    let result = decode_long(stored, opener(sealer), at, &mut out);
    if result.is_err() {
        assert!(out.is_empty(), "half a value after an error");
    }
    result.map(|()| out)
}

#[test]
fn long_values_round_trip_raw() {
    for_each_seed(2, |seed| {
        let mut rng = TestRng::new(seed);
        let sealer = TestSealer::new(rng.next_u64());
        for len in [1, 8_193, 1 << 20, (1 << 20) + 1, 3 << 20] {
            let value = rng.bytes(len);
            for sealer in [None, Some(&sealer)] {
                // The blocks of an earlier value stand in front.
                let mut out = vec![0xAB; 100];
                let temperature = temperature(&mut rng);
                let at = encode_long_with(
                    Codec::Raw,
                    &value,
                    COLUMN,
                    TABLE,
                    temperature,
                    sealer_of(sealer),
                    &mut out,
                )
                .unwrap();
                assert_eq!(out[..100], [0xAB; 100]);
                let stored = &out[100..];
                assert_eq!(
                    (at.offset, at.stored_len as usize, at.value_len as usize),
                    (100, stored.len(), len)
                );
                assert_eq!((at.column, at.table), (COLUMN, TABLE));
                assert_eq!(usize::from(at.chunks), len.div_ceil(LONG_CHUNK_BYTES));

                let chunks = chunks_of(stored);
                assert_eq!(chunks.len(), usize::from(at.chunks));
                let mut nonces = BTreeSet::new();
                for (number, chunk) in chunks.iter().enumerate() {
                    let mut scratch = Vec::new();
                    let block = open_block(chunk, opener(sealer), &mut scratch).unwrap();
                    assert_eq!(block.header.kind, KIND_LONG_VALUE);
                    assert_eq!(block.header.header_len, 32);
                    assert_eq!(block.header.temperature(), temperature);
                    nonces.insert(block.header.nonce);
                    let field =
                        |at: usize| u32::from_le_bytes(block.body[at..at + 4].try_into().unwrap());
                    let raw_len = (len - number * LONG_CHUNK_BYTES).min(LONG_CHUNK_BYTES);
                    assert_eq!(field(0) as usize, len);
                    assert_eq!(field(4) as usize, number | (chunks.len() << 16));
                    assert_eq!((field(8) as usize, field(12)), (raw_len, 0));
                    assert_eq!((field(16), field(20)), (COLUMN.0, TABLE.0));
                }
                if sealer.is_some() {
                    assert_eq!(nonces.len(), chunks.len(), "a nonce used twice");
                }
                assert_eq!(decoded(stored, sealer, &at).unwrap(), value);
            }
        }
    });
}

#[test]
fn swapped_missing_and_repeated_chunks_are_corrupt() {
    for_each_seed(1, |seed| {
        let mut rng = TestRng::new(seed);
        let sealer = TestSealer::new(rng.next_u64());
        let value = rng.bytes(3 * LONG_CHUNK_BYTES + 5);
        for sealer in [None, Some(&sealer)] {
            let make = |value: &[u8], column| {
                let mut out = Vec::new();
                let at = encode_long_with(
                    Codec::Raw,
                    value,
                    column,
                    TABLE,
                    Temperature::Hot,
                    sealer_of(sealer),
                    &mut out,
                )
                .unwrap();
                (at, out)
            };
            let (at, stored) = make(&value, COLUMN);
            let chunks = chunks_of(&stored);
            assert_eq!(chunks.len(), 4);
            assert_eq!(decoded(&stored, sealer, &at).unwrap(), value);

            let corrupt = |stored: &[u8], at: &LongRef| {
                let result = decoded(stored, sealer, at);
                assert!(
                    matches!(result, Err(Error::Corrupt { .. })),
                    "{:?}",
                    result.map(|value| value.len())
                );
            };
            let (_, other) = make(&value, ColumnId(9));
            let others = chunks_of(&other);
            let orders: [&[&[u8]]; 8] = [
                &[chunks[1], chunks[0], chunks[2], chunks[3]],
                &[chunks[0], chunks[2], chunks[1], chunks[3]],
                &[chunks[0], chunks[2], chunks[3]],
                &[chunks[0], chunks[1], chunks[2]],
                &[chunks[0], chunks[1], chunks[1], chunks[2], chunks[3]],
                &[chunks[0], chunks[1], chunks[2], chunks[3], chunks[3]],
                &[chunks[0], chunks[2], chunks[2], chunks[3]],
                &[chunks[0], others[1], chunks[2], chunks[3]],
            ];
            for order in orders {
                let changed = order.concat();
                // Whether the reference still counts the old bytes or the new.
                corrupt(&changed, &at);
                corrupt(
                    &changed,
                    &LongRef {
                        stored_len: changed.len() as u32,
                        ..at
                    },
                );
            }
            // A reference that says something else than its chunks.
            for wrong in [
                LongRef {
                    value_len: at.value_len - 1,
                    ..at
                },
                LongRef {
                    value_len: at.value_len + 1,
                    ..at
                },
                LongRef { chunks: 5, ..at },
                LongRef {
                    column: ColumnId(9),
                    ..at
                },
                LongRef {
                    table: TableId(9),
                    ..at
                },
            ] {
                corrupt(&stored, &wrong);
            }
            corrupt(&stored[..stored.len() - 1], &at);
        }
    });
}

#[test]
fn a_value_length_takes_no_memory_before_its_chunks() {
    let mut stored = Vec::new();
    encode_long_with(
        Codec::Raw,
        &[7],
        COLUMN,
        TABLE,
        Temperature::Hot,
        None,
        &mut stored,
    )
    .unwrap();
    // The chunk claims 1 GiB in 1,024 chunks, and the reference agrees.
    stored[64..68].copy_from_slice(&(1u32 << 30).to_le_bytes());
    stored[70..72].copy_from_slice(&1_024u16.to_le_bytes());
    repair(&mut stored);
    stored.resize(1_024 * 97, 0);
    let at = LongRef {
        offset: 0,
        stored_len: stored.len() as u32,
        value_len: 1 << 30,
        chunks: 1_024,
        column: COLUMN,
        table: TABLE,
    };
    let mut out = Vec::new();
    let result = decode_long(&stored, None, &at, &mut out);
    assert!(matches!(result, Err(Error::Corrupt { .. })), "{result:?}");
    assert!(out.capacity() < 1 << 20, "{} bytes", out.capacity());
}

#[test]
fn a_chunk_of_a_codec_that_cannot_read_it_is_an_error() {
    let value = [5; 100];
    let mut stored = Vec::new();
    let at = encode_long_with(
        Codec::Raw,
        &value,
        COLUMN,
        TABLE,
        Temperature::Cold,
        None,
        &mut stored,
    )
    .unwrap();
    for codec in [1u32, 2, 3, u32::MAX] {
        let mut changed = stored.clone();
        changed[76..80].copy_from_slice(&codec.to_le_bytes());
        repair(&mut changed);
        let result = decoded(&changed, None, &at);
        // Codecs 1 and 2 are M03-S5's: not supported until then, and corrupt after.
        assert!(
            matches!(result, Err(Error::Corrupt { .. } | Error::NotSupported(_))),
            "codec {codec}: {result:?}"
        );
        if codec > 2 {
            assert!(matches!(result, Err(Error::NotSupported(_))), "{result:?}");
        }
    }
    let mut reserved = stored.clone();
    reserved[88] = 1;
    repair(&mut reserved);
    let result = decoded(&reserved, None, &at);
    assert!(matches!(result, Err(Error::NotSupported(_))), "{result:?}");
}

#[test]
fn a_value_that_cannot_be_written_leaves_nothing_behind() {
    let failing = TestSealer {
        limit: 1,
        ..TestSealer::new(1)
    };
    let value = vec![3; 2 * LONG_CHUNK_BYTES + 1];
    let mut out = vec![1, 2, 3];
    let result = encode_long_with(
        Codec::Raw,
        &value,
        COLUMN,
        TABLE,
        Temperature::Hot,
        Some(&failing),
        &mut out,
    );
    assert_eq!(result, Err(Error::ShuttingDown));
    assert_eq!(out, [1, 2, 3]);
    let empty = encode_long(&[], COLUMN, TABLE, Temperature::Hot, None, &mut out);
    assert!(matches!(empty, Err(Error::InvalidArgument(_))), "{empty:?}");
    assert_eq!(out, [1, 2, 3]);
}

/// Until M03-S5 the codecs answer `NotSupported`; from then on the value comes back.
#[test]
fn hot_and_cold_values_round_trip_when_their_codec_is_there() {
    for_each_seed(1, |seed| {
        let mut rng = TestRng::new(seed);
        let words = [&b"the "[..], b"quick ", b"brown ", b"fox "];
        let mut value = Vec::new();
        while value.len() < LONG_CHUNK_BYTES + 100 {
            value.extend_from_slice(rng.pick(&words));
        }
        for temperature in [Temperature::Hot, Temperature::Cold] {
            let mut out = vec![9; 4];
            match encode_long(&value, COLUMN, TABLE, temperature, None, &mut out) {
                Ok(at) => {
                    assert!((at.stored_len as usize) < value.len(), "nothing was saved");
                    assert_eq!(decoded(&out[4..], None, &at).unwrap(), value);
                }
                Err(Error::NotSupported(_)) => assert_eq!(out, [9; 4]),
                Err(other) => panic!("{other}"),
            }
        }
    });
}
