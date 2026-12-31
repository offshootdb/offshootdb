//! Encoding 8, dictionary (`docs/format.md` 7.8): the shared part is a complete column data of
//! the distinct values, and a batch is the code of each row, packed in 16-bit lanes.
//!
//! The entries are sorted, so equal input gives equal bytes. A reader does not depend on the
//! order.
//!
//! Encoding 16 is the same for cold blocks (7.15): the codes are a squeezed batch, and the entries
//! may be squeezed too, as encoding 15 or 17.

use crate::block::{EncodingId, MAX_BATCH_BYTES, MAX_DICT_ENTRIES, corrupt, offset_by};
use crate::encoding::column::{
    ColumnBuilder, ColumnView, StorageClass, as_bytes, as_bytes_mut, batch_ranges, column_len,
    decode_or_clear, fill_nulls, one_of_batch, read_fixed, storage_value, type_of, write_fixed,
};
use crate::encoding::packed::{Packed, SLOTS, packed_size, write_packed};
use crate::encoding::patch::Patches;
use crate::encoding::plain::{missing_row, shared_at};
use crate::encoding::squeeze::{Squeezed, write_squeezed};
use crate::encoding::{Encoding, by_id, fsst, plain, takes};
use base::{BATCH_ROWS, ColumnData, ColumnVector, Error, Result, Value, VarBytes};
use kernels::{lookup, texts};
use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, DefaultHasher};

/// Encoding 8.
pub struct Dictionary;

/// Encoding 16.
pub struct SqueezedDictionary;

/// The distinct values of a column and the code of each row.
struct Plan {
    /// The values, sorted: one zero or empty one when every row is null.
    entries: ColumnVector,
    codes: Vec<u16>,
    /// The distinct values of the rows that are not null.
    distinct: usize,
}

/// A little-endian signed integer of 1 to 16 bytes.
fn signed(bytes: &[u8]) -> i128 {
    let negative = bytes.last().is_some_and(|&high| high >= 0x80);
    let above = if negative { -1 } else { 0 };
    bytes
        .iter()
        .rev()
        .fold(above, |number, &byte| number << 8 | i128::from(byte))
}

/// The order of two entries from their bytes of `docs/format.md` 5.3: numbers by value, floats
/// by the total order of IEEE 754, everything else by its bytes.
fn compare(class: StorageClass, a: &[u8], b: &[u8]) -> Ordering {
    match class {
        StorageClass::I16 | StorageClass::I32 | StorageClass::I64 | StorageClass::I128 => {
            signed(a).cmp(&signed(b))
        }
        StorageClass::F32 => {
            let float = |v: &[u8]| f32::from_bits(signed(v) as u32);
            float(a).total_cmp(&float(b))
        }
        StorageClass::F64 => {
            let float = |v: &[u8]| f64::from_bits(signed(v) as u64);
            float(a).total_cmp(&float(b))
        }
        StorageClass::Bit | StorageClass::Bytes | StorageClass::Fixed(_) => a.cmp(b),
    }
}

impl Plan {
    /// The plan of a column. More than 4,096 distinct values is `InvalidArgument`.
    fn of(column: &ColumnVector) -> Result<Plan> {
        let class = StorageClass::of(&column.data)?;
        if !takes(EncodingId::DICTIONARY, class) {
            return Err(Error::InvalidArgument(format!(
                "a dictionary does not take storage class {}",
                class.tag()
            )));
        }
        let rows = column.len();
        // The bytes of every value, to look them up by.
        let mut fixed = Vec::new();
        let width = class.stored_width().unwrap_or(0);
        if width > 0 {
            write_fixed(&column.data, 0..rows, &mut fixed)?;
        }
        let value_of = |row: usize| {
            if width > 0 {
                fixed.get(row * width..).and_then(|rest| rest.get(..width))
            } else {
                as_bytes(&column.data)
                    .ok()
                    .and_then(|values| values.get(row))
            }
        };

        // Codes in the order the values are first seen. `NONE` marks a null row with no value
        // in front of it.
        const NONE: u16 = u16::MAX;
        let mut found: Vec<&[u8]> = Vec::new();
        let mut numbers: HashMap<&[u8], u16, BuildHasherDefault<DefaultHasher>> =
            HashMap::default();
        let mut codes = Vec::with_capacity(rows);
        let mut before = NONE;
        for row in 0..rows {
            if !column.is_null(row) {
                let value = value_of(row).ok_or_else(missing_row)?;
                before = match numbers.get(value) {
                    Some(&code) => code,
                    None => {
                        if found.len() == MAX_DICT_ENTRIES {
                            return Err(Error::InvalidArgument(format!(
                                "more than {MAX_DICT_ENTRIES} distinct values"
                            )));
                        }
                        let code = found.len() as u16;
                        numbers.insert(value, code);
                        found.push(value);
                        code
                    }
                };
            }
            codes.push(before);
        }

        let mut order: Vec<(&[u8], usize)> = found.iter().copied().zip(0..).collect();
        order.sort_unstable_by(|a, b| compare(class, a.0, b.0));
        let mut ranks = vec![0u16; order.len()];
        for (rank, &(_, seen)) in order.iter().enumerate() {
            if let Some(place) = ranks.get_mut(seen) {
                *place = rank as u16;
            }
        }
        for code in &mut codes {
            *code = ranks.get(usize::from(*code)).copied().unwrap_or(0);
        }

        let mut entries = ColumnVector::new(type_of(class));
        let distinct = order.len();
        let zero = vec![0; width];
        if order.is_empty() {
            order.push((&zero, 0));
        }
        if width > 0 {
            let bytes: Vec<u8> = order
                .iter()
                .flat_map(|&(value, _)| value)
                .copied()
                .collect();
            read_fixed(&mut entries.data, &bytes, 0)?;
        } else {
            let values = as_bytes_mut(&mut entries.data)?;
            for &(value, _) in &order {
                values.push(value)?;
            }
        }
        Ok(Plan {
            entries,
            codes,
            distinct,
        })
    }
}

