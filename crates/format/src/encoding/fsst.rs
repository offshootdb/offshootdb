//! Encoding 9, FSST (`docs/format.md` 7.9): a table of up to 255 symbols of 1 to 8 bytes, and
//! each value as the codes of those symbols, a byte without a symbol as the escape 255 and then
//! itself. Every value can be decoded alone.
//!
//! The table is built from the bottom up, as in section 4 of Boncz, Neumann and Leis, "FSST: Fast
//! Random Access String Compression", PVLDB 13(11), 2020: each round compresses a sample with the
//! table of the round before and keeps the symbols, and the neighbours joined to one symbol, that
//! save the most. What a symbol saves is counted in another way than there. The paper takes how
//! often it was seen times its length, so the shifted copies of a text that comes often all get a
//! code, although one of them does the work. Here it is the codes that the sample would take more
//! without it, so a symbol that stands in another's shadow saves nothing and goes. Joining three
//! neighbours as well as two is from Chehaidar and others, "OptFSST: Optimized FSST String
//! Compression", 2026.

use crate::block::{
    EncodingId, MAX_BATCH_BYTES, MAX_FSST_SYMBOLS, MAX_SYMBOL_BYTES, corrupt, offset_by,
};
use crate::encoding::Encoding;
use crate::encoding::column::{
    ColumnBuilder, ColumnView, as_bytes, as_bytes_mut, decode_or_clear, fill_nulls,
};
use crate::encoding::packed::SLOTS;
use crate::encoding::plain::{
    estimate_by_share, missing_row, read_lengths, shared_at, total_of, value_at, write_lengths,
};
use base::{ColumnVector, Error, Result, Value, VarBytes};
use kernels::fsst as kernel;
use std::cmp::Ordering;

/// Encoding 9.
pub struct Fsst;

/// The code in front of a byte that no symbol stands for.
const ESCAPE: u8 = 255;
/// The bytes of values that the table is built from.
const SAMPLE_BYTES: usize = 16 * 1024;
/// The rounds of the construction.
const ROUNDS: usize = 14;
/// How many symbols the first round may add. Each round adds fewer, as a new symbol has not yet
/// shown what it saves beside the others.
const MOST_NEW: usize = 128;
const FEWEST_NEW: usize = 8;
/// The bytes of a piece of a value that is longer than the whole sample.
const PIECE_BYTES: usize = 1024;
/// The places for the candidates of a round, and how many of them may be taken. A sample of
/// random bytes has more candidates than that, and none that saves anything.
const PLACES: usize = 1 << 14;
const MOST_CANDIDATES: usize = PLACES / 4 * 3;

/// The first `len` bytes of a word, `len` being 1 to 8.
fn mask(len: usize) -> u64 {
    u64::MAX >> (64 - 8 * len.clamp(1, 8))
}

/// The first 8 bytes as a little-endian word, zeros past the end.
fn word_of(bytes: &[u8]) -> u64 {
    match bytes.first_chunk::<8>() {
        Some(&word) => u64::from_le_bytes(word),
        None => bytes
            .iter()
            .rev()
            .fold(0, |word, &byte| word << 8 | u64::from(byte)),
    }
}

/// A symbol of 1 to 8 bytes, its first byte lowest in the word, zeros above. In front of the first
/// symbol of a value stands one of no bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Symbol {
    word: u64,
    len: u8,
}

impl Symbol {
    fn byte(byte: u8) -> Symbol {
        Symbol {
            word: u64::from(byte),
            len: 1,
        }
    }

    fn len(self) -> usize {
        usize::from(self.len)
    }

    /// The bytes of this symbol and then those of `next`. `None` when either has none or they are
    /// over 8 together.
    fn followed_by(self, next: Symbol) -> Option<Symbol> {
        let len = self.len + next.len;
        if self.len == 0 || next.len == 0 || usize::from(len) > MAX_SYMBOL_BYTES {
            return None;
        }
        // `next` has a byte, so this one has at most 7.
        let above = next.word << (8 * u32::from(self.len));
        Some(Symbol {
            word: self.word | above,
            len,
        })
    }

    /// The order of the symbols' bytes.
    fn cmp_bytes(self, other: Symbol) -> Ordering {
        (self.word.swap_bytes(), self.len).cmp(&(other.word.swap_bytes(), other.len))
    }
}

/// A symbol of two bytes or more, as the search for the longest match keeps it.
#[derive(Clone, Copy, Debug)]
struct Long {
    symbol: Symbol,
    code: u8,
}

impl Long {
    fn prefix(self) -> u16 {
        self.symbol.word as u16
    }
}

/// A symbol table as the writer uses it.
struct SymbolTable {
    /// Code 0 first.
    symbols: Vec<Symbol>,
    /// The code of each single byte, or the escape.
    single: [u8; 256],
    /// The symbols of two bytes or more, by their first two bytes and then the longest first.
    long: Vec<Long>,
    /// For every first two bytes, 1 more than the place in `long` of the first symbol that starts
    /// with them, or 0. There are at most 255 places, so a byte holds it.
    starts: Vec<u8>,
}

