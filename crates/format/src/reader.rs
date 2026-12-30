//! Reading one block: a batch of a column, one value, or the newest visible version of a key.
//!
//! A read touches only what it needs: the prelude and validity of a column, its shared part and
//! the batches that hold the rows asked for. A lookup searches the batch keys of the header and
//! then one batch by halving (`docs/format.md` 11.3).
//!
//! The bytes are untrusted. What the frame of a column cannot check about its values is checked
//! here, for what is read: text is UTF-8, a numeric keeps the bytes of 4.6, a decimal its
//! precision, a sequence number is not negative and an operation is 0 or 1. Nothing is checked
//! about rows that are not read, so a damaged block that is not sorted can make a lookup miss,
//! never loop or panic.
//!
//! The offset of a [`base::Error::Corrupt`] counts from the start of the block, taken as not
//! sealed.

use crate::block::{
    BATCH_ROWS, EncodingId, KIND_DATA, MAX_BATCH_BYTES, MAX_DICT_ENTRIES, MAX_KEY_BYTES,
    MAX_SYMBOL_BYTES, OPEN_HEADER_BYTES, OPERATION_COLUMN, Opener, RowMeta, RowOp, SEQ_COLUMN,
    corrupt, offset_by, round8,
};
use crate::encoding::column::{
    ColumnView, PRELUDE_BYTES, StorageClass, as_bytes_mut, read_fixed, storage_value,
    value_bytes as stored_bytes,
};
use crate::encoding::dict::read_codes;
use crate::encoding::packed::{Packed, SLOTS};
use crate::encoding::zstd::squeezed_lengths;
use crate::encoding::{Encoding, by_id, cold_only, fsst, random_access};
use crate::header::{BlockHeader, ColumnDesc, open_block, u16_at, u32_at};
use crate::longvalue::{LongRef, LongValues, read_long_table};
use base::keyenc::encode_key;
use base::numeric::order_part;
use base::{
    BranchId, ColumnData, ColumnId, ColumnType, ColumnVector, Error, Result, Seq, Value, VarBytes,
};
use kernels::{keycmp, utf8};
use std::cell::RefCell;
use std::cmp::Ordering;

// Where the internal columns stand, which the header has checked (4.4).
const BRANCH_AT: usize = 0;
const SEQ_AT: usize = 1;
const OPERATION_AT: usize = 2;

/// The bytes of the branch in front of a lookup key, and of the inverted seq behind it (4.5).
const BRANCH_BYTES: usize = 4;
const SEQ_BYTES: usize = 8;

/// A data block that has been checked.
///
/// It is not `Sync`: a lookup writes into buffers that the reader keeps. Each thread opens its
/// own reader, which costs one pass over the block for the checksum.
///
/// It holds the parsed header, at most about 300 KB, which the caller's reservation covers.
pub struct BlockReader<'a> {
    header: BlockHeader,
    body: &'a [u8],
    /// The storage class of each column of the header.
    classes: Vec<StorageClass>,
    /// The places in the header of the key columns, in the order of the key.
    key: Vec<usize>,
    long_values: Option<&'a dyn LongValues>,
    lookup: RefCell<Lookup>,
    meta: RefCell<Meta>,
}

/// The internal columns of the last batch, whose memory the next one uses again.
struct Meta {
    branches: ColumnVector,
    seqs: ColumnVector,
    operations: ColumnVector,
}

impl Default for Meta {
    fn default() -> Meta {
        Meta {
            branches: ColumnVector::new(ColumnType::I32),
            seqs: ColumnVector::new(ColumnType::I64),
            operations: ColumnVector::new(ColumnType::I16),
        }
    }
}

/// What a lookup writes lookup keys into, kept for the next one.
#[derive(Default)]
struct Lookup {
    target: Vec<u8>,
    probe: Vec<u8>,
    /// The key of the lowest row found so far that is not below the target.
    best: Vec<u8>,
}

/// For each key column, and behind them for the sequence numbers, the one batch that a lookup has
/// decoded because its encoding cannot give one value alone.
type Decoded = Vec<Option<(usize, ColumnVector)>>;

/// One column of the block, its prelude checked against its entry.
struct Column<'r> {
    desc: &'r ColumnDesc,
    class: StorageClass,
    /// The column data.
    data: &'r [u8],
    /// Where it starts, from the start of the block.
    at: usize,
}

impl Column<'_> {
    fn encoding(&self) -> Result<&'static dyn Encoding> {
        by_id(self.desc.encoding)
    }

    fn corrupt(&self, what: &'static str) -> Error {
        corrupt(what, self.at as u64)
    }

    /// An error of a decoder, which counts from the start of the column data.
    fn moved(&self, error: Error) -> Error {
        offset_by(error, self.at)
    }

    fn view(&self) -> Result<ColumnView<'_>> {
        ColumnView::parse(self.data).map_err(|error| self.moved(error))
    }

    fn decode_batch(&self, batch: usize, out: &mut ColumnVector) -> Result<()> {
        self.encoding()?
            .decode_batch(self.data, batch, out)
            .map_err(|error| self.moved(error))
    }

    fn decode_one(&self, row: u32) -> Result<Value> {
        self.encoding()?
            .decode_one(self.data, row)
            .map_err(|error| self.moved(error))
    }

    /// A value as a decoder gives it, that of the storage class, as one of the column's type.
    fn logical(&self, stored: Value) -> Result<Value> {
        use ColumnType as T;
        let wrong = || self.corrupt("a value that is not one of the column's type");
        let text = |bytes: Box<[u8]>| {
            String::from_utf8(bytes.into_vec())
                .map(String::into_boxed_str)
                .map_err(|_| self.corrupt("text that is not UTF-8"))
        };
        let ty = self.desc.ty;
        Ok(match (ty, stored) {
            (_, Value::Null) => Value::Null,
            (T::Bool, value @ Value::Bool(_))
            | (T::I16, value @ Value::I16(_))
            | (T::I32, value @ Value::I32(_))
            | (T::I64, value @ Value::I64(_))
            | (T::F32, value @ Value::F32(_))
            | (T::F64, value @ Value::F64(_))
            | (T::Bytes, value @ Value::Bytes(_)) => value,
            (T::Decimal { .. }, value @ Value::Decimal(_)) if ty.accepts(&value) => value,
            (T::Date, Value::I32(v)) => Value::Date(v),
            (T::Time, Value::I64(v)) => Value::Time(v),
            (T::Timestamp, Value::I64(v)) => Value::Timestamp(v),
            (T::TimestampTz, Value::I64(v)) => Value::TimestampTz(v),
            (T::Text, Value::Bytes(bytes)) => Value::Text(text(bytes)?),
            (T::Json, Value::Bytes(bytes)) => Value::Json(text(bytes)?),
            (T::Numeric, Value::Bytes(bytes)) if order_part(&bytes).is_ok() => {
                Value::Numeric(bytes)
            }
            (
                T::Interval
                | T::Uuid
                | T::Vector { .. }
                | T::HalfVector { .. }
                | T::BitVector { .. },
                Value::Bytes(bytes),
            ) => {
                // The same way from bytes to values as a batch takes.
                let mut one = ColumnVector::new(ty);
                read_fixed(&mut one.data, &bytes, self.at)?;
                if one.len() != 1 {
                    return Err(wrong());
                }
                one.get(0)?
            }
            _ => return Err(wrong()),
        })
    }

    /// Value `index` of a decoded batch of this column, as [`Encoding::decode_one`] gives it. It
    /// is for the encodings of cold blocks, which cannot give one value alone.
    fn value_of(&self, values: &ColumnVector, index: usize) -> Result<Value> {
        if values.is_null(index) {
            return Ok(Value::Null);
        }
        if index >= values.len() {
            return Err(self.corrupt("a batch with too few values"));
        }
        let mut scratch = Vec::new();
        let bytes = stored_bytes(&values.data, index, &mut scratch)?;
        storage_value(self.class, bytes, self.at)
    }

    /// The stored value of a row. From an encoding that cannot give one alone it comes out of the
    /// row's batch, which stays in `cached` for the next row of a lookup.
    fn value_at(&self, row: u32, cached: &mut Option<(usize, ColumnVector)>) -> Result<Value> {
        if random_access(self.desc.encoding) {
            return self.decode_one(row);
        }
        let (batch, index) = (row as usize / BATCH_ROWS, row as usize % BATCH_ROWS);
        let values = match cached {
            Some((held, values)) if *held == batch => values,
            _ => {
                let mut values = ColumnVector::new(self.desc.ty);
                self.decode_batch(batch, &mut values)?;
                &mut cached.insert((batch, values)).1
            }
        };
        self.value_of(values, index)
    }

    /// What the frame of a column cannot check about a decoded batch.
    fn check_values(&self, batch: usize, values: &ColumnVector) -> Result<()> {
        match &values.data {
            ColumnData::Text(text) | ColumnData::Json(text) => {
                if !is_text(text) {
                    return Err(self.corrupt("text that is not UTF-8"));
                }
            }
            ColumnData::Numeric(numbers) => {
                for row in (0..numbers.len()).filter(|&row| !values.is_null(row)) {
                    if numbers.get(row).is_none_or(|n| order_part(n).is_err()) {
                        return Err(self.corrupt("a numeric that keeps other bytes"));
                    }
                }
            }
            ColumnData::Decimal(numbers) => {
                // As `ColumnType::accepts` says it, with the power of ten taken once.
                let limit = match self.desc.ty {
                    ColumnType::Decimal { precision, .. } => {
                        10u128.checked_pow(u32::from(precision)).unwrap_or(0)
                    }
                    _ => 0,
                };
                let bounds = self.encoding()?.decimal_bounds(self.data, batch);
                let within = bounds.is_some_and(|(low, high)| all_below(&[low, high], limit));
                if !within && !all_below(numbers, limit) {
                    return Err(self.corrupt("a decimal past its precision"));
                }
            }
            ColumnData::I64(seqs)
                // The highest bit of all of them together, which wide loops find.
                if self.desc.id == SEQ_COLUMN && seqs.iter().fold(0, |all, &seq| all | seq) < 0 =>
            {
                return Err(self.corrupt("a negative sequence number"));
            }
            ColumnData::I16(operations)
                if self.desc.id == OPERATION_COLUMN
                    && operations.iter().any(|&op| !matches!(op, 0 | 1)) =>
            {
                return Err(self.corrupt("an operation other than put and delete"));
            }
            _ => {}
        }
        Ok(())
    }
}

