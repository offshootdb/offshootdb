//! Encoding 7, boolean bitmap: one bit a row (`docs/format.md` 7.7). A batch is u64 words, row
//! `j` in bit `j`, the low bit first. The bits behind the last row are zero.

use crate::block::{EncodingId, corrupt};
use crate::encoding::Encoding;
use crate::encoding::bitpack::{exact_length, read_without_shared, rows_and_nulls};
use crate::encoding::column::{
    ColumnBuilder, ColumnView, StorageClass, as_bool, as_bool_mut, batch_ranges, column_len,
    decode_or_clear, fill_nulls,
};
use base::{BATCH_ROWS, ColumnVector, Result, Value};

/// The rows of one word.
const WORD_ROWS: usize = 64;

/// Encoding 7.
pub struct Boolean;

/// The bytes of a batch of `rows` rows.
fn batch_len(rows: usize) -> usize {
    8 * rows.div_ceil(WORD_ROWS)
}

/// The words of a batch that has been checked: as long as its rows need, and no bit past them.
fn words<'a>(view: &ColumnView<'a>, batch: usize) -> Result<&'a [[u8; 8]]> {
    let bytes = view.batch(batch)?;
    let at = view.batch_offset(batch);
    let rows = view.batch_rows(batch).len();
    exact_length(at, bytes.len(), batch_len(rows))?;
    let words: &[[u8; 8]] = bytes.as_chunks().0;
    let used = rows % WORD_ROWS;
    let last = words.last().map_or(0, |&word| u64::from_le_bytes(word));
    if used != 0 && last >> used != 0 {
        return Err(corrupt(
            "bits past the last row",
            (at + bytes.len() - 8) as u64,
        ));
    }
    Ok(words)
}

/// Row `index` of the words of a batch.
fn bit(words: &[[u8; 8]], index: usize) -> bool {
    words
        .get(index / WORD_ROWS)
        .is_some_and(|&word| u64::from_le_bytes(word) >> (index % WORD_ROWS) & 1 == 1)
}

impl Encoding for Boolean {
    fn id(&self) -> EncodingId {
        EncodingId::BOOLEAN
    }

    fn name(&self) -> &'static str {
        "boolean"
    }

    fn estimate(&self, sample: &ColumnVector) -> Option<usize> {
        if StorageClass::of(&sample.data).ok()? != StorageClass::Bit {
            return None;
        }
        let (rows, nulls) = rows_and_nulls(sample)?;
        let lens = batch_ranges(rows).map(|range| batch_len(range.len()));
        Some(column_len(rows, nulls, 0, lens))
    }

    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
        let column = fill_nulls(column)?;
        let values = as_bool(&column.data)?;
        let mut builder = ColumnBuilder::new(out, EncodingId::BOOLEAN, &column)?;
        for batch in values.chunks(BATCH_ROWS) {
            let out = builder.batch();
            for rows in batch.chunks(WORD_ROWS) {
                let word = rows
                    .iter()
                    .rev()
                    .fold(0u64, |word, &row| word << 1 | u64::from(row));
                out.extend_from_slice(&word.to_le_bytes());
            }
        }
        builder.finish()
    }

    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
        decode_or_clear(out, |out| {
            let mut view = ColumnView::empty();
            read_without_shared(&mut view, data, EncodingId::BOOLEAN)?;
            view.check_output(&out.data)?;
            let words = words(&view, batch)?;
            let rows = view.batch_rows(batch).len();
            as_bool_mut(&mut out.data)?.extend((0..rows).map(|row| bit(words, row)));
            view.finish_batch(batch, out)
        })
    }

    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
        let mut view = ColumnView::empty();
        read_without_shared(&mut view, data, EncodingId::BOOLEAN)?;
        let (batch, index) = view.locate(row)?;
        if view.is_null(row as usize) {
            return Ok(Value::Null);
        }
        Ok(Value::Bool(bit(words(&view, batch)?, index)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{ColumnData, ColumnType, Error};

    #[test]
    fn seventy_rows_are_two_words_low_bit_first() {
        let mut column = ColumnVector::new(ColumnType::Bool);
        let values: Vec<bool> = (0..70).map(|row| matches!(row, 0 | 2 | 63 | 69)).collect();
        column.data = ColumnData::Bool(values);
        let mut bytes = Vec::new();
        Boolean.encode(&column, &mut bytes).unwrap();
        assert_eq!(Boolean.estimate(&column), Some(bytes.len()));
        assert_eq!(bytes.len(), 48);
        assert_eq!(bytes[32..40], [0b101, 0, 0, 0, 0, 0, 0, 0x80]);
        assert_eq!(bytes[40..48], [0b10_0000, 0, 0, 0, 0, 0, 0, 0]);

        let mut out = ColumnVector::new(ColumnType::Bool);
        Boolean.decode_batch(&bytes, 0, &mut out).unwrap();
        assert_eq!(out, column);
        assert_eq!(Boolean.decode_one(&bytes, 63), Ok(Value::Bool(true)));
        assert_eq!(Boolean.decode_one(&bytes, 64), Ok(Value::Bool(false)));

        // The first bit behind row 69, and the last of the word.
        for (at, set) in [(40, 0b110_0000), (47, 0x80)] {
            let mut bad = bytes.clone();
            bad[at] = set;
            let batch = Boolean.decode_batch(&bad, 0, &mut out);
            assert!(matches!(batch, Err(Error::Corrupt { .. })), "{batch:?}");
            assert!(out.is_empty());
            assert!(Boolean.decode_one(&bad, 0).is_err());
        }
    }
}