impl SymbolTable {
    /// A table of these symbols, which become the codes 0, 1 and so on. More than 255 of them is
    /// `InvalidArgument`.
    fn new(symbols: Vec<Symbol>) -> Result<SymbolTable> {
        if symbols.len() > MAX_FSST_SYMBOLS {
            return Err(Error::InvalidArgument(format!(
                "a symbol table holds at most {MAX_FSST_SYMBOLS} symbols, not {}",
                symbols.len()
            )));
        }
        let mut single = [ESCAPE; 256];
        let mut long = Vec::new();
        for (code, &symbol) in symbols.iter().enumerate() {
            let code = code as u8;
            if symbol.len == 1 {
                if let Some(entry) = single.get_mut(usize::from(symbol.word as u8)) {
                    *entry = code;
                }
            } else {
                long.push(Long { symbol, code });
            }
        }
        long.sort_unstable_by(|a, b| {
            a.prefix()
                .cmp(&b.prefix())
                .then(b.symbol.len.cmp(&a.symbol.len))
                .then(a.symbol.cmp_bytes(b.symbol))
        });
        let mut starts = vec![0; 1 << 16];
        for (place, entry) in long.iter().enumerate().rev() {
            if let Some(start) = starts.get_mut(usize::from(entry.prefix())) {
                *start = place as u8 + 1;
            }
        }
        Ok(SymbolTable {
            symbols,
            single,
            long,
            starts,
        })
    }

    /// Builds the table for these values from a sample of them. The same values give the same table.
    ///
    /// Every byte that occurs gets a symbol, so that no value needs an escape, which some readers
    /// expand at two thirds of the speed. Only when all 256 occur do single bytes have to save as
    /// much as other symbols.
    fn train<'a>(values: impl Iterator<Item = &'a [u8]> + Clone) -> Result<SymbolTable> {
        let mut seen = [0u64; 256];
        for &byte in values.clone().flatten() {
            if let Some(seen) = seen.get_mut(usize::from(byte)) {
                *seen += 1;
            }
        }
        let total: u64 = seen.iter().sum();
        let mut singles: Vec<(u64, u8)> = seen.into_iter().zip(0..=u8::MAX).collect();
        singles.retain(|&(seen, _)| seen > 0);
        let mut fixed = singles.len();
        if fixed > MAX_FSST_SYMBOLS {
            singles.sort_unstable_by(|a, b| b.cmp(a));
            singles.truncate(MAX_FSST_SYMBOLS);
            fixed = 0;
        }
        let singles = singles.into_iter().map(|(_, byte)| Symbol::byte(byte));
        let mut table = SymbolTable::new(singles.collect())?;
        if total == 0 {
            return Ok(table);
        }

        let sample = pick_sample(values);
        let sampled: u64 = sample.iter().map(|value| value.len() as u64).sum();
        let mut candidates = Candidates::new();
        let room = MAX_FSST_SYMBOLS - fixed;
        for round in 0..ROUNDS {
            // The first rounds have many codes for each byte and only few good symbols to find, so
            // a part of the sample does for them.
            let every = match round {
                0..6 => 4,
                6..11 => 2,
                _ => 1,
            };
            let mut uses = [0; 256];
            for value in sample.iter().skip(round % every).step_by(every) {
                candidates.add_value(&table, value, &mut uses);
            }
            let new = (MOST_NEW * (ROUNDS - round) / ROUNDS).max(FEWEST_NEW);
            let mut kept = table.savings(fixed, &uses);
            candidates.take_best(&table, new, &mut kept);
            kept.sort_unstable_by(by_savings);
            kept.truncate(room);
            table = table.with_symbols(fixed, kept.iter().map(|&(symbol, _)| symbol))?;
        }

        // A symbol has to save more than its place in the table takes.
        let mut uses = [0; 256];
        for value in &sample {
            table.parse(value, |code, _| {
                if let Some(uses) = uses.get_mut(usize::from(code)) {
                    *uses += 1;
                }
            });
        }
        let mut kept = table.savings(fixed, &uses);
        kept.retain(|&(symbol, saves)| {
            u64::from(saves) * total > (1 + u64::from(symbol.len)) * sampled
        });
        kept.sort_unstable_by(by_savings);
        table.with_symbols(fixed, kept.iter().map(|&(symbol, _)| symbol))
    }

    /// The first `fixed` symbols of this table and then these.
    fn with_symbols(
        &self,
        fixed: usize,
        others: impl Iterator<Item = Symbol>,
    ) -> Result<SymbolTable> {
        let fixed = self.symbols.iter().take(fixed).copied();
        SymbolTable::new(fixed.chain(others).collect())
    }

    /// The symbols behind the first `fixed`, each with the codes that a text would take more
    /// without it, `uses` being how often each code is used in that text.
    fn savings(&self, fixed: usize, uses: &[u32; 256]) -> Vec<(Symbol, u32)> {
        let symbols = self.symbols.iter().zip(uses).zip(0..=u8::MAX).skip(fixed);
        let savings = symbols.map(|((&symbol, &uses), code)| {
            let bytes = symbol.word.to_le_bytes();
            let mut rest = bytes.get(..symbol.len()).unwrap_or_default();
            // A symbol is one code. What it takes without it, less that one.
            let mut more = 0;
            while !rest.is_empty() {
                let (other, len) = self.longest_but(code, rest);
                more += if other == ESCAPE { 2 } else { 1 };
                rest = rest.get(len..).unwrap_or_default();
            }
            (symbol, uses * (more - 1))
        });
        savings.collect()
    }

    /// The code and length of the longest symbol that `rest` starts with, or the escape and 1.
    /// `rest` has at least one byte.
    #[inline]
    fn longest(&self, rest: &[u8]) -> (u8, usize) {
        self.longest_but(ESCAPE, rest)
    }

    /// [`SymbolTable::longest`] as if this code had no symbol.
    #[inline]
    fn longest_but(&self, without: u8, rest: &[u8]) -> (u8, usize) {
        let word = word_of(rest);
        if rest.len() >= 2 {
            let prefix = word as u16;
            let start = self.starts.get(usize::from(prefix)).copied().unwrap_or(0);
            if let Some(first) = usize::from(start).checked_sub(1) {
                let candidates = self.long.get(first..).unwrap_or_default();
                for entry in candidates.iter().take_while(|e| e.prefix() == prefix) {
                    let len = entry.symbol.len();
                    if len <= rest.len()
                        && word & mask(len) == entry.symbol.word
                        && entry.code != without
                    {
                        return (entry.code, len);
                    }
                }
            }
        }
        let code = self.single.get(usize::from(word as u8)).copied();
        (code.filter(|&code| code != without).unwrap_or(ESCAPE), 1)
    }

    /// Calls `each` with the code of every symbol of a value, and with the symbol. A byte without
    /// one comes as the escape and itself.
    #[inline]
    fn parse(&self, value: &[u8], mut each: impl FnMut(u8, Symbol)) {
        let mut rest = value;
        while let Some(&first) = rest.first() {
            let (code, len) = self.longest(rest);
            let symbol = self.symbols.get(usize::from(code)).copied();
            each(code, symbol.unwrap_or(Symbol::byte(first)));
            rest = rest.get(len..).unwrap_or_default();
        }
    }

    /// Appends the codes of one value.
    fn compress(&self, value: &[u8], out: &mut Vec<u8>) {
        let mut rest = value;
        while let Some(&first) = rest.first() {
            let (code, len) = self.longest(rest);
            out.push(code);
            if code == ESCAPE {
                out.push(first);
            }
            rest = rest.get(len..).unwrap_or_default();
        }
    }

    /// Appends the table as `docs/format.md` 7.9 writes it: the count, the lengths, the symbols.
    fn write(&self, out: &mut Vec<u8>) {
        out.push(self.symbols.len() as u8);
        out.extend(self.symbols.iter().map(|symbol| symbol.len));
        for symbol in &self.symbols {
            let bytes = symbol.word.to_le_bytes();
            out.extend_from_slice(bytes.get(..symbol.len()).unwrap_or_default());
        }
    }
}

