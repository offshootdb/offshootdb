//! Choosing the encodings of a column from a sample.
//!
//! Every candidate of the column's class and temperature estimates the size of the sample, and
//! the two that come out smallest are tried in full by the writer. Nothing here is random, so
//! equal columns give equal picks.

use crate::block::{EncodingId, Temperature};
use crate::encoding::column::StorageClass;
use crate::encoding::{by_id, candidates};
use base::{Bitmap, ColumnData, ColumnVector, Result, VarBytes};
use std::borrow::Cow;
use std::ops::Range;

/// Columns of up to this many rows are their own sample.
const WHOLE_ROWS: usize = 2048;
/// The fewest rows of a sample of a longer column, and the values that a sample of a column with
/// nulls aims to hold.
const SAMPLE_ROWS: usize = 1024;
/// The neighbouring rows of one run of a sample, so that runs, deltas and repeats show.
const RUN_ROWS: usize = 128;
/// How many encodings are tried in full.
const PICKS: usize = 2;

/// The encodings from the one that decodes fastest to the slowest: constant, raw, boolean,
/// bit-packed, frame of reference, ALP, dictionary, delta, run-length, ALP-RD, FSST, plain, the
/// squeezed ones, zstd, zstd with a dictionary.
const DECODE_ORDER: [EncodingId; 17] = [
    EncodingId::CONSTANT,
    EncodingId::RAW,
    EncodingId::BOOLEAN,
    EncodingId::BITPACKED,
    EncodingId::FRAME,
    EncodingId::ALP,
    EncodingId::DICTIONARY,
    EncodingId::DELTA,
    EncodingId::RUN_LENGTH,
    EncodingId::ALP_RD,
    EncodingId::FSST,
    EncodingId::PLAIN,
    EncodingId::SQUEEZED,
    EncodingId::SQUEEZED_DICT,
    EncodingId::SQUEEZED_TEXT,
    EncodingId::ZSTD,
    EncodingId::ZSTD_DICT,
];

/// The two encodings that a writer tries in full for this column, best first. A column that only
/// one encoding estimates gets one, and one that none does gets none. A column of no rows is
/// `InvalidArgument`.
///
/// The best are those whose estimates are smallest. An estimate within 2% of the smallest one
/// left counts as equal to it, and among equals the encoding that decodes faster wins. A hot
/// column never gets zstd.
pub fn pick(column: &ColumnVector, temperature: Temperature) -> Result<Vec<EncodingId>> {
    Ok(rank(column, temperature)?
        .into_iter()
        .map(|(id, _)| id)
        .collect())
}

/// [`pick`] with the size that each pick estimates for the whole column.
pub(crate) fn rank(
    column: &ColumnVector,
    temperature: Temperature,
) -> Result<Vec<(EncodingId, usize)>> {
    let class = StorageClass::of(&column.data)?;
    let sample = sample(column)?;
    let mut estimates = Vec::new();
    for &id in candidates(class, temperature) {
        if let Some(size) = by_id(id)?.estimate(&sample) {
            // From the rows of the sample to those of the column.
            let size = size as u128 * column.len() as u128 / sample.len().max(1) as u128;
            estimates.push((id, usize::try_from(size).unwrap_or(usize::MAX)));
        }
    }

    let mut picks = Vec::with_capacity(PICKS);
    while picks.len() < PICKS {
        let Some(smallest) = estimates.iter().map(|&(_, size)| size).min() else {
            break;
        };
        let best = estimates
            .iter()
            .enumerate()
            .filter(|&(_, &(_, size))| size as u128 * 100 <= smallest as u128 * 102)
            .min_by_key(|&(_, &(id, _))| decode_rank(id));
        let Some((at, _)) = best else {
            break;
        };
        picks.push(estimates.remove(at));
    }
    Ok(picks)
}

/// The place of an encoding in [`DECODE_ORDER`].
fn decode_rank(id: EncodingId) -> usize {
    DECODE_ORDER
        .iter()
        .position(|&listed| listed == id)
        .unwrap_or(DECODE_ORDER.len())
}

/// The first rows of the runs of a sample of a column of `rows` rows, `values` of them not null,
/// spread evenly from the first row to the last. `None` when the column is its own sample.
///
/// The runs hold 1% of the rows and at least 1,024, and enough rows that about 1,024 of them
/// hold a value: on a handful of values, an encoding that stores a table of its own, as FSST
/// does, estimates far worse than it does on the column.
fn run_starts(rows: usize, values: usize) -> Option<impl Iterator<Item = usize>> {
    if rows <= WHOLE_ROWS {
        return None;
    }
    // The rows that hold 1,024 values at the column's share of them. A column of nulls has none
    // to hold.
    let for_values = match values {
        0 => 0,
        _ => rows.saturating_mul(SAMPLE_ROWS).div_ceil(values),
    };
    let wanted = rows.div_ceil(100).max(SAMPLE_ROWS).max(for_values);
    let runs = wanted.div_ceil(RUN_ROWS);
    // Runs that would cover the column would meet: the column is then its own sample.
    if runs.saturating_mul(RUN_ROWS) >= rows {
        return None;
    }
    let last = rows.saturating_sub(RUN_ROWS);
    let between = runs.saturating_sub(1).max(1);
    Some((0..runs).map(move |run| (run as u128 * last as u128 / between as u128) as usize))
}

