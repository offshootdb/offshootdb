//! Whether bytes are UTF-8, as [`std::str::from_utf8`] decides it.
//!
//! The wide versions follow Keiser and Lemire, "Validating UTF-8 In Less Than One Instruction Per
//! Byte", Software: Practice and Experience 51(5), 2021. Three tables of 16 places, looked up by
//! the two halves of a byte and the upper half of the one behind it, each say which mistakes that
//! half allows. A mistake that all three allow is there.

mod neon;
mod scalar;
mod x86;

use crate::level;
use std::sync::OnceLock;

/// Whether `bytes` are UTF-8.
pub fn is_utf8(bytes: &[u8]) -> bool {
    active().is_utf8(bytes)
}

/// One version of the kernel.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Table {
    pub(crate) name: &'static str,
    pub(crate) is_utf8: fn(&[u8]) -> bool,
}

impl Table {
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// [`is_utf8`] with this version.
    pub fn is_utf8(&self, bytes: &[u8]) -> bool {
        (self.is_utf8)(bytes)
    }
}

/// The versions this machine can run, the plain one first. For tests.
#[doc(hidden)]
pub fn versions() -> Vec<Table> {
    [Some(scalar::table()), x86::table(), neon::table()]
        .into_iter()
        .flatten()
        .collect()
}

fn active() -> &'static Table {
    static ACTIVE: OnceLock<Table> = OnceLock::new();
    ACTIVE.get_or_init(|| level::choose(scalar::table(), x86::table().or_else(neon::table)))
}

/// The bytes that a wide version looks at together. It gives fewer to the plain one.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
const BLOCK: usize = 64;

/// What a pair of bytes that follow each other can have wrong, one bit each, and the tables that
/// say so.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
mod mistakes {
    /// A first byte, and no byte that goes on behind it.
    const SHORT: u8 = 1 << 0;
    /// ASCII, and a byte that goes on.
    const LONG: u8 = 1 << 1;
    /// `E0` and a byte below `A0`: two bytes would do.
    const OVERLONG_3: u8 = 1 << 2;
    /// `F4` and a byte from `90`, or a first byte above `F4`: past U+10FFFF.
    const LARGE: u8 = 1 << 3;
    /// `ED` and a byte from `A0`: half of a UTF-16 pair.
    const SURROGATE: u8 = 1 << 4;
    /// `C0` or `C1`: one byte would do.
    const OVERLONG_2: u8 = 1 << 5;
    /// A first byte above `F4` and a byte below `90`, or `F0` and one: three bytes would do.
    const LARGE_OR_OVERLONG_4: u8 = 1 << 6;
    /// Two bytes that go on. No mistake when they are the third or fourth of a letter, so this is
    /// the highest bit, which the check of the lengths turns over.
    const TWO: u8 = 1 << 7;
    /// The mistakes that the lower half of the first byte does not decide.
    const ANY: u8 = SHORT | LONG | TWO;

    /// By the upper half of the first byte.
    pub(super) const FIRST_HIGH: [u8; 16] = [
        LONG,
        LONG,
        LONG,
        LONG,
        LONG,
        LONG,
        LONG,
        LONG,
        TWO,
        TWO,
        TWO,
        TWO,
        SHORT | OVERLONG_2,
        SHORT,
        SHORT | OVERLONG_3 | SURROGATE,
        SHORT | LARGE | LARGE_OR_OVERLONG_4,
    ];

    /// By the lower half of the first byte.
    pub(super) const FIRST_LOW: [u8; 16] = [
        ANY | OVERLONG_3 | OVERLONG_2 | LARGE_OR_OVERLONG_4,
        ANY | OVERLONG_2,
        ANY,
        ANY,
        ANY | LARGE,
        ANY | LARGE | LARGE_OR_OVERLONG_4,
        ANY | LARGE | LARGE_OR_OVERLONG_4,
        ANY | LARGE | LARGE_OR_OVERLONG_4,
        ANY | LARGE | LARGE_OR_OVERLONG_4,
        ANY | LARGE | LARGE_OR_OVERLONG_4,
        ANY | LARGE | LARGE_OR_OVERLONG_4,
        ANY | LARGE | LARGE_OR_OVERLONG_4,
        ANY | LARGE | LARGE_OR_OVERLONG_4,
        ANY | LARGE | LARGE_OR_OVERLONG_4 | SURROGATE,
        ANY | LARGE | LARGE_OR_OVERLONG_4,
        ANY | LARGE | LARGE_OR_OVERLONG_4,
    ];