/// The column data of these entries for a dictionary of encoding `id`. For a fixed class it is raw,
/// or in encoding 16 squeezed numbers when they are smaller. For bytes it is the smaller of plain
/// and FSST, and in encoding 16 of squeezed text too. Among equals the first of them wins.
fn shared_of(id: EncodingId, entries: &ColumnVector) -> Result<Vec<u8>> {
    let encoded = |id| -> Result<Vec<u8>> {
        let mut out = Vec::new();
        by_id(id)?.encode(entries, &mut out)?;
        Ok(out)
    };
    let bytes = StorageClass::of(&entries.data)? == StorageClass::Bytes;
    let mut best = encoded(
        allowed(id, bytes)
            .first()
            .copied()
            .unwrap_or(EncodingId::RAW),
    )?;
    for &other in allowed(id, bytes).iter().skip(1) {
        match encoded(other) {
            Ok(other) if other.len() < best.len() => best = other,
            // Decimals that span 2^64 or more have no squeezed form.
            Ok(_) | Err(Error::InvalidArgument(_)) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(best)
}

/// The encodings that the entries of a dictionary of encoding `id` may have.
fn allowed(id: EncodingId, bytes: bool) -> &'static [EncodingId] {
    use EncodingId as E;
    match (id == E::SQUEEZED_DICT, bytes) {
        (false, false) => &[E::RAW],
        (false, true) => &[E::PLAIN, E::FSST],
        (true, false) => &[E::RAW, E::SQUEEZED],
        (true, true) => &[E::PLAIN, E::FSST, E::SQUEEZED_TEXT],
    }
}

/// The size of [`shared_of`], from at most 256 KB of the entries when they are bytes. `None` when
/// a batch of the entries would be over 8 MiB, which no encoding takes.
fn shared_size(id: EncodingId, entries: &ColumnVector) -> Option<usize> {
    let Ok(values) = as_bytes(&entries.data) else {
        return Some(shared_of(id, entries).ok()?.len());
    };
    for range in batch_ranges(values.len()) {
        let bytes: usize = range
            .map(|row| values.get(row).map_or(0, <[u8]>::len))
            .sum();
        if bytes > MAX_BATCH_BYTES {
            return None;
        }
    }
    plain::estimate_by_share(entries, |part| Some(shared_of(id, part).ok()?.len()))
}

/// Reads the column of the entries, checks it, and gives its own bytes.
#[inline]
fn read_entries<'a>(view: &ColumnView<'a>, entries: &mut ColumnView<'a>) -> Result<&'a [u8]> {
    let shared = view.shared();
    let at = shared_at(view);
    entries.read(shared).map_err(|error| offset_by(error, at))?;
    let refuse = |what| Err(corrupt(what, at as u64));
    if entries.class() != view.class() {
        return refuse("dictionary entries of another class");
    }
    let taken = allowed(view.encoding(), view.class() == StorageClass::Bytes);
    if !taken.contains(&entries.encoding()) {
        return refuse("dictionary entries of an encoding they may not have");
    }
    if entries.nulls() > 0 {
        return refuse("a null dictionary entry");
    }
    if entries.rows() > MAX_DICT_ENTRIES {
        return refuse("a dictionary of too many entries");
    }
    Ok(shared)
}

/// The codes of the rows of one batch.
enum Codes<'a> {
    /// The code of each row.
    Each(&'a [u16]),
    /// Code 0 for each of so many rows, but for these.
    Mostly0(usize, Patches<'a>),
}

/// The packed codes of a batch, which are the whole batch.
#[inline]
fn codes_of<'a>(view: &ColumnView<'a>, batch: usize) -> Result<Packed<'a, u16>> {
    let bytes = view.batch(batch)?;
    let at = view.batch_offset(batch);
    let codes = Packed::<u16>::parse(bytes, false).map_err(|error| offset_by(error, at))?;
    if codes.encoded_len() != bytes.len() {
        return Err(corrupt("a batch of codes of another length", at as u64));
    }
    Ok(codes)
}

/// The codes of a batch, into the first places of `codes`: packed in encoding 8, squeezed in
/// encoding 16. A code past the entries can be among them.
#[inline]
pub(crate) fn read_codes(
    view: &ColumnView<'_>,
    batch: usize,
    codes: &mut [u16; SLOTS],
) -> Result<()> {
    if view.encoding() != EncodingId::SQUEEZED_DICT {
        return codes_of(view, batch)?.unpack(codes);
    }
    let (bytes, at) = (view.batch(batch)?, view.batch_offset(batch));
    let rows = view.batch_rows(batch).len();
    let (squeezed, rest) = Squeezed::parse(bytes, rows).map_err(|error| offset_by(error, at))?;
    if !rest.is_empty() {
        return Err(corrupt("a batch of codes of another length", at as u64));
    }
    let mut numbers = [0; SLOTS];
    squeezed
        .unpack(&mut numbers)
        .map_err(|error| offset_by(error, at))?;
    for (code, &number) in codes.iter_mut().zip(&numbers) {
        *code = u16::try_from(number).map_err(|_| no_entry(view, batch))?;
    }
    Ok(())
}

