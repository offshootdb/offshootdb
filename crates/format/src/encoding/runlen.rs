//! Encoding 6, run-length: run ends and values (`docs/format.md` 7.6).
//!
//! A run is rows that follow one another with the same bits, so 0 and -0 are two values and a NaN
//! is itself. No run crosses a batch. `encode` takes any column of its classes; it is `estimate`
//! that says no when runs are too short to be worth it.

use crate::block::{EncodingId, corrupt, round8};
use crate::encoding::bitpack::{exact_length, read_without_shared, rows_and_nulls};
use crate::encoding::column::{
    ColumnBuilder, ColumnView, StorageClass, batch_ranges, column_len, decode_or_clear, fill_nulls,
    read_fixed, storage_value, write_fixed,
};
use crate::encoding::{Encoding, takes};
use base::{ColumnVector, Error, Result, Value};

/// The average run below which `estimate` says no.
const MIN_AVERAGE_RUN: usize = 3;

/// Encoding 6.
pub struct RunLength;

/// The bytes of one value of a class this encoding takes.
fn width_of(class: StorageClass) -> Result<usize> {
    class
        .stored_width()
        .ok_or_else(|| Error::InvalidArgument("run-length holds no variable values".into()))
}

/// The row after each run of a batch, from its values of `width` bytes each.
fn run_ends(values: &[u8], width: usize) -> Vec<u16> {
    let mut ends = Vec::new();
    let mut values = values.chunks_exact(width);
    let Some(mut before) = values.next() else {
        return ends;
    };
    let mut row = 1;
    for value in values {
        if value != before {
            ends.push(row);
            before = value;
        }
        row += 1;
    }
    ends.push(row);
    ends
}

/// Where the values of a batch of `runs` runs start.
fn values_at(runs: usize) -> usize {
    round8(2 + 2 * runs)
}

fn batch_len(runs: usize, width: usize) -> usize {
    values_at(runs) + runs * width
}

/// The runs of a batch that has been checked: at least one, ends that rise and stop at the rows
/// of the batch, and one value for each.
struct Runs<'a> {
    ends: &'a [[u8; 2]],
    values: &'a [u8],
}

impl<'a> Runs<'a> {
    /// `bytes` is a whole batch of `rows` rows, which starts at `at` in the column data.
    fn parse(bytes: &'a [u8], rows: usize, width: usize, at: usize) -> Result<Runs<'a>> {
        let short = || {
            corrupt(
                "a batch of another length than its content",
                (at + bytes.len()) as u64,
            )
        };
        let count: &[u8; 2] = bytes.first_chunk().ok_or_else(short)?;
        let count = usize::from(u16::from_le_bytes(*count));
        if count == 0 {
            return Err(corrupt("a batch of no run", at as u64));
        }
        exact_length(at, bytes.len(), batch_len(count, width))?;
        let ends = bytes.get(2..2 + 2 * count).ok_or_else(short)?.as_chunks().0;
        let values = bytes.get(values_at(count)..).ok_or_else(short)?;
        let end_of = |end: &[u8; 2]| u16::from_le_bytes(*end);
        let falls = |(before, end): (&[u8; 2], &[u8; 2])| end_of(end) <= end_of(before);
        // Each end with the one before it, and the first with 0.
        let pairs = || std::iter::once(&[0; 2]).chain(ends).zip(ends);
        // All of them without a branch, which wide loops do. One that is wrong is then looked for.
        let after_first = ends.iter().zip(ends.iter().skip(1));
        let wrong = after_first.fold(false, |wrong, pair| wrong | falls(pair));
        if wrong || ends.first().is_some_and(|first| end_of(first) == 0) {
            let run = pairs().position(falls).unwrap_or(0);
            return Err(corrupt(
                "run ends that do not rise",
                (at + 2 + 2 * run) as u64,
            ));
        }
        if ends
            .last()
            .is_none_or(|last| usize::from(end_of(last)) != rows)
        {
            return Err(corrupt(
                "runs that do not end with the batch",
                (at + 2 * count) as u64,
            ));
        }
        Ok(Runs { ends, values })
    }

    /// The run of row `index`, found by halving: the first whose end is above it.
    fn run_of(&self, index: usize) -> usize {
        self.ends
            .partition_point(|&end| usize::from(u16::from_le_bytes(end)) <= index)
    }

    /// The value of every row, one after another.
    fn expand(&self, width: usize, rows: usize) -> Vec<u8> {
        match width {
            2 => self.expand_as::<2>(rows),
            4 => self.expand_as::<4>(rows),
            8 => self.expand_as::<8>(rows),
            16 => self.expand_as::<16>(rows),
            _ => {
                let mut out = Vec::with_capacity(rows * width);
                let mut row = 0;
                for (&end, value) in self.ends.iter().zip(self.values.chunks_exact(width)) {
                    let end = usize::from(u16::from_le_bytes(end));
                    for _ in row..end {
                        out.extend_from_slice(value);
                    }
                    row = end;
                }
                out
            }
        }
    }

    /// [`Runs::expand`] for a width that is known when this is compiled.
    fn expand_as<const W: usize>(&self, rows: usize) -> Vec<u8> {
        /// The rows written at once. Most runs are not longer, and then nothing has to be guessed.
        /// What a step writes past its run, the next run writes again.
        const STEP: usize = 8;
        let mut out = vec![[0; W]; rows + STEP];
        let mut row = 0;
        for (&end, &value) in self.ends.iter().zip(self.values.as_chunks::<W>().0) {
            let end = usize::from(u16::from_le_bytes(end));
            while row < end {
                if let Some(step) = out.get_mut(row..).and_then(<[_]>::first_chunk_mut) {
                    *step = [value; STEP];
                }
                row += STEP;
            }
            row = end;
        }
        out.truncate(rows);
        out.into_flattened()
    }
}

impl Encoding for RunLength {
    fn id(&self) -> EncodingId {
        EncodingId::RUN_LENGTH
    }