/// The most saved first, and among equals the order of the symbols' bytes.
fn by_savings(a: &(Symbol, u32), b: &(Symbol, u32)) -> Ordering {
    b.1.cmp(&a.1).then(a.0.cmp_bytes(b.0))
}

/// A symbol that a round could add, and the codes it would save. One of no bytes is a free place.
#[derive(Clone, Copy, Debug, Default)]
struct Candidate {
    word: u64,
    saves: u32,
    len: u8,
}

impl Candidate {
    fn symbol(self) -> Symbol {
        Symbol {
            word: self.word,
            len: self.len,
        }
    }
}

/// The candidates of a round, in a table that is searched from the place that the symbol's bytes
/// give.
struct Candidates {
    places: Vec<Candidate>,
    /// The places that are taken.
    taken: Vec<u16>,
}

impl Candidates {
    fn new() -> Candidates {
        Candidates {
            places: vec![Default::default(); PLACES],
            taken: Vec::with_capacity(MOST_CANDIDATES),
        }
    }

    /// The place that holds this symbol, or the free one where it would go.
    #[inline]
    fn place_of(&self, symbol: Symbol) -> usize {
        // Multiplicative hashing: the highest bits of the product with 2^64 over the golden ratio.
        let mixed = (symbol.word ^ u64::from(symbol.len) << 60).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut at = (mixed >> (64 - PLACES.trailing_zeros())) as usize;
        // A quarter of the places at least is free, so this ends.
        while let Some(held) = self.places.get(at) {
            if held.len == 0 || held.symbol() == symbol {
                break;
            }
            at = (at + 1) % PLACES;
        }
        at
    }

    /// Adds what a symbol would save.
    #[inline]
    fn add(&mut self, symbol: Symbol, saves: u32) {
        let at = self.place_of(symbol);
        if let Some(held) = self.places.get_mut(at) {
            if held.len == 0 {
                if self.taken.len() == MOST_CANDIDATES {
                    return;
                }
                (held.word, held.len) = (symbol.word, symbol.len);
                self.taken.push(at as u16);
            }
            held.saves += saves;
        }
    }

    /// Compresses one value with `table`, and counts how often it uses each code and what its
    /// neighbours would save as one symbol: a code for two of them, and two codes for three.
    /// Neighbours never span two values.
    fn add_value(&mut self, table: &SymbolTable, value: &[u8], uses: &mut [u32; 256]) {
        let (mut first, mut second) = (Symbol::default(), Symbol::default());
        table.parse(value, |code, third| {
            if let Some(uses) = uses.get_mut(usize::from(code)) {
                *uses += 1;
            }
            if code == ESCAPE {
                self.add(third, 1);
            }
            if let Some(pair) = second.followed_by(third) {
                self.add(pair, 1);
                if let Some(three) = first.followed_by(pair) {
                    self.add(three, 2);
                }
            }
            (first, second) = (second, third);
        });
    }

    /// Appends the `most` candidates that save the most and are not in `table`, in any order, and
    /// forgets them all. What was seen only once is not worth a code.
    fn take_best(&mut self, table: &SymbolTable, most: usize, to: &mut Vec<(Symbol, u32)>) {
        for &symbol in &table.symbols {
            let at = self.place_of(symbol);
            if let Some(held) = self.places.get_mut(at) {
                held.saves = 0;
            }
        }
        let mut best = Vec::with_capacity(self.taken.len());
        for at in self.taken.drain(..) {
            if let Some(place) = self.places.get_mut(usize::from(at)) {
                let held = std::mem::take(place);
                if held.saves > 1 {
                    best.push((held.symbol(), held.saves));
                }
            }
        }
        if best.len() > most {
            best.select_nth_unstable_by(most, by_savings);
            best.truncate(most);
        }
        to.append(&mut best);
    }
}

