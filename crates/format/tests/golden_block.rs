//! Golden blocks of format version 1 (contracts A4): one block for every encoding id and a few
//! with mixes, each next to its rows in text. New code must read these bytes and give these rows.
//!
//! `GOLDEN_WRITE=v1` adds the files that are missing, from the data below. Without it nothing is
//! encoded: a later writer may choose other bytes for the same rows.
//!
//! A line of a `.rows` file is one row: branch, seq, operation and the value of each column
//! behind the internal ones, tabs between them. Floats, binary and vectors are hex.

#[path = "support/seal.rs"]
mod seal;

use base::keyenc::{encode_key, shortest_separator};
use base::numeric::{self, NumericParts, NumericSign};
use base::{
    BATCH_ROWS, ColumnId, ColumnType, ColumnVector, Error, Result, Seq, TableId, Value, VarBytes,
};
use format::block::{BRANCH_COLUMN, INTERNAL_COLUMNS, OPERATION_COLUMN, SEQ_COLUMN};
use format::encoding::by_id;
use format::header::{BlockParts, ColumnPart, assemble};
use format::longvalue::{Codec, decode_long, encode_long_with};
use format::stats::column_stats;
use format::{BlockReader, EncodingId, LongRef, LongValues, RowOp, Sealer, Temperature};
use seal::TestSealer;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Once;
use testkit::{TestRng, golden};

const CRATE: &str = env!("CARGO_MANIFEST_DIR");
const VERSION: u16 = 1;
const TABLE: TableId = TableId(42);
const SCHEMA_VERSION: u32 = 3;

/// The files of version 1. A file of one encoding starts with its id.
const NAMES: [&str; 25] = [
    "01-plain",
    "02-constant",
    "03-bitpack",
    "04-frame",
    "05-delta",
    "06-runlen",
    "07-boolean",
    "08-dict",
    "09-fsst",
    "10-zstd",
    "11-zstd_dict",
    "12-alp",
    "13-alprd",
    "14-raw",
    "deletes",
    "desc-key",
    "long-values",
    "mixed-cold",
    "mixed-hot",
    "nulls",
    "one-row",
    "sealed",
    // Added by M03-S13, behind the others, whose rows depend on their place.
    "15-squeezed",
    "16-squeezed_dict",
    "17-squeezed_text",
];

const E_PLAIN: EncodingId = EncodingId::PLAIN;
const E_CONSTANT: EncodingId = EncodingId::CONSTANT;
const E_BITPACKED: EncodingId = EncodingId::BITPACKED;
const E_FRAME: EncodingId = EncodingId::FRAME;
const E_DELTA: EncodingId = EncodingId::DELTA;
const E_RUNS: EncodingId = EncodingId::RUN_LENGTH;
const E_BOOLEAN: EncodingId = EncodingId::BOOLEAN;
const E_DICT: EncodingId = EncodingId::DICTIONARY;
const E_FSST: EncodingId = EncodingId::FSST;
const E_ZSTD: EncodingId = EncodingId::ZSTD;
const E_ZSTD_DICT: EncodingId = EncodingId::ZSTD_DICT;
const E_ALP: EncodingId = EncodingId::ALP;
const E_ALPRD: EncodingId = EncodingId::ALP_RD;
const E_RAW: EncodingId = EncodingId::RAW;
const E_SQUEEZED: EncodingId = EncodingId::SQUEEZED;
const E_SQUEEZED_DICT: EncodingId = EncodingId::SQUEEZED_DICT;
const E_SQUEEZED_TEXT: EncodingId = EncodingId::SQUEEZED_TEXT;

const WORDS: [&str; 16] = [
    "amber", "birch", "cedar", "dune", "ember", "fjord", "grove", "harbor", "iris", "juniper",
    "kelp", "lagoon", "meadow", "nectar", "onyx", "pine",
];

// ---------------------------------------------------------------------------------------------
// What a golden block is made of.

/// One column behind the internal ones: its type, the encoding it is written with and a value
/// for every row.
struct Column {
    ty: ColumnType,
    encoding: EncodingId,
    /// Whether the column is in the key, and then whether it is descending. The key columns
    /// stand in the order of the key.
    key: Option<bool>,
    values: Vec<Value>,
    /// The rows stored as long values, each with the codec to try.
    long: Vec<(usize, Codec)>,
}

fn column(ty: ColumnType, encoding: EncodingId, values: Vec<Value>) -> Column {
    Column {
        ty,
        encoding,
        key: None,
        values,
        long: Vec::new(),
    }
}

struct Golden {
    name: &'static str,
    temperature: Temperature,
    sealed: bool,
    /// Branch, seq and operation of each row.
    meta: Vec<(u32, u64, RowOp)>,
    columns: Vec<Column>,
}

impl Golden {
    /// `rows` puts on the main branch with a key of rising ids, and `columns` behind the key.
    fn new(name: &'static str, rows: usize, columns: Vec<Column>) -> Golden {
        let ids = (0..rows).map(|row| Value::I64(1_000 + 3 * row as i64));
        let mut key = column(ColumnType::I64, E_DELTA, ids.collect());
        key.key = Some(false);
        Golden {
            name,
            temperature: Temperature::Hot,
            sealed: false,
            meta: (0..rows)
                .map(|row| (1, 500 + row as u64, RowOp::Put))
                .collect(),
            columns: std::iter::once(key).chain(columns).collect(),
        }
    }

    fn key_of(&self, row: usize) -> (Vec<Value>, Vec<bool>) {
        self.columns
            .iter()
            .filter_map(|column| Some((column.values[row].clone(), column.key?)))
            .unzip()
    }

    /// The lookup key of a row (`docs/format.md` 4.5).
    fn lookup_key(&self, row: usize) -> Vec<u8> {
        let (branch, seq, _) = self.meta[row];
        let (key, desc) = self.key_of(row);
        let mut out = branch.to_be_bytes().to_vec();
        encode_key(&key, &desc, &mut out).unwrap();
        out.extend_from_slice(&(!seq).to_be_bytes());
        out
    }

    /// The rows in the order of their lookup keys, as a block holds them.
    fn sorted(self) -> Golden {
        let keys: Vec<Vec<u8>> = (0..self.meta.len())
            .map(|row| self.lookup_key(row))
            .collect();
        let mut order: Vec<usize> = (0..self.meta.len()).collect();
        order.sort_by(|&a, &b| keys[a].cmp(&keys[b]));
        let mut place = vec![0; order.len()];
        for (to, &from) in order.iter().enumerate() {
            place[from] = to;
        }
        let columns = self.columns.into_iter().map(|column| {
            let mut long: Vec<(usize, Codec)> = column
                .long
                .iter()
                .map(|&(row, codec)| (place[row], codec))
                .collect();
            long.sort_by_key(|&(row, _)| row);
            Column {
                values: order
                    .iter()
                    .map(|&row| column.values[row].clone())
                    .collect(),
                long,
                ..column
            }
        });
        Golden {
            meta: order.iter().map(|&row| self.meta[row]).collect(),
            columns: columns.collect(),
            ..self
        }
    }
}

fn vector(ty: ColumnType, values: &[Value]) -> ColumnVector {
    let mut vector = ColumnVector::new(ty);
    for value in values {
        vector.push(value).unwrap();
    }
    vector
}

