//! Bit packing of 1,024 unsigned numbers in lanes (`docs/format.md` 6.1).
//!
//! With lanes of `T` bits there are `S = 1,024 / T` lanes of `T` numbers: number `i` is in lane
//! `i mod S`, row `i div S`. Row `r` fills bits `r*w` to `r*w + w - 1` of its lane, and word `k`
//! of lane `l` is the T-bit little-endian integer at byte `(k*S + l) * T/8`. So numbers of `w`
//! bits take `128 * w` bytes.

mod neon;
mod scalar;
mod x86;

use crate::{delta, level};
use base::{Error, Result};
use std::mem::MaybeUninit;
use std::sync::OnceLock;

/// The numbers of one packed batch.
pub const VALUES: usize = 1024;

/// Where a version writes a batch. It writes every place, and reads none before that.
pub(crate) type Slots<L> = [MaybeUninit<L>; VALUES];

/// The bytes that 1,024 numbers of `width` bits take.
pub const fn packed_bytes(width: u8) -> usize {
    VALUES / 8 * width as usize
}

mod sealed {
    use super::{Table, UnpackFn};
    use crate::delta;

    /// Only this crate can name it, so only this crate can reach a function pointer of a table
    /// and call it without the checks.
    #[derive(Clone, Copy, Debug)]
    pub struct Token;

    pub trait Sealed: Sized {
        fn unpack_fn(table: &Table, token: Token) -> UnpackFn<Self>;
        fn undelta_fn(table: &delta::Table, token: Token) -> delta::UndeltaFn<Self>;
    }
}

pub(crate) use sealed::Token;

/// An unsigned integer that a lane is made of: `u16`, `u32` or `u64`.
pub trait Lane:
    sealed::Sealed + Copy + Default + Eq + std::fmt::Debug + Send + Sync + 'static
{
    /// Its width `T` in bits.
    const BITS: u8;
    /// The signed integer of the same width.
    type Signed: Copy + 'static;
    /// The low [`Lane::BITS`] bits of `value`.
    fn from_u64(value: u64) -> Self;
    fn to_u64(self) -> u64;
    fn wrapping_add(self, other: Self) -> Self;
}

macro_rules! lane {
    ($type:ty, $signed:ty, $field:ident) => {
        impl sealed::Sealed for $type {
            fn unpack_fn(table: &Table, _: Token) -> UnpackFn<$type> {
                table.$field
            }

            fn undelta_fn(table: &delta::Table, _: Token) -> delta::UndeltaFn<$type> {
                table.$field
            }
        }

        impl Lane for $type {
            const BITS: u8 = <$type>::BITS as u8;
            type Signed = $signed;

            fn from_u64(value: u64) -> $type {
                value as $type
            }

            fn to_u64(self) -> u64 {
                u64::from(self)
            }

            fn wrapping_add(self, other: $type) -> $type {
                <$type>::wrapping_add(self, other)
            }
        }
    };
}

lane!(u16, i16, u16);
lane!(u32, i32, u32);
lane!(u64, i64, u64);

/// The function of one version for one lane type. Its caller has checked that `width` is at most
/// `T` and that `packed` holds `128 * width` bytes.
pub(crate) type UnpackFn<L> = fn(width: u8, reference: L, packed: &[u8], out: &mut Slots<L>);

/// One version of the kernel. [`Table::unpack`] checks the arguments, then calls it.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Table {
    pub(crate) name: &'static str,
    pub(crate) u16: UnpackFn<u16>,
    pub(crate) u32: UnpackFn<u32>,
    pub(crate) u64: UnpackFn<u64>,
}

impl Table {
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// [`unpack`] with this version.
    pub fn unpack<L: Lane>(
        &self,
        width: u8,
        reference: L,
        packed: &[u8],
        out: &mut [L; VALUES],
    ) -> Result<()> {
        check::<L>(width, packed.len())?;
        L::unpack_fn(self, Token)(width, reference, packed, slots_of(out));
        Ok(())
    }