fn no_entry(view: &ColumnView<'_>, batch: usize) -> Error {
    corrupt(
        "a code past the dictionary's entries",
        view.batch_offset(batch) as u64,
    )
}

/// One raw batch of entries of a fixed width.
fn fixed_batch<'a>(entries: &ColumnView<'a>, batch: usize, width: usize) -> Result<&'a [u8]> {
    let bytes = entries.batch(batch)?;
    if bytes.len() == entries.batch_rows(batch).len() * width {
        Ok(bytes)
    } else {
        Err(corrupt(
            "a raw batch of another length than its values",
            entries.batch_offset(batch) as u64,
        ))
    }
}

/// The bytes of one batch of entries of a fixed width, decoded when they are squeezed.
fn entry_bytes<'a>(
    entries: &ColumnView<'a>,
    shared: &'a [u8],
    batch: usize,
    width: usize,
) -> Result<Cow<'a, [u8]>> {
    if entries.encoding() == EncodingId::RAW {
        return fixed_batch(entries, batch, width).map(Cow::Borrowed);
    }
    let mut values = ColumnVector::new(type_of(entries.class()));
    by_id(entries.encoding())?.decode_batch(shared, batch, &mut values)?;
    let mut bytes = Vec::with_capacity(values.len() * width);
    write_fixed(&values.data, 0..values.len(), &mut bytes)?;
    Ok(Cow::Owned(bytes))
}

/// Entry `index` of entries of a fixed width, straight from their raw batches.
fn fixed_entry<'a>(entries: &ColumnView<'a>, index: usize, width: usize) -> Result<&'a [u8]> {
    fixed_batch(entries, index / BATCH_ROWS, width)?
        .get(index % BATCH_ROWS * width..)
        .and_then(|rest| rest.get(..width))
        .ok_or_else(missing_row)
}

/// The batches that the entries of a dictionary can have.
const ENTRY_BATCHES: usize = MAX_DICT_ENTRIES.div_ceil(BATCH_ROWS);

