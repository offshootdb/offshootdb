//! Prints a data block for a person to read: the open header, the body header, one line per
//! column and the first 10 rows.
//!
//!     cargo run -p format --example show_block -- <file>
//!
//! The file starts with a data block, and its long value blocks may follow it. On an error it
//! prints the error and exits 1; when the block could not be opened, after the 64 bytes of its
//! open header in hex. A sealed block is such a case, as this program has no keys.

// A developer's tool that reads the one file it is given, outside the engine and its `env`.
#![allow(clippy::disallowed_methods)]

use base::{ColumnType, Error, Result, Value};
use format::block::{BRANCH_COLUMN, INTERNAL_COLUMNS, OPERATION_COLUMN, SEQ_COLUMN};
use format::encoding::by_id;
use format::longvalue::decode_long;
use format::stats::Bound;
use format::{BlockReader, ColumnDesc, LongRef, LongValues, RowOp, open_block};
use std::fmt::Write as _;
use std::process::ExitCode;

/// The rows that are printed.
const ROWS: u32 = 10;
/// The characters of a value that are printed.
const SHOWN: usize = 48;

/// The long value blocks behind the data block of the file.
struct Behind<'a>(&'a [u8]);

impl LongValues for Behind<'_> {
    fn read(&self, at: &LongRef, out: &mut Vec<u8>) -> Result<()> {
        let blocks = usize::try_from(at.offset)
            .ok()
            .and_then(|from| self.0.get(from..))
            .and_then(|rest| rest.get(..at.stored_len as usize))
            .ok_or(Error::NotFound {
                what: "long value blocks in the file",
            })?;
        decode_long(blocks, None, at, out)
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::from("x");
    for byte in bytes {
        // Writing to a string cannot fail.
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// The start of a long text, and how long the whole of it is.
fn short(text: String) -> String {
    match text.char_indices().nth(SHOWN) {
        Some((end, _)) => format!("{}… ({} bytes)", &text[..end], text.len()),
        None => text,
    }
}

fn show(value: &Value) -> String {
    short(match value {
        Value::Null => "NULL".into(),
        Value::Bool(v) => v.to_string(),
        Value::I16(v) => v.to_string(),
        Value::I32(v) | Value::Date(v) => v.to_string(),
        Value::I64(v) | Value::Time(v) | Value::Timestamp(v) | Value::TimestampTz(v) => {
            v.to_string()
        }
        Value::F32(v) => v.to_string(),
        Value::F64(v) => v.to_string(),
        Value::Decimal(v) => v.to_string(),
        Value::Interval {
            months,
            days,
            micros,
        } => format!("{months} months {days} days {micros} us"),
        Value::Uuid(bytes) => hex(bytes),
        Value::Numeric(bytes) | Value::Bytes(bytes) | Value::BitVector(bytes) => hex(bytes),
        Value::Text(text) | Value::Json(text) => format!("{text:?}"),
        Value::Vector(values) => format!("{values:?}"),
        Value::HalfVector(values) => format!("{values:?}"),
    })
}

/// A min or max as its column's type reads it. A cut one is not a value of the column and ends
/// with `~`.
fn show_bound(ty: ColumnType, bound: Option<Bound>) -> String {
    let Some(bound) = bound else {
        return "-".into();
    };
    let bytes = bound.as_bytes();
    let number = |width: usize| {
        let mut wide = [0; 16];
        if bytes.len() != width {
            return None;
        }
        wide[..width].copy_from_slice(bytes);
        // The sign of the highest byte, copied into the bytes above it.
        if bytes.last().is_some_and(|&top| top >= 0x80) {
            wide[width..].fill(0xFF);
        }
        Some(i128::from_le_bytes(wide))
    };
    let text = match ty {
        ColumnType::Bool => number(1).map(|v| (v != 0).to_string()),
        ColumnType::I16 => number(2).map(|v| v.to_string()),
        ColumnType::I32 | ColumnType::Date => number(4).map(|v| v.to_string()),
        ColumnType::I64 | ColumnType::Time | ColumnType::Timestamp | ColumnType::TimestampTz => {
            number(8).map(|v| v.to_string())
        }
        ColumnType::Decimal { .. } => number(16).map(|v| v.to_string()),
        ColumnType::F32 => bytes
            .try_into()
            .ok()
            .map(|b| f32::from_le_bytes(b).to_string()),
        ColumnType::F64 => bytes
            .try_into()
            .ok()
            .map(|b| f64::from_le_bytes(b).to_string()),
        ColumnType::Text => Some(format!("{:?}", String::from_utf8_lossy(bytes))),
        _ => None,
    };
    let text = text.unwrap_or_else(|| hex(bytes));
    if bound.exact { text } else { text + "~" }
}

fn name_of(column: &ColumnDesc) -> String {
    match column.id {
        BRANCH_COLUMN => "branch".into(),
        SEQ_COLUMN => "seq".into(),
        OPERATION_COLUMN => "operation".into(),
        id => id.0.to_string(),
    }
}

fn print_block(bytes: &[u8]) -> Result<()> {
    let mut scratch = Vec::new();
    // The bytes of the open header are printed also when the block cannot be opened.
    let open = match open_block(bytes, None, &mut scratch) {
        Ok(block) => block.header,
        Err(error) => {
            if let Some(head) = bytes.first_chunk::<64>() {
                println!("open header, its 64 bytes: {}", hex(head));
            }
            return Err(error);
        }
    };
    println!(
        "open header: version {}, kind {}, {:?}, {}, header {} bytes, stored {} bytes, \
         checksum {:08x}, domain {}, key {}, nonce {}",
        open.format_version,
        open.kind,
        open.temperature(),
        if open.is_sealed() {
            "sealed"
        } else {
            "not sealed"
        },
        open.header_len,
        open.stored_len,
        open.checksum,
        open.domain.0,
        open.key_id.0,
        hex(&open.nonce),
    );

    let behind = Behind(bytes.get(open.stored_len as usize..).unwrap_or_default());
    let mut scratch = Vec::new();
    let reader = BlockReader::open(bytes, None, &mut scratch)?.with_long_values(&behind);
    let header = reader.header();
    println!(
        "body header: {} rows in {} batches, table {}, schema version {}, seq {} to {}, \
         {} key columns, {} deletes, body {} bytes",
        header.rows,
        header.batches(),
        header.table.0,
        header.schema_version,
        header.min_seq.0,
        header.max_seq.0,
        header.key_columns,
        header.deletes,
        header.body_len,
    );
    println!();
    println!("column\ttype\tencoding\tbytes\tnulls\tmin\tmax");
    for column in &header.columns {
        let key = match column.key_position {
            0 => String::new(),
            place => format!(
                " (key {place}{})",
                if column.descending { " desc" } else { "" }
            ),
        };
        let encoding = by_id(column.encoding)?.name();
        let long = match column.long_values {
            0 => String::new(),
            count => format!(" + {count} long"),
        };
        println!(
            "{}{key}\t{:?}\t{encoding}\t{}{long}\t{}\t{}\t{}{}",
            name_of(column),
            column.ty,
            column.length,
            column.stats.nulls,
            show_bound(column.ty, column.stats.min),
            show_bound(column.ty, column.stats.max),
            if column.stats.has_nan { ", NaN" } else { "" },
        );
    }

    println!();
    let data = header.columns.get(INTERNAL_COLUMNS..).unwrap_or_default();
    let names: Vec<String> = data.iter().map(name_of).collect();
    println!("row\tbranch\tseq\toperation\t{}", names.join("\t"));
    let mut meta = Vec::new();
    reader.read_meta(0, &mut meta)?;
    for (row, meta) in (0..ROWS.min(header.rows)).zip(&meta) {
        let op = match meta.op {
            RowOp::Put => "put",
            RowOp::Delete => "delete",
        };
        let mut line = format!("{row}\t{}\t{}\t{op}", meta.branch.0, meta.seq.0);
        for column in data {
            line.push('\t');
            line.push_str(&show(&reader.read_value(column.id, row)?));
        }
        println!("{line}");
    }
    Ok(())
}

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    let (Some(path), None) = (arguments.next(), arguments.next()) else {
        eprintln!("usage: show_block <file>");
        return ExitCode::FAILURE;
    };
    let printed = std::fs::read(&path)
        .map_err(|error| Error::Io {
            op: "read",
            path: path.to_string_lossy().into_owned(),
            kind: error.kind(),
        })
        .and_then(|bytes| print_block(&bytes));
    match printed {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