/// The encoding of an internal column: constant while it holds one value.
fn internal(id: ColumnId, ty: ColumnType, values: Vec<Value>, other: EncodingId) -> ColumnPart {
    let constant = values.windows(2).all(|pair| pair[0] == pair[1]);
    let encoding = if constant { E_CONSTANT } else { other };
    let values = vector(ty, &values);
    let mut data = Vec::new();
    by_id(encoding).unwrap().encode(&values, &mut data).unwrap();
    ColumnPart {
        id,
        ty,
        key_position: 0,
        descending: false,
        encoding,
        stats: column_stats(ty, &values).unwrap(),
        data,
        long_values: Vec::new(),
    }
}

/// The data block of rows in their order, its long value blocks behind it.
fn build(golden: &Golden) -> Vec<u8> {
    let sealer = TestSealer::default();
    let sealer = golden.sealed.then_some(&sealer as &dyn Sealer);
    let meta = &golden.meta;
    let branches = meta.iter().map(|&(b, ..)| Value::I32(b.cast_signed()));
    let seqs = meta.iter().map(|&(_, seq, _)| Value::I64(seq as i64));
    let operations = meta
        .iter()
        .map(|&(.., op)| Value::I16(i16::from(op == RowOp::Delete)));
    let mut parts = vec![
        internal(BRANCH_COLUMN, ColumnType::I32, branches.collect(), E_RUNS),
        internal(SEQ_COLUMN, ColumnType::I64, seqs.collect(), E_DELTA),
        internal(
            OPERATION_COLUMN,
            ColumnType::I16,
            operations.collect(),
            E_RUNS,
        ),
    ];
    let mut long_blocks = Vec::new();
    let mut keys = 0;
    for (number, column) in golden.columns.iter().enumerate() {
        let id = ColumnId(number as u32 + 1);
        let full = vector(column.ty, &column.values);
        let mut stored = column.values.clone();
        let mut long_values = Vec::new();
        for &(row, codec) in &column.long {
            let (bytes, empty) = match &column.values[row] {
                Value::Text(text) => (text.as_bytes(), Value::Text("".into())),
                Value::Json(text) => (text.as_bytes(), Value::Json("".into())),
                Value::Bytes(bytes) => (&**bytes, Value::Bytes([].into())),
                other => panic!("no long value: {other:?}"),
            };
            let at = encode_long_with(
                codec,
                bytes,
                id,
                TABLE,
                golden.temperature,
                sealer,
                &mut long_blocks,
            );
            long_values.push((row as u32, at.unwrap()));
            stored[row] = empty;
        }
        let mut data = Vec::new();
        by_id(column.encoding)
            .unwrap()
            .encode(&vector(column.ty, &stored), &mut data)
            .unwrap_or_else(|error| panic!("{} column {id:?}: {error}", golden.name));
        keys += u8::from(column.key.is_some());
        parts.push(ColumnPart {
            id,
            ty: column.ty,
            key_position: if column.key.is_some() { keys } else { 0 },
            descending: column.key == Some(true),
            encoding: column.encoding,
            stats: column_stats(column.ty, &full).unwrap(),
            data,
            long_values,
        });
    }

    let mut batch_keys = VarBytes::new();
    batch_keys.push(&[]).unwrap();
    for first in (BATCH_ROWS..meta.len()).step_by(BATCH_ROWS) {
        let (last, next) = (golden.lookup_key(first - 1), golden.lookup_key(first));
        batch_keys.push(&shortest_separator(&last, &next)).unwrap();
    }
    let parts = BlockParts {
        table: TABLE,
        schema_version: SCHEMA_VERSION,
        temperature: golden.temperature,
        key_columns: u16::from(keys),
        rows: meta.len() as u32,
        min_seq: Seq(meta.iter().map(|&(_, seq, _)| seq).min().unwrap()),
        max_seq: Seq(meta.iter().map(|&(_, seq, _)| seq).max().unwrap()),
        deletes: meta.iter().filter(|&&(.., op)| op == RowOp::Delete).count() as u32,
        batch_keys,
        columns: parts,
    };
    let mut bytes = assemble(&parts, sealer).unwrap();
    bytes.extend(long_blocks);
    bytes
}

// ---------------------------------------------------------------------------------------------
// The text of rows.

fn hex(out: &mut String, bytes: &[u8]) {
    out.push('x');
    for byte in bytes {
        write!(out, "{byte:02x}").unwrap();
    }
}

fn quoted(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => write!(out, "\\u{{{:x}}}", u32::from(c)).unwrap(),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn render(out: &mut String, value: &Value) {
    match value {
        Value::Null => out.push_str("NULL"),
        Value::Bool(v) => write!(out, "{v}").unwrap(),
        Value::I16(v) => write!(out, "{v}").unwrap(),
        Value::I32(v) | Value::Date(v) => write!(out, "{v}").unwrap(),
        Value::I64(v) | Value::Time(v) | Value::Timestamp(v) | Value::TimestampTz(v) => {
            write!(out, "{v}").unwrap();
        }
        Value::Decimal(v) => write!(out, "{v}").unwrap(),
        Value::F32(v) => write!(out, "0x{:08x}", v.to_bits()).unwrap(),
        Value::F64(v) => write!(out, "0x{:016x}", v.to_bits()).unwrap(),
        Value::Interval {
            months,
            days,
            micros,
        } => write!(out, "{months}/{days}/{micros}").unwrap(),
        Value::Uuid(bytes) => hex(out, bytes),
        Value::Numeric(bytes) | Value::Bytes(bytes) | Value::BitVector(bytes) => hex(out, bytes),
        Value::Text(text) | Value::Json(text) => quoted(out, text),
        Value::Vector(values) => {
            let values: Vec<String> = values
                .iter()
                .map(|v| format!("{:08x}", v.to_bits()))
                .collect();
            write!(out, "[{}]", values.join(" ")).unwrap();
        }
        Value::HalfVector(values) => {
            let values: Vec<String> = values.iter().map(|v| format!("{v:04x}")).collect();
            write!(out, "[{}]", values.join(" ")).unwrap();
        }
    }
}

fn line<'a>(
    out: &mut String,
    (branch, seq, op): (u32, u64, RowOp),
    values: impl Iterator<Item = &'a Value>,
) {
    let op = match op {
        RowOp::Put => "put",
        RowOp::Delete => "delete",
    };
    write!(out, "{branch}\t{seq}\t{op}").unwrap();
    for value in values {
        out.push('\t');
        render(out, value);
    }
    out.push('\n');
}

/// The `.rows` file of the data a block is made of.
fn source_rows(golden: &Golden) -> String {
    let mut out = String::new();
    for (row, &meta) in golden.meta.iter().enumerate() {
        line(
            &mut out,
            meta,
            golden.columns.iter().map(|c| &c.values[row]),
        );
    }
    out
}

fn text_of(value: &Value) -> String {
    let mut out = String::new();
    render(&mut out, value);
    out
}

// ---------------------------------------------------------------------------------------------
// Reading a golden block.

/// The long value blocks behind a data block.
struct Behind<'a> {
    bytes: &'a [u8],
}

fn stored_len(bytes: &[u8]) -> usize {
    u32::from_le_bytes(*bytes[16..].first_chunk().unwrap()) as usize
}

impl LongValues for Behind<'_> {
    fn read(&self, at: &LongRef, out: &mut Vec<u8>) -> Result<()> {
        let from = stored_len(self.bytes) + at.offset as usize;
        let blocks = &self.bytes[from..from + at.stored_len as usize];
        decode_long(blocks, Some(&TestSealer::default()), at, out)
    }
}

