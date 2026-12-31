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
    use crate::unpack::Slots;
    use std::arch::aarch64::*;
    use std::mem::MaybeUninit;

    type Unpack = unsafe fn(u64, &[u8], &mut Slots<u64>);

    macro_rules! table {
        ($($width:literal)*) => {
            /// One function for each width.
            const WIDTHS: [Unpack; 65] = [$(unpack::<$width>),*];
        };
    }
    with_widths!(u64 table);

    /// The caller has checked that `width` is at most 64 and the length of `packed`.
    pub(super) fn dispatch(width: u8, reference: u64, packed: &[u8], out: &mut Slots<u64>) {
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
    fn store(to: &mut [MaybeUninit<u64>; 2], values: uint64x2_t) {
        // SAFETY: the array holds the 16 bytes that are written, and the store takes any
        // alignment.
        unsafe { vst1q_u64(to.as_mut_ptr().cast(), values) }
    }

    /// Both lanes of `x` shifted left by `by` bits, or right by `-by`, for `by` from -63 to 63.
    #[cfg(not(miri))]
    #[target_feature(enable = "neon")]
    #[inline]
    fn shift_lanes(x: uint64x2_t, by: i64) -> uint64x2_t {
        vshlq_u64(x, vdupq_n_s64(by))
    }

    /// Miri cannot run that shift, so under it the lanes are shifted one at a time. The loads and
    /// stores around it, which are what Miri is run for, are the same.
    #[cfg(miri)]
    #[target_feature(enable = "neon")]
    fn shift_lanes(x: uint64x2_t, by: i64) -> uint64x2_t {
        let mut lanes = [0; 2];
        // SAFETY: the array holds the 16 bytes that are written.
        unsafe { vst1q_u64(lanes.as_mut_ptr(), x) };
        let [a, b] = lanes.map(|v: u64| if by < 0 { v >> -by } else { v << by });
        vcombine_u64(vcreate_u64(a), vcreate_u64(b))
    }

    #[target_feature(enable = "neon")]
    fn unpack<const W: usize>(reference: u64, packed: &[u8], out: &mut Slots<u64>) {
        if W == 0 {
            for slot in out {
                slot.write(reference);
            }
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
        out: &mut Slots<u64>,
    ) {
        if R >= 64 {
            return;
        }
        let first = R * W / 64;
        let shift = (R * W % 64) as i64;
        let mask = vdupq_n_u64(u64::MAX >> (64 - W));
        let (low, _) = words[first].as_chunks::<16>();
        let (slots, _) = out[R * 16..][..16].as_chunks_mut::<2>();
        let finish = |x| vaddq_u64(vandq_u64(x, mask), reference);
        if shift + W as i64 > 64 {
            // The number goes on in the next word of its lane.
            let (high, _) = words[first + 1].as_chunks::<16>();
            for ((slot, low), high) in slots.iter_mut().zip(low).zip(high) {
                let low = shift_lanes(load(low), -shift);
                let high = shift_lanes(load(high), 64 - shift);
                store(slot, finish(vorrq_u64(low, high)));
            }
        } else {
            for (slot, low) in slots.iter_mut().zip(low) {
                store(slot, finish(shift_lanes(load(low), -shift)));
            }
        }
    }
}