    /// [`append`] with this version.
    pub fn append<L: Lane>(
        &self,
        width: u8,
        reference: L,
        packed: &[u8],
        rows: usize,
        out: &mut Vec<L::Signed>,
    ) -> Result<()> {
        check::<L>(width, packed.len())?;
        append_batch(rows, out, |slots| {
            L::unpack_fn(self, Token)(width, reference, packed, slots);
        })
    }
}

/// The places of numbers that are there already.
pub(crate) fn slots_of<L: Lane>(numbers: &mut [L; VALUES]) -> &mut Slots<L> {
    // SAFETY: a `MaybeUninit` lies in memory as what it holds. No version takes a number away from
    // a place: each writes numbers and nothing else, as `Slots` says.
    #[allow(unsafe_code)]
    unsafe {
        &mut *std::ptr::from_mut(numbers).cast()
    }
}

/// Appends the first `rows` numbers of the batch that `write` writes. More than a batch has is
/// `InvalidArgument`.
pub(crate) fn append_batch<L: Lane>(
    rows: usize,
    out: &mut Vec<L::Signed>,
    write: impl FnOnce(&mut Slots<L>),
) -> Result<()> {
    const {
        assert!(
            size_of::<L>() == size_of::<L::Signed>() && align_of::<L>() == align_of::<L::Signed>()
        );
    }
    if rows > VALUES {
        return Err(Error::InvalidArgument(format!(
            "{rows} rows of a batch of {VALUES}"
        )));
    }
    out.reserve(VALUES);
    let free = out.spare_capacity_mut().as_mut_ptr();
    // SAFETY: `reserve` made room for a whole batch behind the length, and nothing else reaches that
    // room while `out` is borrowed here. Both kinds of numbers have the same size and alignment, as
    // asserted above, and a place may be without a number.
    #[allow(unsafe_code)]
    write(unsafe { &mut *free.cast::<Slots<L>>() });
    // SAFETY: `write` wrote every place, as `Slots` says, `rows` is no more than those, and every
    // pattern of bits is a number of either kind.
    #[allow(unsafe_code)]
    unsafe {
        out.set_len(out.len() + rows);
    }
    Ok(())
}

/// Unpacks 1,024 numbers of `width` bits each and adds `reference` to every one, wrapping.
///
/// `packed` holds at least `128 * width` bytes; what is behind them is not read. A width over
/// `T` or a shorter `packed` is `InvalidArgument`.
pub fn unpack<L: Lane>(
    width: u8,
    reference: L,
    packed: &[u8],
    out: &mut [L; VALUES],
) -> Result<()> {
    active().unpack(width, reference, packed, out)
}

/// Appends the first `rows` of the numbers that [`unpack`] gives to `out`, as signed ones, so that they
/// are written once, where they stay.
///
/// `out` gets room for a whole batch. More than 1,024 rows are `InvalidArgument`, as is what
/// [`unpack`] refuses, with nothing appended.
pub fn append<L: Lane>(
    width: u8,
    reference: L,
    packed: &[u8],
    rows: usize,
    out: &mut Vec<L::Signed>,
) -> Result<()> {
    active().append(width, reference, packed, rows, out)
}

/// Packs the low `width` bits of every number into the first `128 * width` bytes of `out`, the
/// inverse of [`unpack`]. A width over `T` or a shorter `out` is `InvalidArgument`.
pub fn pack<L: Lane>(width: u8, values: &[L; VALUES], out: &mut [u8]) -> Result<()> {
    check::<L>(width, out.len())?;
    scalar::pack(width, values, &mut out[..packed_bytes(width)]);
    Ok(())
}

fn check<L: Lane>(width: u8, len: usize) -> Result<()> {
    if width > L::BITS {
        return Err(Error::InvalidArgument(format!(
            "a width of {width} bits is over the {} of the lane",
            L::BITS
        )));
    }
    if len < packed_bytes(width) {
        return Err(Error::InvalidArgument(format!(
            "{len} bytes do not hold 1,024 numbers of {width} bits"
        )));
    }
    Ok(())
}

