//! The NEON version: 16 bytes at a time.

use super::Table;

/// `None` on a machine that is not aarch64, which always has NEON.
pub(super) fn table() -> Option<Table> {
    #[cfg(target_arch = "aarch64")]
    {
        Some(Table {
            name: "neon",
            common_prefix: wide::common_prefix,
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

    use super::super::scalar;
    use std::arch::aarch64::*;

    pub(super) fn common_prefix(a: &[u8], b: &[u8]) -> usize {
        // Under 16 bytes there is no register to fill: single bytes, with nothing set up first.
        if a.len().min(b.len()) < 16 {
            return scalar::common_prefix(a, b);
        }
        // SAFETY: every aarch64 processor has NEON.
        unsafe { wide(a, b) }
    }

    /// The place of the first byte of 16 that differs, or `None` when they are all equal.
    #[target_feature(enable = "neon")]
    #[inline]
    fn first_difference(a: &[u8; 16], b: &[u8; 16]) -> Option<usize> {
        // SAFETY: each array holds the 16 bytes that are read, and the load takes any
        // alignment.
        let (a, b) = unsafe { (vld1q_u8(a.as_ptr()), vld1q_u8(b.as_ptr())) };
        // NEON has no instruction for one bit of each byte. Shifting each pair of bytes by four
        // and keeping the low byte leaves four bits of the mask for each byte.
        let equal = vreinterpretq_u16_u8(vceqq_u8(a, b));
        let nibbles = vget_lane_u64(vreinterpret_u64_u8(vshrn_n_u16(equal, 4)), 0);
        (nibbles != u64::MAX).then(|| (!nibbles).trailing_zeros() as usize / 4)
    }

    #[target_feature(enable = "neon")]
    fn wide(a: &[u8], b: &[u8]) -> usize {
        let len = a.len().min(b.len());
        let (a, b) = (&a[..len], &b[..len]);
        let mut done = 0;
        while let (Some(x), Some(y)) = (a[done..].first_chunk(), b[done..].first_chunk()) {
            if let Some(at) = first_difference(x, y) {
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
            (Some(x), Some(y)) => first_difference(x, y).map_or(len, |at| len - 16 + at),
            _ => scalar::common_prefix(a, b),
        }
    }
}
