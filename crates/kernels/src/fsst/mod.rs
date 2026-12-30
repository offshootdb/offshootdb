//! Expanding the codes of FSST (`docs/format.md` 7.9) for many values at once.
//!
//! A code below 255 stands for a symbol of 1 to 8 bytes, and 255 is the escape: the byte behind
//! it stands for itself. A value never ends with an escape.

mod scalar;
mod word;
mod x86;

use crate::level;
use base::{Error, Result};
use std::sync::OnceLock;

/// The code in front of a byte that no symbol stands for.
pub const ESCAPE: u8 = 255;
/// The most bytes of a symbol.
pub const MAX_SYMBOL_BYTES: usize = 8;

/// In place of a length: no symbol has this code.
const NO_SYMBOL: u8 = 0x80;

/// A symbol table as the kernel reads it. Place `c` is what code `c` writes, and place `256 + b`
/// what byte `b` writes behind an escape. The escape itself writes nothing.
///
/// Every length is at most 8 or [`NO_SYMBOL`], which `word.rs` relies on. The bytes of a word past
/// its length are zero, which `x86.rs` relies on for right results, never for memory.
#[derive(Clone, Debug)]
pub struct Symbols {
    words: [u64; 512],
    lens: [u8; 512],
    /// Every code below this one has a symbol. At most 255, as the escape has none.
    dense: u8,
    /// No symbol has a zero byte.
    no_zeros: bool,
}

/// The bytes of a word that a symbol of so many bytes has.
const BYTES_OF: [u64; MAX_SYMBOL_BYTES + 1] = {
    let mut masks = [0; MAX_SYMBOL_BYTES + 1];
    let mut len = 1;
    while len <= MAX_SYMBOL_BYTES {
        masks[len] = u64::MAX >> (64 - 8 * len);
        len += 1;
    }
    masks
};

/// The highest bit of the lowest byte of a word that is zero, and maybe of others above it.
fn zero_bytes(word: u64) -> u64 {
    word.wrapping_sub(0x0101_0101_0101_0101) & !word & 0x8080_8080_8080_8080
}

/// A table without a symbol, where the other tables begin.
static EMPTY: Symbols = {
    let (mut words, mut lens) = ([0; 512], [NO_SYMBOL; 512]);
    lens[ESCAPE as usize] = 0;
    let mut byte = 0;
    while byte < 256 {
        words[256 + byte] = byte as u64;
        lens[256 + byte] = 1;
        byte += 1;
    }
    Symbols {
        words,
        lens,
        dense: 0,
        no_zeros: true,
    }
};

impl Symbols {
    /// The table of these symbols: the bytes of each, the first one lowest in the word, and how
    /// many they are, 0 for a code without a symbol. A symbol of more than 8 bytes is
    /// `InvalidArgument`. What is said of code 255 does not count.
    pub fn new(words: &[u64; 256], lens: &[u8; 256]) -> Result<Symbols> {
        let mut table = EMPTY.clone();
        let mut zeros = 0;
        let places = table.words.iter_mut().zip(&mut table.lens);
        let given = words.iter().zip(lens).take(usize::from(ESCAPE));
        for ((symbol, place), (&word, &len)) in places.zip(given) {
            let Some(&bytes) = BYTES_OF.get(usize::from(len)) else {
                return Err(Error::InvalidArgument(format!(
                    "a symbol of {len} bytes, over the {MAX_SYMBOL_BYTES} of the longest"
                )));
            };
            *symbol = word & bytes;
            if len > 0 {
                *place = len;
            }
            zeros |= zero_bytes(word | !bytes);
        }
        table.no_zeros = zeros == 0;
        let dense = lens.iter().take(usize::from(ESCAPE));
        table.dense = dense.take_while(|&&len| len > 0).count() as u8;
        Ok(table)
    }

    /// A table without a symbol.
    pub fn empty() -> Symbols {
        EMPTY.clone()
    }

