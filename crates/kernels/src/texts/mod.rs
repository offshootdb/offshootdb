//! Appending short texts by their number: the entries of a dictionary, for the rows of a batch.
//!
//! Every text has 16 bytes here, zeros behind its own, so a row copies one register and moves on by
//! the length. What it writes past its text, the next row writes again.

mod scalar;
mod word;

use crate::level;
use base::{Error, Result};
use std::sync::OnceLock;

/// The most bytes of a text.
pub const TEXT_BYTES: usize = 16;

/// Appends to both vectors. Its caller has checked the codes, the lengths and the size.
type GatherFn = fn(&[[u8; TEXT_BYTES]], &[u8], &[u16], &mut Vec<u8>, &mut Vec<u32>);

/// One version of the kernel. [`Table::gather`] checks the arguments, then calls it.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Table {
    name: &'static str,
    gather: GatherFn,
}

impl Table {
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// [`gather`] with this version.
    pub fn gather(
        &self,
        texts: &[[u8; TEXT_BYTES]],
        lens: &[u8],
        codes: &[u16],
        bytes: &mut Vec<u8>,
        ends: &mut Vec<u32>,
    ) -> Result<()> {
        let highest = codes.iter().fold(0, |highest, &code| code.max(highest));
        let longest = lens.iter().fold(0, |longest, &len| len.max(longest));
        if texts.len() != lens.len() || usize::from(longest) > TEXT_BYTES {
            return Err(Error::InvalidArgument(format!(
                "{} texts with {} lengths of up to {longest} bytes",
                texts.len(),
                lens.len()
            )));
        }
        if !codes.is_empty() && usize::from(highest) >= texts.len() {
            return Err(Error::InvalidArgument(format!(
                "text {highest} of {} texts",
                texts.len()
            )));
        }
        // As `codes` is a slice, 16 times its length cannot overflow by itself.
        let last = bytes.len().checked_add(TEXT_BYTES * codes.len());
        if last.is_none_or(|last| u32::try_from(last).is_err()) {
            return Err(Error::InvalidArgument(format!(
                "{} texts behind {} bytes are past what an offset can say",
                codes.len(),
                bytes.len()
            )));
        }
        (self.gather)(texts, lens, codes, bytes, ends);
        Ok(())
    }
}

/// Appends text `code` to `bytes` for each code, and where it ends in `bytes` to `ends`. A text is
/// the first `lens[code]` bytes of `texts[code]`.
///
/// A code without a text, a length over 16, another number of lengths than of texts, or an end that
/// 32 bits cannot hold, is `InvalidArgument`. `bytes` grows by at most 16 bytes for each code and
/// 16 more.
pub fn gather(
    texts: &[[u8; TEXT_BYTES]],
    lens: &[u8],
    codes: &[u16],
    bytes: &mut Vec<u8>,
    ends: &mut Vec<u32>,
) -> Result<()> {
    active().gather(texts, lens, codes, bytes, ends)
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

    fn text(bytes: &[u8]) -> [u8; TEXT_BYTES] {
        let mut text = [0; TEXT_BYTES];
        text[..bytes.len()].copy_from_slice(bytes);
        text
    }

    #[test]
    fn texts_appends_behind_what_is_there() {
        let texts = [text(b"ab"), text(b""), text(b"0123456789abcdef")];
        for version in versions() {
            let (mut bytes, mut ends) = (b">".to_vec(), vec![1]);
            let codes = [2, 0, 1, 0, 2];
            let done = version.gather(&texts, &[2, 0, 16], &codes, &mut bytes, &mut ends);
            assert_eq!(done, Ok(()));
            assert_eq!(bytes, b">0123456789abcdefabab0123456789abcdef");
            assert_eq!(ends, [1, 17, 19, 19, 21, 37], "{}", version.name());
        }
    }

    #[test]
    fn texts_checks_its_arguments() {
        let texts = [text(b"ab"); 2];
        let (mut bytes, mut ends) = (vec![7], Vec::new());
        for (lens, codes) in [(&[2, 2][..], &[2u16][..]), (&[2, 17], &[0]), (&[2], &[0])] {
            let refused = gather(&texts, lens, codes, &mut bytes, &mut ends);
            assert!(matches!(refused, Err(Error::InvalidArgument(_))));
        }
        assert_eq!(gather(&[], &[], &[], &mut bytes, &mut ends), Ok(()));
        assert!(gather(&[], &[], &[0], &mut bytes, &mut ends).is_err());
        assert_eq!((bytes, ends), (vec![7], vec![]));
    }
}