/// Appends the values of the codes to `out`, from entries of a fixed width. Every code must be
/// one of an entry. Only the batches of entries that a code asks for are read.
fn expand_fixed(
    (entries, shared): (&ColumnView<'_>, &[u8]),
    codes: &[u16],
    width: usize,
    out: &mut ColumnVector,
    at: usize,
) -> Result<()> {
    let asked = codes.iter().fold(0u64, |asked, &code| {
        asked | 1 << (usize::from(code) / BATCH_ROWS % 64)
    });
    let mut held: [Cow<'_, [u8]>; ENTRY_BATCHES] = Default::default();
    for (batch, bytes) in held.iter_mut().enumerate() {
        if asked >> batch & 1 == 1 {
            *bytes = entry_bytes(entries, shared, batch, width)?;
        }
    }
    let batches: [&[u8]; ENTRY_BATCHES] = held.each_ref().map(|bytes| &**bytes);
    match width {
        2 => gather::<2>(&batches, codes, out, at),
        4 => gather::<4>(&batches, codes, out, at),
        8 => gather::<8>(&batches, codes, out, at),
        16 => gather::<16>(&batches, codes, out, at),
        _ => {
            let mut bytes = Vec::with_capacity(codes.len() * width);
            for &code in codes {
                let (batch, index) = (
                    usize::from(code) / BATCH_ROWS,
                    usize::from(code) % BATCH_ROWS,
                );
                let entry = batches.get(batch).and_then(|entries| {
                    let rest = entries.get(index * width..)?;
                    rest.get(..width)
                });
                bytes.extend_from_slice(entry.ok_or_else(missing_row)?);
            }
            read_fixed(&mut out.data, &bytes, at)
        }
    }
}

/// Appends the entry of each code to a column of numbers, straight from one raw batch of entries.
/// `false`, with nothing appended, for a column that is not of numbers. Every code must be one of
/// an entry.
fn gather_numbers(entries: &[u8], codes: &Codes<'_>, out: &mut ColumnData) -> Result<bool> {
    macro_rules! numbers {
        ($values:expr, $type:ty, $each:expr) => {{
            let (entries, _) = entries.as_chunks();
            let number = |code: usize| {
                let entry = entries.get(code).copied().unwrap_or_default();
                <$type>::from_le_bytes(entry)
            };
            match codes {
                Codes::Each(codes) => $each(entries, codes, $values, &number)?,
                Codes::Mostly0(rows, patches) => {
                    $values.resize(*rows, number(0));
                    for (position, code) in patches.iter() {
                        if let Some(value) = $values.get_mut(position) {
                            *value = number(code as usize);
                        }
                    }
                }
            }
        }};
        // The widths that the kernel has.
        ($values:expr, $type:ty) => {
            numbers!($values, $type, |entries, codes, values, _: &_| {
                lookup::append(entries, codes, values)
            })
        };
    }
    /// The other widths, which no processor looks up several of at once.
    fn one_by_one<const W: usize, T>(
        _: &[[u8; W]],
        codes: &[u16],
        values: &mut Vec<T>,
        number: &impl Fn(usize) -> T,
    ) -> Result<()> {
        values.extend(codes.iter().map(|&code| number(usize::from(code))));
        Ok(())
    }
    match out {
        ColumnData::I16(v) => numbers!(v, i16, one_by_one),
        ColumnData::I32(v) | ColumnData::Date(v) => numbers!(v, i32),
        ColumnData::I64(v)
        | ColumnData::Time(v)
        | ColumnData::Timestamp(v)
        | ColumnData::TimestampTz(v) => numbers!(v, i64),
        ColumnData::F32(v) => numbers!(v, f32),
        ColumnData::F64(v) => numbers!(v, f64),
        ColumnData::Decimal(v) => numbers!(v, i128, one_by_one),
        _ => return Ok(false),
    }
    Ok(true)
}

/// [`expand_fixed`] for entries of `W` bytes, which the compiler then copies in one load.
fn gather<const W: usize>(
    batches: &[&[u8]; ENTRY_BATCHES],
    codes: &[u16],
    out: &mut ColumnVector,
    at: usize,
) -> Result<()> {
    let batches = batches.map(|bytes| bytes.as_chunks::<W>().0);
    let mut missing = false;
    let values: Vec<[u8; W]> = codes
        .iter()
        .map(|&code| {
            let (batch, index) = (
                usize::from(code) / BATCH_ROWS,
                usize::from(code) % BATCH_ROWS,
            );
            let entry = batches.get(batch).and_then(|entries| entries.get(index));
            missing |= entry.is_none();
            entry.copied().unwrap_or([0; W])
        })
        .collect();
    if missing {
        return Err(missing_row());
    }
    read_fixed(&mut out.data, values.as_flattened(), at)
}

/// The batches of squeezed entries of variable length that a code asks for, decoded. The others,
/// and those of another encoding, stay empty.
fn squeezed_entries(
    entries: &ColumnView<'_>,
    shared: &[u8],
    codes: &[u16],
) -> Result<Vec<VarBytes>> {
    let mut held = vec![VarBytes::new(); entries.batches()];
    if entries.encoding() != EncodingId::SQUEEZED_TEXT {
        return Ok(held);
    }
    for &code in codes {
        if let Some(batch) = held.get_mut(usize::from(code) / BATCH_ROWS)
            && batch.is_empty()
        {
            let mut values = ColumnVector::new(type_of(StorageClass::Bytes));
            let number = usize::from(code) / BATCH_ROWS;
            by_id(EncodingId::SQUEEZED_TEXT)?.decode_batch(shared, number, &mut values)?;
            std::mem::swap(batch, as_bytes_mut(&mut values.data)?);
        }
    }
    Ok(held)
}

/// The entries of variable length as they are stored: the bytes of a plain one, the codes of an
/// FSST one, or a squeezed one from `held`. Only the batches of entries that a code asks for are
/// read.
fn stored_entries<'a>(
    entries: &ColumnView<'a>,
    held: &'a [VarBytes],
    codes: &[u16],
) -> Result<Vec<&'a [u8]>> {
    let mut stored: Vec<&[u8]> = vec![&[]; entries.rows()];
    let mut read = vec![false; entries.batches()];
    let mut lengths = [0; SLOTS];
    let codes = if entries.batches() == 1 {
        codes.get(..1).unwrap_or_default()
    } else {
        codes
    };
    for &code in codes {
        let part = usize::from(code) / BATCH_ROWS;
        if let Some(done @ false) = read.get_mut(part) {
            *done = true;
            if entries.encoding() == EncodingId::SQUEEZED_TEXT {
                let batch = held.get(part).ok_or_else(missing_row)?;
                let places = stored.iter_mut().skip(part * BATCH_ROWS);
                for (index, place) in places.take(batch.len()).enumerate() {
                    *place = batch.get(index).ok_or_else(missing_row)?;
                }
                continue;
            }
            let mut rest = if entries.encoding() == EncodingId::FSST {
                fsst::codes_of(entries, part, &mut lengths)?.0
            } else {
                plain::values_of(entries, part, &mut lengths)?
            };
            let places = stored.iter_mut().skip(part * BATCH_ROWS);
            for (place, &len) in places.take(entries.batch_rows(part).len()).zip(&lengths) {
                (*place, rest) = rest
                    .split_at_checked(len as usize)
                    .ok_or_else(missing_row)?;
            }
        }
    }
    Ok(stored)
}

/// An entry of at most 16 bytes, expanded once and then copied whole for each row that has it.
#[derive(Clone, Copy)]
struct Short {
    bytes: [u8; SHORT_BYTES],
    /// 0 while the entry is unknown, and for an empty one, which needs no copy.
    len: u8,
}

const SHORT_BYTES: usize = texts::TEXT_BYTES;
/// Over so many entries none is kept: these take 17 KB.
const SHORT_ENTRIES: usize = 1024;

