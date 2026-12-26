//! The NEON version: 64 bytes at a time, in four registers.

use super::Table;

/// `None` on a machine that is not aarch64, which always has NEON.
pub(super) fn table() -> Option<Table> {
    #[cfg(target_arch = "aarch64")]
    {
        Some(Table {
            name: "neon",
            is_utf8: wide::is_utf8,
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

    use super::super::mistakes::{FIRST_HIGH, FIRST_LOW, SECOND_HIGH};
    use super::super::{BLOCK, scalar};
    use std::arch::aarch64::*;

    pub(super) fn is_utf8(bytes: &[u8]) -> bool {
        if bytes.len() < BLOCK {
            return scalar::is_utf8(bytes);
        }
        // SAFETY: every aarch64 processor has NEON.
        unsafe { wide(bytes) }
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn load(bytes: &[u8; 16]) -> uint8x16_t {
        // SAFETY: the array holds the 16 bytes that are read, and the load takes any alignment.
        unsafe { vld1q_u8(bytes.as_ptr()) }
    }

    /// Not zero where `bytes`, which follow `before`, are not UTF-8. A letter that goes on behind
    /// `bytes` is no mistake yet.
    #[target_feature(enable = "neon")]
    #[inline]
    fn mistakes(before: uint8x16_t, bytes: uint8x16_t) -> uint8x16_t {
        let first = vextq_u8(before, bytes, 15);
        let pair = vandq_u8(
            vandq_u8(
                vqtbl1q_u8(load(&FIRST_HIGH), vshrq_n_u8(first, 4)),
                vqtbl1q_u8(load(&FIRST_LOW), vandq_u8(first, vdupq_n_u8(0x0F))),
            ),
            vqtbl1q_u8(load(&SECOND_HIGH), vshrq_n_u8(bytes, 4)),
        );
        // The highest bit is set where the letter of two bytes before has three, or that of three
        // bytes before has four. There, and only there, two bytes that go on are right.
        let third = vqsubq_u8(vextq_u8(before, bytes, 14), vdupq_n_u8(0xE0 - 0x80));
        let fourth = vqsubq_u8(vextq_u8(before, bytes, 13), vdupq_n_u8(0xF0 - 0x80));
        let goes_on = vandq_u8(vorrq_u8(third, fourth), vdupq_n_u8(0x80));
        veorq_u8(goes_on, pair)
    }

    /// Not zero when the last letter of `bytes` goes on behind them.
    #[target_feature(enable = "neon")]
    #[inline]
    fn unfinished(bytes: uint8x16_t) -> uint8x16_t {
        const MOST: [u8; 16] = {
            let mut most = [0xFF; 16];
            (most[13], most[14], most[15]) = (0xF0 - 1, 0xE0 - 1, 0xC0 - 1);
            most
        };
        vqsubq_u8(bytes, load(&MOST))
    }

    #[target_feature(enable = "neon")]
    fn wide(bytes: &[u8]) -> bool {
        let (mut before, mut found) = (vdupq_n_u8(0), vdupq_n_u8(0));
        let (blocks, rest) = bytes.as_chunks::<BLOCK>();
        // The zeros behind the rest end a letter that is cut off.
        let mut last = [0; BLOCK];
        last[..rest.len()].copy_from_slice(rest);
        for block in blocks.iter().chain([&last]) {
            let [a, b, c, d] = block.as_chunks::<16>().0 else {
                return false;
            };
            let [a, b, c, d] = [load(a), load(b), load(c), load(d)];
            let all = vorrq_u8(vorrq_u8(a, b), vorrq_u8(c, d));
            if vmaxvq_u8(all) < 0x80 {
                found = vorrq_u8(found, unfinished(before));
            } else {
                found = vorrq_u8(found, mistakes(before, a));
                found = vorrq_u8(found, mistakes(a, b));
                found = vorrq_u8(found, mistakes(b, c));
                found = vorrq_u8(found, mistakes(c, d));
            }
            before = d;
        }
        vmaxvq_u8(found) == 0
    }
}