/// Whether a column holds values of this type, so that a batch of them can go into it. To compare it
/// with a new column of the type would take memory for every batch of text.
fn is_column_of(data: &ColumnData, ty: ColumnType) -> bool {
    use ColumnType as T;
    match data {
        ColumnData::Bool(_) => ty == T::Bool,
        ColumnData::I16(_) => ty == T::I16,
        ColumnData::I32(_) => ty == T::I32,
        ColumnData::I64(_) => ty == T::I64,
        ColumnData::F32(_) => ty == T::F32,
        ColumnData::F64(_) => ty == T::F64,
        ColumnData::Decimal(_) => matches!(ty, T::Decimal { .. }),
        ColumnData::Numeric(_) => ty == T::Numeric,
        ColumnData::Date(_) => ty == T::Date,
        ColumnData::Time(_) => ty == T::Time,
        ColumnData::Timestamp(_) => ty == T::Timestamp,
        ColumnData::TimestampTz(_) => ty == T::TimestampTz,
        ColumnData::Interval(_) => ty == T::Interval,
        ColumnData::Uuid(_) => ty == T::Uuid,
        ColumnData::Text(_) => ty == T::Text,
        ColumnData::Bytes(_) => ty == T::Bytes,
        ColumnData::Json(_) => ty == T::Json,
        ColumnData::Vector { dims, .. } => ty == T::Vector { dims: *dims },
        ColumnData::HalfVector { dims, .. } => ty == T::HalfVector { dims: *dims },
        ColumnData::BitVector { bits, .. } => ty == T::BitVector { bits: *bits },
    }
}

/// Whether every number is less than `limit` away from zero.
fn all_below(numbers: &[i128], limit: u128) -> bool {
    let Some(most) = i64::try_from(limit).ok().filter(|&limit| limit > 0) else {
        return numbers.iter().all(|number| number.unsigned_abs() < limit);
    };
    // A number that is has all its value in the lower half, so the halves are looked at one by one
    // and without a branch, which the compiler does for several numbers together.
    let most = most.cast_unsigned() - 1;
    let mut wrong = 0;
    for &number in numbers {
        let (low, high) = (number as i64, (number >> 64) as i64);
        wrong |= high ^ low >> 63;
        // From 0 to twice the most, when it is within.
        let moved = low.cast_unsigned().wrapping_add(most);
        wrong |= i64::from(moved > 2 * most);
    }
    wrong == 0
}

/// UTF-8 once over the bytes of all values, and then every value begins and ends on a letter,
/// which it does wherever it is cut when all of them are ASCII.
fn is_text(values: &VarBytes) -> bool {
    let (bytes, mut offsets) = (&values.bytes, values.offsets.iter());
    if bytes.is_ascii() {
        let last = offsets.fold(0, |last, &offset| last.max(offset));
        return last as usize <= bytes.len();
    }
    // As `str::is_char_boundary` says it: the end, or a byte that no letter goes on with.
    let starts = |offset: usize| match bytes.get(offset) {
        Some(&byte) => !(0x80..0xC0).contains(&byte),
        None => offset == bytes.len(),
    };
    utf8::is_utf8(bytes) && offsets.all(|&offset| starts(offset as usize))
}

fn needs_source() -> Error {
    Error::InvalidArgument("long value needs a source".into())
}

/// Appends the long value at `at` to `out` and checks that it is as long as its reference says.
/// `column` is where the column that holds it starts.
fn fetch(source: &dyn LongValues, at: &LongRef, column: usize, out: &mut Vec<u8>) -> Result<()> {
    let start = out.len();
    source.append(at, out)?;
    if out.len().checked_sub(start) == Some(at.value_len as usize) {
        Ok(())
    } else {
        Err(corrupt(
            "a long value of another length than its reference says",
            column as u64,
        ))
    }
}

/// The length of each of the 1,024 slots at the start of a batch of variable length (7.1).
fn lengths_of(view: &ColumnView<'_>, batch: usize) -> Result<[u32; SLOTS]> {
    let at = view.batch_offset(batch);
    let mut lengths = [0; SLOTS];
    if view.encoding() == EncodingId::SQUEEZED_TEXT {
        squeezed_lengths(view, batch, &mut lengths)?;
        return Ok(lengths);
    }
    let packed =
        Packed::<u32>::parse(view.batch(batch)?, false).map_err(|error| offset_by(error, at))?;
    packed.unpack(&mut lengths)?;
    Ok(lengths)
}

/// The sum of the first `rows` lengths, held to what a batch may decode to.
fn sum_of(lengths: &[u32], rows: usize) -> usize {
    lengths
        .iter()
        .take(rows)
        .fold(0, |sum: usize, &len| sum.saturating_add(len as usize))
        .min(MAX_BATCH_BYTES)
}