/// [`expand_bytes`] when no row of the column is null and every entry that a code asks for has at
/// most 16 bytes, so that no row needs a decision. `false`, with nothing appended, when it is not
/// so.
fn expand_short(
    view: &ColumnView<'_>,
    (stored, table, at): (&[&[u8]], Option<&fsst::Symbols>, usize),
    (codes, mostly_0): (&[u16], Option<Patches<'_>>),
    out: &mut ColumnVector,
) -> Result<bool> {
    if view.nulls() > 0 {
        return Ok(false);
    }
    // Texts and lengths stand apart: where a row starts depends on every length in front of it, so
    // a length must be quick to load.
    let mut texts = vec![[0; SHORT_BYTES]; stored.len()];
    let mut lens = vec![0; stored.len()];
    // With few entries all of them are expanded, which is less work than to ask which ones the
    // codes name. An entry that does not fit, or that is damaged, may be one that no code names, and
    // so it is left to `expand_bytes`, which finds it again when it is not.
    let mut asked = vec![stored.len() <= codes.len() / 4; stored.len()];
    if !asked.first().is_some_and(|&all| all) {
        for &code in codes {
            if let Some(asked) = asked.get_mut(usize::from(code)) {
                *asked = true;
            }
        }
    }
    let (mut shortest, mut longest) = (SHORT_BYTES, 0);
    let places = texts.iter_mut().zip(&mut lens).zip(&asked);
    for (entry, ((text, place), _)) in stored.iter().zip(places).filter(|(_, place)| *place.1) {
        let len = match table.map(|table| table.decoded_len(entry, at)) {
            Some(Ok(len)) => len,
            Some(Err(_)) => return Ok(false),
            None => entry.len(),
        };
        let Some(to) = text.get_mut(..len) else {
            return Ok(false);
        };
        match table {
            Some(table) => {
                table.expand(entry, to);
            }
            None => to.copy_from_slice(entry),
        }
        *place = len as u8;
        (shortest, longest) = (shortest.min(len), longest.max(len));
    }

    let VarBytes { offsets, bytes } = as_bytes_mut(&mut out.data)?;
    if (shortest, longest) == (1, 1) {
        let mut letters = [0; SHORT_ENTRIES];
        for (letter, text) in letters.iter_mut().zip(&texts) {
            [*letter, ..] = *text;
        }
        let letter = |code: usize| letters.get(code % SHORT_ENTRIES).copied().unwrap_or(0);
        if let Some(patches) = mostly_0 {
            bytes.resize(codes.len(), letter(0));
            for (row, code) in patches.iter() {
                if let Some(byte) = bytes.get_mut(row) {
                    *byte = letter(code as usize);
                }
            }
        } else {
            bytes.extend(codes.iter().map(|&code| letter(code.into())));
        }
        offsets.extend(1..=codes.len() as u32);
        return Ok(true);
    }
    texts::gather(&texts, &lens, codes, bytes, offsets)?;
    Ok(true)
}

/// Appends the values of a batch of a column of variable length, a null row empty. Entries are
/// taken from where they are stored, so the output is the only memory that grows with them.
///
/// `mostly_0` has the codes that are not 0, when the batch is stored so.
fn expand_bytes(
    view: &ColumnView<'_>,
    batch: usize,
    (codes, mostly_0): (&[u16], Option<Patches<'_>>),
    out: &mut ColumnVector,
) -> Result<()> {
    let mut entries = ColumnView::empty();
    let shared = read_entries(view, &mut entries)?;
    let at = shared_at(view);
    let table = match entries.encoding() {
        EncodingId::FSST => Some(fsst::table_of(&entries).map_err(|error| offset_by(error, at))?),
        _ => {
            plain::no_shared(&entries).map_err(|error| offset_by(error, at))?;
            None
        }
    };
    let held = squeezed_entries(&entries, shared, codes).map_err(|error| offset_by(error, at))?;
    let stored = stored_entries(&entries, &held, codes).map_err(|error| offset_by(error, at))?;

    let rows = view.batch_rows(batch);
    if stored.len() <= SHORT_ENTRIES
        && expand_short(view, (&stored, table.as_ref(), at), (codes, mostly_0), out)?
    {
        return Ok(());
    }

    // The size is known and checked before memory is taken: a short code may stand for a long
    // entry. A null row counts for nothing, whatever its code.
    const UNKNOWN: usize = usize::MAX;
    let mut sizes = vec![UNKNOWN; stored.len()];
    let unknown = Short {
        bytes: [0; SHORT_BYTES],
        len: 0,
    };
    let kept = if stored.len() <= SHORT_ENTRIES {
        stored.len()
    } else {
        0
    };
    let mut short = vec![unknown; kept];
    let mut total = 0;
    for (row, &code) in rows.clone().zip(codes) {
        if view.is_null(row) {
            continue;
        }
        let code = usize::from(code);
        let (Some(&entry), Some(size)) = (stored.get(code), sizes.get_mut(code)) else {
            return Err(no_entry(view, batch));
        };
        if *size == UNKNOWN {
            *size = match &table {
                Some(table) => table.decoded_len(entry, at)?,
                None => entry.len(),
            };
            if let Some(short) = short.get_mut(code)
                && let Some(to) = short.bytes.get_mut(..*size)
            {
                match &table {
                    Some(table) => {
                        table.expand(entry, to);
                    }
                    None => to.copy_from_slice(entry),
                }
                short.len = *size as u8;
            }
        }
        total += *size;
        if total > MAX_BATCH_BYTES {
            return Err(corrupt(
                "values that decode to more than a batch",
                view.batch_offset(batch) as u64,
            ));
        }
    }

    let values = as_bytes_mut(&mut out.data)?;
    values.bytes.resize(total, 0);
    values.offsets.reserve(rows.len());
    let mut written = 0;
    for (row, &code) in rows.zip(codes) {
        if !view.is_null(row) {
            let entry = stored.get(usize::from(code)).ok_or_else(missing_row)?;
            let room = values.bytes.get_mut(written..).ok_or_else(missing_row)?;
            let short = short.get(usize::from(code)).filter(|short| short.len > 0);
            if let (Some(short), Some(to)) = (short, room.first_chunk_mut()) {
                // What it writes past the entry is written again by the next one.
                *to = short.bytes;
                written += usize::from(short.len);
                values.offsets.push(written as u32);
                continue;
            }
            written += match &table {
                Some(table) => table.expand(entry, room),
                None => {
                    let to = room.get_mut(..entry.len()).ok_or_else(missing_row)?;
                    to.copy_from_slice(entry);
                    entry.len()
                }
            };
        }
        values.offsets.push(written as u32);
    }
    Ok(())
}

/// The distinct values and the codes are those of the whole sample, as a part of it would count the
/// entries more than once when scaled. The size is exact while the entries hold at most 256 KB.
fn estimate(id: EncodingId, sample: &ColumnVector) -> Option<usize> {
    let rows = sample.len();
    if rows == 0 {
        return None;
    }
    let plan = Plan::of(sample).ok()?;
    if 2 * plan.distinct > rows {
        return None;
    }
    let nulls = (0..rows).filter(|&row| sample.is_null(row)).count();
    let mut batches = Vec::new();
    for range in batch_ranges(rows) {
        let codes = plan.codes.get(range)?;
        batches.push(if id == EncodingId::DICTIONARY {
            packed_size(codes, false).ok()?
        } else {
            let mut squeezed = Vec::new();
            write_codes(id, codes, &mut squeezed).ok()?;
            squeezed.len()
        });
    }
    Some(column_len(
        rows,
        nulls,
        shared_size(id, &plan.entries)?,
        batches,
    ))
}

fn write_codes(id: EncodingId, codes: &[u16], out: &mut Vec<u8>) -> Result<()> {
    if id == EncodingId::DICTIONARY {
        write_packed(codes, false, out)
    } else {
        let codes: Vec<u64> = codes.iter().map(|&code| code.into()).collect();
        write_squeezed(&codes, out)
    }
}

fn encode(id: EncodingId, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
    let filled = fill_nulls(column)?;
    let plan = Plan::of(column)?;
    let shared = shared_of(id, &plan.entries)?;
    let mut builder = ColumnBuilder::new(out, id, &filled)?;
    builder.set_shared(&shared)?;
    for batch in 0..builder.batches() {
        let rows = builder.batch_rows(batch);
        let codes = plan.codes.get(rows).ok_or_else(missing_row)?;
        write_codes(id, codes, builder.batch())?;
    }
    builder.finish()
}

fn decode_batch(id: EncodingId, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
    decode_or_clear(out, |out| {
        let mut view = ColumnView::empty();
        view.read_as(data, id)?;
        view.check_output(&out.data)?;
        let mut entries = ColumnView::empty();
        let shared = read_entries(&view, &mut entries)?;
        let rows = view.batch_rows(batch).len();
        // Raw entries that are all in one batch are looked up where they are.
        let one_batch = match view.class().stored_width() {
            Some(width) if entries.encoding() == EncodingId::RAW && entries.batches() == 1 => {
                Some(fixed_batch(&entries, 0, width)?)
            }
            _ => None,
        };
        let mostly_0 = if id == EncodingId::DICTIONARY {
            codes_of(&view, batch)?.only_patches()
        } else {
            None
        };
        if let (Some(raw), Some(patches)) = (one_batch, mostly_0) {
            let mut used = patches.iter().take_while(|&(position, _)| position < rows);
            if used.any(|(_, code)| code as usize >= entries.rows()) {
                return Err(no_entry(&view, batch));
            }
            if gather_numbers(raw, &Codes::Mostly0(rows, patches), &mut out.data)? {
                return view.finish_batch(batch, out);
            }
        }
        let mut codes = [0; SLOTS];
        read_codes(&view, batch, &mut codes)?;
        let codes = codes.get(..rows).unwrap_or_default();
        // Every code is checked before any is looked up: the highest, which wide loops find.
        let highest = codes.iter().fold(0, |highest, &code| code.max(highest));
        if usize::from(highest) >= entries.rows() {
            return Err(no_entry(&view, batch));
        }
        match view.class().stored_width() {
            Some(width) => {
                let gathered = match one_batch {
                    Some(raw) => gather_numbers(raw, &Codes::Each(codes), &mut out.data)?,
                    None => false,
                };
                if !gathered {
                    let at = view.batch_offset(batch);
                    expand_fixed((&entries, shared), codes, width, out, at)?;
                }
            }
            None => expand_bytes(&view, batch, (codes, mostly_0), out)?,
        }
        view.finish_batch(batch, out)
    })
}

/// The smallest and the largest of the entries, when they are decimals and fewer than the rows of a
/// batch.
fn decimal_bounds(data: &[u8]) -> Option<(i128, i128)> {
    let (mut view, mut entries) = (ColumnView::empty(), ColumnView::empty());
    view.read_as(data, EncodingId::DICTIONARY).ok()?;
    read_entries(&view, &mut entries).ok()?;
    if view.class() != StorageClass::I128 || entries.batches() != 1 {
        return None;
    }
    let raw = fixed_batch(&entries, 0, size_of::<i128>()).ok()?;
    let entries = raw.as_chunks().0.iter().copied().map(i128::from_le_bytes);
    // An entry that no row names may be outside, and then every row is looked at.
    Some((entries.clone().min()?, entries.max()?))
}

impl Encoding for Dictionary {
    fn id(&self) -> EncodingId {
        EncodingId::DICTIONARY
    }

    fn name(&self) -> &'static str {
        "dict"
    }

    fn estimate(&self, sample: &ColumnVector) -> Option<usize> {
        estimate(self.id(), sample)
    }

    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
        encode(self.id(), column, out)
    }

    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
        decode_batch(self.id(), data, batch, out)
    }

    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
        let mut view = ColumnView::empty();
        view.read_as(data, EncodingId::DICTIONARY)?;
        let (batch, index) = view.locate(row)?;
        if view.is_null(row as usize) {
            return Ok(Value::Null);
        }
        let mut entries = ColumnView::empty();
        let shared = read_entries(&view, &mut entries)?;
        // One code, without unpacking the others.
        let code = usize::from(codes_of(&view, batch)?.get(index)?);
        if code >= entries.rows() {
            return Err(no_entry(&view, batch));
        }
        let at = shared_at(&view);
        match view.class().stored_width() {
            Some(width) => storage_value(view.class(), fixed_entry(&entries, code, width)?, at),
            None => by_id(entries.encoding())?
                .decode_one(shared, code as u32)
                .map_err(|error| offset_by(error, at)),
        }
    }

    fn decimal_bounds(&self, data: &[u8], _batch: usize) -> Option<(i128, i128)> {
        decimal_bounds(data)
    }
}