/// The sample of the construction: at most 16 KB of whole values picked evenly over those that
/// are not empty. A value that is longer than the whole sample gives evenly spaced pieces of
/// itself, else a column of long values would have no sample. No random numbers.
fn pick_sample<'a>(values: impl Iterator<Item = &'a [u8]> + Clone) -> Vec<&'a [u8]> {
    let filled = values.filter(|value| !value.is_empty());
    let (mut count, mut total) = (0usize, 0usize);
    for value in filled.clone() {
        count += 1;
        total += value.len();
    }
    if total <= SAMPLE_BYTES {
        return filled.collect();
    }
    // As many values as fit at the average length.
    let picks = (SAMPLE_BYTES * count).div_ceil(total).min(count).max(1);
    let mut sample = Vec::new();
    let (mut left, mut pick) = (SAMPLE_BYTES, 0);
    for (place, value) in filled.enumerate() {
        if pick >= picks || place < pick * count / picks {
            continue;
        }
        pick += 1;
        if value.len() <= left {
            sample.push(value);
            left -= value.len();
        } else if value.len() > SAMPLE_BYTES {
            let share = (SAMPLE_BYTES / picks).min(left);
            let pieces = share.div_ceil(PIECE_BYTES);
            let last = value.len() - PIECE_BYTES;
            for piece in 0..pieces {
                let at = piece * last / pieces.saturating_sub(1).max(1);
                let len = PIECE_BYTES.min(share - piece * PIECE_BYTES);
                if let Some(bytes) = value.get(at..).and_then(|rest| rest.get(..len)) {
                    sample.push(bytes);
                    left -= len;
                }
            }
        }
    }
    sample
}

/// Reads the table at the start of `bytes` into an empty one, for the values of a whole batch or for
/// a long one, and gives the bytes it takes. Errors are those of [`Symbols::parse`].
fn read_for_many(bytes: &[u8], table: &mut kernel::Symbols) -> Result<usize> {
    let read = bytes.split_first().and_then(|(&count, rest)| {
        let (lengths, symbols) = rest.split_at_checked(usize::from(count))?;
        Some(1 + lengths.len() + table.read(lengths, symbols)?)
    });
    match read {
        Some(used) => Ok(used),
        None => Err(match Symbols::parse(bytes) {
            Err(error) => error,
            Ok(_) => corrupt("a symbol table that cannot be read", 0),
        }),
    }
}

/// A symbol table as a reader uses it for one short value. It is on the stack, so reading it takes
/// no memory.
pub(super) struct Symbols {
    words: [u64; 256],
    /// 0 for a code without a symbol.
    lens: [u8; 256],
}

impl Symbols {
    /// Reads the table at the start of `bytes`, which may go on behind it, and gives the bytes
    /// the table takes. Errors count their offset from the start of the table.
    fn parse(bytes: &[u8]) -> Result<(Symbols, usize)> {
        let short = || corrupt("a symbol table past its end", bytes.len() as u64);
        let (&count, rest) = bytes.split_first().ok_or_else(short)?;
        let count = usize::from(count);
        let lengths = rest.get(..count).ok_or_else(short)?;
        let mut table = Symbols {
            words: [0; 256],
            lens: [0; 256],
        };
        let mut at = count;
        let places = table.words.iter_mut().zip(&mut table.lens);
        for (code, (&len, (word, kept))) in lengths.iter().zip(places).enumerate() {
            if len == 0 || usize::from(len) > MAX_SYMBOL_BYTES {
                return Err(corrupt("a symbol of no or too many bytes", 1 + code as u64));
            }
            let len_bytes = usize::from(len);
            let symbols = rest.get(at..).ok_or_else(short)?;
            *word = match symbols.first_chunk::<8>() {
                Some(&bytes) => u64::from_le_bytes(bytes) & mask(len_bytes),
                None => word_of(symbols.get(..len_bytes).ok_or_else(short)?),
            };
            *kept = len;
            at += usize::from(len);
        }
        Ok((table, 1 + at))
    }

    fn len_of(&self, code: u8) -> usize {
        usize::from(self.lens.get(usize::from(code)).copied().unwrap_or(0))
    }

    /// The bytes one value decodes to. Checks every code, so that [`Symbols::expand`] cannot
    /// fail. `at` is where `codes` starts, for the offset of an error.
    pub(super) fn decoded_len(&self, codes: &[u8], at: usize) -> Result<usize> {
        let (mut size, mut next) = (0usize, 0usize);
        while let Some(&code) = codes.get(next) {
            if code == ESCAPE {
                if next + 1 == codes.len() {
                    return Err(corrupt("an escape that ends its value", (at + next) as u64));
                }
                size += 1;
                next += 2;
            } else {
                let len = self.len_of(code);
                if len == 0 {
                    return Err(corrupt("a code without a symbol", (at + next) as u64));
                }
                size += len;
                next += 1;
            }
        }
        Ok(size)
    }