/// The `.rows` file of a block, from whole batches. On the way every value is read once more on
/// its own, and every row is looked up by its key.
fn decoded_rows(name: &str, bytes: &[u8]) -> String {
    let sealer = TestSealer::default();
    let source = Behind { bytes };
    let mut scratch = Vec::new();
    let reader = BlockReader::open(bytes, Some(&sealer), &mut scratch)
        .unwrap_or_else(|error| panic!("{name}: {error}"))
        .with_long_values(&source);
    let header = reader.header();
    let columns = &header.columns[INTERNAL_COLUMNS..];
    let mut key_columns: Vec<(u8, usize)> = columns
        .iter()
        .enumerate()
        .filter(|(_, c)| c.key_position > 0)
        .map(|(at, c)| (c.key_position, at))
        .collect();
    key_columns.sort_unstable();

    let mut out = String::new();
    let mut meta = Vec::new();
    let mut row = 0;
    for batch in 0..header.batches() {
        reader.read_meta(batch, &mut meta).unwrap();
        let vectors: Vec<ColumnVector> = columns
            .iter()
            .map(|column| {
                let mut vector = ColumnVector::new(column.ty);
                reader
                    .read_batch(column.id, batch, &mut vector)
                    .unwrap_or_else(|error| panic!("{name} {:?}: {error}", column.id));
                assert_eq!(vector.len(), meta.len(), "{name} {:?}", column.id);
                vector
            })
            .collect();
        for (at, meta) in meta.iter().enumerate() {
            let values: Vec<Value> = vectors.iter().map(|v| v.get(at).unwrap()).collect();
            line(
                &mut out,
                (meta.branch.0, meta.seq.0, meta.op),
                values.iter(),
            );
            for (column, value) in columns.iter().zip(&values) {
                let one = reader.read_value(column.id, row).unwrap();
                assert!(
                    text_of(&one) == text_of(value),
                    "{name} {:?} row {row}: read_value differs from read_batch",
                    column.id
                );
            }
            let key: Vec<Value> = key_columns
                .iter()
                .map(|&(_, at)| values[at].clone())
                .collect();
            let found = reader.find(meta.branch, &key, meta.seq).unwrap();
            assert_eq!(found, Some(row), "{name}: the row looked up by its key");
            row += 1;
        }
    }
    assert_eq!(row, header.rows, "{name}");
    out
}

// ---------------------------------------------------------------------------------------------
// The data.

fn word(rng: &mut TestRng) -> &'static str {
    rng.pick(&WORDS)
}

fn values(rows: usize, mut value: impl FnMut(usize) -> Value) -> Vec<Value> {
    (0..rows).map(&mut value).collect()
}

/// `values` with every `every`th one null.
fn some_null(every: usize, mut values: Vec<Value>) -> Vec<Value> {
    for value in values.iter_mut().skip(every / 2).step_by(every) {
        *value = Value::Null;
    }
    values
}

/// Runs of 1 to 64 rows of one value.
fn runs(
    rng: &mut TestRng,
    rows: usize,
    mut value: impl FnMut(&mut TestRng) -> Value,
) -> Vec<Value> {
    let mut values = Vec::with_capacity(rows);
    while values.len() < rows {
        let run = 1 + rng.below(64) as usize;
        let value = value(rng);
        values.resize(rows.min(values.len() + run), value);
    }
    values
}

/// Rows of one of `count` values, drawn once.
fn few(
    rng: &mut TestRng,
    rows: usize,
    count: usize,
    mut value: impl FnMut(&mut TestRng) -> Value,
) -> Vec<Value> {
    let few: Vec<Value> = (0..count).map(|_| value(rng)).collect();
    (0..rows).map(|_| rng.pick(&few).clone()).collect()
}

fn text(text: String) -> Value {
    Value::Text(text.into())
}

fn json(text: String) -> Value {
    Value::Json(text.into())
}

fn bytes(bytes: Vec<u8>) -> Value {
    Value::Bytes(bytes.into())
}

/// A number with up to four decimals, sometimes zero, an infinity or NaN.
fn number(rng: &mut TestRng) -> Value {
    let sign = match rng.below(20) {
        0 => NumericSign::NaN,
        1 => NumericSign::PlusInfinity,
        2 => NumericSign::MinusInfinity,
        3..=10 => NumericSign::Negative,
        _ => NumericSign::Positive,
    };
    let parts = NumericParts {
        sign,
        weight: 0,
        dscale: 4,
        digits: vec![rng.below(10_000) as u16, rng.below(10_000) as u16],
    };
    Value::Numeric(numeric::encode(&parts).unwrap().into())
}

fn uuid(rng: &mut TestRng) -> Value {
    let mut id = [0; 16];
    id.copy_from_slice(&rng.bytes(16));
    Value::Uuid(id)
}

fn interval(rng: &mut TestRng) -> Value {
    Value::Interval {
        months: rng.below(48) as i32 - 24,
        days: rng.below(60) as i32 - 30,
        micros: rng.below(86_400_000_000) as i64,
    }
}

fn floats(rng: &mut TestRng, dims: usize) -> Value {
    Value::Vector(
        (0..dims)
            .map(|_| (rng.below(2_001) as f32 - 1_000.0) / 1_000.0)
            .collect(),
    )
}

fn halves(rng: &mut TestRng, dims: usize) -> Value {
    Value::HalfVector((0..dims).map(|_| rng.next_u64() as u16).collect())
}

/// `bits` bits, the unused low ones of the last byte zero.
fn bit_vector(rng: &mut TestRng, bits: usize) -> Value {
    let mut bytes = rng.bytes(bits.div_ceil(8));
    if let (Some(last), used @ 1..) = (bytes.last_mut(), bits % 8) {
        *last &= 0xFF << (8 - used);
    }
    Value::BitVector(bytes.into())
}

const DECIMAL: ColumnType = ColumnType::Decimal {
    precision: 38,
    scale: 4,
};

fn plain(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 1_100;
    let names = values(ROWS, |row| text(format!("{}-{row}", word(rng))));
    let raw = values(ROWS, |_| {
        let len = rng.below(13) as usize;
        bytes(rng.bytes(len))
    });
    let documents = values(ROWS, |row| {
        json(format!("{{\"id\":{row},\"tag\":\"{}\"}}", word(rng)))
    });
    let numbers = values(ROWS, |_| number(rng));
    Golden::new(
        "01-plain",
        ROWS,
        vec![
            column(ColumnType::Text, E_PLAIN, some_null(11, names)),
            column(ColumnType::Bytes, E_PLAIN, raw),
            column(ColumnType::Json, E_PLAIN, documents),
            column(ColumnType::Numeric, E_PLAIN, numbers),
        ],
    )
}

