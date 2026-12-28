//! The AVX2 version: 64 bytes at a time, in two registers.

use super::Table;

/// `None` on a machine without AVX2.
pub(super) fn table() -> Option<Table> {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        return Some(Table {
            name: "avx2",
            is_utf8: avx2::is_utf8,
        });
    }
    None
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    #![allow(unsafe_code)]

    use super::super::mistakes::{FIRST_HIGH, FIRST_LOW, SECOND_HIGH};
    use super::super::{BLOCK, scalar};
    use std::arch::x86_64::*;

    pub(super) fn is_utf8(bytes: &[u8]) -> bool {
        if bytes.len() < BLOCK {
            return scalar::is_utf8(bytes);
        }
        // SAFETY: `table` hands this function out only where it saw AVX2.
        unsafe { wide(bytes) }
    }

    #[target_feature(enable = "avx2")]
    #[inline]
    fn load(bytes: &[u8; 32]) -> __m256i {
        // SAFETY: the array holds the 32 bytes that are read, and the load takes any alignment.
        unsafe { _mm256_loadu_si256(bytes.as_ptr().cast()) }
    }

    /// The same table in both halves of a register, as the lookup works in each half alone.
    #[target_feature(enable = "avx2")]
    #[inline]
    fn both(table: &[u8; 16]) -> __m256i {
        // SAFETY: the array holds the 16 bytes that are read, and the load takes any alignment.
        _mm256_broadcastsi128_si256(unsafe { _mm_loadu_si128(table.as_ptr().cast()) })
    }

    /// The upper half of each byte. There is no shift for bytes, so the bits that come in from
    /// the byte above are cut off.
    #[target_feature(enable = "avx2")]
    #[inline]
    fn high(bytes: __m256i) -> __m256i {
        _mm256_and_si256(_mm256_srli_epi16(bytes, 4), _mm256_set1_epi8(0x0F))
    }

    /// Not zero where `bytes`, which follow `before`, are not UTF-8. A letter that goes on behind
    /// `bytes` is no mistake yet.
    #[target_feature(enable = "avx2")]
    #[inline]
    fn mistakes(before: __m256i, bytes: __m256i) -> __m256i {
        // The upper half of `before` and the lower one of `bytes`: `alignr` works in each half
        // alone, too.
        let between = _mm256_permute2x128_si256(before, bytes, 0x21);
        let first = _mm256_alignr_epi8(bytes, between, 15);
        let low = _mm256_and_si256(first, _mm256_set1_epi8(0x0F));
        let pair = _mm256_and_si256(
            _mm256_and_si256(
                _mm256_shuffle_epi8(both(&FIRST_HIGH), high(first)),
                _mm256_shuffle_epi8(both(&FIRST_LOW), low),
            ),
            _mm256_shuffle_epi8(both(&SECOND_HIGH), high(bytes)),
        );
        // The highest bit is set where the letter of two bytes before has three, or that of three
        // bytes before has four. There, and only there, two bytes that go on are right.
        let least = |byte: u8| _mm256_set1_epi8((byte - 0x80).cast_signed());
        let third = _mm256_subs_epu8(_mm256_alignr_epi8(bytes, between, 14), least(0xE0));
        let fourth = _mm256_subs_epu8(_mm256_alignr_epi8(bytes, between, 13), least(0xF0));
        let goes_on = _mm256_and_si256(
            _mm256_or_si256(third, fourth),
            _mm256_set1_epi8(0x80u8.cast_signed()),
        );
        _mm256_xor_si256(goes_on, pair)
    }

    /// Not zero when the last letter of `bytes` goes on behind them.
    #[target_feature(enable = "avx2")]
    #[inline]
    fn unfinished(bytes: __m256i) -> __m256i {
        const MOST: [u8; 32] = {
            let mut most = [0xFF; 32];
            (most[29], most[30], most[31]) = (0xF0 - 1, 0xE0 - 1, 0xC0 - 1);
            most
        };
        _mm256_subs_epu8(bytes, load(&MOST))
    }

    #[target_feature(enable = "avx2")]
    fn wide(bytes: &[u8]) -> bool {
        let (mut before, mut found) = (_mm256_setzero_si256(), _mm256_setzero_si256());
        let (blocks, rest) = bytes.as_chunks::<BLOCK>();
        // The zeros behind the rest end a letter that is cut off.
        let mut last = [0; BLOCK];
        last[..rest.len()].copy_from_slice(rest);
        for block in blocks.iter().chain([&last]) {
            let [a, b] = block.as_chunks::<32>().0 else {
                return false;
            };
            let (a, b) = (load(a), load(b));
            if _mm256_movemask_epi8(_mm256_or_si256(a, b)) == 0 {
                found = _mm256_or_si256(found, unfinished(before));
            } else {
                found = _mm256_or_si256(found, mistakes(before, a));
                found = _mm256_or_si256(found, mistakes(a, b));
            }
            before = b;
        }
        _mm256_testz_si256(found, found) == 1
    }
}
