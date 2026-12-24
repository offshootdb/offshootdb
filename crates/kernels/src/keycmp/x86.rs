//! The AVX2 version: 32 bytes at a time, then 16.

use super::Table;

/// `None` on a machine without AVX2.
pub(super) fn table() -> Option<Table> {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        return Some(Table {
            name: "avx2",
            common_prefix: avx2::common_prefix,
        });
    }
    None
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    #![allow(unsafe_code)]

    use super::super::scalar;
    use std::arch::x86_64::*;

    pub(super) fn common_prefix(a: &[u8], b: &[u8]) -> usize {
        // Under 16 bytes there is no register to fill: single bytes, with no call in between.
        if a.len().min(b.len()) < 16 {
            return scalar::common_prefix(a, b);
        }
        // SAFETY: `table` hands this function out only where it saw AVX2.
        unsafe { wide(a, b) }
    }

    /// The place of the first byte of 32 that differs, or `None` when they are all equal.
    #[target_feature(enable = "avx2")]
    #[inline]
    fn first_difference_32(a: &[u8; 32], b: &[u8; 32]) -> Option<usize> {
        // SAFETY: each array holds the 32 bytes that are read, and the load takes any
        // alignment.
        let (a, b) = unsafe {
            (
                _mm256_loadu_si256(a.as_ptr().cast()),
                _mm256_loadu_si256(b.as_ptr().cast()),
            )
        };
        let equal = _mm256_movemask_epi8(_mm256_cmpeq_epi8(a, b)) as u32;
        (equal != u32::MAX).then(|| equal.trailing_ones() as usize)
    }

    /// The same for 16 bytes.
    #[target_feature(enable = "avx2")]
    #[inline]
    fn first_difference_16(a: &[u8; 16], b: &[u8; 16]) -> Option<usize> {
        // SAFETY: each array holds the 16 bytes that are read, and the load takes any
        // alignment.
        let (a, b) = unsafe {
            (
                _mm_loadu_si128(a.as_ptr().cast()),
                _mm_loadu_si128(b.as_ptr().cast()),
            )
        };
        let equal = _mm_movemask_epi8(_mm_cmpeq_epi8(a, b)) as u16;
        (equal != u16::MAX).then(|| equal.trailing_ones() as usize)
    }

    #[target_feature(enable = "avx2")]
    fn wide(a: &[u8], b: &[u8]) -> usize {
        let len = a.len().min(b.len());
        let (a, b) = (&a[..len], &b[..len]);
        let mut done = 0;
        while let (Some(x), Some(y)) = (a[done..].first_chunk(), b[done..].first_chunk()) {
            if let Some(at) = first_difference_32(x, y) {
                return done + at;
            }
            done += 32;
        }
        if let (Some(x), Some(y)) = (a[done..].first_chunk(), b[done..].first_chunk()) {
            if let Some(at) = first_difference_16(x, y) {
                return done + at;
            }
            done += 16;
        }
        if done == len {
            return len;
        }
        // Fewer than 16 bytes are left. The last 16 of each slice hold them, behind bytes that
        // were equal.
        match (a.last_chunk(), b.last_chunk()) {
            (Some(x), Some(y)) => first_difference_16(x, y).map_or(len, |at| len - 16 + at),
            _ => scalar::common_prefix(a, b),
        }
    }
}