    /// Puts the symbols that stand one after another at the start of `bytes`, that of code 0 first,
    /// into this table, which has none, and gives the bytes they take. `lens` says how long each
    /// is. `None` for over 255 symbols, for one of no or over 8 bytes, and when `bytes` ends inside
    /// them; the table is then of no use.
    ///
    /// It does what [`Symbols::new`] does, for a table as the format stores it. A batch reads one
    /// before its first code, which is much of the work for a short batch. So it fills a table that
    /// stands where it is used, as moving one costs as much as reading it.
    pub fn read(&mut self, lens: &[u8], bytes: &[u8]) -> Option<usize> {
        // Looked at together, so that the loop below has no more than a load, a mask and a store.
        let (shortest, longest) = lens.iter().fold((1, 0), |(shortest, longest), &len| {
            (len.min(shortest), len.max(longest))
        });
        if lens.len() > usize::from(ESCAPE)
            || self.dense > 0
            || shortest == 0
            || usize::from(longest) > MAX_SYMBOL_BYTES
        {
            return None;
        }
        self.lens.get_mut(..lens.len())?.copy_from_slice(lens);
        let mut at = 0;
        for (symbol, &len) in self.words.iter_mut().zip(lens) {
            let rest = bytes.get(at..)?;
            let word = match rest.first_chunk() {
                Some(&word) => u64::from_le_bytes(word),
                None => {
                    let rest = rest.get(..usize::from(len))?;
                    let mut word = [0; MAX_SYMBOL_BYTES];
                    word.get_mut(..rest.len())?.copy_from_slice(rest);
                    u64::from_le_bytes(word)
                }
            };
            *symbol = word & BYTES_OF.get(usize::from(len)).copied()?;
            at += usize::from(len);
        }
        let zeros = bytes
            .get(..at)?
            .iter()
            .fold(0u8, |zeros, &byte| zeros | u8::from(byte == 0));
        self.no_zeros = zeros == 0;
        self.dense = lens.len() as u8;
        Some(at)
    }
}

/// Appends to `bytes` and `ends`. Its caller has checked that the lengths add up to the codes.
type ExpandFn = fn(&Symbols, &[u8], &[u32], usize, &mut Vec<u8>, &mut Vec<u32>) -> bool;

/// One version of the kernel. [`Table::expand`] checks the arguments, then calls it.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Table {
    name: &'static str,
    expand: ExpandFn,
}

impl Table {
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// [`expand`] with this version.
    pub fn expand(
        &self,
        symbols: &Symbols,
        codes: &[u8],
        lengths: &[u32],
        most: usize,
        bytes: &mut Vec<u8>,
        ends: &mut Vec<u32>,
    ) -> Result<bool> {
        // No 2^32 lengths fit the memory, so this cannot wrap. A sum that is checked at every step
        // is no loop for wide registers.
        let total = lengths
            .iter()
            .fold(0u64, |total, &len| total.wrapping_add(u64::from(len)));
        if total != codes.len() as u64 {
            return Err(Error::InvalidArgument(format!(
                "lengths that add up to {total} for {} codes",
                codes.len()
            )));
        }
        let last = bytes.len().checked_add(most);
        if last.is_none_or(|last| u32::try_from(last).is_err()) {
            return Err(Error::InvalidArgument(format!(
                "{most} bytes behind {} are past what an offset can say",
                bytes.len()
            )));
        }
        let before = (bytes.len(), ends.len());
        let good = (self.expand)(symbols, codes, lengths, most, bytes, ends);
        if !good {
            bytes.truncate(before.0);
            ends.truncate(before.1);
        }
        Ok(good)
    }
}

/// Appends to `bytes` what the codes of some values stand for, and to `ends` where in `bytes` each
/// value ends. `lengths` says how many codes each value has.
///
/// `false`, with both as they were, when a code has no symbol, a value ends with an escape, or
/// the values are over `most` bytes together. Lengths that do not add up to the codes, or an end
/// that 32 bits cannot hold, are `InvalidArgument`.
///
/// `bytes` grows to at most 8 bytes for each code, and to at most 8 KiB more than `most`.
pub fn expand(
    symbols: &Symbols,
    codes: &[u8],
    lengths: &[u32],
    most: usize,
    bytes: &mut Vec<u8>,
    ends: &mut Vec<u32>,
) -> Result<bool> {
    active().expand(symbols, codes, lengths, most, bytes, ends)
}

/// The codes between two looks at the memory and at `most`.
const CHUNK: usize = 1024;

/// How the output grows, the same way in every version.
#[derive(Clone, Copy, Debug)]
struct Growth {
    /// The most that sound codes can fill, from the start of the vector.
    bound: usize,
}

impl Growth {
    /// For so many codes behind the bytes that are there.
    fn of(bytes: &[u8], codes: usize, most: usize) -> Growth {
        let codes = codes.saturating_mul(MAX_SYMBOL_BYTES);
        let most = most.saturating_add(CHUNK * MAX_SYMBOL_BYTES);
        Growth {
            bound: bytes.len().saturating_add(codes.min(most)),
        }
    }