fn constant(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 1_100;
    let number = number(rng);
    let one = [
        (ColumnType::Bool, Value::Bool(true)),
        (ColumnType::I16, Value::I16(-7)),
        (ColumnType::I32, Value::I32(123_456)),
        (ColumnType::I64, Value::I64(9_000_000_000_000_000)),
        (ColumnType::F32, Value::F32(f32::from_bits(0x7FC0_1234))),
        (ColumnType::F64, Value::F64(-0.0)),
        (DECIMAL, Value::Decimal(-12_345)),
        (ColumnType::Numeric, number),
        (ColumnType::Date, Value::Date(-730)),
        (ColumnType::Time, Value::Time(3_600_000_000)),
        (ColumnType::Timestamp, Value::Timestamp(0)),
        (ColumnType::TimestampTz, Value::TimestampTz(i64::MAX)),
        (ColumnType::Interval, interval(rng)),
        (ColumnType::Uuid, uuid(rng)),
        (ColumnType::Text, text("the same in every row".into())),
        (ColumnType::Bytes, bytes(vec![0, 255])),
        (ColumnType::Json, json("{}".into())),
        (ColumnType::Vector { dims: 3 }, floats(rng, 3)),
        (ColumnType::HalfVector { dims: 3 }, halves(rng, 3)),
        (ColumnType::BitVector { bits: 20 }, bit_vector(rng, 20)),
        (ColumnType::I64, Value::Null),
    ];
    let mut columns: Vec<Column> = one
        .into_iter()
        .map(|(ty, value)| column(ty, E_CONSTANT, vec![value; ROWS]))
        .collect();
    let with_nulls = some_null(5, vec![text("or null".into()); ROWS]);
    columns.push(column(ColumnType::Text, E_CONSTANT, with_nulls));
    Golden::new("02-constant", ROWS, columns)
}

fn bitpack(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 2_100;
    let small = values(ROWS, |_| Value::I16(rng.below(1_000) as i16));
    let patched = values(ROWS, |row| match row % 97 {
        0 => Value::I32(1_000_000_000),
        _ => Value::I32(rng.below(5_000) as i32),
    });
    let wide = values(ROWS, |_| Value::I64(rng.below(1 << 40) as i64));
    let dates = values(ROWS, |_| Value::Date(rng.below(20_000) as i32));
    let nulls = values(ROWS, |_| Value::I32(rng.below(8) as i32));
    Golden::new(
        "03-bitpack",
        ROWS,
        vec![
            column(ColumnType::I16, E_BITPACKED, small),
            column(ColumnType::I32, E_BITPACKED, patched),
            column(ColumnType::I64, E_BITPACKED, wide),
            column(ColumnType::Date, E_BITPACKED, dates),
            column(ColumnType::I32, E_BITPACKED, some_null(3, nulls)),
        ],
    )
}

fn frame(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 1_100;
    let small = values(ROWS, |_| Value::I16(rng.below(1_000) as i16 - 500));
    let high = values(ROWS, |_| {
        Value::I32(1_700_000_000 + rng.below(1_000) as i32)
    });
    let low = values(ROWS, |_| {
        Value::I64(-9_000_000_000_000_000_000 + rng.below(100) as i64)
    });
    let dates = values(ROWS, |_| Value::Date(8_000 + rng.below(365) as i32));
    let times = values(ROWS, |_| Value::Time(rng.below(86_400_000_000) as i64));
    let stamps = values(ROWS, |_| {
        Value::Timestamp(800_000_000_000_000 + rng.below(1 << 20) as i64)
    });
    let decimals = values(ROWS, |_| {
        Value::Decimal(10i128.pow(30) + i128::from(rng.below(1_000_000)))
    });
    let ends = values(ROWS, |row| match row % 500 {
        0 => Value::I64(i64::MIN),
        1 => Value::I64(i64::MAX),
        _ => Value::I64(rng.below(10) as i64),
    });
    Golden::new(
        "04-frame",
        ROWS,
        vec![
            column(ColumnType::I16, E_FRAME, small),
            column(ColumnType::I32, E_FRAME, high),
            column(ColumnType::I64, E_FRAME, low),
            column(ColumnType::Date, E_FRAME, dates),
            column(ColumnType::Time, E_FRAME, times),
            column(ColumnType::Timestamp, E_FRAME, stamps),
            column(DECIMAL, E_FRAME, some_null(7, decimals)),
            column(ColumnType::I64, E_FRAME, ends),
        ],
    )
}

fn delta(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 2_100;
    let mut at = -5_000;
    let counts = values(ROWS, |_| {
        at += 1 + rng.below(5) as i32;
        Value::I32(at)
    });
    let mut stamp = 800_000_000_000_000;
    let stamps = values(ROWS, |_| {
        stamp += rng.below(3_000_000) as i64;
        Value::TimestampTz(stamp)
    });
    let dates = values(ROWS, |row| Value::Date(9_000 + row as i32 / 40));
    let saw = values(ROWS, |row| Value::I16((row % 500) as i16 - 250));
    let falling = values(ROWS, |row| {
        Value::I64(i64::MAX - 1_000 * row as i64 - rng.below(1_000) as i64)
    });
    Golden::new(
        "05-delta",
        ROWS,
        vec![
            column(ColumnType::I32, E_DELTA, counts),
            column(ColumnType::TimestampTz, E_DELTA, stamps),
            column(ColumnType::Date, E_DELTA, dates),
            column(ColumnType::I16, E_DELTA, saw),
            column(ColumnType::I64, E_DELTA, some_null(9, falling)),
        ],
    )
}

fn run_length(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 1_100;
    let columns = vec![
        column(
            ColumnType::I16,
            E_RUNS,
            runs(rng, ROWS, |r| Value::I16(r.below(100) as i16 - 50)),
        ),
        column(
            ColumnType::I32,
            E_RUNS,
            runs(rng, ROWS, |r| Value::I32(r.next_u64() as i32)),
        ),
        column(
            ColumnType::I64,
            E_RUNS,
            some_null(13, runs(rng, ROWS, |r| Value::I64(r.next_u64() as i64))),
        ),
        column(
            ColumnType::F32,
            E_RUNS,
            runs(rng, ROWS, |r| {
                Value::F32(f32::from_bits(r.next_u64() as u32))
            }),
        ),
        column(
            ColumnType::F64,
            E_RUNS,
            runs(rng, ROWS, |r| {
                Value::F64(*r.pick(&[0.0, -0.0, 1.5, f64::INFINITY, f64::NAN]))
            }),
        ),
        column(
            DECIMAL,
            E_RUNS,
            runs(rng, ROWS, |r| {
                Value::Decimal(i128::from(r.next_u64()) << 32)
            }),
        ),
        column(ColumnType::Uuid, E_RUNS, runs(rng, ROWS, uuid)),
        column(ColumnType::Interval, E_RUNS, runs(rng, ROWS, interval)),
        column(
            ColumnType::HalfVector { dims: 4 },
            E_RUNS,
            runs(rng, ROWS, |r| halves(r, 4)),
        ),
        column(
            ColumnType::BitVector { bits: 20 },
            E_RUNS,
            runs(rng, ROWS, |r| bit_vector(r, 20)),
        ),
    ];
    Golden::new("06-runlen", ROWS, columns)
}

fn boolean(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 1_100;
    let random = values(ROWS, |_| Value::Bool(rng.chance(0.5)));
    let nullable = values(ROWS, |_| Value::Bool(rng.chance(0.9)));
    let in_runs = runs(rng, ROWS, |r| Value::Bool(r.chance(0.5)));
    let thirds = values(ROWS, |row| Value::Bool(row % 3 == 0));
    Golden::new(
        "07-boolean",
        ROWS,
        vec![
            column(ColumnType::Bool, E_BOOLEAN, random),
            column(ColumnType::Bool, E_BOOLEAN, some_null(4, nullable)),
            column(ColumnType::Bool, E_BOOLEAN, in_runs),
            column(ColumnType::Bool, E_BOOLEAN, thirds),
        ],
    )
}