    /// Checks every code of the values of a batch, and that they decode to no more than a batch
    /// may hold. `at` is where `codes` starts, for the offset of an error.
    fn check(&self, codes: &[u8], lengths: &[u32], at: usize) -> Result<()> {
        let (mut rest, mut total, mut next) = (codes, 0, at);
        for &len in lengths {
            let (value, after) = rest
                .split_at_checked(len as usize)
                .ok_or_else(missing_row)?;
            total += self.decoded_len(value, next)?;
            if total > MAX_BATCH_BYTES {
                return Err(too_long(at));
            }
            rest = after;
            next += value.len();
        }
        Ok(())
    }

    /// Writes one value at the start of `out`, which holds at least [`Symbols::decoded_len`]
    /// bytes, and gives how many it wrote. A code copies 8 bytes while `out` has room for them,
    /// so bytes behind the value may change.
    #[inline]
    pub(super) fn expand(&self, codes: &[u8], out: &mut [u8]) -> usize {
        let (mut written, mut next) = (0usize, 0usize);
        while let Some(&code) = codes.get(next) {
            let Some(room) = out.get_mut(written..) else {
                break;
            };
            if code == ESCAPE {
                if let (Some(to), Some(&byte)) = (room.first_mut(), codes.get(next + 1)) {
                    *to = byte;
                }
                written += 1;
                next += 2;
            } else {
                let len = self.len_of(code);
                let word = self.words.get(usize::from(code)).copied().unwrap_or(0);
                if let Some(to) = room.first_chunk_mut::<8>() {
                    *to = word.to_le_bytes();
                } else if let Some(to) = room.get_mut(..len) {
                    let bytes = word.to_le_bytes();
                    to.copy_from_slice(bytes.get(..len).unwrap_or_default());
                }
                written += len;
                next += 1;
            }
        }
        written
    }
}

/// The table of a column, which is its whole shared part.
pub(super) fn table_of(view: &ColumnView<'_>) -> Result<Symbols> {
    let shared = view.shared();
    let at = shared_at(view);
    let (table, used) = Symbols::parse(shared).map_err(|error| offset_by(error, at))?;
    if used != shared.len() {
        return Err(other_length(view));
    }
    Ok(table)
}

fn other_length(view: &ColumnView<'_>) -> Error {
    corrupt("a symbol table of another length", shared_at(view) as u64)
}

/// The codes of one batch, which must be exactly what its lengths say, and where they start in
/// the column data. A value takes at most two codes a byte, so those of a batch take at most
/// twice what a batch decodes to.
pub(super) fn codes_of<'a>(
    view: &ColumnView<'a>,
    batch: usize,
    lengths: &mut [u32; SLOTS],
) -> Result<(&'a [u8], usize)> {
    let at = view.batch_offset(batch);
    let rows = view.batch_rows(batch).len();
    let bytes = view.batch(batch)?;
    let (total, codes) = read_lengths(bytes, at, 2 * MAX_BATCH_BYTES, lengths, rows)?;
    if codes.len() != total {
        return Err(corrupt(
            "an FSST batch of another length than its values",
            at as u64,
        ));
    }
    Ok((codes, at + bytes.len() - codes.len()))
}

fn too_long(at: usize) -> Error {
    corrupt("values that decode to more than a batch", at as u64)
}

impl Encoding for Fsst {
    fn id(&self) -> EncodingId {
        EncodingId::FSST
    }

    fn name(&self) -> &'static str {
        "fsst"
    }

    fn estimate(&self, sample: &ColumnVector) -> Option<usize> {
        estimate_by_share(sample, |part| {
            let mut out = Vec::new();
            self.encode(part, &mut out).ok()?;
            Some(out.len())
        })
    }

    fn encode(&self, column: &ColumnVector, out: &mut Vec<u8>) -> Result<()> {
        let column = fill_nulls(column)?;
        let mut builder = ColumnBuilder::new(out, EncodingId::FSST, &column)?;
        let values = as_bytes(&column.data)?;
        let all = (0..values.len()).map(|row| values.get(row).unwrap_or_default());
        let table = SymbolTable::train(all)?;
        let mut shared = Vec::new();
        table.write(&mut shared);
        builder.set_shared(&shared)?;

        let mut codes = Vec::new();
        let mut lengths = Vec::with_capacity(SLOTS);
        for batch in 0..builder.batches() {
            codes.clear();
            lengths.clear();
            for row in builder.batch_rows(batch) {
                let before = codes.len();
                table.compress(values.get(row).ok_or_else(missing_row)?, &mut codes);
                lengths.push((codes.len() - before) as u32);
            }
            let to = builder.batch();
            write_lengths(&lengths, to)?;
            to.extend_from_slice(&codes);
        }
        builder.finish()
    }

    fn decode_batch(&self, data: &[u8], batch: usize, out: &mut ColumnVector) -> Result<()> {
        decode_around(data, batch, &[], out, |_, _| Ok(()))
    }

    fn decode_one(&self, data: &[u8], row: u32) -> Result<Value> {
        let mut view = ColumnView::empty();
        view.read_as(data, EncodingId::FSST)?;
        let (batch, index) = view.locate(row)?;
        if view.is_null(row as usize) {
            return Ok(Value::Null);
        }
        let table = table_of(&view)?;
        let mut lengths = [0; SLOTS];
        let (codes, at) = codes_of(&view, batch, &mut lengths)?;
        let value = value_at(&lengths, codes, index)?;
        let len = table.decoded_len(value, at)?;
        if len > MAX_BATCH_BYTES {
            return Err(too_long(at));
        }
        let mut out = vec![0; len];
        table.expand(value, &mut out);
        Ok(Value::Bytes(out.into_boxed_slice()))
    }
}