impl Encoding for SqueezedDictionary {
    fn id(&self) -> EncodingId {
        EncodingId::SQUEEZED_DICT
    }

    fn name(&self) -> &'static str {
        "squeezed_dict"
    }

    fn estimate(&self, sample: &ColumnVector) -> Option<usize> {
        estimate(self.id(), sample)
    }

    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
        encode(self.id(), column, out)
    }

    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
        decode_batch(self.id(), data, batch, out)
    }

    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
        one_of_batch(self, data, row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::round8;
    use crate::encoding::column::value_bytes;
    use base::ColumnType;

    /// Both ways of reading must refuse the same bytes.
    #[test]
    fn entries_of_plain_with_a_shared_part_are_refused_by_both_reads() {
        let mut column = ColumnVector::new(ColumnType::Bytes);
        column.push(&Value::Bytes(b"x"[..].into())).unwrap();
        let mut plain = Vec::new();
        by_id(EncodingId::PLAIN)
            .unwrap()
            .encode(&column, &mut plain)
            .unwrap();
        let batch = ColumnView::parse(&plain)
            .unwrap()
            .batch(0)
            .unwrap()
            .to_vec();

        let dictionary = |entries: &[u8]| {
            let mut out = Vec::new();
            let mut builder =
                ColumnBuilder::new(&mut out, EncodingId::DICTIONARY, &column).unwrap();
            builder.set_shared(entries).unwrap();
            write_packed(&[0u16], false, builder.batch()).unwrap();
            builder.finish().unwrap();
            out
        };
        let read = |data: &[u8]| {
            let mut out = ColumnVector::new(ColumnType::Bytes);
            (
                Dictionary.decode_batch(data, 0, &mut out),
                Dictionary.decode_one(data, 0),
            )
        };
        let (batch_read, one) = read(&dictionary(&plain));
        assert_eq!(
            (batch_read, one),
            (Ok(()), Ok(Value::Bytes(b"x"[..].into())))
        );

        let mut entries = Vec::new();
        let mut builder = ColumnBuilder::new(&mut entries, EncodingId::PLAIN, &column).unwrap();
        builder.set_shared(&[0]).unwrap();
        builder.batch().extend_from_slice(&batch);
        builder.finish().unwrap();
        let (batch_read, one) = read(&dictionary(&entries));
        assert!(matches!(one, Err(Error::Corrupt { .. })), "{one:?}");
        assert!(
            matches!(batch_read, Err(Error::Corrupt { .. })),
            "{batch_read:?}"
        );
    }

    const DECIMAL: ColumnType = ColumnType::Decimal {
        precision: 20,
        scale: 2,
    };

    /// Value `n` of a type. The values rise with `n`, so the lowest is code 0. Texts have `len`
    /// bytes and one more for each step of `n`, or always one byte when `len` is 1.
    fn value(ty: ColumnType, n: usize, len: usize) -> Value {
        let number = 7 * n as i64 - 9;
        let text = || match len {
            1 => vec![b'a' + n as u8],
            _ => (0..len + n).map(|i| b'a' + (n + i) as u8 % 26).collect(),
        };
        match ty {
            ColumnType::I16 => Value::I16(number as i16),
            ColumnType::I32 => Value::I32(number as i32),
            ColumnType::Date => Value::Date(number as i32),
            ColumnType::I64 => Value::I64(number << 40),
            ColumnType::Time => Value::Time(number + 9),
            ColumnType::Timestamp => Value::Timestamp(number),
            ColumnType::TimestampTz => Value::TimestampTz(number),
            ColumnType::F32 => Value::F32(number as f32 / 3.0),
            ColumnType::F64 => Value::F64(number as f64 / 3.0),
            ColumnType::Uuid => Value::Uuid([n as u8; 16]),
            ColumnType::Text => Value::Text(String::from_utf8(text()).unwrap().into()),
            ColumnType::Bytes => Value::Bytes(text().into()),
            _ => Value::Decimal(i128::from(number) << 30),
        }
    }

    /// `rows` rows with value `most`, but for one in 97, which goes through the first `others`
    /// values. One in 50 is null when `nulls`.
    fn column(
        (ty, len): (ColumnType, usize),
        rows: usize,
        (most, others): (usize, usize),
        nulls: bool,
    ) -> ColumnVector {
        let mut column = ColumnVector::new(ty);
        for row in 0..rows {
            let n = if row % 97 == 5 { row % others } else { most };
            let null = nulls && row % 50 == 7;
            let value = if null { Value::Null } else { value(ty, n, len) };
            column.push(&value).unwrap();
        }
        column
    }

    fn encoded(column: &ColumnVector) -> Vec<u8> {
        let mut data = Vec::new();
        Dictionary.encode(column, &mut data).unwrap();
        data
    }

    /// Reads every batch, and holds each of its rows to the row alone.
    fn batches(data: &[u8], ty: ColumnType) -> Vec<ColumnVector> {
        let view = ColumnView::parse(data).unwrap();
        let read = |batch: usize| {
            let mut out = ColumnVector::new(ty);
            Dictionary.decode_batch(data, batch, &mut out).unwrap();
            for (index, row) in view.batch_rows(batch).enumerate() {
                let alone = Dictionary.decode_one(data, row as u32).unwrap();
                let mut scratch = Vec::new();
                let stored = if out.is_null(index) {
                    Value::Null
                } else {
                    let bytes = value_bytes(&out.data, index, &mut scratch).unwrap();
                    storage_value(view.class(), bytes, 0).unwrap()
                };
                assert_eq!(stored, alone, "{ty:?} row {row}");
            }
            out
        };
        (0..view.batches()).map(read).collect()
    }

    /// Codes of no bits, where all but a few rows have the first entry, and codes of some, for
    /// every type that is looked up in a way of its own and for texts of one letter, of up to 16
    /// bytes and of more.
    #[test]
    fn a_batch_has_the_rows_that_were_written() {
        use ColumnType as T;
        let numbers = [
            T::I16,
            T::I32,
            T::Date,
            T::I64,
            T::Time,
            T::Timestamp,
            T::TimestampTz,
            T::F32,
            T::F64,
            DECIMAL,
            T::Uuid,
        ];
        let texts = [T::Text, T::Bytes];
        let kinds = numbers.into_iter().map(|ty| (ty, 0));
        let kinds = kinds.chain(
            texts
                .into_iter()
                .flat_map(|ty| [0, 1, 2, 13, 40].map(|n| (ty, n))),
        );
        for kind in kinds {
            for rows in [1, 300, 1_024, 1_100, 2_048] {
                for most in [0, 2] {
                    for nulls in [false, true] {
                        let column = column(kind, rows, (most, 5), nulls);
                        let data = encoded(&column);
                        let view = ColumnView::parse(&data).unwrap();
                        let no_bits = codes_of(&view, 0).unwrap().only_patches().is_some();
                        assert_eq!(no_bits, most == 0 || rows == 1, "{kind:?} {rows}");
                        let mut row = 0;
                        for batch in batches(&data, kind.0) {
                            for index in 0..batch.len() {
                                assert_eq!(batch.get(index), column.get(row), "{kind:?} {row}");
                                row += 1;
                            }
                        }
                        assert_eq!(row, rows);
                    }
                }
            }
        }
    }

    /// The last two bytes of these columns are the code of the last row that has not code 0.
    #[test]
    fn a_code_past_the_entries_is_refused_when_codes_take_no_bits() {
        for kind in [
            (ColumnType::I64, 0),
            (ColumnType::Text, 1),
            (ColumnType::Text, 13),
        ] {
            let mut data = encoded(&column(kind, 1_024, (0, 5), false));
            let row = (0..1_024)
                .rev()
                .find(|row| row % 97 == 5 && row % 5 > 0)
                .unwrap();
            let end = data.len();
            for code in [5u16, u16::MAX] {
                data[end - 2..].copy_from_slice(&code.to_le_bytes());
                let mut out = ColumnVector::new(kind.0);
                let error = Dictionary.decode_batch(&data, 0, &mut out).unwrap_err();
                assert!(out.is_empty());
                assert_eq!(error, no_entry(&ColumnView::parse(&data).unwrap(), 0));
                assert_eq!(Dictionary.decode_one(&data, row), Err(error));
            }
        }
    }

    /// A slot behind the last row is not read, whatever stands there.
    #[test]
    fn a_code_behind_the_last_row_does_not_count() {
        for kind in [
            (ColumnType::I64, 0),
            (ColumnType::Text, 1),
            (ColumnType::Text, 13),
        ] {
            let whole = column(kind, 300, (0, 5), false);
            let mut data = encoded(&whole);
            let view = ColumnView::parse(&data).unwrap();
            let count = codes_of(&view, 0).unwrap().patch_count();
            // The positions stand in front of the codes, both padded to 8 bytes.
            let end = data.len();
            let last = end - 2 * count - round8(2 * count) + 2 * (count - 1);
            let position = u16::from_le_bytes([data[last], data[last + 1]]);
            data[last..last + 2].copy_from_slice(&1_000u16.to_le_bytes());
            data[end - 2..].copy_from_slice(&u16::MAX.to_le_bytes());
            let [batch] = batches(&data, kind.0).try_into().unwrap();
            for row in 0..300 {
                let want = if row == usize::from(position) {
                    value(kind.0, 0, kind.1)
                } else {
                    whole.get(row).unwrap()
                };
                assert_eq!(batch.get(row), Ok(want), "{kind:?} {row}");
            }
        }
    }
}