fn dictionary(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 2_100;
    let columns = vec![
        column(
            ColumnType::I32,
            E_DICT,
            few(rng, ROWS, 10, |r| Value::I32(r.next_u64() as i32)),
        ),
        column(
            ColumnType::I64,
            E_DICT,
            few(rng, ROWS, 5, |r| Value::I64(r.next_u64() as i64)),
        ),
        column(
            ColumnType::F64,
            E_DICT,
            few(rng, ROWS, 6, |r| Value::F64(f64::from_bits(r.next_u64()))),
        ),
        column(
            DECIMAL,
            E_DICT,
            few(rng, ROWS, 4, |r| {
                Value::Decimal(i128::from(r.next_u64()) * 7)
            }),
        ),
        column(ColumnType::Uuid, E_DICT, few(rng, ROWS, 8, uuid)),
        column(ColumnType::Interval, E_DICT, few(rng, ROWS, 3, interval)),
        column(
            ColumnType::Text,
            E_DICT,
            some_null(8, few(rng, ROWS, 16, |r| text(word(r).to_owned()))),
        ),
        column(
            ColumnType::Bytes,
            E_DICT,
            few(rng, ROWS, 5, |r| bytes(r.bytes(6))),
        ),
        column(
            ColumnType::Json,
            E_DICT,
            few(rng, ROWS, 6, |r| {
                json(format!("{{\"state\":\"{}\"}}", word(r)))
            }),
        ),
        column(ColumnType::Numeric, E_DICT, few(rng, ROWS, 4, number)),
        column(
            ColumnType::BitVector { bits: 12 },
            E_DICT,
            few(rng, ROWS, 3, |r| bit_vector(r, 12)),
        ),
    ];
    Golden::new("08-dict", ROWS, columns)
}

/// An address, a record and a key with a common front: text that symbols shorten.
fn strings(rng: &mut TestRng, rows: usize) -> [Vec<Value>; 3] {
    let addresses = values(rows, |row| {
        text(format!(
            "https://example.com/{}/items/{row}?ref={}",
            word(rng),
            word(rng)
        ))
    });
    let records = values(rows, |row| {
        json(format!(
            "{{\"order\":{row},\"item\":\"{}\",\"count\":{},\"paid\":{}}}",
            word(rng),
            rng.below(90),
            rng.chance(0.5)
        ))
    });
    let keys = values(rows, |_| {
        let mut key = b"object/region-1/".to_vec();
        key.extend(word(rng).bytes());
        key.extend(rng.bytes(3));
        bytes(key)
    });
    [addresses, records, keys]
}

fn of_strings(name: &'static str, rows: usize, encoding: EncodingId, rng: &mut TestRng) -> Golden {
    let [addresses, records, keys] = strings(rng, rows);
    Golden::new(
        name,
        rows,
        vec![
            column(ColumnType::Text, encoding, some_null(17, addresses)),
            column(ColumnType::Json, encoding, records),
            column(ColumnType::Bytes, encoding, keys),
        ],
    )
}

fn fsst(rng: &mut TestRng) -> Golden {
    of_strings("09-fsst", 1_100, E_FSST, rng)
}

fn zstd(rng: &mut TestRng) -> Golden {
    let mut golden = of_strings("10-zstd", 1_100, E_ZSTD, rng);
    golden.temperature = Temperature::Cold;
    golden
}

fn zstd_dict(rng: &mut TestRng) -> Golden {
    let mut golden = of_strings("11-zstd_dict", 2_100, E_ZSTD_DICT, rng);
    golden.temperature = Temperature::Cold;
    golden
}

fn alp(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 2_100;
    let readings = values(ROWS, |_| {
        Value::F32((rng.below(10_000) as f32 - 5_000.0) / 100.0)
    });
    let prices = values(ROWS, |_| Value::F64(rng.below(1_000_000) as f64 / 100.0));
    let odd = values(ROWS, |row| {
        Value::F64(match row % 101 {
            0 => f64::NAN,
            1 => f64::INFINITY,
            2 => f64::NEG_INFINITY,
            3 => -0.0,
            4 => f64::from_bits(rng.next_u64()),
            _ => rng.below(2_000) as f64 / 10.0,
        })
    });
    Golden::new(
        "12-alp",
        ROWS,
        vec![
            column(ColumnType::F32, E_ALP, readings),
            column(ColumnType::F64, E_ALP, prices),
            column(ColumnType::F64, E_ALP, some_null(19, odd)),
        ],
    )
}

fn alprd(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 1_100;
    let short = values(ROWS, |_| {
        Value::F32(f32::from_bits(0x3F00_0000 | (rng.next_u64() as u32 >> 9)))
    });
    // Doubles from 1 up to 2, and now and then one with other top bits, which becomes an
    // exception.
    let long = values(ROWS, |row| {
        let bits = match row % 73 {
            0 => rng.next_u64(),
            _ => 0x3FF0_0000_0000_0000 | (rng.next_u64() >> 12),
        };
        Value::F64(f64::from_bits(bits))
    });
    Golden::new(
        "13-alprd",
        ROWS,
        vec![
            column(ColumnType::F32, E_ALPRD, short),
            column(ColumnType::F64, E_ALPRD, some_null(23, long)),
        ],
    )
}

fn raw(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 1_030;
    let mut columns = Vec::new();
    let mut add = |ty, value: &mut dyn FnMut(&mut TestRng) -> Value, rng: &mut TestRng| {
        columns.push(column(ty, E_RAW, values(ROWS, |_| value(rng))));
    };
    add(
        ColumnType::I16,
        &mut |r| Value::I16(r.next_u64() as i16),
        rng,
    );
    add(
        ColumnType::I32,
        &mut |r| Value::I32(r.next_u64() as i32),
        rng,
    );
    add(
        ColumnType::I64,
        &mut |r| Value::I64(r.next_u64() as i64),
        rng,
    );
    add(
        ColumnType::F32,
        &mut |r| Value::F32(f32::from_bits(r.next_u64() as u32)),
        rng,
    );
    add(
        ColumnType::F64,
        &mut |r| Value::F64(f64::from_bits(r.next_u64())),
        rng,
    );
    add(
        DECIMAL,
        &mut |r| Value::Decimal(i128::from(r.next_u64() as i64) * 1_000_000_000_000),
        rng,
    );
    add(
        ColumnType::Date,
        &mut |r| Value::Date(r.next_u64() as i32),
        rng,
    );
    add(
        ColumnType::Time,
        &mut |r| Value::Time(r.below(86_400_000_000) as i64),
        rng,
    );
    add(
        ColumnType::Timestamp,
        &mut |r| Value::Timestamp(r.next_u64() as i64),
        rng,
    );
    add(
        ColumnType::TimestampTz,
        &mut |r| Value::TimestampTz(r.next_u64() as i64),
        rng,
    );
    add(ColumnType::Interval, &mut interval, rng);
    add(ColumnType::Uuid, &mut uuid, rng);
    add(ColumnType::Vector { dims: 4 }, &mut |r| floats(r, 4), rng);
    add(
        ColumnType::HalfVector { dims: 4 },
        &mut |r| halves(r, 4),
        rng,
    );
    add(
        ColumnType::BitVector { bits: 100 },
        &mut |r| bit_vector(r, 100),
        rng,
    );
    Golden::new("14-raw", ROWS, columns)
}

