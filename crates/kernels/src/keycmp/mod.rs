//! Comparing two byte strings, such as lookup keys: byte by byte, and one comes before any
//! longer one that starts with it.

mod neon;
mod scalar;
mod x86;

use crate::level;
use std::cmp::Ordering;
use std::sync::OnceLock;

/// The number of bytes at the start that `a` and `b` share.
pub fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    active().common_prefix(a, b)
}

/// The order of `a` and `b`, as [`Ord`] gives it for byte slices.
pub fn compare(a: &[u8], b: &[u8]) -> Ordering {
    active().compare(a, b)
}

/// One version of the kernel.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Table {
    pub(crate) name: &'static str,
    pub(crate) common_prefix: fn(&[u8], &[u8]) -> usize,
}

impl Table {
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// [`common_prefix`] with this version.
    pub fn common_prefix(&self, a: &[u8], b: &[u8]) -> usize {
        (self.common_prefix)(a, b)
    }

    /// [`compare`] with this version: the first byte that differs decides, else the lengths.
    pub fn compare(&self, a: &[u8], b: &[u8]) -> Ordering {
        let shared = self.common_prefix(a, b);
        match (a.get(shared), b.get(shared)) {
            (Some(x), Some(y)) => x.cmp(y),
            _ => a.len().cmp(&b.len()),
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keycmp_finds_every_first_difference() {
        let a: Vec<u8> = (0..80).collect();
        for version in versions() {
            for len in 0..a.len() {
                let short = &a[..len];
                assert_eq!(version.common_prefix(short, &a), len, "{}", version.name());
                assert_eq!(version.compare(short, &a), Ordering::Less);
                assert_eq!(version.compare(&a, short), Ordering::Greater);
                assert_eq!(version.compare(short, short), Ordering::Equal);

                let mut b = a.clone();
                b[len] = 0xFF;
                assert_eq!(version.common_prefix(&a, &b), len, "{}", version.name());
                assert_eq!(version.compare(&a, &b), Ordering::Less);
                assert_eq!(version.compare(&b, &a), Ordering::Greater);
            }
        }
    }

    #[test]
    fn keycmp_agrees_with_the_order_of_slices() {
        let words: [&[u8]; 8] = [b"", b"\0", b"a", b"a\0", b"aa", b"ab", b"b", b"\xff"];
        for a in words {
            for b in words {
                assert_eq!(compare(a, b), a.cmp(b), "{a:?} {b:?}");
                let shared = a.iter().zip(b).take_while(|(x, y)| x == y).count();
                assert_eq!(common_prefix(a, b), shared, "{a:?} {b:?}");
            }
        }
    }
}
