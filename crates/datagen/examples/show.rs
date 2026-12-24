//! Prints the first rows of a generated dataset for a person to read, then the fingerprint and the
//! raw bytes of all its rows at scale 1.
//!
//!     cargo run -p datagen --example show -- chat --seed 1 --rows 20

use base::{ColumnType, Value};
use datagen::fingerprint::Fingerprint;
use datagen::{Scale, raw_bytes, synthetic};
use std::process::ExitCode;

/// A longer text is cut here, in characters.
const SHOWN_CHARS: usize = 300;
/// And a vector after this many numbers.
const SHOWN_NUMBERS: usize = 4;

fn main() -> ExitCode {
    match run(std::env::args().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("show: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    const USAGE: &str = "usage: show <dataset> [--seed <number>] [--rows <number>]";
    let (mut name, mut seed, mut shown) = (None, 1, 20);
    while let Some(arg) = args.next() {
        let mut number = || {
            let value = args.next().and_then(|v| v.parse::<u64>().ok());
            value.ok_or_else(|| format!("{arg} needs a number\n{USAGE}"))
        };
        match arg.as_str() {
            "--seed" => seed = number()?,
            "--rows" => shown = number()?,
            _ if name.is_none() && !arg.starts_with('-') => name = Some(arg),
            _ => return Err(USAGE.to_owned()),
        }
    }
    let name = name.ok_or(USAGE)?;
    let datasets = synthetic();
    let Some(dataset) = datasets.iter().find(|d| d.name() == name) else {
        let names: Vec<_> = datasets.iter().map(|d| d.name()).collect();
        return Err(format!(
            "no dataset `{name}`; there are: {}",
            names.join(", ")
        ));
    };

    // The rows first: a generator that is not written yet says so here.
    let batches = dataset.rows(seed, Scale(1)).map_err(|e| e.to_string())?;
    let schema = dataset.schema();
    let (mut rows, mut bytes, mut fingerprint) = (0u64, 0, Fingerprint::new());
    for batch in batches {
        let batch = batch.map_err(|e| e.to_string())?;
        fingerprint.add_batch(&batch).map_err(|e| e.to_string())?;
        bytes += raw_bytes(&batch);
        for row in 0..batch.rows {
            if rows < shown {
                println!("row {rows}");
                for (def, column) in schema.columns.iter().zip(&batch.columns) {
                    let value = column.get(row).map_err(|e| e.to_string())?;
                    println!(
                        "  column {} {:?}: {}",
                        def.id.0,
                        def.ty,
                        readable(def.ty, &value)
                    );
                }
            }
            rows += 1;
        }
    }
    println!(
        "seed {seed}, scale 1: {rows} rows, {bytes} raw bytes, fingerprint {:016x}",
        fingerprint.finish()
    );
    Ok(())
}

fn readable(ty: ColumnType, value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(v) => v.to_string(),
        Value::I16(v) => v.to_string(),
        Value::I32(v) => v.to_string(),
        Value::I64(v) => v.to_string(),
        Value::F32(v) => v.to_string(),
        Value::F64(v) => v.to_string(),
        Value::Decimal(v) => match ty {
            ColumnType::Decimal { scale, .. } if scale > 0 => {
                let unit = 10u128.pow(u32::from(scale));
                let (whole, part) = (v.unsigned_abs() / unit, v.unsigned_abs() % unit);
                let sign = if *v < 0 { "-" } else { "" };
                format!("{sign}{whole}.{part:0width$}", width = usize::from(scale))
            }
            _ => v.to_string(),
        },
        Value::Numeric(v) => format!("a numeric of {} bytes", v.len()),
        Value::Date(days) => date(i64::from(*days)),
        Value::Time(micros) => time(*micros),
        Value::Timestamp(micros) => timestamp(*micros),
        Value::TimestampTz(micros) => format!("{}Z", timestamp(*micros)),
        Value::Interval {
            months,
            days,
            micros,
        } => format!("{months} months, {days} days, {micros} microseconds"),
        Value::Uuid(v) => {
            let hex: String = v.iter().map(|b| format!("{b:02x}")).collect();
            let parts = [0..8, 8..12, 12..16, 16..20, 20..32];
            parts.map(|part| &hex[part]).join("-")
        }
        Value::Text(v) | Value::Json(v) => match v.char_indices().nth(SHOWN_CHARS) {
            Some((end, _)) => format!("{:?}… ({} bytes)", &v[..end], v.len()),
            None => format!("{v:?}"),
        },
        Value::Bytes(v) => format!("{} bytes", v.len()),
        Value::Vector(v) => {
            let first = &v[..v.len().min(SHOWN_NUMBERS)];
            format!("{first:?}… ({} numbers)", v.len())
        }
        Value::HalfVector(v) => format!("{} half-precision numbers", v.len()),
        Value::BitVector(v) => format!("{} bytes of bits", v.len()),
    }
}

/// The date of a number of days after 2000-01-01.
fn date(days: i64) -> String {
    // Howard Hinnant, "chrono-Compatible Low-Level Date Algorithms", civil_from_days, whose day 0
    // is 1970-01-01.
    let z = days + 10_957 + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// A time of day in microseconds.
fn time(micros: i64) -> String {
    let seconds = micros / 1_000_000;
    format!(
        "{:02}:{:02}:{:02}.{:06}",
        seconds / 3_600,
        seconds / 60 % 60,
        seconds % 60,
        micros % 1_000_000
    )
}

/// Microseconds after 2000-01-01 as a date and a time.
fn timestamp(micros: i64) -> String {
    const DAY: i64 = 86_400_000_000;
    let (days, rest) = (micros.div_euclid(DAY), micros.rem_euclid(DAY));
    format!("{}T{}", date(days), time(rest))
}