/// Every form of squeezed numbers: differences from the smallest value and from the value before,
/// decimals with and without exceptions, bits of floats, decimals of 16 bytes and whole values.
fn squeezed(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 1_300;
    let small = values(ROWS, |_| Value::I16(rng.below(300) as i16 - 150));
    let wide = values(ROWS, |_| Value::I32(rng.next_u64() as i32));
    let mut stamp = 800_000_000_000_000;
    let stamps = values(ROWS, |_| {
        stamp += 1_000_000 + rng.below(5_000) as i64;
        Value::Timestamp(stamp)
    });
    let ends = values(ROWS, |row| {
        Value::I64(match row % 400 {
            0 => i64::MIN,
            1 => i64::MAX,
            _ => rng.below(10) as i64,
        })
    });
    let totals = values(ROWS, |_| {
        Value::Decimal(-(1 << 70) + i128::from(rng.below(1 << 20)))
    });
    let prices = values(ROWS, |_| Value::F64(rng.below(100_000) as f64 / 100.0));
    let odd = values(ROWS, |row| {
        Value::F64(match row % 101 {
            0 => f64::NAN,
            1 => -0.0,
            2 => f64::from_bits(rng.next_u64()),
            _ => rng.below(2_000) as f64 / 10.0,
        })
    });
    let bits = values(ROWS, |_| {
        Value::F64(f64::from_bits(0x3FF0_0000_0000_0000 | rng.next_u64() >> 12))
    });
    let volts = values(ROWS, |_| {
        Value::F32((rng.below(400) as f32 + 3_000.0) / 1_000.0)
    });
    let ids = few(rng, ROWS, 40, uuid);
    let columns = vec![
        column(ColumnType::I16, E_SQUEEZED, small),
        column(ColumnType::I32, E_SQUEEZED, wide),
        column(ColumnType::Timestamp, E_SQUEEZED, stamps),
        column(ColumnType::I64, E_SQUEEZED, some_null(9, ends)),
        column(DECIMAL, E_SQUEEZED, totals),
        column(ColumnType::F64, E_SQUEEZED, prices),
        column(ColumnType::F64, E_SQUEEZED, some_null(19, odd)),
        column(ColumnType::F64, E_SQUEEZED, bits),
        column(ColumnType::F32, E_SQUEEZED, volts),
        column(ColumnType::Uuid, E_SQUEEZED, ids),
        column(ColumnType::I32, E_SQUEEZED, values(ROWS, |_| Value::I32(7))),
    ];
    let mut golden = Golden::new("15-squeezed", ROWS, columns);
    golden.temperature = Temperature::Cold;
    golden
}

/// Entries that are raw, squeezed numbers, plain or FSST, and squeezed text.
fn squeezed_dictionary(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 2_100;
    let days = few(rng, ROWS, 700, |r| {
        Value::TimestampTz(700_000_000_000_000 + 86_400_000_000 * r.below(2_000) as i64)
    });
    let columns = vec![
        column(ColumnType::TimestampTz, E_SQUEEZED_DICT, days),
        column(
            ColumnType::I32,
            E_SQUEEZED_DICT,
            few(rng, ROWS, 3, |r| Value::I32(r.next_u64() as i32)),
        ),
        column(
            ColumnType::F64,
            E_SQUEEZED_DICT,
            few(rng, ROWS, 6, |r| Value::F64(f64::from_bits(r.next_u64()))),
        ),
        column(
            DECIMAL,
            E_SQUEEZED_DICT,
            few(rng, ROWS, 90, |r| {
                Value::Decimal(i128::from(r.below(1 << 30)))
            }),
        ),
        column(ColumnType::Uuid, E_SQUEEZED_DICT, few(rng, ROWS, 8, uuid)),
        column(
            ColumnType::Text,
            E_SQUEEZED_DICT,
            some_null(8, few(rng, ROWS, 16, |r| text(word(r).to_owned()))),
        ),
        column(
            ColumnType::Bytes,
            E_SQUEEZED_DICT,
            few(rng, ROWS, 5, |r| bytes(r.bytes(6))),
        ),
    ];
    let mut golden = Golden::new("16-squeezed_dict", ROWS, columns);
    golden.temperature = Temperature::Cold;
    golden
}

fn squeezed_text(rng: &mut TestRng) -> Golden {
    let mut golden = of_strings("17-squeezed_text", 1_100, E_SQUEEZED_TEXT, rng);
    golden.temperature = Temperature::Cold;
    golden
}

fn mixed_hot(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 1_300;
    let names = values(ROWS, |row| {
        text(format!("{} {} #{row}", word(rng), word(rng)))
    });
    let states = few(rng, ROWS, 5, |r| text(word(r).to_owned()));
    let prices = values(ROWS, |_| Value::F64(rng.below(100_000) as f64 / 100.0));
    let mut stamp = 800_000_000_000_000;
    let stamps = values(ROWS, |_| {
        stamp += rng.below(1_000_000) as i64;
        Value::Timestamp(stamp)
    });
    let paid = values(ROWS, |_| Value::Bool(rng.chance(0.7)));
    let totals = values(ROWS, |_| Value::Decimal(i128::from(rng.below(10_000_000))));
    let ids = values(ROWS, |_| uuid(rng));
    let counts = values(ROWS, |_| Value::I32(1 + rng.below(20) as i32));
    Golden::new(
        "mixed-hot",
        ROWS,
        vec![
            column(ColumnType::Text, E_FSST, names),
            column(ColumnType::Text, E_DICT, some_null(6, states)),
            column(ColumnType::F64, E_ALP, prices),
            column(ColumnType::Timestamp, E_DELTA, stamps),
            column(ColumnType::Bool, E_BOOLEAN, paid),
            column(DECIMAL, E_FRAME, totals),
            column(ColumnType::Uuid, E_RAW, ids),
            column(ColumnType::I32, E_FRAME, some_null(10, counts)),
        ],
    )
}

fn mixed_cold(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 1_300;
    let [_, records, _] = strings(rng, ROWS);
    let notes = values(ROWS, |row| {
        text(format!("note {row}: {} by the {}", word(rng), word(rng)))
    });
    let documents = records.clone();
    let states = few(rng, ROWS, 4, |r| text(word(r).to_owned()));
    let places = values(ROWS, |_| {
        Value::F32(f32::from_bits(0x4200_0000 | (rng.next_u64() as u32 >> 12)))
    });
    let counts = values(ROWS, |_| Value::I32(rng.below(1_000) as i32));
    let days = runs(rng, ROWS, |r| Value::Date(9_000 + r.below(30) as i32));
    let embeddings = values(ROWS, |_| floats(rng, 4));
    let flags = vec![Value::Bool(false); ROWS];
    let mut golden = Golden::new(
        "mixed-cold",
        ROWS,
        vec![
            column(ColumnType::Text, E_ZSTD_DICT, some_null(7, notes)),
            column(ColumnType::Json, E_ZSTD, documents),
            column(ColumnType::Text, E_DICT, states),
            column(ColumnType::F32, E_ALPRD, places),
            column(ColumnType::I32, E_BITPACKED, counts),
            column(ColumnType::Date, E_RUNS, days),
            column(ColumnType::Vector { dims: 4 }, E_RAW, embeddings),
            column(ColumnType::Bool, E_CONSTANT, flags),
        ],
    );
    golden.temperature = Temperature::Cold;
    golden
}