/// The versions this machine can run, the plain one first. For tests.
#[doc(hidden)]
pub fn versions() -> Vec<Table> {
    [
        Some(scalar::table()),
        x86::table(),
        x86::table_512(),
        neon::table(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn active() -> &'static Table {
    static ACTIVE: OnceLock<Table> = OnceLock::new();
    ACTIVE.get_or_init(|| {
        let wide = x86::table_512().or_else(x86::table).or_else(neon::table);
        level::choose(scalar::table(), wide)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers with all their bits in use.
    fn numbers<L: Lane>(salt: u64) -> [L; VALUES] {
        std::array::from_fn(|i| L::from_u64((i as u64 + salt).wrapping_mul(0x9E37_79B9_7F4A_7C15)))
    }

    /// The layout of the module's first lines, one bit at a time.
    fn pack_by_bits<L: Lane>(width: u8, values: &[L; VALUES]) -> Vec<u8> {
        let t = usize::from(L::BITS);
        let lanes = VALUES / t;
        let mut bytes = vec![0u8; packed_bytes(width)];
        for (i, value) in values.iter().enumerate() {
            let (lane, row) = (i % lanes, i / lanes);
            for bit in 0..usize::from(width) {
                let in_lane = row * usize::from(width) + bit;
                let word = (in_lane / t) * lanes + lane;
                let at = word * t + in_lane % t;
                if value.to_u64() >> bit & 1 == 1 {
                    bytes[at / 8] |= 1 << (at % 8);
                }
            }
        }
        bytes
    }

    /// Every width, or under Miri, which interprets each of the million steps, the ones where
    /// the handling of a word changes.
    fn widths<L: Lane>() -> Vec<u8> {
        if cfg!(miri) {
            vec![0, 1, 7, L::BITS - 1, L::BITS]
        } else {
            (0..=L::BITS).collect()
        }
    }

    fn every_width<L: Lane>() {
        let mask = |width: u8| u64::MAX.checked_shr(64 - u32::from(width)).unwrap_or(0);
        for width in widths::<L>() {
            let values = numbers::<L>(u64::from(width));
            let mut packed = vec![0xAA; packed_bytes(width) + 3];
            pack(width, &values, &mut packed).unwrap();
            assert_eq!(
                packed[..packed_bytes(width)],
                pack_by_bits(width, &values),
                "width {width}"
            );
            assert_eq!(packed[packed_bytes(width)..], [0xAA; 3], "width {width}");

            let reference = L::from_u64(u64::MAX - 5);
            for version in versions() {
                let mut out = [L::default(); VALUES];
                version.unpack(width, reference, &packed, &mut out).unwrap();
                for (i, (got, value)) in out.iter().zip(&values).enumerate() {
                    let want = reference.wrapping_add(L::from_u64(value.to_u64() & mask(width)));
                    assert_eq!(*got, want, "{} width {width} at {i}", version.name());
                }
            }
        }
    }

    #[test]
    fn every_width_of_u16_packs_and_unpacks() {
        every_width::<u16>();
    }

    #[test]
    fn every_width_of_u32_packs_and_unpacks() {
        every_width::<u32>();
    }

    #[test]
    fn every_width_of_u64_packs_and_unpacks() {
        every_width::<u64>();
    }

    #[test]
    fn a_wrong_width_or_a_short_slice_is_refused() {
        let invalid = |result: Result<()>| matches!(result, Err(Error::InvalidArgument(_)));
        let mut out = [0u16; VALUES];
        let mut bytes = vec![0; packed_bytes(17)];
        assert!(invalid(unpack(17, 0, &bytes, &mut out)));
        assert!(invalid(pack(17, &out, &mut bytes)));
        for width in [1, 16] {
            let short = vec![0; packed_bytes(width) - 1];
            assert!(invalid(unpack(width, 0u16, &short, &mut out)));
            assert!(invalid(pack(width, &out, &mut bytes[..short.len()])));
        }
        assert_eq!(unpack(0, 7u16, &[], &mut out), Ok(()));
        assert_eq!(out, [7; VALUES]);
    }
}
