//! The AVX-512 version and one of 256 bits: 256 bytes at a time by carry-less multiplication.
//!
//! The bytes are one long polynomial. A register of it, times what x to the power of a distance is
//! modulo the polynomial of the checksum, can be added that distance further on. So four registers,
//! or eight of half the size, fold the whole input into themselves, then into one, and the CPU's
//! instruction for the checksum takes the last 16 bytes. See Gopal and others, "Fast CRC Computation
//! for Generic Polynomials Using PCLMULQDQ Instruction", Intel, 2009.
//!
//! Both read the input from front to back. The crate reads three parts of it side by side, which is
//! as fast as 256 bits on AMD's processors while a block is in a cache, and half as fast when it comes
//! from memory.

use super::Table;

/// `None` on a machine without VPCLMULQDQ and AVX-512.
pub(super) fn table() -> Option<Table> {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx512f")
        && is_x86_feature_detected!("vpclmulqdq")
        && is_x86_feature_detected!("pclmulqdq")
        && is_x86_feature_detected!("sse4.2")
    {
        return Some(Table {
            name: "avx512",
            crc32c: avx512::crc32c,
        });
    }
    None
}

/// `None` on a machine without VPCLMULQDQ and AVX2.
pub(super) fn table_256() -> Option<Table> {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2")
        && is_x86_feature_detected!("vpclmulqdq")
        && is_x86_feature_detected!("pclmulqdq")
        && is_x86_feature_detected!("sse4.2")
    {
        return Some(Table {
            name: "avx2",
            crc32c: avx2::crc32c,
        });
    }
    None
}

/// Fewer bytes than these go to the crate.
#[cfg(target_arch = "x86_64")]
const FEWEST: usize = 1024;

/// What moves the two halves of 16 bytes on by a distance.
#[cfg(target_arch = "x86_64")]
mod distance {
    /// x to the power of `exponent` modulo the polynomial, its bits in reverse and moved up by one,
    /// which is how the reflected form of the checksum needs it.
    const fn power(exponent: u32) -> i64 {
        let (mut value, mut done) = (1u32, 0);
        while done < exponent {
            let over = value >> 31;
            value = (value << 1) ^ (over * 0x1EDC_6F41);
            done += 1;
        }
        (value.reverse_bits() as i64) << 1
    }

    /// What moves the lower and the upper half of 16 bytes on by so many bits.
    const fn by(bits: u32) -> [i64; 2] {
        [power(bits + 32), power(bits - 32)]
    }

    pub(super) const BY_2048: [i64; 2] = by(2048);
    pub(super) const BY_512: [i64; 2] = by(512);
    pub(super) const BY_256: [i64; 2] = by(256);
    pub(super) const BY_128: [i64; 2] = by(128);
}

#[cfg(target_arch = "x86_64")]
mod avx512 {
    #![allow(unsafe_code)]

    use super::FEWEST;
    use super::distance::*;
    use std::arch::x86_64::*;

    const REGISTER: usize = 64;

    pub(super) fn crc32c(seed: u32, bytes: &[u8]) -> u32 {
        if bytes.len() < FEWEST {
            return ::crc32c::crc32c_append(seed, bytes);
        }
        let (whole, rest) = bytes.as_chunks::<REGISTER>();
        // SAFETY: `table` hands this function out only where it saw all that `fold` needs.
        let folded = unsafe { fold(seed, whole) };
        ::crc32c::crc32c_append(folded, rest)
    }

    #[target_feature(enable = "avx512f,vpclmulqdq,pclmulqdq,sse4.2")]
    #[inline]
    fn load(bytes: &[u8; REGISTER]) -> __m512i {
        // SAFETY: the array holds the 64 bytes that are read, and the load takes any alignment.
        unsafe { _mm512_loadu_si512(bytes.as_ptr().cast()) }
    }

    /// Four times 16 bytes moved on, and what stands there added.
    #[target_feature(enable = "avx512f,vpclmulqdq,pclmulqdq,sse4.2")]
    #[inline]
    fn onto(moved: __m512i, by: [i64; 2], there: __m512i) -> __m512i {
        let by = _mm512_broadcast_i32x4(_mm_set_epi64x(by[1], by[0]));
        let low = _mm512_clmulepi64_epi128::<0x00>(moved, by);
        let high = _mm512_clmulepi64_epi128::<0x11>(moved, by);
        _mm512_ternarylogic_epi64::<0x96>(low, high, there)
    }

    #[target_feature(enable = "avx512f,vpclmulqdq,pclmulqdq,sse4.2")]
    #[inline]
    fn onto_16(moved: __m128i, by: [i64; 2], there: __m128i) -> __m128i {
        let by = _mm_set_epi64x(by[1], by[0]);
        let low = _mm_clmulepi64_si128::<0x00>(moved, by);
        let high = _mm_clmulepi64_si128::<0x11>(moved, by);
        _mm_xor_si128(_mm_xor_si128(low, high), there)
    }