    /// Makes room for `room` bytes more: twice the memory of before, but never past the bound.
    fn reserve(self, bytes: &mut Vec<u8>, room: usize) {
        if bytes.capacity() - bytes.len() < room {
            let least = bytes.len() + room;
            let wanted = (2 * bytes.capacity()).min(self.bound).max(least);
            bytes.reserve_exact(wanted - bytes.len());
        }
    }
}

/// Where the values end, as the wide versions note it while they go from chunk to chunk.
///
/// The ends go straight into the free memory of the vector. A `push` for each would read and write
/// the length of the vector for each, and for short values that took as long as their codes.
struct Ends<'a> {
    lengths: std::slice::Iter<'a, u32>,
    /// Where the next value ends, in codes from the start of the chunk. [`usize::MAX`] behind the
    /// last value.
    next: usize,
    to: &'a mut Vec<u32>,
    written: usize,
}

impl<'a> Ends<'a> {
    fn new(lengths: &'a [u32], to: &'a mut Vec<u32>) -> Ends<'a> {
        to.reserve(lengths.len());
        let mut lengths = lengths.iter();
        let next = lengths.next().map_or(usize::MAX, |&len| len as usize);
        Ends {
            lengths,
            next,
            to,
            written: 0,
        }
    }

    /// Notes the ends of the values that end in a chunk of `len` codes. `place` says where in the
    /// output the code at a place of the chunk starts, or `None` when a value cannot end there.
    #[inline(always)]
    fn of_chunk(
        &mut self,
        len: usize,
        mut place: impl FnMut(usize) -> Option<usize>,
    ) -> Option<()> {
        // Everything that changes for each value is held here and not in `self`: what is written to
        // the free memory could change `self` for all that the compiler knows.
        let mut next = self.next;
        let mut lengths = self.lengths.clone();
        let free = self.to.spare_capacity_mut().get_mut(self.written..)?;
        let left = free.len();
        let mut free = free.iter_mut();
        while next <= len {
            let end = place(next)?;
            free.next()?.write(end as u32);
            next = match lengths.next() {
                Some(&len) => next.wrapping_add(len as usize),
                None => usize::MAX,
            };
        }
        self.written += left - free.len();
        self.lengths = lengths;
        self.next = if next == usize::MAX { next } else { next - len };
        Some(())
    }

    /// Notes the values without a code behind the last chunk, which end where the output does.
    /// `None` when a value has codes that no chunk had.
    fn finish(mut self, end: usize) -> Option<()> {
        self.of_chunk(0, |_| Some(end))?;
        if self.next != usize::MAX {
            return None;
        }
        // SAFETY: the first `written` places of the free memory are written, one after another, and
        // they are within the capacity, as each came from the slice of that memory.
        #[allow(unsafe_code)]
        unsafe {
            self.to.set_len(self.to.len() + self.written);
        }
        Some(())
    }
}

