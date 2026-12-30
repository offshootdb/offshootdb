//! Adding a reference to differences of 64 bits, each sum as a number of 128: the decimals of a batch.

mod scalar;
mod word;

use crate::level;
use std::sync::OnceLock;

/// Appends one sum for each difference.
type WidenFn = fn(i64, &[u64], &mut Vec<i128>);

/// One version of the kernel.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Table {
    name: &'static str,
    append: WidenFn,
}

impl Table {
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// [`append`] with this version.
    pub fn append(&self, reference: i64, differences: &[u64], out: &mut Vec<i128>) {
        (self.append)(reference, differences, out);
    }
}

/// Appends the reference plus each difference to `out`. A sum is taken in 64 bits, where it wraps, and
/// then widened with its sign.
pub fn append(reference: i64, differences: &[u64], out: &mut Vec<i128>) {
    active().append(reference, differences, out);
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

    #[test]
    fn widen_keeps_the_sign_and_wraps_in_64_bits() {
        for version in versions() {
            let mut out = vec![5];
            version.append(-3, &[0, 3, 10, u64::MAX], &mut out);
            assert_eq!(out, [5, -3, 0, 7, -4], "{}", version.name());
            version.append(i64::MAX, &[1], &mut out);
            assert_eq!(out.last(), Some(&i128::from(i64::MIN)));
        }
        let mut out = Vec::new();
        append(0, &[], &mut out);
        assert!(out.is_empty());
    }
}
