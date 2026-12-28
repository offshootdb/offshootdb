//! Expanding the codes of FSST (`docs/format.md` 7.9) for many values at once.
//!
//! A code below 255 stands for a symbol of 1 to 8 bytes, and 255 is the escape: the byte behind
//! it stands for itself. A value never ends with an escape.

mod scalar;
mod word;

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
/// Every length is at most 8 or [`NO_SYMBOL`], which `word.rs` relies on.
#[derive(Clone, Debug)]
pub struct Symbols {
    words: [u64; 512],
    lens: [u8; 512],
    /// Every code below this one has a symbol. At most 255, as the escape has none.
    dense: u8,
}

impl Symbols {
    /// The table of these symbols: the bytes of each, the first one lowest in the word, and how
    /// many they are, 0 for a code without a symbol. A symbol of more than 8 bytes is
    /// `InvalidArgument`. What is said of code 255 does not count.
    pub fn new(words: &[u64; 256], lens: &[u8; 256]) -> Result<Symbols> {
        let mut table = Symbols {
            words: [0; 512],
            lens: [NO_SYMBOL; 512],
            dense: 0,
        };
        let (symbols, literals) = table.words.split_at_mut(256);
        symbols.copy_from_slice(words);
        for (literal, byte) in literals.iter_mut().zip(0..) {
            *literal = byte;
        }
        let (symbols, literals) = table.lens.split_at_mut(256);
        literals.fill(1);
        for (code, (place, &len)) in symbols.iter_mut().zip(lens).enumerate() {
            if code == usize::from(ESCAPE) {
                *place = 0;
            } else if usize::from(len) > MAX_SYMBOL_BYTES {
                return Err(Error::InvalidArgument(format!(
                    "a symbol of {len} bytes, over the {MAX_SYMBOL_BYTES} of the longest"
                )));
            } else if len > 0 {
                *place = len;
            }
        }
        let known = |len: &&u8| (1..=MAX_SYMBOL_BYTES).contains(&usize::from(**len));
        let dense = lens.iter().take(usize::from(ESCAPE)).take_while(known);
        table.dense = dense.count() as u8;
        Ok(table)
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
        let total: u64 = lengths.iter().map(|&len| u64::from(len)).sum();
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

/// The versions this machine can run, the plain one first. For tests.
#[doc(hidden)]
pub fn versions() -> Vec<Table> {
    vec![scalar::table(), word::table()]
}

fn active() -> &'static Table {
    static ACTIVE: OnceLock<Table> = OnceLock::new();
    ACTIVE.get_or_init(|| level::choose(scalar::table(), Some(word::table())))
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
}