/// The versions this machine can run, the plain one first. For tests.
#[doc(hidden)]
pub fn versions() -> Vec<Table> {
    [
        Some(scalar::table()),
        Some(word::table()),
        x86::pairs(),
        x86::table(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn active() -> &'static Table {
    static ACTIVE: OnceLock<Table> = OnceLock::new();
    ACTIVE.get_or_init(|| {
        let wide = x86::table().or_else(x86::pairs).unwrap_or_else(word::table);
        level::choose(scalar::table(), Some(wide))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Code 0 is "ab", code 1 "abcdefgh", code 2 "c".
    fn symbols() -> Symbols {
        let (mut words, mut lens) = ([0; 256], [0; 256]);
        for (code, symbol) in [&b"ab"[..], b"abcdefgh", b"c"].into_iter().enumerate() {
            let mut word = [0; 8];
            word[..symbol.len()].copy_from_slice(symbol);
            words[code] = u64::from_le_bytes(word);
            lens[code] = symbol.len() as u8;
        }
        Symbols::new(&words, &lens).unwrap()
    }

    /// The bytes and ends behind `>` and an end of 1, which have to stay.
    fn run(
        version: &Table,
        codes: &[u8],
        lengths: &[u32],
        most: usize,
    ) -> Option<(String, Vec<u32>)> {
        let (mut bytes, mut ends) = (b">".to_vec(), vec![1]);
        let good = version.expand(&symbols(), codes, lengths, most, &mut bytes, &mut ends);
        if !good.unwrap() {
            assert_eq!((&bytes[..], &ends[..]), (&b">"[..], &[1][..]));
            return None;
        }
        Some((String::from_utf8(bytes).unwrap(), ends))
    }

    #[test]
    fn fsst_expands_what_the_format_says() {
        for version in versions() {
            let codes = [0, 1, ESCAPE, b'z', 2, ESCAPE, b'\0'];
            let got = run(&version, &codes, &[1, 0, 4, 2], 99);
            let want = (">ababcdefghzc\0".to_owned(), vec![1, 3, 3, 13, 14]);
            assert_eq!(got, Some(want), "{}", version.name());
            assert_eq!(run(&version, &[], &[], 0), Some((">".to_owned(), vec![1])));
            assert_eq!(
                run(&version, &[], &[0, 0], 0),
                Some((">".to_owned(), vec![1, 1, 1]))
            );
        }
    }

    #[test]
    fn fsst_refuses_damaged_codes_anywhere() {
        let lengths = if cfg!(miri) { 7..11 } else { 1..40 };
        for version in versions() {
            for len in lengths.clone() {
                for at in 0..len {
                    let mut codes = vec![2; len];
                    let whole = [len as u32];
                    assert!(run(&version, &codes, &whole, len).is_some());
                    assert!(run(&version, &codes, &whole, len - 1).is_none(), "too long");
                    codes[at] = 3;
                    assert!(run(&version, &codes, &whole, 999).is_none(), "no symbol");
                    codes[at] = ESCAPE;
                    let parts = [at as u32 + 1, (len - at - 1) as u32];
                    assert!(
                        run(&version, &codes, &parts, 999).is_none(),
                        "an escape ends a value"
                    );
                    let ends = at + 1 == len;
                    assert_eq!(run(&version, &codes, &whole, 999).is_none(), ends);
                }
            }
        }
    }

    #[test]
    fn fsst_takes_an_escaped_255() {
        for version in versions() {
            for before in 0..20u32 {
                let mut codes = vec![2; before as usize];
                codes.extend([ESCAPE, ESCAPE, 2, ESCAPE, ESCAPE]);
                let (mut bytes, mut ends) = (Vec::new(), Vec::new());
                let lengths = [before + 2, 3];
                let good = version.expand(&symbols(), &codes, &lengths, 99, &mut bytes, &mut ends);
                assert_eq!(good, Ok(true));
                let mut want = vec![b'c'; before as usize];
                want.extend([255, b'c', 255]);
                assert_eq!((bytes, ends), (want, vec![before + 1, before + 3]));
            }
        }
    }

    #[test]
    fn fsst_checks_its_arguments() {
        let refused = |result| assert!(matches!(result, Err(Error::InvalidArgument(_))));
        let (mut bytes, mut ends) = (vec![1], Vec::new());
        for lengths in [&[][..], &[1], &[3], &[u32::MAX, 3]] {
            refused(expand(
                &symbols(),
                &[0, 0],
                lengths,
                9,
                &mut bytes,
                &mut ends,
            ));
        }
        for most in [u32::MAX as usize, usize::MAX] {
            refused(expand(&symbols(), &[0], &[1], most, &mut bytes, &mut ends));
        }
        let mut lens = [0; 256];
        lens[4] = 9;
        refused(Symbols::new(&[0; 256], &lens).map(|_| true));
    }

    #[test]
    fn fsst_reads_a_table_as_the_format_stores_it() {
        let read = |lens: &[u8], bytes: &[u8]| {
            let mut table = Symbols::empty();
            table.read(lens, bytes).map(|used| (table, used))
        };
        let (table, used) = read(&[2, 8, 1], b"ababcdefghc").unwrap();
        let same = symbols();
        assert_eq!((table.words, table.lens), (same.words, same.lens));
        assert_eq!((table.dense, table.no_zeros, used), (3, true, 11));
        // What stands behind the symbols does not count.
        let (table, used) = read(&[2, 8, 1], b"ababcdefghcABCDEFGHI").unwrap();
        assert_eq!((table.words, used), (same.words, 11));
        assert!(!read(&[2], b"a\0").unwrap().0.no_zeros);
        assert!(read(&[1], b"a\0").unwrap().0.no_zeros);
        assert_eq!(read(&[], b"").unwrap().1, 0);

        assert!(read(&[2, 8, 1], b"ababcdefgh").is_none(), "short");
        assert!(read(&[2, 0], b"ababcdefgh").is_none(), "no byte");
        assert!(read(&[2, 9], b"ababcdefghi").is_none(), "too long");
        assert!(read(&[1; 255], &[b'a'; 255]).is_some());
        assert!(read(&[1; 256], &[b'a'; 256]).is_none(), "too many");
        assert!(symbols().read(&[1], b"a").is_none(), "filled before");
    }
}
