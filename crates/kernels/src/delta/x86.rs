//! The AVX2 version: the running sums of all lanes side by side, a block of rows at a time, then
//! each block turned from rows into lanes.

use super::Table;

/// `None` on a machine without AVX2.
pub(super) fn table() -> Option<Table> {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        return Some(Table {
            name: "avx2",
            u16: avx2::u16,
            u32: avx2::u32,
            u64: avx2::u64,
        });
    }
    None
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    #![allow(unsafe_code)]

    use crate::unpack::VALUES;
    use std::arch::x86_64::*;
    use std::array::from_fn;

    /// One `undelta` for a lane type, with `$n` lanes to a register, in blocks of `$rows` rows.
    /// `$store` turns the block and writes it.
    macro_rules! undelta {
        ($type:ident, $n:literal, $rows:literal, $add:ident, $store:ident) => {
            pub(super) fn $type(
                bases: &[$type],
                deltas: &[$type; VALUES],
                out: &mut [$type; VALUES],
            ) {
                /// `T`, the rows of a lane.
                const ROWS: usize = <$type>::BITS as usize;
                /// The registers that hold one row of every lane: 1,024 bits.
                const GROUPS: usize = VALUES / ROWS / $n;

                #[target_feature(enable = "avx2")]
                #[inline]
                fn load(from: &[$type; $n]) -> __m256i {
                    // SAFETY: the array holds the 32 bytes that are read, and the load takes
                    // any alignment.
                    unsafe { _mm256_loadu_si256(from.as_ptr().cast()) }
                }

                #[target_feature(enable = "avx2")]
                fn wide(bases: &[$type], deltas: &[$type; VALUES], out: &mut [$type; VALUES]) {
                    let (bases, _) = bases.as_chunks::<$n>();
                    let bases: &[[$type; $n]; GROUPS] = bases
                        .first_chunk()
                        .expect("Table::undelta checked the count");
                    // Row r of the deltas is registers r*GROUPS and on.
                    let (deltas, _) = deltas.as_chunks::<$n>();

                    let mut sums: [__m256i; GROUPS] = from_fn(|group| load(&bases[group]));
                    for first in (0..ROWS).step_by($rows) {
                        for (group, sum) in sums.iter_mut().enumerate() {
                            let rows: [__m256i; $rows] = from_fn(|row| {
                                *sum = $add(*sum, load(&deltas[(first + row) * GROUPS + group]));
                                *sum
                            });
                            $store(rows, group * $n, first, out);
                        }
                    }
                }

                // SAFETY: `table` hands this function out only where it saw AVX2.
                unsafe { wide(bases, deltas, out) }
            }
        };
    }

    undelta!(u16, 16, 8, _mm256_add_epi16, store_u16);
    undelta!(u32, 8, 8, _mm256_add_epi32, store_u32);
    undelta!(u64, 4, 4, _mm256_add_epi64, store_u64);

    /// Writes `values` from value `first` of lane `lane` on, in lanes of `ROWS` values.
    macro_rules! write {
        ($name:ident, $type:ty, $rows:literal, $n:literal, $register:ty, $write:ident) => {
            #[target_feature(enable = "avx2")]
            #[inline]
            fn $name(out: &mut [$type; VALUES], lane: usize, first: usize, values: $register) {
                let to: &mut [$type] = &mut out[lane * $rows + first..][..$n];
                // SAFETY: the slice holds the bytes of the register that are written, and the
                // store takes any alignment.
                unsafe { $write(to.as_mut_ptr().cast(), values) }
            }
        };
    }

    write!(write_u16, u16, 16, 8, __m128i, _mm_storeu_si128);
    write!(write_u32, u32, 32, 8, __m256i, _mm256_storeu_si256);
    write!(write_u64, u64, 64, 4, __m256i, _mm256_storeu_si256);

    /// Eight rows of 16 lanes. Each half of the registers is turned on its own, so that
    /// register i then holds lane i in its low half and lane i + 8 in its high half.
    #[target_feature(enable = "avx2")]
    #[inline]
    fn store_u16(rows: [__m256i; 8], lane: usize, first: usize, out: &mut [u16; VALUES]) {
        let [a, b, c, d, e, f, g, h] = rows;
        // Two rows at a time, then four, then eight: the numbers that go to one lane meet.
        let pairs = |x, y| [_mm256_unpacklo_epi16(x, y), _mm256_unpackhi_epi16(x, y)];
        let fours = |x, y| [_mm256_unpacklo_epi32(x, y), _mm256_unpackhi_epi32(x, y)];
        let ([ab0, ab1], [cd0, cd1]) = (pairs(a, b), pairs(c, d));
        let ([ef0, ef1], [gh0, gh1]) = (pairs(e, f), pairs(g, h));
        // Every register has its own name, and the loops count: the compiler does not unroll a
        // loop over arrays of arrays joined into one by an iterator, and keeps them in memory.
        let ([t0, t1], [t2, t3]) = (fours(ab0, cd0), fours(ab1, cd1));
        let ([b0, b1], [b2, b3]) = (fours(ef0, gh0), fours(ef1, gh1));
        let (top, bottom) = ([t0, t1, t2, t3], [b0, b1, b2, b3]);
        for i in 0..4 {
            let lanes = [
                _mm256_unpacklo_epi64(top[i], bottom[i]),
                _mm256_unpackhi_epi64(top[i], bottom[i]),
            ];
            for (j, both) in lanes.into_iter().enumerate() {
                let at = lane + 2 * i + j;
                write_u16(out, at, first, _mm256_castsi256_si128(both));
                write_u16(out, at + 8, first, _mm256_extracti128_si256::<1>(both));
            }
        }
    }

    /// Eight rows of 8 lanes.
    #[target_feature(enable = "avx2")]
    #[inline]
    fn store_u32(rows: [__m256i; 8], lane: usize, first: usize, out: &mut [u32; VALUES]) {
        let [a, b, c, d, e, f, g, h] = rows;
        let pairs = |x, y| [_mm256_unpacklo_epi32(x, y), _mm256_unpackhi_epi32(x, y)];
        let fours = |x, y| [_mm256_unpacklo_epi64(x, y), _mm256_unpackhi_epi64(x, y)];
        let ([ab0, ab1], [cd0, cd1]) = (pairs(a, b), pairs(c, d));
        let ([ef0, ef1], [gh0, gh1]) = (pairs(e, f), pairs(g, h));
        // Register i of the top holds lanes i and i + 4 of the first four rows.
        let ([t0, t1], [t2, t3]) = (fours(ab0, cd0), fours(ab1, cd1));
        let ([b0, b1], [b2, b3]) = (fours(ef0, gh0), fours(ef1, gh1));
        let (top, bottom) = ([t0, t1, t2, t3], [b0, b1, b2, b3]);
        for i in 0..4 {
            let low = _mm256_permute2x128_si256::<0x20>(top[i], bottom[i]);
            let high = _mm256_permute2x128_si256::<0x31>(top[i], bottom[i]);
            write_u32(out, lane + i, first, low);
            write_u32(out, lane + i + 4, first, high);
        }
    }

    /// Four rows of 4 lanes.
    #[target_feature(enable = "avx2")]
    #[inline]
    fn store_u64(rows: [__m256i; 4], lane: usize, first: usize, out: &mut [u64; VALUES]) {
        let [a, b, c, d] = rows;
        // Register i holds lanes i and i + 2 of two rows.
        let ab = [_mm256_unpacklo_epi64(a, b), _mm256_unpackhi_epi64(a, b)];
        let cd = [_mm256_unpacklo_epi64(c, d), _mm256_unpackhi_epi64(c, d)];
        for i in 0..2 {
            let low = _mm256_permute2x128_si256::<0x20>(ab[i], cd[i]);
            let high = _mm256_permute2x128_si256::<0x31>(ab[i], cd[i]);
            write_u64(out, lane + i, first, low);
            write_u64(out, lane + i + 2, first, high);
        }
    }
}