    #[target_feature(enable = "avx512f,vpclmulqdq,pclmulqdq,sse4.2")]
    fn fold(seed: u32, bytes: &[[u8; REGISTER]]) -> u32 {
        // The checksum so far counts as a part of the first four bytes.
        let mut start = [0; REGISTER];
        if let Some(first) = start.first_chunk_mut() {
            *first = (!seed).to_le_bytes();
        }
        let mut start = load(&start);
        let (fours, rest) = bytes.as_chunks::<4>();
        let mut fours = fours.iter();
        let Some([a, b, c, d]) = fours.next() else {
            return ::crc32c::crc32c_append(seed, bytes.as_flattened());
        };
        start = _mm512_xor_si512(start, load(a));
        let (mut a, mut b, mut c, mut d) = (start, load(b), load(c), load(d));
        for [next_a, next_b, next_c, next_d] in fours {
            a = onto(a, BY_2048, load(next_a));
            b = onto(b, BY_2048, load(next_b));
            c = onto(c, BY_2048, load(next_c));
            d = onto(d, BY_2048, load(next_d));
        }
        let mut all = onto(onto(onto(a, BY_512, b), BY_512, c), BY_512, d);
        for next in rest {
            all = onto(all, BY_512, load(next));
        }
        let first = onto_16(
            _mm512_extracti32x4_epi32::<0>(all),
            BY_256,
            _mm512_extracti32x4_epi32::<2>(all),
        );
        let second = onto_16(
            _mm512_extracti32x4_epi32::<1>(all),
            BY_256,
            _mm512_extracti32x4_epi32::<3>(all),
        );
        let last = onto_16(first, BY_128, second);
        let low = _mm_cvtsi128_si64(last).cast_unsigned();
        let high = _mm_cvtsi128_si64(_mm_unpackhi_epi64(last, last)).cast_unsigned();
        !(_mm_crc32_u64(_mm_crc32_u64(0, low), high) as u32)
    }
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    #![allow(unsafe_code)]

    use super::FEWEST;
    use super::distance::*;
    use std::arch::x86_64::*;

    const REGISTER: usize = 32;
    /// The registers that fold side by side.
    const REGISTERS: usize = 8;

    pub(super) fn crc32c(seed: u32, bytes: &[u8]) -> u32 {
        if bytes.len() < FEWEST {
            return ::crc32c::crc32c_append(seed, bytes);
        }
        let (whole, rest) = bytes.as_chunks::<REGISTER>();
        // SAFETY: `table_256` hands this function out only where it saw all that `fold` needs.
        let folded = unsafe { fold(seed, whole) };
        ::crc32c::crc32c_append(folded, rest)
    }

    #[target_feature(enable = "avx2,vpclmulqdq,pclmulqdq,sse4.2")]
    #[inline]
    fn load(bytes: &[u8; REGISTER]) -> __m256i {
        // SAFETY: the array holds the 32 bytes that are read, and the load takes any alignment.
        unsafe { _mm256_loadu_si256(bytes.as_ptr().cast()) }
    }

    /// Twice 16 bytes moved on, and what stands there added.
    #[target_feature(enable = "avx2,vpclmulqdq,pclmulqdq,sse4.2")]
    #[inline]
    fn onto(moved: __m256i, by: __m256i, there: __m256i) -> __m256i {
        let low = _mm256_clmulepi64_epi128::<0x00>(moved, by);
        let high = _mm256_clmulepi64_epi128::<0x11>(moved, by);
        _mm256_xor_si256(_mm256_xor_si256(low, high), there)
    }

    #[target_feature(enable = "avx2,vpclmulqdq,pclmulqdq,sse4.2")]
    #[inline]
    fn both(by: [i64; 2]) -> __m256i {
        _mm256_set_epi64x(by[1], by[0], by[1], by[0])
    }

    #[target_feature(enable = "avx2,vpclmulqdq,pclmulqdq,sse4.2")]
    fn fold(seed: u32, bytes: &[[u8; REGISTER]]) -> u32 {
        let (eights, rest) = bytes.as_chunks::<REGISTERS>();
        let mut eights = eights.iter();
        let Some(first) = eights.next() else {
            return ::crc32c::crc32c_append(seed, bytes.as_flattened());
        };
        let mut held = [_mm256_setzero_si256(); REGISTERS];
        for (held, bytes) in held.iter_mut().zip(first) {
            *held = load(bytes);
        }
        // The checksum so far counts as a part of the first four bytes.
        let start = _mm256_set_epi32(0, 0, 0, 0, 0, 0, 0, (!seed).cast_signed());
        if let [first, ..] = &mut held {
            *first = _mm256_xor_si256(*first, start);
        }
        let by = both(BY_2048);
        for next in eights {
            for (held, next) in held.iter_mut().zip(next) {
                *held = onto(*held, by, load(next));
            }
        }
        let by = both(BY_256);
        let [mut all, others @ ..] = held;
        for next in others {
            all = onto(all, by, next);
        }
        for next in rest {
            all = onto(all, by, load(next));
        }
        let [low, high] = [
            _mm256_castsi256_si128(all),
            _mm256_extracti128_si256::<1>(all),
        ];
        let by = _mm_set_epi64x(BY_128[1], BY_128[0]);
        let moved = _mm_xor_si128(
            _mm_clmulepi64_si128::<0x00>(low, by),
            _mm_clmulepi64_si128::<0x11>(low, by),
        );
        let last = _mm_xor_si128(moved, high);
        let low = _mm_cvtsi128_si64(last).cast_unsigned();
        let high = _mm_cvtsi128_si64(_mm_unpackhi_epi64(last, last)).cast_unsigned();
        !(_mm_crc32_u64(_mm_crc32_u64(0, low), high) as u32)
    }
}
