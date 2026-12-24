//! The NEON version: the running sums of all lanes side by side, a block of rows at a time, then
//! each block turned from rows into lanes.

use super::Table;

/// `None` on a machine that is not aarch64, which always has NEON.
pub(super) fn table() -> Option<Table> {
    #[cfg(target_arch = "aarch64")]
    {
        Some(Table {
            name: "neon",
            u16: wide::u16,
            u32: wide::u32,
            u64: wide::u64,
        })
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        None
    }
}

#[cfg(target_arch = "aarch64")]
mod wide {
    #![allow(unsafe_code)]

    use crate::unpack::VALUES;
    use std::arch::aarch64::*;
    use std::array::from_fn;

    /// One `undelta` for a lane type, with `$n` lanes to a register. `$transpose` turns `$n`
    /// registers that hold a row each into `$n` that hold a lane each.
    macro_rules! undelta {
        ($type:ident, $register:ty, $n:literal, $load:ident, $store:ident, $add:ident,
         $transpose:ident) => {
            pub(super) fn $type(
                bases: &[$type],
                deltas: &[$type; VALUES],
                out: &mut [$type; VALUES],
            ) {
                /// `T`, the rows of a lane.
                const ROWS: usize = <$type>::BITS as usize;
                /// The registers that hold one row of every lane: 1,024 bits.
                const GROUPS: usize = VALUES / ROWS / $n;

                #[target_feature(enable = "neon")]
                #[inline]
                fn load(from: &[$type; $n]) -> $register {
                    // SAFETY: the array holds the 16 bytes that are read, and the load takes
                    // any alignment.
                    unsafe { $load(from.as_ptr()) }
                }

                #[target_feature(enable = "neon")]
                fn wide(bases: &[$type], deltas: &[$type; VALUES], out: &mut [$type; VALUES]) {
                    let (bases, _) = bases.as_chunks::<$n>();
                    let bases: &[[$type; $n]; GROUPS] = bases
                        .first_chunk()
                        .expect("Table::undelta checked the count");
                    // Row r of the deltas is registers r*GROUPS and on.
                    let (deltas, _) = deltas.as_chunks::<$n>();
                    let (out, _) = out.as_chunks_mut::<$n>();

                    let mut sums: [$register; GROUPS] = from_fn(|group| load(&bases[group]));
                    for first in (0..ROWS).step_by($n) {
                        for (group, sum) in sums.iter_mut().enumerate() {
                            let rows: [$register; $n] = from_fn(|row| {
                                *sum = $add(*sum, load(&deltas[(first + row) * GROUPS + group]));
                                *sum
                            });
                            for (i, values) in $transpose(rows).into_iter().enumerate() {
                                // Lane l is the values from l*ROWS on.
                                let lane = group * $n + i;
                                let to = &mut out[(lane * ROWS + first) / $n];
                                // SAFETY: the array holds the 16 bytes that are written, and
                                // the store takes any alignment.
                                unsafe { $store(to.as_mut_ptr(), values) };
                            }
                        }
                    }
                }

                // SAFETY: every aarch64 processor has NEON.
                unsafe { wide(bases, deltas, out) }
            }
        };
    }

    undelta!(
        u16,
        uint16x8_t,
        8,
        vld1q_u16,
        vst1q_u16,
        vaddq_u16,
        transpose_u16
    );
    undelta!(
        u32,
        uint32x4_t,
        4,
        vld1q_u32,
        vst1q_u32,
        vaddq_u32,
        transpose_u32
    );
    undelta!(
        u64,
        uint64x2_t,
        2,
        vld1q_u64,
        vst1q_u64,
        vaddq_u64,
        transpose_u64
    );

    /// Register i of the result holds number i of each register of `rows`.
    #[target_feature(enable = "neon")]
    #[inline]
    fn transpose_u64([a, b]: [uint64x2_t; 2]) -> [uint64x2_t; 2] {
        [vzip1q_u64(a, b), vzip2q_u64(a, b)]
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn transpose_u32([a, b, c, d]: [uint32x4_t; 4]) -> [uint32x4_t; 4] {
        // Pairs of numbers from two rows, then pairs of those pairs.
        let ab = [vtrn1q_u32(a, b), vtrn2q_u32(a, b)].map(|x| vreinterpretq_u64_u32(x));
        let cd = [vtrn1q_u32(c, d), vtrn2q_u32(c, d)].map(|x| vreinterpretq_u64_u32(x));
        [
            vzip1q_u64(ab[0], cd[0]),
            vzip1q_u64(ab[1], cd[1]),
            vzip2q_u64(ab[0], cd[0]),
            vzip2q_u64(ab[1], cd[1]),
        ]
        .map(|x| vreinterpretq_u32_u64(x))
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn transpose_u16(rows: [uint16x8_t; 8]) -> [uint16x8_t; 8] {
        // Two rows at a time: their even numbers side by side, then their odd ones.
        let pairs: [uint32x4_t; 8] = from_fn(|i| {
            let (a, b) = (rows[i / 2 * 2], rows[i / 2 * 2 + 1]);
            vreinterpretq_u32_u16(if i % 2 == 0 {
                vtrn1q_u16(a, b)
            } else {
                vtrn2q_u16(a, b)
            })
        });
        // Four rows: a register holds the numbers 0 and 4, 1 and 5, 2 and 6, or 3 and 7.
        let fours = |first: usize| -> [uint64x2_t; 4] {
            let [a, b] = [pairs[first], pairs[first + 1]];
            let [c, d] = [pairs[first + 2], pairs[first + 3]];
            [
                vtrn1q_u32(a, c),
                vtrn1q_u32(b, d),
                vtrn2q_u32(a, c),
                vtrn2q_u32(b, d),
            ]
            .map(|x| vreinterpretq_u64_u32(x))
        };
        let (top, bottom) = (fours(0), fours(4));
        from_fn(|i| {
            let (a, b) = (top[i % 4], bottom[i % 4]);
            vreinterpretq_u16_u64(if i < 4 {
                vzip1q_u64(a, b)
            } else {
                vzip2q_u64(a, b)
            })
        })
    }
}
