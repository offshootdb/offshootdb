//! Undoing the delta lanes of encoding 5 (`docs/format.md` 7.5).
//!
//! With lanes of `T` bits the 1,024 values are cut into `S = 1,024 / T` lanes of `T` values that
//! follow one another: value `l*T + r` is row `r` of lane `l`, and its delta is number `r*S + l`
//! of the deltas. Each lane starts at its base and adds its deltas, wrapping.

mod neon;
mod scalar;
mod x86;

use crate::level;
use crate::unpack::{Lane, Slots, Token, VALUES, append_batch, slots_of};
use base::{Error, Result};
use std::sync::OnceLock;

/// The function of one version for one lane type. Its caller has checked that `bases` holds
/// `1,024 / T` numbers.
pub(crate) type UndeltaFn<L> = fn(bases: &[L], deltas: &[L; VALUES], out: &mut Slots<L>);

/// One version of the kernel. [`Table::undelta`] checks the arguments, then calls it.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Table {
    pub(crate) name: &'static str,
    pub(crate) u16: UndeltaFn<u16>,
    pub(crate) u32: UndeltaFn<u32>,
    pub(crate) u64: UndeltaFn<u64>,
}

impl Table {
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// [`undelta`] with this version.
    pub fn undelta<L: Lane>(
        &self,
        bases: &[L],
        deltas: &[L; VALUES],
        out: &mut [L; VALUES],
    ) -> Result<()> {
        check(bases)?;
        L::undelta_fn(self, Token)(bases, deltas, slots_of(out));
        Ok(())
    }

    /// [`append`] with this version.
    pub fn append<L: Lane>(
        &self,
        bases: &[L],
        deltas: &[L; VALUES],
        rows: usize,
        out: &mut Vec<L::Signed>,
    ) -> Result<()> {
        check(bases)?;
        append_batch(rows, out, |slots| {
            L::undelta_fn(self, Token)(bases, deltas, slots);
        })
    }
}

fn check<L: Lane>(bases: &[L]) -> Result<()> {
    let lanes = VALUES / usize::from(L::BITS);
    if bases.len() == lanes {
        Ok(())
    } else {
        Err(Error::InvalidArgument(format!(
            "{} bases for {lanes} delta lanes",
            bases.len()
        )))
    }
}

/// The 1,024 values of the delta lanes. `bases` holds one number per lane, `1,024 / T` of them;
/// another count is `InvalidArgument`.
pub fn undelta<L: Lane>(bases: &[L], deltas: &[L; VALUES], out: &mut [L; VALUES]) -> Result<()> {
    active().undelta(bases, deltas, out)
}

/// Appends the first `rows` of the values that [`undelta`] gives to `out`, as signed ones. `out` gets
/// room for a whole batch. More than 1,024 rows are `InvalidArgument`, as is what [`undelta`]
/// refuses, with nothing appended.
pub fn append<L: Lane>(
    bases: &[L],
    deltas: &[L; VALUES],
    rows: usize,
    out: &mut Vec<L::Signed>,
) -> Result<()> {
    active().append(bases, deltas, rows, out)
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

    /// Makes deltas from values as `docs/format.md` 7.5 reads them, then undoes them.
    fn round_trip<L: Lane>() {
        let t = usize::from(L::BITS);
        let lanes = VALUES / t;
        let values: [L; VALUES] = std::array::from_fn(|i| {
            L::from_u64((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x55)
        });
        let bases: Vec<L> = (0..lanes)
            .map(|l| L::from_u64(values[l * t].to_u64().wrapping_sub(l as u64 + 1)))
            .collect();
        let deltas: [L; VALUES] = std::array::from_fn(|i| {
            let (lane, row) = (i % lanes, i / lanes);
            let before = if row == 0 {
                bases[lane]
            } else {
                values[lane * t + row - 1]
            };
            L::from_u64(
                values[lane * t + row]
                    .to_u64()
                    .wrapping_sub(before.to_u64()),
            )
        });
        for version in versions() {
            let mut out = [L::default(); VALUES];
            version.undelta(&bases, &deltas, &mut out).unwrap();
            assert_eq!(out, values, "{}", version.name());
        }
    }

    #[test]
    fn every_lane_type_comes_back() {
        round_trip::<u16>();
        round_trip::<u32>();
        round_trip::<u64>();
    }

    #[test]
    fn a_wrong_number_of_bases_is_refused() {
        let deltas = [0u32; VALUES];
        let mut out = [0u32; VALUES];
        for count in [0, 31, 33] {
            let result = undelta(&vec![0; count], &deltas, &mut out);
            assert!(matches!(result, Err(Error::InvalidArgument(_))), "{count}");
        }
    }
}