    fn name(&self) -> &'static str {
        "runlen"
    }

    fn estimate(&self, sample: &ColumnVector) -> Option<usize> {
        let class = StorageClass::of(&sample.data).ok()?;
        if !takes(EncodingId::RUN_LENGTH, class) {
            return None;
        }
        let width = width_of(class).ok()?;
        let (rows, nulls) = rows_and_nulls(sample)?;
        let column = fill_nulls(sample).ok()?;
        let mut runs = 0;
        let mut lens = Vec::with_capacity(rows.div_ceil(base::BATCH_ROWS));
        let mut values = Vec::new();
        for range in batch_ranges(rows) {
            values.clear();
            write_fixed(&column.data, range, &mut values).ok()?;
            let ends = run_ends(&values, width);
            runs += ends.len();
            lens.push(batch_len(ends.len(), width));
        }
        (rows >= MIN_AVERAGE_RUN * runs).then(|| column_len(rows, nulls, 0, lens))
    }

    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
        let column = fill_nulls(column)?;
        let mut builder = ColumnBuilder::new(out, EncodingId::RUN_LENGTH, &column)?;
        let width = width_of(StorageClass::of(&column.data)?)?;
        let mut values = Vec::new();
        for batch in 0..builder.batches() {
            values.clear();
            write_fixed(&column.data, builder.batch_rows(batch), &mut values)?;
            let ends = run_ends(&values, width);
            let out = builder.batch();
            let start = out.len();
            out.extend_from_slice(&(ends.len() as u16).to_le_bytes());
            for end in &ends {
                out.extend_from_slice(&end.to_le_bytes());
            }
            out.resize(start + values_at(ends.len()), 0);
            for &end in &ends {
                let last = usize::from(end) - 1;
                out.extend(values.chunks_exact(width).nth(last).into_iter().flatten());
            }
        }
        builder.finish()
    }

    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
        decode_or_clear(out, |out| {
            let mut view = ColumnView::empty();
            read_without_shared(&mut view, data, EncodingId::RUN_LENGTH)?;
            view.check_output(&out.data)?;
            let width = width_of(view.class())?;
            let bytes = view.batch(batch)?;
            let at = view.batch_offset(batch);
            let rows = view.batch_rows(batch).len();
            let runs = Runs::parse(bytes, rows, width, at)?;
            read_fixed(&mut out.data, &runs.expand(width, rows), at)?;
            view.finish_batch(batch, out)
        })
    }

    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
        let mut view = ColumnView::empty();
        read_without_shared(&mut view, data, EncodingId::RUN_LENGTH)?;
        let (batch, index) = view.locate(row)?;
        if view.is_null(row as usize) {
            return Ok(Value::Null);
        }
        let width = width_of(view.class())?;
        let bytes = view.batch(batch)?;
        let at = view.batch_offset(batch);
        let runs = Runs::parse(bytes, view.batch_rows(batch).len(), width, at)?;
        let run = runs.run_of(index);
        let value = runs
            .values
            .chunks_exact(width)
            .nth(run)
            .ok_or_else(|| corrupt("runs that do not end with the batch", at as u64))?;
        storage_value(
            view.class(),
            value,
            at + values_at(runs.ends.len()) + run * width,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{Bitmap, ColumnData, ColumnType};

    fn i32s(values: &[i32]) -> ColumnVector {
        let mut column = ColumnVector::new(ColumnType::I32);
        column.data = ColumnData::I32(values.to_vec());
        column
    }

    fn written(column: &ColumnVector) -> Vec<u8> {
        let mut bytes = Vec::new();
        RunLength.encode(column, &mut bytes).unwrap();
        bytes
    }

    const VALUES: [i32; 12] = [7, 7, 7, -1, -1, -1, 5, 5, 5, 7, 7, 7];

    /// The 12 rows of [`VALUES`] as `docs/format.md` 5 and 7.6 put them, byte by byte.
    fn by_hand() -> Vec<u8> {
        let mut bytes = Vec::new();
        // Encoding 6, class 3, no nulls, width 4, 12 rows.
        bytes.extend([6, 0, 3, 0, 4, 0, 0, 0, 12, 0, 0, 0, 0, 0, 0, 0]);
        // No shared part. Batch 0 from 32 to 64.
        bytes.extend([0, 0, 0, 0, 32, 0, 0, 0, 64, 0, 0, 0, 0, 0, 0, 0]);
        // Four runs, which end after rows 3, 6, 9 and 12, and zeros up to a multiple of 8.
        bytes.extend([4, 0, 3, 0, 6, 0, 9, 0, 12, 0, 0, 0, 0, 0, 0, 0]);
        // A value for each run: 7, -1, 5 and 7.
        bytes.extend([7, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 5, 0, 0, 0, 7, 0, 0, 0]);
        bytes
    }

    #[test]
    fn twelve_rows_byte_for_byte() {
        let bytes = written(&i32s(&VALUES));
        assert_eq!(bytes, by_hand());
        assert_eq!(RunLength.estimate(&i32s(&VALUES)), Some(64));
        let mut out = ColumnVector::new(ColumnType::I32);
        RunLength.decode_batch(&bytes, 0, &mut out).unwrap();
        assert_eq!(out, i32s(&VALUES));
        for (row, &value) in VALUES.iter().enumerate() {
            let got = RunLength.decode_one(&bytes, row as u32);
            assert_eq!(got, Ok(Value::I32(value)), "row {row}");
        }
    }

    #[test]
    fn a_null_row_joins_the_run_before_it() {
        let mut column = i32s(&VALUES);
        let mut present = Bitmap::filled(12, true);
        present.set(3, false).unwrap();
        present.set(7, false).unwrap();
        column.validity = Some(present);
        let bytes = written(&column);
        // The null at row 3 repeats the 7 before it, so the first run ends after row 4.
        assert_eq!(bytes[40..50], [4, 0, 4, 0, 6, 0, 9, 0, 12, 0]);
        assert_eq!(RunLength.decode_one(&bytes, 3), Ok(Value::Null));
    }

    #[test]
    fn run_ends_that_fall_repeat_or_stop_early_are_corrupt() {
        let good = by_hand();
        // Where the four ends and the count stand in the column data.
        let cases: [(&str, usize, u8); 7] = [
            ("fall", 36, 2),
            ("repeat", 36, 3),
            ("stop early", 40, 11),
            ("pass the batch", 40, 13),
            ("start at 0", 34, 0),
            ("no run", 32, 0),
            ("more runs than bytes", 32, 5),
        ];
        let mut out = ColumnVector::new(ColumnType::I32);
        for (what, at, byte) in cases {
            let mut bad = good.clone();
            bad[at] = byte;
            let batch = RunLength.decode_batch(&bad, 0, &mut out);
            assert!(
                matches!(batch, Err(Error::Corrupt { .. })),
                "{what}: {batch:?}"
            );
            assert!(out.is_empty(), "{what}");
            let one = RunLength.decode_one(&bad, 0);
            assert!(matches!(one, Err(Error::Corrupt { .. })), "{what}: {one:?}");
        }
    }

    #[test]
    fn runs_are_found_by_bits() {
        let nan = f32::from_bits(0x7FC0_0001);
        let mut column = ColumnVector::new(ColumnType::F32);
        column.data = ColumnData::F32(vec![0.0, 0.0, 0.0, -0.0, -0.0, -0.0, nan, nan, nan]);
        let bytes = written(&column);
        assert_eq!(bytes[32..40], [3, 0, 3, 0, 6, 0, 9, 0]);
        for (row, bits) in [(2, 0), (3, 0x8000_0000), (8, 0x7FC0_0001)] {
            let Ok(Value::F32(value)) = RunLength.decode_one(&bytes, row) else {
                panic!("row {row} is no f32");
            };
            assert_eq!(value.to_bits(), bits, "row {row}");
        }
    }

    #[test]
    fn the_estimate_wants_runs_of_three() {
        // Three runs in 9 rows are enough, three in 8 are not.
        assert!(RunLength.estimate(&i32s(&VALUES[..9])).is_some());
        assert_eq!(RunLength.estimate(&i32s(&VALUES[..8])), None);
        // Encoding them is still possible.
        assert!(!written(&i32s(&VALUES[..8])).is_empty());
    }
}