/// At most how many bytes of values a batch of variable length decodes to, and the bytes that
/// its decoder holds besides them. It reads lengths, codes and headers, and no value.
fn value_bytes(column: &Column<'_>, view: &ColumnView<'_>, batch: usize) -> Result<(usize, usize)> {
    let rows = view.batch_rows(batch);
    Ok(match column.desc.encoding {
        EncodingId::CONSTANT => {
            let present = rows.filter(|&row| !view.is_null(row)).count();
            let bytes = view.shared().len().saturating_mul(present);
            (bytes.min(MAX_BATCH_BYTES), 0)
        }
        // A code stands for at most 8 bytes.
        EncodingId::FSST => {
            let codes = sum_of(&lengths_of(view, batch)?, rows.len());
            let bytes = codes.saturating_mul(MAX_SYMBOL_BYTES);
            (bytes.min(MAX_BATCH_BYTES), 0)
        }
        EncodingId::DICTIONARY | EncodingId::SQUEEZED_DICT => dictionary_bytes(view, batch)?,
        // Plain and the forms of zstd say the length of every value.
        _ => (sum_of(&lengths_of(view, batch)?, rows.len()), 0),
    })
}

/// [`value_bytes`] for a dictionary: the length of each entry, as often as a code of the batch
/// asks for it.
fn dictionary_bytes(view: &ColumnView<'_>, batch: usize) -> Result<(usize, usize)> {
    let entries = ColumnView::parse(view.shared())?;
    let count = entries.rows();
    let coded = entries.encoding() == EncodingId::FSST;
    let squeezed = entries.encoding() == EncodingId::SQUEEZED_TEXT;
    if count > MAX_DICT_ENTRIES || !(coded || squeezed || entries.encoding() == EncodingId::PLAIN) {
        return Err(corrupt("dictionary entries that cannot be", 0));
    }
    let factor = if coded { MAX_SYMBOL_BYTES } else { 1 };

    let at = view.batch_offset(batch);
    let mut codes = [0; SLOTS];
    read_codes(view, batch, &mut codes)?;
    // As the decoder does, only the batches of entries that a code asks for are read.
    let mut lengths: Vec<Option<[u32; SLOTS]>> = vec![None; entries.batches()];
    let mut bytes: usize = 0;
    // The decoder holds the squeezed entries of a batch that is asked for whole.
    let mut entry_bytes: usize = 0;
    for (row, &code) in view.batch_rows(batch).zip(&codes) {
        if view.is_null(row) {
            continue;
        }
        let no_entry = || corrupt("a code past the dictionary's entries", at as u64);
        let code = usize::from(code);
        let (part, index) = (code / BATCH_ROWS, code % BATCH_ROWS);
        let cached = lengths.get_mut(part).filter(|_| code < count);
        let cached = cached.ok_or_else(no_entry)?;
        let slots = match cached {
            Some(slots) => slots,
            None => {
                let slots = cached.insert(lengths_of(&entries, part)?);
                if squeezed {
                    let rows = entries.batch_rows(part).len();
                    entry_bytes = entry_bytes.saturating_add(sum_of(slots, rows));
                }
                slots
            }
        };
        let len = slots.get(index).ok_or_else(no_entry)?;
        bytes = bytes.saturating_add((*len as usize).saturating_mul(factor));
    }
    // The decoder keeps a slice, a size and 17 bytes for each entry, and this kept the lengths.
    let kept = 56 * count + size_of::<[u32; SLOTS]>() * lengths.len();
    let kept = kept.saturating_add(entry_bytes);
    Ok((bytes.min(MAX_BATCH_BYTES), kept))
}

/// At most what the decoder of a squeezed column holds besides its values: a part that was a frame,
/// the numbers of a batch and, for a dictionary of values of a fixed width, its entries.
fn squeezed_bytes(column: &Column<'_>, view: &ColumnView<'_>) -> Result<usize> {
    const PART_AND_NUMBERS: usize = 32 << 10;
    let entries = match column.class.stored_width() {
        Some(width) if column.desc.encoding == EncodingId::SQUEEZED_DICT => {
            let entries = ColumnView::parse(view.shared()).map_err(|error| column.moved(error))?;
            // All of them, and one batch as it is decoded and written out.
            width.saturating_mul(entries.rows().min(MAX_DICT_ENTRIES) + 3 * BATCH_ROWS)
        }
        _ => 0,
    };
    Ok(PART_AND_NUMBERS.saturating_add(entries))
}