/// Fills `out` with one batch, as [`Encoding::decode_batch`] does, but for the rows of `others`,
/// which rise and count from the start of the batch. For each of them `put` appends the value to the
/// bytes and to the offsets. In the batch such a row has to be an empty value that is not null.
///
/// So the values around long ones go where they belong at once. A batch that is decoded first and
/// then opened for them is copied twice.
pub(crate) fn decode_around(
    data: &[u8],
    batch: usize,
    others: &[usize],
    out: &mut ColumnVector,
    mut put: impl FnMut(usize, &mut VarBytes) -> Result<()>,
) -> Result<()> {
    decode_or_clear(out, |out| {
        let mut view = ColumnView::empty();
        view.read_as(data, EncodingId::FSST)?;
        view.check_output(&out.data)?;
        let mut symbols = kernel::Symbols::empty();
        let used = read_for_many(view.shared(), &mut symbols)
            .map_err(|error| offset_by(error, shared_at(&view)))?;
        if used != view.shared().len() {
            return Err(other_length(&view));
        }
        let mut lengths = [0; SLOTS];
        let (codes, at) = codes_of(&view, batch, &mut lengths)?;
        let rows = view.batch_rows(batch);
        let lengths = lengths.get(..rows.len()).unwrap_or_default();

        // So many codes may stand for more than a batch may hold, so their size is taken first. A
        // block of our writer never has them.
        if codes.len() > MAX_BATCH_BYTES / MAX_SYMBOL_BYTES {
            table_of(&view)?.check(codes, lengths, at)?;
        }
        let values = as_bytes_mut(&mut out.data)?;
        let (mut done, mut rest, mut room) = (0, codes, MAX_BATCH_BYTES);
        for &other in others.iter().chain([&rows.len()]) {
            let part = lengths.get(done..other).ok_or_else(missing_row)?;
            // `codes_of` has checked that all of them add up to the codes.
            let count = total_of(part) as usize;
            let (codes_here, behind) = rest.split_at_checked(count).ok_or_else(missing_row)?;
            // One pass over sound codes. It takes at most 8 bytes for each, which is what
            // `value_bytes` of the reader counts.
            let before = values.bytes.len();
            let (bytes, ends) = (&mut values.bytes, &mut values.offsets);
            if !kernel::expand(&symbols, codes_here, part, room, bytes, ends)? {
                // For the place of the damage.
                table_of(&view)?.check(codes, lengths, at)?;
                return Err(corrupt("codes that do not expand", at as u64));
            }
            room -= values.bytes.len() - before;
            (done, rest) = (other, behind);
            if other < rows.len() {
                if lengths.get(other) != Some(&0) || view.is_null(rows.start + other) {
                    return Err(corrupt(
                        "a long value where no empty value stands",
                        view.batch_offset(batch) as u64,
                    ));
                }
                put(other, values)?;
                done += 1;
            }
        }
        view.finish_batch(batch, out)
    })
}

/// Writes a symbol table made for `value` and then the codes of `value`, as a long value chunk
/// stores them (`docs/format.md` 8.2). A value of over 8 MiB is `InvalidArgument`.
pub fn compress_one(value: &[u8], out: &mut Vec<u8>) -> Result<()> {
    if value.len() > MAX_BATCH_BYTES {
        return Err(Error::InvalidArgument(format!(
            "{} bytes are over the {MAX_BATCH_BYTES} of one value",
            value.len()
        )));
    }
    let table = SymbolTable::train(std::iter::once(value))?;
    table.write(out);
    table.compress(value, out);
    Ok(())
}