/// Two branches and several versions of each key, deletes among them.
fn deletes(rng: &mut TestRng) -> Golden {
    let mut meta = Vec::new();
    let mut keys = Vec::new();
    let mut names = Vec::new();
    let mut counts = Vec::new();
    let mut ratios = Vec::new();
    let mut seq = 100;
    for (branch, ids) in [(1u32, 0..400i64), (5, 100..260)] {
        for id in ids {
            for _ in 0..1 + rng.below(4) {
                seq += 1 + rng.below(3);
                let delete = rng.chance(0.25);
                let op = if delete { RowOp::Delete } else { RowOp::Put };
                meta.push((branch, seq, op));
                keys.push(Value::I64(id));
                let put = |value: Value| if delete { Value::Null } else { value };
                names.push(put(text(format!("{} {id}", word(rng)))));
                counts.push(put(Value::I32(rng.below(100) as i32)));
                ratios.push(put(Value::F64(rng.below(1_000) as f64 / 7.0)));
            }
        }
    }
    let rows = meta.len();
    let mut golden = Golden::new(
        "deletes",
        rows,
        vec![
            column(ColumnType::Text, E_PLAIN, names),
            column(ColumnType::I32, E_FRAME, counts),
            column(ColumnType::F64, E_RAW, ratios),
        ],
    );
    golden.columns[0].values = keys;
    golden.meta = meta;
    golden
}

/// Long values of each codec, one of them of two chunks.
fn long_values(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 120;
    let mut pages = values(ROWS, |row| text(format!("page {row}")));
    let mut documents = values(ROWS, |row| json(format!("[{row}]")));
    let mut blobs = values(ROWS, |row| bytes(vec![row as u8; 3]));

    let mut sentences = |len: usize| {
        let mut out = String::new();
        while out.len() < len {
            write!(out, "the {} is by the {}. ", word(rng), word(rng)).unwrap();
        }
        out
    };
    // Symbols shorten these: codec 2.
    let mut long_pages = Vec::new();
    for row in [3, 64, 90] {
        pages[row] = text(sentences(9_000 + row * 10));
        long_pages.push((row, Codec::Fsst));
    }
    // zstd shortens these: codec 1. The last is over a chunk of 1 MiB.
    let mut long_documents = Vec::new();
    for row in [0, 77] {
        documents[row] = json(format!("\"{}\"", sentences(12_000)));
        long_documents.push((row, Codec::Zstd));
    }
    let repeated = "a line that comes again and again. ".repeat(30_100);
    assert!(repeated.len() > 1 << 20);
    pages[110] = text(repeated);
    long_pages.push((110, Codec::Zstd));
    // Random bytes do not shrink, so they are stored raw: codec 0.
    let mut long_blobs = Vec::new();
    for row in [1, 119] {
        blobs[row] = bytes(rng.bytes(9_000));
        long_blobs.push((row, Codec::Zstd));
    }

    let mut pages = column(ColumnType::Text, E_PLAIN, some_null(29, pages));
    pages.long = long_pages;
    let mut documents = column(ColumnType::Json, E_FSST, documents);
    documents.long = long_documents;
    let mut blobs = column(ColumnType::Bytes, E_PLAIN, blobs);
    blobs.long = long_blobs;
    Golden::new("long-values", ROWS, vec![pages, documents, blobs])
}

fn one_row(rng: &mut TestRng) -> Golden {
    let one = [
        (ColumnType::Bool, E_BOOLEAN, Value::Bool(false)),
        (ColumnType::I16, E_RAW, Value::I16(i16::MIN)),
        (ColumnType::I32, E_FRAME, Value::I32(i32::MAX)),
        (ColumnType::I64, E_DELTA, Value::I64(i64::MIN)),
        (ColumnType::F32, E_ALP, Value::F32(2.5)),
        (ColumnType::F64, E_ALPRD, Value::F64(f64::MIN_POSITIVE)),
        (DECIMAL, E_FRAME, Value::Decimal(1 - 10i128.pow(38))),
        (ColumnType::Numeric, E_PLAIN, number(rng)),
        (ColumnType::Date, E_BITPACKED, Value::Date(9_000)),
        (ColumnType::Time, E_RUNS, Value::Time(86_400_000_000)),
        (ColumnType::Timestamp, E_DICT, Value::Timestamp(-1)),
        (ColumnType::TimestampTz, E_RAW, Value::TimestampTz(1)),
        (ColumnType::Interval, E_RAW, interval(rng)),
        (ColumnType::Uuid, E_DICT, uuid(rng)),
        (
            ColumnType::Text,
            E_FSST,
            text("tab\t, quote \" and \u{1d11e}".into()),
        ),
        (ColumnType::Bytes, E_PLAIN, bytes(Vec::new())),
        (ColumnType::Json, E_PLAIN, json("null".into())),
        (ColumnType::Vector { dims: 8 }, E_RAW, floats(rng, 8)),
        (ColumnType::HalfVector { dims: 8 }, E_RAW, halves(rng, 8)),
        (ColumnType::BitVector { bits: 9 }, E_RAW, bit_vector(rng, 9)),
    ];
    let columns = one
        .into_iter()
        .map(|(ty, encoding, value)| column(ty, encoding, vec![value]))
        .collect();
    Golden::new("one-row", 1, columns)
}

/// Every type with a third of its rows null, then columns of nulls alone and of none.
fn nulls(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 600;
    let mut third = |ty, encoding, value: &mut dyn FnMut(&mut TestRng) -> Value| {
        let values = values(ROWS, |_| value(rng));
        column(ty, encoding, some_null(3, values))
    };
    let mut columns = vec![
        third(ColumnType::Bool, E_BOOLEAN, &mut |r| {
            Value::Bool(r.chance(0.5))
        }),
        third(ColumnType::I16, E_FRAME, &mut |r| {
            Value::I16(r.below(9) as i16)
        }),
        third(ColumnType::I32, E_DELTA, &mut |r| {
            Value::I32(r.below(9) as i32)
        }),
        third(ColumnType::I64, E_DICT, &mut |r| {
            Value::I64(r.below(9) as i64)
        }),
        third(ColumnType::F32, E_RAW, &mut |r| {
            Value::F32(r.below(9) as f32)
        }),
        third(ColumnType::F64, E_ALP, &mut |r| {
            Value::F64(r.below(9) as f64 / 4.0)
        }),
        third(DECIMAL, E_RAW, &mut |r| {
            Value::Decimal(i128::from(r.below(9)))
        }),
        third(ColumnType::Numeric, E_PLAIN, &mut number),
        third(ColumnType::Date, E_RUNS, &mut |r| {
            Value::Date(r.below(2) as i32)
        }),
        third(ColumnType::Time, E_RAW, &mut |r| {
            Value::Time(r.below(9) as i64)
        }),
        third(ColumnType::Timestamp, E_BITPACKED, &mut |r| {
            Value::Timestamp(r.below(9) as i64)
        }),
        third(ColumnType::TimestampTz, E_FRAME, &mut |r| {
            Value::TimestampTz(r.below(9) as i64)
        }),
        third(ColumnType::Interval, E_RAW, &mut interval),
        third(ColumnType::Uuid, E_RAW, &mut uuid),
        third(ColumnType::Text, E_FSST, &mut |r| text(word(r).to_owned())),
        third(ColumnType::Bytes, E_PLAIN, &mut |r| bytes(r.bytes(2))),
        third(ColumnType::Json, E_DICT, &mut |r| {
            json(format!("\"{}\"", word(r)))
        }),
        third(ColumnType::Vector { dims: 2 }, E_RAW, &mut |r| floats(r, 2)),
        third(ColumnType::HalfVector { dims: 2 }, E_RAW, &mut |r| {
            halves(r, 2)
        }),
        third(ColumnType::BitVector { bits: 3 }, E_RAW, &mut |r| {
            bit_vector(r, 3)
        }),
    ];
    for (ty, encoding) in [
        (ColumnType::Bool, E_CONSTANT),
        (ColumnType::I64, E_DELTA),
        (ColumnType::Text, E_PLAIN),
    ] {
        columns.push(column(ty, encoding, vec![Value::Null; ROWS]));
    }
    let present = values(ROWS, |row| Value::I32(row as i32 % 7));
    columns.push(column(ColumnType::I32, E_FRAME, present));
    Golden::new("nulls", ROWS, columns)
}