    /// By the upper half of the second byte.
    pub(super) const SECOND_HIGH: [u8; 16] = [
        SHORT,
        SHORT,
        SHORT,
        SHORT,
        SHORT,
        SHORT,
        SHORT,
        SHORT,
        LONG | OVERLONG_2 | TWO | OVERLONG_3 | LARGE_OR_OVERLONG_4,
        LONG | OVERLONG_2 | TWO | OVERLONG_3 | LARGE,
        LONG | OVERLONG_2 | TWO | SURROGATE | LARGE,
        LONG | OVERLONG_2 | TWO | SURROGATE | LARGE,
        SHORT,
        SHORT,
        SHORT,
        SHORT,
    ];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_agrees_on_every_pair_of_bytes_wherever_it_stands() {
        // Behind ASCII and behind a letter of three bytes, across the edges of 16, 32 and 64.
        let places = if cfg!(miri) {
            vec![15, 31, 63]
        } else {
            vec![0, 14, 15, 16, 30, 31, 62, 63, 64, 95, 126]
        };
        for version in versions() {
            for front in ["a", "\u{20AC}"] {
                let text = front.repeat(64);
                for &at in &places {
                    // The nearest place where a letter starts.
                    let at = (0..=at)
                        .rev()
                        .find(|&at| text.is_char_boundary(at))
                        .unwrap();
                    let mut bytes = text.as_bytes()[..at].to_vec();
                    let behind = bytes.len();
                    bytes.extend([0; 2]);
                    bytes.extend("z".repeat(70).bytes());
                    for pair in (0..=u16::MAX).step_by(if cfg!(miri) { 97 } else { 1 }) {
                        bytes[behind..behind + 2].copy_from_slice(&pair.to_be_bytes());
                        let want = std::str::from_utf8(&bytes).is_ok();
                        assert_eq!(version.is_utf8(&bytes), want, "{pair:04X} at {at}");
                    }
                }
            }
        }
    }

    #[test]
    fn utf8_agrees_at_the_edges_of_what_is_a_letter() {
        let cases: [(&[u8], bool); 16] = [
            (b"\xC2\x80", true),
            (b"\xC1\xBF", false),
            (b"\xE0\xA0\x80", true),
            (b"\xE0\x9F\xBF", false),
            (b"\xED\x9F\xBF", true),
            (b"\xED\xA0\x80", false),
            (b"\xEE\x80\x80", true),
            (b"\xF0\x90\x80\x80", true),
            (b"\xF0\x8F\xBF\xBF", false),
            (b"\xF4\x8F\xBF\xBF", true),
            (b"\xF4\x90\x80\x80", false),
            (b"\xF5\x80\x80\x80", false),
            (b"\xFF", false),
            (b"\xF0\x90\x80", false),
            (b"\xE2\x82", false),
            (b"\xE2\x82\xAC\xAC", false),
        ];
        for version in versions() {
            for (letter, good) in cases {
                for before in 0..140 {
                    for after in [0, 1, 2, 3, 64, 130] {
                        let mut bytes = vec![b'a'; before];
                        bytes.extend_from_slice(letter);
                        bytes.resize(bytes.len() + after, b'a');
                        let name = version.name();
                        assert_eq!(
                            version.is_utf8(&bytes),
                            good,
                            "{name} {letter:X?} at {before}"
                        );
                    }
                    if cfg!(miri) && before > 2 {
                        break;
                    }
                }
            }
        }
    }
}