/// The rows of the sample, as a column.
fn sample(column: &ColumnVector) -> Result<Cow<'_, ColumnVector>> {
    let rows = column.len();
    let values = column.validity.as_ref().map_or(rows, Bitmap::count_present);
    let Some(starts) = run_starts(rows, values) else {
        return Ok(Cow::Borrowed(column));
    };
    let runs: Vec<Range<usize>> = starts.map(|start| start..start + RUN_ROWS).collect();
    Ok(Cow::Owned(take(column, &runs, usize::MAX)?))
}

/// The rows of `runs` of a column, one run after another, each inside the column. A value of
/// variable length over `longest` bytes comes out empty, and stays present. The memory taken is
/// what the rows need and no more.
pub(crate) fn take(
    column: &ColumnVector,
    runs: &[Range<usize>],
    longest: usize,
) -> Result<ColumnVector> {
    fn entries<T: Copy>(values: &[T], width: usize, runs: &[Range<usize>]) -> Vec<T> {
        let rows: usize = runs.iter().map(ExactSizeIterator::len).sum();
        let mut out = Vec::with_capacity(rows * width);
        for run in runs {
            let taken = values.get(run.start * width..run.end * width);
            out.extend_from_slice(taken.unwrap_or_default());
        }
        out
    }
    fn strings(values: &VarBytes, runs: &[Range<usize>], longest: usize) -> Result<VarBytes> {
        let kept = |row: usize| {
            let value = values.get(row).unwrap_or_default();
            if value.len() > longest { &[] } else { value }
        };
        let rows: usize = runs.iter().map(ExactSizeIterator::len).sum();
        let bytes = runs
            .iter()
            .flat_map(Range::clone)
            .map(|row| kept(row).len())
            .sum();
        let mut out = VarBytes {
            offsets: Vec::with_capacity(rows + 1),
            bytes: Vec::with_capacity(bytes),
        };
        out.offsets.push(0);
        for row in runs.iter().flat_map(Range::clone) {
            out.push(kept(row))?;
        }
        Ok(out)
    }

    use ColumnData as D;
    let data = match &column.data {
        D::Bool(v) => D::Bool(entries(v, 1, runs)),
        D::I16(v) => D::I16(entries(v, 1, runs)),
        D::I32(v) => D::I32(entries(v, 1, runs)),
        D::I64(v) => D::I64(entries(v, 1, runs)),
        D::F32(v) => D::F32(entries(v, 1, runs)),
        D::F64(v) => D::F64(entries(v, 1, runs)),
        D::Decimal(v) => D::Decimal(entries(v, 1, runs)),
        D::Date(v) => D::Date(entries(v, 1, runs)),
        D::Time(v) => D::Time(entries(v, 1, runs)),
        D::Timestamp(v) => D::Timestamp(entries(v, 1, runs)),
        D::TimestampTz(v) => D::TimestampTz(entries(v, 1, runs)),
        D::Interval(v) => D::Interval(entries(v, 1, runs)),
        D::Uuid(v) => D::Uuid(entries(v, 1, runs)),
        D::Numeric(v) => D::Numeric(strings(v, runs, longest)?),
        D::Text(v) => D::Text(strings(v, runs, longest)?),
        D::Bytes(v) => D::Bytes(strings(v, runs, longest)?),
        D::Json(v) => D::Json(strings(v, runs, longest)?),
        D::Vector { dims, values } => D::Vector {
            dims: *dims,
            values: entries(values, usize::from(*dims), runs),
        },
        D::HalfVector { dims, values } => D::HalfVector {
            dims: *dims,
            values: entries(values, usize::from(*dims), runs),
        },
        D::BitVector { bits, bytes } => D::BitVector {
            bits: *bits,
            bytes: entries(bytes, bits.div_ceil(8) as usize, runs),
        },
    };
    let validity = match &column.validity {
        Some(validity) => {
            let rows = runs.iter().map(ExactSizeIterator::len).sum();
            let mut taken = Bitmap::filled(rows, true);
            for (to, row) in runs.iter().flat_map(Range::clone).enumerate() {
                taken.set(to, validity.get(row))?;
            }
            Some(taken)
        }
        None => None,
    };
    Ok(ColumnVector { data, validity })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::cold_only;
    use base::{ColumnType, Value};

    fn ints(values: impl IntoIterator<Item = i64>) -> ColumnVector {
        let mut column = ColumnVector::new(ColumnType::I64);
        for value in values {
            column.push(&Value::I64(value)).unwrap();
        }
        column
    }

    #[test]
    fn up_to_2_048_rows_are_their_own_sample() {
        for rows in [1, 1_024, 2_048] {
            assert!(run_starts(rows, rows).is_none(), "{rows}");
        }
        for rows in [2_049, 65_536, 300_050, 1_000_000] {
            let starts: Vec<usize> = run_starts(rows, rows).unwrap().collect();
            let sampled = starts.len() * RUN_ROWS;
            let wanted = rows.div_ceil(100).max(SAMPLE_ROWS);
            assert!(sampled >= wanted && sampled < wanted + RUN_ROWS, "{rows}");
            assert_eq!(starts[0], 0);
            assert_eq!(starts[starts.len() - 1] + RUN_ROWS, rows);
            // The runs do not meet, and no two gaps differ by more than the rounding.
            let gaps: Vec<usize> = starts.windows(2).map(|pair| pair[1] - pair[0]).collect();
            let (low, high) = (gaps.iter().min().unwrap(), gaps.iter().max().unwrap());
            assert!(
                *low >= RUN_ROWS && high - low <= 1,
                "{rows}: {low} to {high}"
            );
        }
    }

    #[test]
    fn a_sample_keeps_values_and_nulls() {
        let mut column = ColumnVector::new(ColumnType::Text);
        for row in 0..5_000 {
            let value = if row % 7 == 0 {
                Value::Null
            } else {
                Value::Text(format!("row {row}").into())
            };
            column.push(&value).unwrap();
        }
        let taken = sample(&column).unwrap();
        // 4,285 rows hold a value, so it takes 1,195 rows to hold 1,024, in runs of 128.
        assert_eq!(taken.len(), 1_280);
        let starts = run_starts(5_000, 4_285).unwrap();
        for (place, row) in starts.flat_map(|s| s..s + RUN_ROWS).enumerate() {
            assert_eq!(taken.get(place).unwrap(), column.get(row).unwrap(), "{row}");
        }
    }

    #[test]
    fn a_sparse_column_is_sampled_until_about_1_024_rows_hold_a_value() {
        // A column of `rows` rows with a value in every `step`th.
        let sparse = |rows: usize, step: usize| {
            let mut column = ColumnVector::new(ColumnType::I64);
            for row in 0..rows {
                let value = match row % step {
                    0 => Value::I64(row as i64),
                    _ => Value::Null,
                };
                column.push(&value).unwrap();
            }
            column
        };
        let held = |column: &ColumnVector| {
            let taken = sample(column).unwrap();
            let values = taken.validity.as_ref().unwrap().count_present();
            (taken.len(), values)
        };
        // One in 16: 16,384 rows hold 1,024 values.
        assert_eq!(held(&sparse(20_000, 16)), (16_384, 1_024));
        // Under 1,024 values in all: every one of them.
        assert_eq!(held(&sparse(20_000, 100)), (20_000, 200));
        // Nothing but nulls: there is no value to look for.
        let mut nulls = ColumnVector::new(ColumnType::I64);
        (0..20_000).for_each(|_| nulls.push(&Value::Null).unwrap());
        assert_eq!(held(&nulls), (1_024, 0));
    }

    #[test]
    fn the_smallest_come_first_and_equals_go_to_the_faster() {
        // One value: constant is smallest by far.
        let same = pick(&ints(std::iter::repeat_n(7, 3_000)), Temperature::Hot).unwrap();
        assert_eq!(same.len(), 2);
        assert_eq!(same[0], EncodingId::CONSTANT);

        // Rising by one: the deltas need no bits at all.
        let rising = pick(&ints(1_000_000..1_004_096), Temperature::Hot).unwrap();
        assert_eq!(rising[0], EncodingId::DELTA);

        // Small values from zero: bit-packed and frame of reference differ by the 8 bytes of a
        // reference, under 2% of 1,200, so the faster one comes first.
        let small = ints((0..1_024).map(|row| (row * 7919) % 509));
        let ranked = rank(&small, Temperature::Hot).unwrap();
        assert_eq!(ranked[0].0, EncodingId::BITPACKED);
        assert_eq!(ranked[1].0, EncodingId::FRAME);
        assert!(ranked[0].1 * 100 <= ranked[1].1 * 102);
    }

    #[test]
    fn a_hot_column_never_gets_zstd() {
        let mut column = ColumnVector::new(ColumnType::Text);
        for row in 0..4_000 {
            let value = format!("the same long preamble of the sentence, number {row}");
            column.push(&Value::Text(value.into())).unwrap();
        }
        let hot = pick(&column, Temperature::Hot).unwrap();
        assert!(hot.iter().all(|&id| !cold_only(id)), "{hot:?}");
        let cold = pick(&column, Temperature::Cold).unwrap();
        assert!(cold.iter().any(|&id| cold_only(id)), "{cold:?}");
    }

    #[test]
    fn a_large_column_is_estimated_from_its_sample() {
        // 20 bits without order: each row's number is mixed (SplitMix64).
        let column = ints((1..=100_000u64).map(|row| {
            let mut z = row.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((z ^ (z >> 31)) >> 44) as i64
        }));
        let ranked = rank(&column, Temperature::Hot).unwrap();
        // 20 bits a value and the little around them.
        let size = ranked[0].1;
        assert!((250_000..=265_000).contains(&size), "{size}");
    }
}