/// A key of an ascending number and a descending text.
fn descending_key(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 1_100;
    let groups = values(ROWS, |row| Value::I32(row as i32 / 40));
    let names = values(ROWS, |row| text(format!("{}-{:02}", word(rng), row % 40)));
    let sizes = values(ROWS, |_| Value::I64(rng.below(1_000_000) as i64));
    let states = few(rng, ROWS, 3, |r| text(word(r).to_owned()));
    let mut golden = Golden::new(
        "desc-key",
        ROWS,
        vec![
            column(ColumnType::I64, E_FRAME, sizes),
            column(ColumnType::Text, E_DICT, states),
        ],
    );
    let mut group = column(ColumnType::I32, E_RUNS, groups);
    group.key = Some(false);
    let mut name = column(ColumnType::Text, E_PLAIN, names);
    name.key = Some(true);
    golden.columns.splice(0..1, [group, name]);
    golden
}

fn sealed(rng: &mut TestRng) -> Golden {
    const ROWS: usize = 600;
    let [mut addresses, ..] = strings(rng, ROWS);
    addresses[200] = text("sealed away. ".repeat(900));
    let counts = values(ROWS, |_| Value::I32(rng.below(50) as i32));
    let prices = values(ROWS, |_| Value::F64(rng.below(10_000) as f64 / 100.0));
    let mut addresses = column(ColumnType::Text, E_FSST, addresses);
    addresses.long = vec![(200, Codec::Zstd)];
    let mut golden = Golden::new(
        "sealed",
        ROWS,
        vec![
            addresses,
            column(ColumnType::I32, E_FRAME, some_null(5, counts)),
            column(ColumnType::F64, E_ALP, prices),
        ],
    );
    golden.sealed = true;
    golden
}

/// Every golden block, its rows in the order a block holds them. The same on every call.
fn goldens() -> Vec<Golden> {
    let makers: [fn(&mut TestRng) -> Golden; 25] = [
        plain,
        constant,
        bitpack,
        frame,
        delta,
        run_length,
        boolean,
        dictionary,
        fsst,
        zstd,
        zstd_dict,
        alp,
        alprd,
        raw,
        deletes,
        descending_key,
        long_values,
        mixed_cold,
        mixed_hot,
        nulls,
        one_row,
        sealed,
        squeezed,
        squeezed_dictionary,
        squeezed_text,
    ];
    let goldens: Vec<Golden> = (1u64..)
        .zip(makers)
        .map(|(seed, make)| make(&mut TestRng::new(seed)).sorted())
        .collect();
    let names: Vec<&str> = goldens.iter().map(|g| g.name).collect();
    assert_eq!(names, NAMES);
    goldens
}

// ---------------------------------------------------------------------------------------------
// The tests.

#[allow(clippy::disallowed_methods)]
fn exists(file: &str) -> bool {
    Path::new(CRATE).join("golden/v1").join(file).exists()
}

/// With `GOLDEN_WRITE`, builds the blocks and adds the files that are missing, once. A file that
/// is there is not built again.
fn written() {
    static WRITTEN: Once = Once::new();
    WRITTEN.call_once(|| {
        if std::env::var_os("GOLDEN_WRITE").is_none() {
            return;
        }
        for golden in goldens() {
            let blk = format!("{}.blk", golden.name);
            if !exists(&blk) {
                golden::check(CRATE, VERSION, &blk, &build(&golden));
            }
            let rows = format!("{}.rows", golden.name);
            if !exists(&rows) {
                golden::check(CRATE, VERSION, &rows, source_rows(&golden).as_bytes());
            }
        }
    });
}

fn block(name: &str) -> Vec<u8> {
    golden::read(CRATE, VERSION, &format!("{name}.blk"))
}

fn open(bytes: &[u8]) -> Result<()> {
    let mut scratch = Vec::new();
    BlockReader::open(bytes, Some(&TestSealer::default()), &mut scratch).map(drop)
}

#[test]
fn every_golden_block_gives_its_rows() {
    written();
    let mut files: Vec<String> = NAMES
        .iter()
        .flat_map(|name| [format!("{name}.blk"), format!("{name}.rows")])
        .collect();
    files.sort();
    assert_eq!(golden::list(CRATE, VERSION), files);
    for name in NAMES {
        let rows = golden::read(CRATE, VERSION, &format!("{name}.rows"));
        let rows = String::from_utf8(rows).unwrap();
        let decoded = decoded_rows(name, &block(name));
        // A file may be large, so a difference shows one line.
        for (number, (read, wanted)) in decoded.lines().zip(rows.lines()).enumerate() {
            let start = |line: &str| line.chars().take(400).collect::<String>();
            assert!(
                read == wanted,
                "{name}.rows line {}:\n  file:  {}\n  block: {}",
                number + 1,
                start(wanted),
                start(read)
            );
        }
        assert!(
            decoded == rows,
            "{name}: the block and its file differ in rows"
        );
    }
}

#[test]
fn a_block_of_one_encoding_holds_its_columns_in_it() {
    written();
    for name in NAMES {
        let Some(id) = name.get(..2).and_then(|id| id.parse::<u16>().ok()) else {
            continue;
        };
        let bytes = block(name);
        let mut scratch = Vec::new();
        let reader = BlockReader::open(&bytes, None, &mut scratch).unwrap();
        let columns = &reader.header().columns[INTERNAL_COLUMNS..];
        let used: Vec<u16> = columns
            .iter()
            .filter(|c| c.key_position == 0)
            .map(|c| c.encoding.0)
            .collect();
        assert!(!used.is_empty(), "{name}");
        assert!(used.iter().all(|&e| e == id), "{name}: {used:?}");
    }
}

#[test]
fn a_block_with_byte_100_changed_is_corrupt() {
    written();
    for name in NAMES {
        let mut bytes = block(name);
        bytes[100] ^= 0x40;
        let result = open(&bytes);
        assert!(
            matches!(result, Err(Error::Corrupt { .. })),
            "{name}: {result:?}"
        );
    }
}

#[test]
fn a_block_of_version_2_with_a_good_checksum_is_too_new() {
    written();
    for name in NAMES {
        let mut bytes = block(name);
        let len = stored_len(&bytes);
        bytes[8..10].copy_from_slice(&2u16.to_le_bytes());
        bytes[20..24].fill(0);
        let checksum = kernels::crc::crc32c(0, &bytes[..len]);
        bytes[20..24].copy_from_slice(&checksum.to_le_bytes());
        let result = open(&bytes);
        assert!(
            matches!(
                result,
                Err(Error::VersionTooNew {
                    found: 2,
                    max: 1,
                    ..
                })
            ),
            "{name}: {result:?}"
        );
    }
}
