//! Comparing up to 1,024 values with one constant, into one bit per value.
//!
//! Integers are signed. Floats compare as in PostgreSQL: NaN equals NaN and is greater than
//! everything else, and -0 equals 0.

mod neon;
mod scalar;
mod x86;

use crate::level;
use base::{Error, Result};
use std::cmp::Ordering;
use std::sync::OnceLock;

/// The most values of one call.
pub const MAX_VALUES: usize = 1024;
/// The words of the result: bit `i` is bit `i mod 64` of word `i div 64`.
pub const WORDS: usize = MAX_VALUES / 64;

/// What must hold between a value and the constant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CmpOp {
    /// Whether the operator holds for a value that compares to the constant as `order`.
    pub fn holds(self, order: Ordering) -> bool {
        match self {
            CmpOp::Eq => order.is_eq(),
            CmpOp::Ne => order.is_ne(),
            CmpOp::Lt => order.is_lt(),
            CmpOp::Le => order.is_le(),
            CmpOp::Gt => order.is_gt(),
            CmpOp::Ge => order.is_ge(),
        }
    }
}

mod sealed {
    use super::{CompareFn, Table};

    /// Only this crate can name it, so only this crate can reach a function pointer of a table
    /// and call it without the checks.
    #[derive(Clone, Copy, Debug)]
    pub struct Token;

    pub trait Sealed: Sized {
        fn compare_fn(table: &Table, token: Token) -> CompareFn<Self>;
    }
}

/// A type the filter compares: `i16`, `i32`, `i64`, `f32` or `f64`.
pub trait Comparable: sealed::Sealed + Copy + std::fmt::Debug + 'static {}

macro_rules! comparable {
    ($type:ty, $field:ident) => {
        impl sealed::Sealed for $type {
            fn compare_fn(table: &Table, _: sealed::Token) -> CompareFn<$type> {
                table.$field
            }
        }

        impl Comparable for $type {}
    };
}

comparable!(i16, i16);
comparable!(i32, i32);
comparable!(i64, i64);
comparable!(f32, f32);
comparable!(f64, f64);

/// The function of one version for one type. Its caller has checked that there are at most 1,024
/// values.
pub(crate) type CompareFn<V> = fn(op: CmpOp, values: &[V], with: V, out: &mut [u64; WORDS]);

/// One version of the kernel. [`Table::compare`] checks the arguments, then calls it.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Table {
    pub(crate) name: &'static str,
    pub(crate) i16: CompareFn<i16>,
    pub(crate) i32: CompareFn<i32>,
    pub(crate) i64: CompareFn<i64>,
    pub(crate) f32: CompareFn<f32>,
    pub(crate) f64: CompareFn<f64>,
}

impl Table {
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// [`compare`] with this version.
    pub fn compare<V: Comparable>(
        &self,
        op: CmpOp,
        values: &[V],
        with: V,
        out: &mut [u64; WORDS],
    ) -> Result<()> {
        if values.len() > MAX_VALUES {
            return Err(Error::InvalidArgument(format!(
                "{} values are over the {MAX_VALUES} of one call",
                values.len()
            )));
        }
        V::compare_fn(self, sealed::Token)(op, values, with, out);
        Ok(())
    }
}

/// Sets bit `i` of `out` when `op` holds between `values[i]` and `with`, and clears every other
/// bit. More than 1,024 values are `InvalidArgument`.
pub fn compare<V: Comparable>(
    op: CmpOp,
    values: &[V],
    with: V,
    out: &mut [u64; WORDS],
) -> Result<()> {
    active().compare(op, values, with, out)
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

    const OPS: [CmpOp; 6] = [
        CmpOp::Eq,
        CmpOp::Ne,
        CmpOp::Lt,
        CmpOp::Le,
        CmpOp::Gt,
        CmpOp::Ge,
    ];

    /// The positions whose bit is set.
    fn bits(words: &[u64; WORDS]) -> Vec<usize> {
        (0..MAX_VALUES)
            .filter(|i| words[i / 64] >> (i % 64) & 1 == 1)
            .collect()
    }

    fn check<V: Comparable>(values: &[V], with: V, order: impl Fn(V) -> Ordering) {
        for version in versions() {
            for op in OPS {
                let mut out = [u64::MAX; WORDS];
                version.compare(op, values, with, &mut out).unwrap();
                let want: Vec<usize> = (0..values.len())
                    .filter(|&i| op.holds(order(values[i])))
                    .collect();
                assert_eq!(bits(&out), want, "{} {op:?} {with:?}", version.name());
            }
        }
    }

    #[test]
    fn integers_are_signed() {
        let values: Vec<i16> = (0..200)
            .map(|i| [i16::MIN, -1, 0, 1, i16::MAX][i % 5])
            .collect();
        for with in [i16::MIN, 0, i16::MAX] {
            check(&values, with, |v| v.cmp(&with));
        }
        check(&[i32::MIN, -5, 5, i32::MAX], -5, |v| v.cmp(&-5));
        check(&[i64::MIN, -5, 5, i64::MAX], 5, |v| v.cmp(&5));
    }

    #[test]
    fn floats_put_nan_last_and_both_zeros_together() {
        let odd_nan = f64::from_bits(0xFFF8_0000_0000_0001);
        let values = [
            f64::NEG_INFINITY,
            -1.0,
            -0.0,
            0.0,
            1.0,
            f64::INFINITY,
            f64::NAN,
            odd_nan,
        ];
        // Each value's place in the order: the two zeros share one, and so do the two NaN.
        let places = [0, 1, 2, 2, 3, 4, 5, 5];
        for (with, place) in values.iter().zip(places) {
            check(&values, *with, |v| {
                let of = values.iter().position(|x| x.to_bits() == v.to_bits());
                places[of.unwrap()].cmp(&place)
            });
        }
        let singles = [-0.0f32, f32::NAN, 2.0];
        check(&singles, 0.0, |v| {
            if v.is_nan() || v > 0.0 {
                Ordering::Greater
            } else {
                Ordering::Equal
            }
        });
    }

    #[test]
    fn a_full_call_and_an_empty_one() {
        let values = vec![3i32; MAX_VALUES];
        check(&values, 3, |v| v.cmp(&3));
        check::<i32>(&[], 3, |v| v.cmp(&3));
        let mut out = [0; WORDS];
        let result = compare(CmpOp::Eq, &vec![0i64; MAX_VALUES + 1], 0, &mut out);
        assert!(matches!(result, Err(Error::InvalidArgument(_))));
    }
}
