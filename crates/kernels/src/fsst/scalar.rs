//! The plain loop: one code after the other.

use super::{ESCAPE, Growth, Symbols, Table};

pub(super) fn table() -> Table {
    Table {
        name: "scalar",
        expand,
    }
}

pub(super) fn expand(
    symbols: &Symbols,
    codes: &[u8],
    lengths: &[u32],
    most: usize,
    bytes: &mut Vec<u8>,
    ends: &mut Vec<u32>,
) -> bool {
    let last = bytes.len() + most;
    let growth = Growth::of(bytes, codes.len(), most);
    let mut codes = codes.iter();
    for &len in lengths {
        let mut value = codes.by_ref().take(len as usize);
        while let Some(&code) = value.next() {
            let place = if code == ESCAPE {
                let Some(&byte) = value.next() else {
                    return false;
                };
                256 + usize::from(byte)
            } else {
                usize::from(code)
            };
            let (Some(word), Some(&len)) = (symbols.words.get(place), symbols.lens.get(place))
            else {
                return false;
            };
            // `NO_SYMBOL` is past the 8 bytes of a word.
            let word = word.to_le_bytes();
            let Some(symbol) = word.get(..usize::from(len)) else {
                return false;
            };
            if bytes.len() + symbol.len() > last {
                return false;
            }
            growth.reserve(bytes, symbol.len());
            bytes.extend_from_slice(symbol);
        }
        ends.push(bytes.len() as u32);
    }
    true
}
