//! The NEON version. NEON is part of every aarch64, so the code of `scalar.rs` is compiled to it
//! already, and for 16-bit and 32-bit lanes well. For 64-bit lanes the compiler does many rows
//! one number at a time, so those are written out here, and the table takes the other two from
//! `scalar.rs`.

use super::Table;

/// `None` on a machine that is not aarch64.
pub(super) fn table() -> Option<Table> {
    #[cfg(target_arch = "aarch64")]
    {
        let scalar = super::scalar::table();
        Some(Table {
            name: "neon",
            u64: wide::dispatch,
            ..scalar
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

    use super::super::scalar::{each_row, with_widths};
    use crate::unpack::VALUES;
    use std::arch::aarch64::*;

    type Unpack = unsafe fn(u64, &[u8], &mut [u64; VALUES]);

    macro_rules! table {
        ($($width:literal)*) => {
            /// One function for each width.
            const WIDTHS: [Unpack; 65] = [$(unpack::<$width>),*];
        };
    }
    with_widths!(u64 table);

    /// The caller has checked that `width` is at most 64 and the length of `packed`.
    pub(super) fn dispatch(width: u8, reference: u64, packed: &[u8], out: &mut [u64; VALUES]) {
        let unpack = WIDTHS[usize::from(width)];
        // SAFETY: every aarch64 processor has NEON. `mod.rs` has checked that `packed` holds
        // 128*width bytes, and every access in the functions of the table is bounds-checked.
        unsafe { unpack(reference, packed, out) }
    }

    #[target_feature(enable = "neon")]
    fn load(from: &[u8; 16]) -> uint64x2_t {
        // SAFETY: the array holds the 16 bytes that are read, and the load takes any alignment.
        vreinterpretq_u64_u8(unsafe { vld1q_u8(from.as_ptr()) })
    }

    #[target_feature(enable = "neon")]
    fn store(to: &mut [u64; 2], values: uint64x2_t) {
        // SAFETY: the array holds the 16 bytes that are written, and the store takes any
        // alignment.
        unsafe { vst1q_u64(to.as_mut_ptr(), values) }
    }

    #[target_feature(enable = "neon")]
    fn unpack<const W: usize>(reference: u64, packed: &[u8], out: &mut [u64; VALUES]) {
        if W == 0 {
            out.fill(reference);
            return;
        }
        let (words, _) = packed.as_chunks::<128>();
        let words: &[[u8; 128]; W] = words
            .first_chunk()
            .expect("Table::unpack checked the length");
        let reference = vdupq_n_u64(reference);
        each_row!(W, reference, words, out);
    }

    /// Row `R` of the 16 lanes, for a width from 1 to 64, two lanes to a register.
    #[target_feature(enable = "neon")]
    fn row<const W: usize, const R: usize>(
        reference: uint64x2_t,
        words: &[[u8; 128]; W],
        out: &mut [u64; VALUES],
    ) {
        if R >= 64 {
            return;
        }
        let first = R * W / 64;
        let shift = (R * W % 64) as i64;
        let mask = vdupq_n_u64(u64::MAX >> (64 - W));
        // A shift by a negative count goes right.
        let right = vdupq_n_s64(-shift);
        let (low, _) = words[first].as_chunks::<16>();
        let (slots, _) = out[R * 16..][..16].as_chunks_mut::<2>();
        let finish = |x| vaddq_u64(vandq_u64(x, mask), reference);
        if shift as usize + W > 64 {
            // The number goes on in the next word of its lane.
            let left = vdupq_n_s64(64 - shift);
            let (high, _) = words[first + 1].as_chunks::<16>();
            for ((slot, low), high) in slots.iter_mut().zip(low).zip(high) {
                let x = vorrq_u64(vshlq_u64(load(low), right), vshlq_u64(load(high), left));
                store(slot, finish(x));
            }
        } else {
            for (slot, low) in slots.iter_mut().zip(low) {
                store(slot, finish(vshlq_u64(load(low), right)));
            }
        }
    }
}