/// Reads what [`compress_one`] wrote and appends the value, which must be exactly `raw_len`
/// bytes. On an error `out` is as it was.
pub fn expand_one(bytes: &[u8], raw_len: usize, out: &mut Vec<u8>) -> Result<()> {
    if raw_len > MAX_BATCH_BYTES {
        return Err(corrupt("a value of more than 8 MiB", 0));
    }
    let mut symbols = kernel::Symbols::empty();
    let used = read_for_many(bytes, &mut symbols)?;
    let codes = bytes.get(used..).unwrap_or_default();
    let (start, mut end) = (out.len(), Vec::new());
    let codes_len = u32::try_from(codes.len()).map_err(|_| too_long(used))?;
    // Many long values may go into one vector. The kernel makes room for no more than this one, so
    // each of them would move all in front of it.
    out.reserve(raw_len.min(MAX_SYMBOL_BYTES * codes.len()) + 8 * 1024);
    if kernel::expand(&symbols, codes, &[codes_len], raw_len, out, &mut end)?
        && out.len() - start == raw_len
    {
        return Ok(());
    }
    out.truncate(start);
    // For the place of a code that cannot be.
    Symbols::parse(bytes)?.0.decoded_len(codes, used)?;
    Err(corrupt("codes that decode to another length", used as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbol(bytes: &[u8]) -> Symbol {
        Symbol {
            word: word_of(bytes),
            len: bytes.len() as u8,
        }
    }

    fn written(table: &SymbolTable) -> Vec<u8> {
        let mut out = Vec::new();
        table.write(&mut out);
        out
    }

    fn corrupt_at(result: Result<()>) -> u64 {
        match result {
            Err(Error::Corrupt { offset, .. }) => offset,
            other => panic!("not Corrupt: {other:?}"),
        }
    }

    #[test]
    fn the_table_and_the_codes_are_those_of_the_document() {
        let table = SymbolTable::new(vec![symbol(b"a"), symbol(b"ab"), symbol(b"abcdefgh")]);
        let table = table.unwrap();
        let mut bytes = written(&table);
        assert_eq!(bytes, b"\x03\x01\x02\x08aababcdefgh");
        // The longest symbol wins, and a byte without one is escaped.
        table.compress(b"abcdefghabZa", &mut bytes);
        assert_eq!(bytes[15..], [2, 1, ESCAPE, b'Z', 0]);
        let mut out = Vec::new();
        expand_one(&bytes, 12, &mut out).unwrap();
        assert_eq!(out, b"abcdefghabZa");
        // Behind the value, what is there stays.
        expand_one(&bytes, 12, &mut out).unwrap();
        assert_eq!(out, b"abcdefghabZaabcdefghabZa");
    }

    #[test]
    fn a_table_takes_at_most_255_symbols_of_1_to_8_bytes() {
        let symbols = |n: u16| (0..n).map(|i| symbol(&i.to_le_bytes())).collect();
        assert!(SymbolTable::new(symbols(255)).is_ok());
        let refused = SymbolTable::new(symbols(256)).map(|_| ());
        assert!(matches!(refused, Err(Error::InvalidArgument(_))));

        // On the reading side the count is one byte, so only the lengths can be wrong.
        for (table, at) in [(&b"\x01\x00"[..], 1), (b"\x02\x01\x09abcdefghij", 2)] {
            let mut out = Vec::new();
            assert_eq!(corrupt_at(expand_one(table, 0, &mut out)), at);
            assert_eq!(out, []);
        }
    }

    #[test]
    fn what_no_writer_makes_is_refused() {
        // One symbol "ab"; code 0 is the only code.
        let table = b"\x01\x02ab";
        let with = |codes: &[u8]| [&table[..], codes].concat();
        let expand = |bytes: &[u8], raw_len| {
            let mut out = vec![7];
            let result = expand_one(bytes, raw_len, &mut out);
            if result.is_err() {
                assert_eq!(out, [7]);
            }
            result
        };
        assert_eq!(expand(&with(&[0, ESCAPE, b'z']), 3), Ok(()));
        assert_eq!(corrupt_at(expand(&with(&[0, 1]), 4)), 5, "no symbol");
        assert_eq!(corrupt_at(expand(&with(&[254]), 2)), 4, "no symbol");
        assert_eq!(corrupt_at(expand(&with(&[0, ESCAPE]), 3)), 5, "no byte");
        assert_eq!(corrupt_at(expand(&with(&[0]), 1)), 4, "too long");
        assert_eq!(corrupt_at(expand(&with(&[0]), 3)), 4, "too short");
        assert_eq!(corrupt_at(expand(&with(&[0]), MAX_BATCH_BYTES + 1)), 0);
        for cut in 0..table.len() {
            assert!(expand(&table[..cut], 0).is_err(), "cut at {cut}");
        }
    }

    #[test]
    fn a_table_learns_the_words_of_its_sample() {
        let value = b"status=active;status=closed;status=active;".repeat(20);
        let mut bytes = Vec::new();
        compress_one(&value, &mut bytes).unwrap();
        assert!(bytes.len() * 3 < value.len(), "{} bytes", bytes.len());
        let mut again = Vec::new();
        compress_one(&value, &mut again).unwrap();
        assert_eq!(again, bytes);
        let mut out = Vec::new();
        expand_one(&bytes, value.len(), &mut out).unwrap();
        assert_eq!(out, value);

        let long = vec![0; MAX_BATCH_BYTES + 1];
        assert!(matches!(
            compress_one(&long, &mut Vec::new()),
            Err(Error::InvalidArgument(_))
        ));
        let mut empty = Vec::new();
        compress_one(b"", &mut empty).unwrap();
        assert_eq!(empty, [0]);
    }

    #[test]
    fn the_sample_is_whole_values_spread_over_the_column() {
        let values: Vec<Vec<u8>> = (0..4_000u32)
            .map(|i| format!("value number {i:06}").into_bytes())
            .collect();
        let all = values.iter().map(Vec::as_slice);
        let sample = pick_sample(all);
        let bytes: usize = sample.iter().map(|v| v.len()).sum();
        assert!(
            (SAMPLE_BYTES - 20..=SAMPLE_BYTES).contains(&bytes),
            "{bytes}"
        );
        assert_eq!(sample[0], values[0]);
        let last = sample[sample.len() - 1];
        assert!(last > &values[3_900][..], "picks reach the end");

        // A value longer than the sample gives pieces from its whole length.
        let long: Vec<u8> = (0..1_000_000u32).map(|i| (i / 4_000) as u8).collect();
        let sample = pick_sample(std::iter::once(&long[..]));
        assert_eq!(sample.len(), 16);
        assert_eq!(sample.iter().map(|v| v.len()).sum::<usize>(), SAMPLE_BYTES);
        assert_eq!(sample[15], &long[long.len() - PIECE_BYTES..]);
    }

    /// The codes of every batch of a column of these texts, whose escapes are counted.
    fn escapes(texts: &[Vec<u8>]) -> usize {
        let mut column = ColumnVector::new(base::ColumnType::Bytes);
        for text in texts {
            column.push(&Value::Bytes(text.clone().into())).unwrap();
        }
        let mut data = Vec::new();
        Fsst.encode(&column, &mut data).unwrap();
        let view = ColumnView::parse(&data).unwrap();
        let mut escapes = 0;
        for batch in 0..view.batches() {
            let mut out = ColumnVector::new(base::ColumnType::Bytes);
            Fsst.decode_batch(&data, batch, &mut out).unwrap();
            for (index, row) in view.batch_rows(batch).enumerate() {
                assert_eq!(out.get(index), column.get(row), "row {row}");
            }
            let mut rest = codes_of(&view, batch, &mut [0; SLOTS]).unwrap().0;
            while let [first, after @ ..] = rest {
                rest = after;
                if *first == ESCAPE {
                    escapes += 1;
                    rest = after.get(1..).unwrap_or_default();
                }
            }
        }
        escapes
    }

    /// A letter that the sample does not hold has a symbol all the same, unless there are more
    /// letters than codes.
    #[test]
    fn text_needs_no_escape_while_its_bytes_fit_the_table() {
        let words = [
            "order ",
            "shipped ",
            "to ",
            "customer ",
            "late ",
            "invoice ",
        ];
        let mut texts: Vec<Vec<u8>> = (0..3_000usize)
            .map(|row| {
                let words = (0..8).map(|word| words[(row * 7 + word * word) % words.len()]);
                words.collect::<String>().into_bytes()
            })
            .collect();
        for (row, byte) in (0u8..=255)
            .filter(|b| !b.is_ascii_lowercase())
            .take(200)
            .enumerate()
        {
            texts[row * 13 + 1].push(byte);
        }
        assert_eq!(escapes(&texts), 0);
        // Every byte there is: one of the 256 has no code.
        texts[2_999].extend(0..=255);
        assert!(escapes(&texts) > 0);
    }

    #[test]
    fn a_long_value_needs_no_escape_either() {
        let mut value = b"the same words again and again, ".repeat(2_000);
        value[40_000] = b'%';
        let mut out = Vec::new();
        compress_one(&value, &mut out).unwrap();
        let (_, used) = Symbols::parse(&out).unwrap();
        assert!(!out[used..].contains(&ESCAPE));
        let mut back = Vec::new();
        expand_one(&out, value.len(), &mut back).unwrap();
        assert!(back == value);
    }

    /// How often each symbol of a table is used for a text.
    fn uses(table: &SymbolTable, text: &[u8]) -> Vec<usize> {
        let mut uses = vec![0; table.symbols.len()];
        table.parse(text, |code, _| uses[usize::from(code)] += 1);
        uses
    }

    /// Of a text that repeats, every shifted copy of eight bytes comes as often as the others. Only
    /// those that the codes use may take a place.
    #[test]
    fn a_symbol_in_the_shadow_of_another_gets_no_code() {
        let mut text = Vec::new();
        for number in 0..400u32 {
            let line = format!(
                r#"{{"tool_call_id":"{:08x}","finished_at":{},"status":"success"}},"#,
                number.wrapping_mul(2_654_435_761),
                number * 7_919
            );
            text.extend_from_slice(line.as_bytes());
        }
        let table = SymbolTable::train(std::iter::once(&text[..])).unwrap();
        let uses = uses(&table, &text);
        // One or two may be there for where a piece of the sample begins.
        let long = table.symbols.iter().zip(&uses).filter(|(s, _)| s.len > 1);
        let idle = long.filter(|&(_, &uses)| uses == 0).count();
        assert!(idle <= 4, "{idle} symbols have no use");
        let codes: usize = uses.iter().sum();
        assert!(
            codes * 4 < text.len(),
            "{codes} codes for {} bytes",
            text.len()
        );
    }

    /// 256 different bytes and 255 codes: the escape is for one that is rare.
    #[test]
    fn the_byte_without_a_symbol_is_not_a_frequent_one() {
        let mut text: Vec<u8> = (0..=255).collect();
        text.extend((0..20_000u32).map(|at| (at * at % 251) as u8));
        let table = SymbolTable::train(std::iter::once(&text[..])).unwrap();
        assert!(table.symbols.len() <= MAX_FSST_SYMBOLS);
        let mut codes = Vec::new();
        table.compress(&text, &mut codes);
        let escapes = codes.iter().filter(|&&code| code == ESCAPE).count();
        assert!(escapes < 200, "{escapes} escapes");
    }

    #[test]
    fn other_values_are_put_where_empty_ones_stand() {
        let texts = ["", "one", "", "", "two two", ""];
        let mut column = ColumnVector::new(base::ColumnType::Bytes);
        for text in texts {
            column
                .push(&Value::Bytes(text.as_bytes().to_vec().into()))
                .unwrap();
        }
        let mut data = Vec::new();
        Fsst.encode(&column, &mut data).unwrap();
        let around = |others: &[usize]| {
            let mut out = ColumnVector::new(base::ColumnType::Bytes);
            let result = decode_around(&data, 0, others, &mut out, |row, values| {
                values.push(format!("<{row}>").as_bytes())
            });
            result.map(|()| {
                let values = as_bytes(&out.data).unwrap();
                let texts = (0..values.len()).map(|row| values.get(row).unwrap().to_vec());
                texts.map(|text| String::from_utf8(text).unwrap()).collect()
            })
        };
        let some = |texts: &[&str]| -> Result<Vec<String>> {
            Ok(texts.iter().map(|&text| text.to_owned()).collect())
        };
        assert_eq!(around(&[]), some(&texts));
        assert_eq!(
            around(&[0, 2, 3, 5]),
            some(&["<0>", "one", "<2>", "<3>", "two two", "<5>"])
        );
        assert_eq!(around(&[3]), some(&["", "one", "", "<3>", "two two", ""]));
        // A value that is there is no place for another.
        assert!(matches!(around(&[1]), Err(Error::Corrupt { .. })));
        assert!(matches!(around(&[0, 4]), Err(Error::Corrupt { .. })));
    }
}
