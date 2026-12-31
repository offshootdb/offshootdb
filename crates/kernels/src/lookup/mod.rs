//! Looking up numbers by their code: the entries of a dictionary, for the rows of a batch.
//!
//! A compiler that may use AVX2 turns the plain loop into gather instructions. The microcode against
//! Gather Data Sampling (INTEL-SA-00828) made those many times slower on Intel's processors from
//! Skylake to Rocket Lake, so no version here but the plain one leaves the choice to the compiler.

mod scalar;
mod x86;

use crate::level;
use base::{Error, Result};
use std::mem::MaybeUninit;
use std::sync::OnceLock;

/// Writes the entry of each code to the place of the code. Its caller has checked that every code
/// has an entry, and that there are as many places as codes.
type LookupFn<const W: usize> = fn(&[[u8; W]], &[u16], &mut [MaybeUninit<[u8; W]>]);

/// One version of the kernel. [`Table::append`] checks the arguments, then calls it.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Table {
    name: &'static str,
    four: LookupFn<4>,
    eight: LookupFn<8>,
}

mod sealed {
    use super::{LookupFn, Table};

    pub trait Sealed<const W: usize> {
        /// The version for numbers of this width.
        fn of(table: &Table) -> LookupFn<W>;
    }
}

/// A number of `W` bytes, of which every pattern of bits is one.
pub trait Number<const W: usize>: Copy + sealed::Sealed<W> {}

macro_rules! numbers {
    ($field:ident, $width:literal, $($type:ty),+) => {$(
        impl sealed::Sealed<$width> for $type {
            fn of(table: &Table) -> LookupFn<$width> {
                table.$field
            }
        }

        impl Number<$width> for $type {}
    )+};
}

numbers!(four, 4, i32, f32);
numbers!(eight, 8, i64, f64);

impl Table {
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// [`append`] with this version.
    pub fn append<const W: usize, T: Number<W>>(
        &self,
        entries: &[[u8; W]],
        codes: &[u16],
        out: &mut Vec<T>,
    ) -> Result<()> {
        // The highest code, which wide loops find.
        let highest = codes.iter().fold(0, |highest, &code| code.max(highest));
        if !codes.is_empty() && usize::from(highest) >= entries.len() {
            return Err(Error::InvalidArgument(format!(
                "entry {highest} of {} entries",
                entries.len()
            )));
        }
        const {
            assert!(size_of::<T>() == W && cfg!(target_endian = "little"));
        }
        out.reserve(codes.len());
        let places = out.spare_capacity_mut().as_mut_ptr();
        // SAFETY: `reserve` made room for one number for each code behind the length, and nothing
        // else can reach that room while `out` is borrowed here. A number has `W` bytes, as asserted
        // above, and bytes have no alignment.
        #[allow(unsafe_code)]
        let places = unsafe { std::slice::from_raw_parts_mut(places.cast(), codes.len()) };
        T::of(self)(entries, codes, places);
        // SAFETY: every version writes all places, each with the bytes of an entry. Those are a
        // number, as `Number` is only implemented for types that have no other patterns of bits.
        #[allow(unsafe_code)]
        unsafe {
            out.set_len(out.len() + codes.len());
        }
        Ok(())
    }
}

/// Appends entry `code` of `entries` to `out` for each code. The entries are little-endian.
///
/// A code without an entry is `InvalidArgument`, with nothing appended.
pub fn append<const W: usize, T: Number<W>>(
    entries: &[[u8; W]],
    codes: &[u16],
    out: &mut Vec<T>,
) -> Result<()> {
    active().append(entries, codes, out)
}

/// The versions this machine can run, the plain one first. For tests.
#[doc(hidden)]
pub fn versions() -> Vec<Table> {
    let mut versions = vec![scalar::table()];
    versions.extend(x86::loads());
    versions.extend(x86::permutations_256());
    versions.extend(x86::permutations());
    versions
}

fn active() -> &'static Table {
    static ACTIVE: OnceLock<Table> = OnceLock::new();
    ACTIVE.get_or_init(|| {
        let wide = x86::permutations().or_else(x86::permutations_256);
        level::choose(scalar::table(), wide.or_else(x86::loads))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_gives_the_entry_of_each_code_behind_what_is_there() {
        let entries = [1.5f64, -0.0, f64::INFINITY].map(f64::to_le_bytes);
        for version in versions() {
            let mut out = vec![7.0];
            version.append(&entries, &[2, 0, 0, 1], &mut out).unwrap();
            let bits: Vec<u64> = out.iter().map(|number: &f64| number.to_bits()).collect();
            let wanted = [7.0, f64::INFINITY, 1.5, 1.5, -0.0].map(f64::to_bits);
            assert_eq!(bits, wanted, "{}", version.name());
        }
    }

    #[test]
    fn lookup_refuses_a_code_without_an_entry() {
        let entries = [1i32, 2].map(i32::to_le_bytes);
        for version in versions() {
            let mut out = vec![9];
            let refused = version.append(&entries, &[0, 1, 2], &mut out);
            assert!(matches!(refused, Err(Error::InvalidArgument(_))));
            assert_eq!(out, [9], "{}", version.name());
            assert_eq!(version.append::<4, i32>(&[], &[], &mut out), Ok(()));
        }
        assert!(append::<4, i32>(&[], &[0], &mut Vec::new()).is_err());
    }
}