impl<'a> BlockReader<'a> {
    /// Checks the block at the start of `bytes`, which may go on behind it, and reads its
    /// header; it decodes no column. `scratch` holds the body of a sealed block. A block of
    /// another kind than data is `InvalidArgument`.
    pub fn open(
        bytes: &'a [u8],
        opener: Option<&dyn Opener>,
        scratch: &'a mut Vec<u8>,
    ) -> Result<BlockReader<'a>> {
        let block = open_block(bytes, opener, scratch)?;
        if block.header.kind != KIND_DATA {
            return Err(Error::InvalidArgument(
                "a block that is not a data block".into(),
            ));
        }
        let header = BlockHeader::parse(block.body, block.header.header_len)?;
        let classes = header
            .columns
            .iter()
            .map(|desc| StorageClass::of_type(desc.ty))
            .collect::<Result<Vec<_>>>()?;
        // The header has checked that each place of the key has one column.
        let mut key = vec![0; usize::from(header.key_columns)];
        for (place, desc) in header.columns.iter().enumerate() {
            let position = usize::from(desc.key_position).checked_sub(1);
            if let Some(slot) = position.and_then(|position| key.get_mut(position)) {
                *slot = place;
            }
        }
        Ok(BlockReader {
            header,
            body: block.body,
            classes,
            key,
            long_values: None,
            lookup: RefCell::default(),
            meta: RefCell::default(),
        })
    }

    pub fn header(&self) -> &BlockHeader {
        &self.header
    }

    /// The internal columns of one batch. On an error `out` is left empty.
    pub fn read_meta(&self, batch: usize, out: &mut Vec<RowMeta>) -> Result<()> {
        out.clear();
        self.check_batch(batch)?;
        let mut kept = self.meta.borrow_mut();
        let Meta {
            branches,
            seqs,
            operations,
        } = &mut *kept;
        let row = (batch * BATCH_ROWS) as u32;
        let one_branch = self.one_value(BRANCH_AT, row)?;
        let one_operation = self.one_value(OPERATION_AT, row)?;
        let all = [
            (BRANCH_AT, &mut *branches, one_branch.is_some()),
            (SEQ_AT, &mut *seqs, false),
            (OPERATION_AT, &mut *operations, one_operation.is_some()),
        ];
        for (place, values, known) in all {
            if !known {
                let column = self.column(place)?;
                column.decode_batch(batch, values)?;
                column.check_values(batch, values)?;
            }
        }
        // Most blocks have one branch, and only rows that were put.
        if let (Some(Value::I32(branch)), Some(Value::I16(0)), ColumnData::I64(seqs)) =
            (&one_branch, &one_operation, &seqs.data)
        {
            let branch = BranchId(branch.cast_unsigned());
            out.extend(seqs.iter().map(|&seq| RowMeta {
                branch,
                seq: Seq(seq.cast_unsigned()),
                op: RowOp::Put,
            }));
            return Ok(());
        }
        for (place, values, known) in [
            (BRANCH_AT, &mut *branches, one_branch.is_some()),
            (OPERATION_AT, &mut *operations, one_operation.is_some()),
        ] {
            if known {
                let column = self.column(place)?;
                column.decode_batch(batch, values)?;
                column.check_values(batch, values)?;
            }
        }
        let (ColumnData::I32(branches), ColumnData::I64(seqs), ColumnData::I16(operations)) =
            (&branches.data, &seqs.data, &operations.data)
        else {
            return Err(corrupt("internal columns of other types", 0));
        };
        let rows = branches.iter().zip(seqs).zip(operations);
        out.extend(rows.map(|((&branch, &seq), &operation)| RowMeta {
            branch: BranchId(branch.cast_unsigned()),
            seq: Seq(seq.cast_unsigned()),
            op: if operation == 0 {
                RowOp::Put
            } else {
                RowOp::Delete
            },
        }));
        Ok(())
    }

    /// The value of every row of the batch that starts at `row`, when the encoding of the column
    /// says that there is one.
    fn one_value(&self, place: usize, row: u32) -> Result<Option<Value>> {
        let column = self.column(place)?;
        if column.desc.encoding == EncodingId::CONSTANT {
            column.decode_one(row).map(Some)
        } else {
            Ok(None)
        }
    }

    /// One batch of one column, as the column's type. A column that the block does not have is
    /// `NotFound`, as the block may be older than the column; a batch past the last is
    /// `InvalidArgument`. On an error `out` is left empty.
    ///
    /// The memory it takes is at most [`BlockReader::decoded_bytes`].
    pub fn read_batch(&self, column: ColumnId, batch: usize, out: &mut ColumnVector) -> Result<()> {
        out.clear();
        let place = self.place(column)?;
        self.check_batch(batch)?;
        let column = self.column(place)?;
        if !is_column_of(&out.data, column.desc.ty) {
            *out = ColumnVector::new(column.desc.ty);
        }
        let result = self
            .decode_with_long_values(&column, batch, out)
            .and_then(|()| column.check_values(batch, out));
        if result.is_err() {
            out.clear();
        }
        result
    }

    /// One value, as the column's type.
    pub fn read_value(&self, column: ColumnId, row: u32) -> Result<Value> {
        let place = self.place(column)?;
        self.check_row(row)?;
        let column = self.column(place)?;
        if let Some(at) = self.long_ref_of(&column, row)? {
            let source = self.long_values.ok_or_else(needs_source)?;
            let mut value = Vec::new();
            fetch(source, &at, column.at, &mut value)?;
            return column.logical(Value::Bytes(value.into_boxed_slice()));
        }
        let stored = if random_access(column.desc.encoding) {
            column.decode_one(row)?
        } else {
            let mut values = ColumnVector::new(column.desc.ty);
            column.decode_batch(row as usize / BATCH_ROWS, &mut values)?;
            column.value_of(&values, row as usize % BATCH_ROWS)?
        };
        let value = column.logical(stored)?;
        match (column.desc.id, &value) {
            (SEQ_COLUMN, Value::I64(seq)) if *seq < 0 => {
                Err(column.corrupt("a negative sequence number"))
            }
            (OPERATION_COLUMN, Value::I16(operation)) if !matches!(operation, 0 | 1) => {
                Err(column.corrupt("an operation other than put and delete"))
            }
            _ => Ok(value),
        }
    }

    /// The row of the newest version of the key that is not above `max_seq`, delete or not.
    ///
    /// `key` has one value for each key column of the block, in the order of the key. Another
    /// number of values, a value of another type or a key over `MAX_KEY_BYTES` is
    /// `InvalidArgument`.
    pub fn find(&self, branch: BranchId, key: &[Value], max_seq: Seq) -> Result<Option<u32>> {
        let mut lookup = self.lookup.borrow_mut();
        let Lookup {
            target,
            probe,
            best,
        } = &mut *lookup;
        self.target_key(branch, key, max_seq, target)?;

        // The last batch whose batch key is at or below the target. That of batch 0 is empty.
        let (mut low, mut high) = (1, self.header.batches());
        while low < high {
            let middle = low + (high - low) / 2;
            let batch_key = self.header.batch_keys.get(middle);
            if batch_key.is_some_and(|key| keycmp::compare(key, target) != Ordering::Greater) {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        let batch = low.saturating_sub(1);

        // The first row of the batch at or above the target. At most 11 rows are looked at,
        // whatever order a damaged block has them in.
        let rows = self.header.rows as usize;
        let first = batch * BATCH_ROWS;
        let count = rows.saturating_sub(first).min(BATCH_ROWS);
        let mut decoded: Decoded = vec![None; self.key.len() + 1];
        let (mut low, mut high) = (0, count);
        while low < high {
            let middle = low + (high - low) / 2;
            self.row_key(first + middle, probe, &mut decoded)?;
            if keycmp::compare(probe, target) == Ordering::Less {
                low = middle + 1;
            } else {
                high = middle;
                std::mem::swap(probe, best);
            }
        }
        let candidate = first + low;
        if low == count {
            // Every row of the batch is below. The next batch starts above the target.
            if candidate >= rows {
                return Ok(None);
            }
            self.row_key(candidate, best, &mut decoded)?;
        }

        // The branch and the key are all but the seq. A damaged block may also offer a row
        // below the target, which is a version above `max_seq`.
        let shared = target.len() - SEQ_BYTES;
        let found = best.len() == target.len()
            && best.get(..shared) == target.get(..shared)
            && keycmp::compare(best, target) != Ordering::Less;
        Ok(found.then_some(candidate as u32))
    }

    /// Where long values come from. Without it, reading one is an error, never an empty value.
    pub fn with_long_values(self, source: &'a dyn LongValues) -> BlockReader<'a> {
        BlockReader {
            long_values: Some(source),
            ..self
        }
    }

    /// Where the long value of a row lies, or `None` when the row holds it in the block. It
    /// reads nothing outside the block.
    pub fn long_ref(&self, column: ColumnId, row: u32) -> Result<Option<LongRef>> {
        let place = self.place(column)?;
        self.check_row(row)?;
        self.long_ref_of(&self.column(place)?, row)
    }

    /// At most the memory that [`BlockReader::read_batch`] takes for this batch at any moment,
    /// from headers, lengths and codes alone, so that the caller can reserve it. It does not
    /// count what a [`LongValues`] source takes for itself, or the zstd context that a thread
    /// keeps.
    ///
    /// The values are counted three times: a `Vec` that grows holds its old and its new bytes
    /// while it moves them. To that come what the decoder holds meanwhile and, for long values,
    /// the batch as it was before they were put in.
    pub fn decoded_bytes(&self, column: ColumnId, batch: usize) -> Result<usize> {
        let place = self.place(column)?;
        self.check_batch(batch)?;
        let column = self.column(place)?;
        let view = column.view()?;
        let rows = view.batch_rows(batch).len();
        // A bitmap starts at 4 words and doubles.
        let validity = 24 * rows.div_ceil(64).max(4);

        let (mut held, mut besides) = match column.class.stored_width() {
            // The run-length and dictionary decoders hold the values of fixed width once more,
            // and the constant one up to 4 KiB of copies.
            Some(width) => {
                let values = rows.saturating_mul(width);
                (values, values.saturating_add(width))
            }
            None => {
                let (values, besides) =
                    value_bytes(&column, &view, batch).map_err(|error| column.moved(error))?;
                (values.saturating_add(4 * (rows + 1)), besides)
            }
        };
        if cold_only(column.desc.encoding) {
            besides = besides.saturating_add(squeezed_bytes(&column, &view)?);
        }
        // Emptying the values of the null rows copies a column of variable length.
        if column.class == StorageClass::Bytes && view.nulls() > 0 {
            besides = besides.saturating_add(held.saturating_mul(3));
        }

        if column.desc.long_values > 0 {
            let table = self.long_table(&column)?;
            let first = batch * BATCH_ROWS;
            let (mut total, mut largest): (usize, usize) = (0, 0);
            for (row, at) in &table {
                if (first..first + rows).contains(&(*row as usize)) {
                    total = total.saturating_add(at.value_len as usize);
                    largest = largest.max(at.value_len as usize);
                }
            }
            // The table, the batch as decoded, and one value on its way to its place.
            besides = besides
                .saturating_add(64 * table.len())
                .saturating_add(held.saturating_mul(2))
                .saturating_add(largest.saturating_mul(2));
            held = held.saturating_add(total);
        }
        Ok(held
            .saturating_mul(3)
            .saturating_add(besides)
            .saturating_add(validity)
            // Symbol tables and other small things of a fixed size.
            .saturating_add(8 << 10))
    }

    /// The place of a column in the header.
    fn place(&self, id: ColumnId) -> Result<usize> {
        self.header
            .columns
            .iter()
            .position(|desc| desc.id == id)
            .ok_or(Error::NotFound { what: "column" })
    }

    fn check_batch(&self, batch: usize) -> Result<()> {
        let batches = self.header.batches();
        if batch < batches {
            return Ok(());
        }
        Err(Error::InvalidArgument(format!(
            "batch {batch} is past the {batches} batches"
        )))
    }

    fn check_row(&self, row: u32) -> Result<()> {
        let rows = self.header.rows;
        if row < rows {
            return Ok(());
        }
        Err(Error::InvalidArgument(format!(
            "row {row} is past the {rows} rows"
        )))
    }

    /// The column at `place`, whose prelude must say what its entry says (5.1).
    fn column(&self, place: usize) -> Result<Column<'_>> {
        let (Some(desc), Some(&class)) = (self.header.columns.get(place), self.classes.get(place))
        else {
            return Err(Error::NotFound { what: "column" });
        };
        let at = OPEN_HEADER_BYTES + desc.offset as usize;
        let data = self
            .body
            .get(desc.offset as usize..)
            .and_then(|rest| rest.get(..desc.length as usize))
            .ok_or_else(|| corrupt("column data that passes the body", at as u64))?;
        let agrees = data.first_chunk::<PRELUDE_BYTES>().is_some_and(|prelude| {
            u16_at(prelude, 0) == desc.encoding.0
                && prelude[2] == class.tag()
                && u32_at(prelude, 4) == class.value_width()
                && u32_at(prelude, 8) == self.header.rows
                && u32_at(prelude, 12) == desc.stats.nulls
        });
        if !agrees {
            return Err(corrupt(
                "column data that does not agree with its column entry",
                at as u64,
            ));
        }
        Ok(Column {
            desc,
            class,
            data,
            at,
        })
    }

    /// The long value table of a column, its rows rising.
    fn long_table(&self, column: &Column<'_>) -> Result<Vec<(u32, LongRef)>> {
        let desc = column.desc;
        if desc.long_values == 0 {
            return Ok(Vec::new());
        }
        let start = round8(desc.offset as usize + desc.length as usize);
        let bytes = self.body.get(start..).unwrap_or_default();
        read_long_table(
            bytes,
            desc.long_values,
            self.header.rows,
            desc.id,
            self.header.table,
        )
        .map_err(|error| offset_by(error, OPEN_HEADER_BYTES + start))
    }

    fn long_ref_of(&self, column: &Column<'_>, row: u32) -> Result<Option<LongRef>> {
        if column.desc.long_values == 0 {
            return Ok(None);
        }
        let table = self.long_table(column)?;
        let Ok(found) = table.binary_search_by_key(&row, |&(row, _)| row) else {
            return Ok(None);
        };
        if column.view()?.is_null(row as usize) {
            return Err(column.corrupt("a long value in a row that is null"));
        }
        Ok(table.get(found).map(|&(_, at)| at))
    }

    /// One batch, with its long values in the place of the empty values that stand for them.
    ///
    /// The values are put together in `out`, whose memory a caller that decodes many batches has
    /// already paid for. It grows with what the source gives, not with what the table says.
    fn decode_with_long_values(
        &self,
        column: &Column<'_>,
        batch: usize,
        out: &mut ColumnVector,
    ) -> Result<()> {
        let table = self.long_table(column)?;
        let first = batch * BATCH_ROWS;
        let from = table.partition_point(|&(row, _)| (row as usize) < first);
        let to = table.partition_point(|&(row, _)| (row as usize) < first + BATCH_ROWS);
        let here = table.get(from..to).unwrap_or_default();
        if here.is_empty() {
            return column.decode_batch(batch, out);
        }
        let source = self.long_values.ok_or_else(needs_source)?;
        let mut left = here.iter();
        let mut put = |values: &mut VarBytes| -> Result<()> {
            let (_, at) = left.next().ok_or_else(needs_source)?;
            // Straight behind the values in front of it, where a push would copy it once more.
            // What an offset cannot reach is refused before memory is taken.
            let end = values.bytes.len() as u64 + u64::from(at.value_len);
            let end = u32::try_from(end)
                .map_err(|_| Error::InvalidArgument("over 4 GB of bytes in one column".into()))?;
            fetch(source, at, column.at, &mut values.bytes)?;
            values.offsets.push(end);
            Ok(())
        };

        let rows: Vec<usize> = here.iter().map(|&(row, _)| row as usize - first).collect();
        if column.desc.encoding == EncodingId::FSST {
            // An error of the source does not count from where the column starts.
            let mut failed = None;
            let decoded = fsst::decode_around(column.data, batch, &rows, out, |_, values| {
                put(values).inspect_err(|error| failed = Some(error.clone()))
            });
            return decoded.map_err(|error| failed.unwrap_or_else(|| column.moved(error)));
        }
        column.decode_batch(batch, out)?;
        let present = out.validity.clone();
        let is_null = |row| present.as_ref().is_some_and(|present| !present.get(row));
        let whole = as_bytes_mut(&mut out.data)?;
        let held = whole.clone();
        whole.clear();
        let mut long = rows.iter().peekable();
        for row in 0..held.len() {
            let stand_in = held.get(row).unwrap_or_default();
            if long.next_if(|&&long| long == row).is_none() {
                whole.push(stand_in)?;
                continue;
            }
            if is_null(row) || !stand_in.is_empty() {
                return Err(column.corrupt("a long value where no empty value stands"));
            }
            put(whole)?;
        }
        Ok(())
    }

    /// Writes the lookup key to search for: the branch, the key and `max_seq` inverted (11.3).
    fn target_key(
        &self,
        branch: BranchId,
        key: &[Value],
        max_seq: Seq,
        out: &mut Vec<u8>,
    ) -> Result<()> {
        if key.len() != self.key.len() {
            return Err(Error::InvalidArgument(format!(
                "a key of {} columns in a block whose key has {}",
                key.len(),
                self.key.len()
            )));
        }
        out.clear();
        out.extend_from_slice(&branch.0.to_be_bytes());
        for (&place, value) in self.key.iter().zip(key) {
            let desc = self.header.columns.get(place);
            let Some(desc) = desc.filter(|desc| desc.ty.accepts(value)) else {
                return Err(Error::InvalidArgument(
                    "a key value of another type than its column".into(),
                ));
            };
            encode_key(std::slice::from_ref(value), &[desc.descending], out)?;
            if out.len() > BRANCH_BYTES + MAX_KEY_BYTES {
                return Err(Error::InvalidArgument(format!(
                    "the key is over {MAX_KEY_BYTES} bytes"
                )));
            }
        }
        out.extend_from_slice(&(!max_seq.0).to_be_bytes());
        Ok(())
    }

    /// Writes the lookup key of a row (4.5) into `out`.
    fn row_key(&self, row: usize, out: &mut Vec<u8>, decoded: &mut Decoded) -> Result<()> {
        out.clear();
        let row = row as u32;
        let branches = self.column(BRANCH_AT)?;
        let Value::I32(branch) = branches.decode_one(row)? else {
            return Err(branches.corrupt("a branch that is not a number"));
        };
        out.extend_from_slice(&branch.cast_unsigned().to_be_bytes());

        let mut decoded = decoded.iter_mut();
        for (&place, cached) in self.key.iter().zip(decoded.by_ref()) {
            let column = self.column(place)?;
            let value = column.logical(column.value_at(row, cached)?)?;
            encode_key(std::slice::from_ref(&value), &[column.desc.descending], out)
                .map_err(|_| column.corrupt("a value that no key holds"))?;
            if out.len() > BRANCH_BYTES + MAX_KEY_BYTES {
                return Err(column.corrupt("a row whose key is too long"));
            }
        }

        let seqs = self.column(SEQ_AT)?;
        let seq = match decoded.next() {
            Some(cached) => seqs.value_at(row, cached)?,
            None => seqs.decode_one(row)?,
        };
        match seq {
            Value::I64(seq) if seq >= 0 => {
                out.extend_from_slice(&(!seq.cast_unsigned()).to_be_bytes());
                Ok(())
            }
            _ => Err(seqs.corrupt("a negative sequence number")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::{BRANCH_COLUMN, KIND_LONG_VALUE, Temperature};
    use crate::header::{BlockParts, ColumnPart, assemble, frame_block};
    use crate::longvalue::{decode_long, encode_long};
    use crate::stats::{ColumnStats, column_stats};
    use base::TableId;
    use base::numeric::{NumericParts, NumericSign};

    const TABLE: TableId = TableId(7);
    const ID: ColumnId = ColumnId(1);
    const NAME: ColumnId = ColumnId(2);

    fn column(ty: ColumnType, values: &[Value]) -> ColumnVector {
        let mut column = ColumnVector::new(ty);
        for value in values {
            column.push(value).unwrap();
        }
        column
    }

    fn encoded(encoding: EncodingId, values: &ColumnVector) -> Vec<u8> {
        let mut data = Vec::new();
        by_id(encoding).unwrap().encode(values, &mut data).unwrap();
        data
    }

    /// A column whose data is `values` in `encoding`.
    fn part(
        id: ColumnId,
        ty: ColumnType,
        encoding: EncodingId,
        values: &ColumnVector,
    ) -> ColumnPart {
        ColumnPart {
            id,
            ty,
            key_position: u8::from(id == ID),
            descending: false,
            encoding,
            stats: column_stats(ty, values).unwrap(),
            data: encoded(encoding, values),
            long_values: Vec::new(),
        }
    }

    #[test]
    fn a_decimal_is_held_to_its_precision_at_both_ends() {
        let limits = [1, 10, 10u128.pow(18), 1 << 62, (1 << 63) - 1, 1 << 63];
        for limit in limits.into_iter().chain([10u128.pow(19), 10u128.pow(38)]) {
            let limit_signed = limit as i128;
            for good in [0, limit_signed - 1, 1 - limit_signed] {
                assert!(all_below(&[0, good, 0], limit), "{good} under {limit}");
            }
            let others = [
                i128::MIN,
                i128::MAX,
                1 << 64,
                -(1 << 64),
                i128::from(u64::MAX),
            ];
            let others = others.into_iter().filter(|n| n.unsigned_abs() >= limit);
            for bad in others.chain([limit_signed, -limit_signed]) {
                assert!(!all_below(&[0, bad, 0], limit), "{bad} under {limit}");
            }
        }
        assert!(all_below(&[], 0));
        assert!(!all_below(&[0], 0));
    }

    fn ids(rows: usize) -> Vec<Value> {
        (0..rows).map(|row| Value::I32(row as i32 * 2)).collect()
    }

    /// Rows of one batch on branch 1 with the keys 0, 2, 4 and so on and `value` behind them.
    fn parts_of(value: ColumnPart, rows: usize) -> BlockParts {
        use ColumnType as T;
        let mut batch_keys = VarBytes::new();
        batch_keys.push(&[]).unwrap();
        let branch = column(T::I32, &vec![Value::I32(1); rows]);
        let seq = column(T::I64, &vec![Value::I64(3); rows]);
        let operation = column(T::I16, &vec![Value::I16(0); rows]);
        BlockParts {
            table: TABLE,
            schema_version: 1,
            temperature: Temperature::Hot,
            key_columns: 1,
            rows: rows as u32,
            min_seq: Seq(3),
            max_seq: Seq(3),
            deletes: 0,
            batch_keys,
            columns: vec![
                part(BRANCH_COLUMN, T::I32, EncodingId::RAW, &branch),
                part(SEQ_COLUMN, T::I64, EncodingId::RAW, &seq),
                part(OPERATION_COLUMN, T::I16, EncodingId::RAW, &operation),
                part(ID, T::I32, EncodingId::RAW, &column(T::I32, &ids(rows))),
                value,
            ],
        }
    }

    fn block_of(value: ColumnPart, rows: usize) -> Vec<u8> {
        assemble(&parts_of(value, rows), None).unwrap()
    }

    fn texts(values: &[&str]) -> ColumnVector {
        let values: Vec<Value> = values.iter().map(|&v| Value::Text(v.into())).collect();
        column(ColumnType::Text, &values)
    }

    fn corrupt_what(error: Error) -> String {
        match error {
            Error::Corrupt { what, .. } => what.to_string(),
            other => panic!("expected Corrupt, got {other}"),
        }
    }

    /// A column of text whose bytes are `pieces`, whatever they are.
    fn raw_text(pieces: &[&[u8]]) -> ColumnVector {
        let mut bytes = VarBytes::new();
        for piece in pieces {
            bytes.push(piece).unwrap();
        }
        ColumnVector {
            data: ColumnData::Text(bytes),
            validity: None,
        }
    }

    /// `read_batch` and `read_value` of row `row` both refuse the text, and `out` is empty.
    fn assert_not_text(block: &[u8], row: u32) {
        let mut scratch = Vec::new();
        let reader = BlockReader::open(block, None, &mut scratch).unwrap();
        let mut out = texts(&["from an earlier read"]);
        let error = reader.read_batch(NAME, 0, &mut out).unwrap_err();
        assert_eq!(corrupt_what(error), "text that is not UTF-8");
        assert_eq!(out.len(), 0);
        let error = reader.read_value(NAME, row).unwrap_err();
        assert_eq!(corrupt_what(error), "text that is not UTF-8");
    }

    #[test]
    fn text_that_is_not_utf8_is_corrupt() {
        let encodings = [
            EncodingId::PLAIN,
            EncodingId::DICTIONARY,
            EncodingId::FSST,
            EncodingId::ZSTD,
        ];
        for encoding in encodings {
            let broken = raw_text(&[b"ant", b"b\xff", b"cat"]);
            let block = block_of(part(NAME, ColumnType::Text, encoding, &broken), 3);
            assert_not_text(&block, 1);
            // The bytes of all values are text, and a value still ends inside a letter.
            let split = raw_text(&[b"ant", b"\xc3", b"\xa9"]);
            let block = block_of(part(NAME, ColumnType::Text, encoding, &split), 3);
            assert_not_text(&block, 1);
        }
    }

    /// The chunk blocks of long values, one value after another.
    struct Store {
        stored: Vec<u8>,
        /// A read of this offset fails.
        lost: Option<u64>,
    }

    impl LongValues for Store {
        fn read(&self, at: &LongRef, out: &mut Vec<u8>) -> Result<()> {
            if self.lost == Some(at.offset) {
                return Err(Error::NotFound { what: "long value" });
            }
            let start = at.offset as usize;
            let stored = &self.stored[start..start + at.stored_len as usize];
            decode_long(stored, None, at, out)
        }
    }

    /// A block whose rows 1 and 2 hold the two long values of the returned store.
    fn block_with_long_values(values: [&str; 2]) -> (Vec<u8>, Store, [LongRef; 2]) {
        let mut stored = Vec::new();
        let refs = values.map(|value| {
            encode_long(
                value.as_bytes(),
                NAME,
                TABLE,
                Temperature::Hot,
                None,
                &mut stored,
            )
            .unwrap()
        });
        let mut name = part(
            NAME,
            ColumnType::Text,
            EncodingId::PLAIN,
            &texts(&["ant", "", "", "dog"]),
        );
        name.long_values = vec![(1, refs[0]), (2, refs[1])];
        (block_of(name, 4), Store { stored, lost: None }, refs)
    }

    #[test]
    fn a_long_value_needs_a_source() {
        let (one, two) = ("bee ".repeat(3_000), "cat ".repeat(5_000));
        let (block, store, refs) = block_with_long_values([&one, &two]);
        let mut scratch = Vec::new();
        let reader = BlockReader::open(&block, None, &mut scratch).unwrap();
        assert_eq!(reader.long_ref(NAME, 1).unwrap(), Some(refs[0]));
        assert_eq!(reader.long_ref(NAME, 2).unwrap(), Some(refs[1]));
        assert_eq!(reader.long_ref(NAME, 3).unwrap(), None);
        assert_eq!(reader.long_ref(ID, 1).unwrap(), None);

        let needs = |error| matches!(error, Error::InvalidArgument(what) if what == "long value needs a source");
        assert!(needs(reader.read_value(NAME, 1).unwrap_err()));
        let mut out = ColumnVector::new(ColumnType::Text);
        assert!(needs(reader.read_batch(NAME, 0, &mut out).unwrap_err()));
        assert_eq!(out.len(), 0);
        // A value that the block holds needs none.
        assert_eq!(
            reader.read_value(NAME, 3).unwrap(),
            Value::Text("dog".into())
        );

        let reader = reader.with_long_values(&store);
        let whole = texts(&["ant", &one, &two, "dog"]);
        reader.read_batch(NAME, 0, &mut out).unwrap();
        assert_eq!(out, whole);
        assert_eq!(
            reader.read_value(NAME, 2).unwrap(),
            Value::Text(two.as_str().into())
        );
        assert!(out.heap_bytes() <= reader.decoded_bytes(NAME, 0).unwrap());
    }

    /// A source that says more or less than the reference did.
    struct Other(&'static [u8]);

    impl LongValues for Other {
        fn read(&self, _at: &LongRef, out: &mut Vec<u8>) -> Result<()> {
            out.clear();
            out.extend_from_slice(self.0);
            Ok(())
        }
    }

    #[test]
    fn a_long_value_of_another_length_or_not_text_is_corrupt() {
        let (block, _, _) = block_with_long_values(["ab", "cd"]);
        for (source, what) in [
            (
                Other(b"abc"),
                "a long value of another length than its reference says",
            ),
            (Other(b"a\xff"), "text that is not UTF-8"),
        ] {
            let mut scratch = Vec::new();
            let reader = BlockReader::open(&block, None, &mut scratch)
                .unwrap()
                .with_long_values(&source);
            let mut out = ColumnVector::new(ColumnType::Text);
            let error = reader.read_batch(NAME, 0, &mut out).unwrap_err();
            assert_eq!(corrupt_what(error), what);
            assert_eq!(out.len(), 0);
            let error = reader.read_value(NAME, 1).unwrap_err();
            assert_eq!(corrupt_what(error), what);
        }
    }

    #[test]
    fn out_is_empty_after_an_error_in_the_middle_of_a_batch() {
        // The second long value of the batch is gone, after the first is in its place.
        let (block, mut store, refs) = block_with_long_values(["one", "two"]);
        store.lost = Some(refs[1].offset);
        let mut scratch = Vec::new();
        let reader = BlockReader::open(&block, None, &mut scratch)
            .unwrap()
            .with_long_values(&store);
        let mut out = texts(&["from an earlier read"]);
        let error = reader.read_batch(NAME, 0, &mut out).unwrap_err();
        assert_eq!(error, Error::NotFound { what: "long value" });
        assert_eq!(out, ColumnVector::new(ColumnType::Text));

        // Every value of fixed width but one in the middle keeps the precision.
        let ty = ColumnType::Decimal {
            precision: 3,
            scale: 0,
        };
        let good = column(ty, &[1, 2, 3, 4].map(Value::Decimal));
        let mut bad = good.clone();
        let ColumnData::Decimal(numbers) = &mut bad.data else {
            panic!("a decimal column");
        };
        numbers[2] = 1_000;
        let mut value = part(NAME, ty, EncodingId::RAW, &good);
        value.data = encoded(EncodingId::RAW, &bad);
        let block = block_of(value, 4);
        let mut scratch = Vec::new();
        let reader = BlockReader::open(&block, None, &mut scratch).unwrap();
        let mut out = ColumnVector::new(ty);
        let error = reader.read_batch(NAME, 0, &mut out).unwrap_err();
        assert_eq!(corrupt_what(error), "a decimal past its precision");
        assert_eq!(out, ColumnVector::new(ty));
        assert_eq!(reader.read_value(NAME, 1).unwrap(), Value::Decimal(2));
        let error = reader.read_value(NAME, 2).unwrap_err();
        assert_eq!(
            corrupt_what(error),
            "a value that is not one of the column's type"
        );
    }

    #[test]
    fn a_numeric_that_keeps_other_bytes_is_corrupt() {
        let mut bytes = VarBytes::new();
        bytes.push(b"\xff\xff\xff").unwrap();
        let numbers = ColumnVector {
            data: ColumnData::Numeric(bytes),
            validity: None,
        };
        let one = base::numeric::encode(&NumericParts {
            sign: NumericSign::Positive,
            weight: 0,
            dscale: 0,
            digits: vec![1],
        })
        .unwrap();
        let good = column(ColumnType::Numeric, &[Value::Numeric(one.into())]);
        let mut value = part(NAME, ColumnType::Numeric, EncodingId::PLAIN, &good);
        value.data = encoded(EncodingId::PLAIN, &numbers);
        let block = block_of(value, 1);
        let mut scratch = Vec::new();
        let reader = BlockReader::open(&block, None, &mut scratch).unwrap();
        let mut out = ColumnVector::new(ColumnType::Numeric);
        let error = reader.read_batch(NAME, 0, &mut out).unwrap_err();
        assert_eq!(corrupt_what(error), "a numeric that keeps other bytes");
        assert_eq!(out.len(), 0);
        assert!(reader.read_value(NAME, 0).is_err());
    }

    #[test]
    fn an_unknown_column_is_not_found() {
        let block = block_of(
            part(NAME, ColumnType::Text, EncodingId::PLAIN, &texts(&["a"])),
            1,
        );
        let mut scratch = Vec::new();
        let reader = BlockReader::open(&block, None, &mut scratch).unwrap();
        let unknown = ColumnId(99);
        let missing = Error::NotFound { what: "column" };
        let mut out = texts(&["from an earlier read"]);
        assert_eq!(
            reader.read_batch(unknown, 0, &mut out).unwrap_err(),
            missing
        );
        assert_eq!(out.len(), 0);
        assert_eq!(reader.read_value(unknown, 0).unwrap_err(), missing);
        assert_eq!(reader.long_ref(unknown, 0).unwrap_err(), missing);
        assert_eq!(reader.decoded_bytes(unknown, 0).unwrap_err(), missing);
    }

    #[test]
    fn a_batch_or_row_past_the_end_is_an_argument_error() {
        let block = block_of(
            part(NAME, ColumnType::Text, EncodingId::PLAIN, &texts(&["a"])),
            1,
        );
        let mut scratch = Vec::new();
        let reader = BlockReader::open(&block, None, &mut scratch).unwrap();
        let invalid = |error| matches!(error, Error::InvalidArgument(_));
        let mut out = texts(&["from an earlier read"]);
        assert!(invalid(reader.read_batch(NAME, 1, &mut out).unwrap_err()));
        assert_eq!(out.len(), 0);
        let mut meta = vec![RowMeta {
            branch: BranchId(1),
            seq: Seq(1),
            op: RowOp::Put,
        }];
        assert!(invalid(reader.read_meta(1, &mut meta).unwrap_err()));
        assert!(meta.is_empty());
        assert!(invalid(reader.read_value(NAME, 1).unwrap_err()));
        assert!(invalid(reader.long_ref(NAME, 1).unwrap_err()));
        assert!(invalid(reader.decoded_bytes(NAME, 1).unwrap_err()));
    }

    #[test]
    fn a_block_of_another_kind_is_not_opened() {
        let block = frame_block(KIND_LONG_VALUE, Temperature::Hot, 32, &[0; 40], None).unwrap();
        let mut scratch = Vec::new();
        let result = BlockReader::open(&block, None, &mut scratch);
        assert!(matches!(result, Err(Error::InvalidArgument(_))));
    }

    #[test]
    fn bytes_behind_the_block_are_not_read() {
        let mut block = block_of(
            part(NAME, ColumnType::Text, EncodingId::PLAIN, &texts(&["a"])),
            1,
        );
        block.extend_from_slice(b"the next block");
        let mut scratch = Vec::new();
        let reader = BlockReader::open(&block, None, &mut scratch).unwrap();
        assert_eq!(reader.header().rows, 1);
        assert_eq!(reader.read_value(NAME, 0).unwrap(), Value::Text("a".into()));
    }

    #[test]
    fn column_data_that_does_not_agree_with_its_entry_is_corrupt() {
        let what = "column data that does not agree with its column entry";
        let value = |change: &dyn Fn(&mut ColumnPart)| {
            let mut value = part(NAME, ColumnType::Text, EncodingId::PLAIN, &texts(&["a"]));
            change(&mut value);
            block_of(value, 1)
        };
        let two_rows = encoded(EncodingId::PLAIN, &texts(&["a", "b"]));
        for block in [
            // Another encoding than the entry names.
            value(&|value| value.encoding = EncodingId::FSST),
            // Another number of rows.
            value(&|value| value.data = two_rows.clone()),
            // Another number of nulls; a column of nulls alone has no min or max.
            value(&|value| {
                value.stats = ColumnStats {
                    nulls: 1,
                    ..ColumnStats::default()
                }
            }),
            // Another class.
            value(&|value| {
                value.encoding = EncodingId::CONSTANT;
                let numbers = column(ColumnType::I64, &[Value::I64(1)]);
                value.data = encoded(EncodingId::CONSTANT, &numbers);
            }),
        ] {
            let mut scratch = Vec::new();
            let reader = BlockReader::open(&block, None, &mut scratch).unwrap();
            let mut out = ColumnVector::new(ColumnType::Text);
            let error = reader.read_batch(NAME, 0, &mut out).unwrap_err();
            assert_eq!(corrupt_what(error), what);
            let error = reader.read_value(NAME, 0).unwrap_err();
            assert_eq!(corrupt_what(error), what);
            let error = reader.decoded_bytes(NAME, 0).unwrap_err();
            assert_eq!(corrupt_what(error), what);
        }
    }

    #[test]
    fn an_operation_or_a_seq_out_of_range_is_corrupt() {
        let value = || {
            part(
                NAME,
                ColumnType::Text,
                EncodingId::PLAIN,
                &texts(&["a", "b"]),
            )
        };
        let checks = [
            (
                SEQ_AT,
                SEQ_COLUMN,
                column(ColumnType::I64, &[3, -1].map(Value::I64)),
                "a negative sequence number",
            ),
            (
                OPERATION_AT,
                OPERATION_COLUMN,
                column(ColumnType::I16, &[0, 2].map(Value::I16)),
                "an operation other than put and delete",
            ),
        ];
        for (place, id, values, what) in checks {
            let mut parts = parts_of(value(), 2);
            let ty = parts.columns[place].ty;
            parts.columns[place].data = part(id, ty, EncodingId::RAW, &values).data;
            let block = assemble(&parts, None).unwrap();
            let mut scratch = Vec::new();
            let reader = BlockReader::open(&block, None, &mut scratch).unwrap();
            let mut meta = Vec::new();
            let error = reader.read_meta(0, &mut meta).unwrap_err();
            assert_eq!(corrupt_what(error), what);
            assert!(meta.is_empty());
            let mut out = ColumnVector::new(ty);
            let error = reader.read_batch(id, 0, &mut out).unwrap_err();
            assert_eq!(corrupt_what(error), what);
            assert_eq!(out.len(), 0);
            let error = reader.read_value(id, 1).unwrap_err();
            assert_eq!(corrupt_what(error), what);
        }
    }

    #[test]
    fn the_rows_of_a_batch_come_with_branch_seq_and_operation() {
        let mut parts = parts_of(
            part(
                NAME,
                ColumnType::Text,
                EncodingId::PLAIN,
                &texts(&["a", "b"]),
            ),
            2,
        );
        let operations = column(ColumnType::I16, &[0, 1].map(Value::I16));
        let branches = column(ColumnType::I32, &[1, -2].map(Value::I32));
        parts.columns[OPERATION_AT] = part(
            OPERATION_COLUMN,
            ColumnType::I16,
            EncodingId::RAW,
            &operations,
        );
        parts.columns[BRANCH_AT] = part(BRANCH_COLUMN, ColumnType::I32, EncodingId::RAW, &branches);
        parts.deletes = 1;
        parts.columns[4] = part(
            NAME,
            ColumnType::Text,
            EncodingId::PLAIN,
            &column(ColumnType::Text, &[Value::Text("a".into()), Value::Null]),
        );
        let block = assemble(&parts, None).unwrap();
        let mut scratch = Vec::new();
        let reader = BlockReader::open(&block, None, &mut scratch).unwrap();
        let mut meta = Vec::new();
        reader.read_meta(0, &mut meta).unwrap();
        let expected = [(1, RowOp::Put), (u32::MAX - 1, RowOp::Delete)];
        assert_eq!(
            meta,
            expected.map(|(branch, op)| RowMeta {
                branch: BranchId(branch),
                seq: Seq(3),
                op,
            })
        );
    }

    #[test]
    fn a_key_that_is_not_one_of_the_block_is_an_argument_error() {
        let block = block_of(
            part(NAME, ColumnType::Text, EncodingId::PLAIN, &texts(&["a"])),
            1,
        );
        let mut scratch = Vec::new();
        let reader = BlockReader::open(&block, None, &mut scratch).unwrap();
        for key in [
            &[][..],
            &[Value::I32(0), Value::I32(0)],
            &[Value::I64(0)],
            &[Value::Text("a".into())],
        ] {
            let result = reader.find(BranchId(1), key, Seq(9));
            assert!(matches!(result, Err(Error::InvalidArgument(_))), "{key:?}");
        }
        assert_eq!(
            reader.find(BranchId(1), &[Value::I32(0)], Seq(9)).unwrap(),
            Some(0)
        );
        assert_eq!(
            reader.find(BranchId(1), &[Value::I32(0)], Seq(2)).unwrap(),
            None
        );
        assert_eq!(
            reader.find(BranchId(2), &[Value::I32(0)], Seq(9)).unwrap(),
            None
        );
        assert_eq!(
            reader.find(BranchId(1), &[Value::Null], Seq(9)).unwrap(),
            None
        );
    }
}
