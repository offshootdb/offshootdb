//! The AVX2 version: the code of `scalar.rs`, compiled for AVX2, so that its loops over the
//! lanes work on 256 bits.
//!
//! The AVX-512 version: the same rows, 512 bits at a time. It is written out, as the compiler stays at
//! 256 bits for many processors. A number that goes on in the next word of its lane takes one
//! instruction of VBMI2, which joins two words and shifts them.

use super::Table;

/// `None` on a machine without AVX2.
pub(super) fn table() -> Option<Table> {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        return Some(Table {
            name: "avx2",
            u16: avx2::lanes_u16::dispatch,
            u32: avx2::lanes_u32::dispatch,
            u64: avx2::lanes_u64::dispatch,
        });
    }
    None
}

/// `None` on a machine without AVX-512, its instructions for bytes, and VBMI2.
pub(super) fn table_512() -> Option<Table> {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx512f")
        && is_x86_feature_detected!("avx512bw")
        && is_x86_feature_detected!("avx512vbmi2")
    {
        return Some(Table {
            name: "avx512",
            u16: avx512::lanes_u16::dispatch,
            u32: avx512::lanes_u32::dispatch,
            u64: avx512::lanes_u64::dispatch,
        });
    }
    None
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    #![allow(unsafe_code)]

    use super::super::scalar::with_widths;

    macro_rules! lane {
        ($module:ident, $type:ty, $($width:literal)*) => {
            pub(super) mod $module {
                use crate::unpack::VALUES;
                use crate::unpack::scalar::$module::body;

                type Unpack = unsafe fn($type, &[u8], &mut [$type; VALUES]);
                /// One function for each width.
                const WIDTHS: [Unpack; <$type>::BITS as usize + 1] = [$(unpack::<$width>),*];

                #[target_feature(enable = "avx2")]
                fn unpack<const W: usize>(
                    reference: $type,
                    packed: &[u8],
                    out: &mut [$type; VALUES],
                ) {
                    body::<W>(reference, packed, out);
                }

                /// The table of this file holds it, so only a machine with AVX2 gets here.
                pub(in crate::unpack) fn dispatch(
                    width: u8,
                    reference: $type,
                    packed: &[u8],
                    out: &mut [$type; VALUES],
                ) {
                    let unpack = WIDTHS[usize::from(width)];
                    // SAFETY: `table` hands this function out only where it saw AVX2.
                    // `mod.rs` has checked that `packed` holds 128*width bytes, and the loads
                    // in `body` are bounds-checked and need no alignment.
                    unsafe { unpack(reference, packed, out) }
                }
            }
        };
    }

    with_widths!(u16 lane lanes_u16, u16,);
    with_widths!(u32 lane lanes_u32, u32,);
    with_widths!(u64 lane lanes_u64, u64,);
}

#[cfg(target_arch = "x86_64")]
mod avx512 {
    #![allow(unsafe_code)]

    use super::super::scalar::with_widths;

    macro_rules! lane {
        (
            $module:ident, $type:ty, $set:ident, $and:ident, $add:ident, $shift:ident, $join:ident,
            $($width:literal)*
        ) => {
            pub(super) mod $module {
                use crate::unpack::VALUES;
                use crate::unpack::scalar::$module::body;
                use crate::unpack::scalar::each_row;
                use std::arch::x86_64::*;

                /// `T`, the bits of a lane.
                const BITS: usize = <$type>::BITS as usize;

                type Unpack = unsafe fn($type, &[u8], &mut [$type; VALUES]);
                /// One function for each width.
                const WIDTHS: [Unpack; BITS + 1] = [$(unpack::<$width>),*];

                #[target_feature(enable = "avx512f,avx512bw,avx512vbmi2")]
                fn unpack<const W: usize>(
                    reference: $type,
                    packed: &[u8],
                    out: &mut [$type; VALUES],
                ) {
                    if W == 0 || W == BITS {
                        return body::<W>(reference, packed, out);
                    }
                    let (words, _) = packed.as_chunks::<128>();
                    let words: &[[u8; 128]; W] = words
                        .first_chunk()
                        .expect("Table::unpack checked the length");
                    let reference = $set(reference.cast_signed());
                    each_row!(W, reference, words, out);
                }

                /// Row `R` of every lane, for a width from 1 to `T - 1`.
                #[target_feature(enable = "avx512f,avx512bw,avx512vbmi2")]
                #[inline]
                fn row<const W: usize, const R: usize>(
                    reference: __m512i,
                    words: &[[u8; 128]; W],
                    out: &mut [$type; VALUES],
                ) {
                    if R >= BITS {
                        return;
                    }
                    let first = R * W / BITS;
                    let shift = R * W % BITS;
                    let by = $set(shift as _);
                    let mask = $set((<$type>::MAX >> (BITS - W)).cast_signed());
                    let (rows, _) = out.as_chunks_mut::<{ VALUES / BITS }>();
                    let (slots, _) = rows[R].as_chunks_mut::<{ VALUES / BITS / 2 }>();
                    for (half, slots) in slots.iter_mut().enumerate() {
                        let low = load(&words[first], half);
                        let number = if shift + W > BITS {
                            // The number goes on in the next word of its lane.
                            $join(low, load(&words[first + 1], half), by)
                        } else {
                            $shift(low, by)
                        };
                        let number = $add($and(number, mask), reference);
                        // SAFETY: half the lanes are 64 bytes, and the store takes any alignment.
                        unsafe { _mm512_storeu_si512(slots.as_mut_ptr().cast(), number) }
                    }
                }

                /// One word of the first or the second half of the lanes.
                #[target_feature(enable = "avx512f")]
                #[inline]
                fn load(words: &[u8; 128], half: usize) -> __m512i {
                    let half: &[u8; 64] = &words.as_chunks().0[half];
                    // SAFETY: the array holds the 64 bytes that are read, and the load takes any
                    // alignment.
                    unsafe { _mm512_loadu_si512(half.as_ptr().cast()) }
                }

                /// The table of this file holds it, so only a machine with these instructions gets
                /// here.
                pub(in crate::unpack) fn dispatch(
                    width: u8,
                    reference: $type,
                    packed: &[u8],
                    out: &mut [$type; VALUES],
                ) {
                    let unpack = WIDTHS[usize::from(width)];
                    // SAFETY: `table_512` hands this function out only where it saw all three.
                    // `mod.rs` has checked that `packed` holds 128*width bytes.
                    unsafe { unpack(reference, packed, out) }
                }
            }
        };
    }

    with_widths!(u16 lane lanes_u16, u16, _mm512_set1_epi16, _mm512_and_si512, _mm512_add_epi16,
        _mm512_srlv_epi16, _mm512_shrdv_epi16,);
    with_widths!(u32 lane lanes_u32, u32, _mm512_set1_epi32, _mm512_and_si512, _mm512_add_epi32,
        _mm512_srlv_epi32, _mm512_shrdv_epi32,);
    with_widths!(u64 lane lanes_u64, u64, _mm512_set1_epi64, _mm512_and_si512, _mm512_add_epi64,
        _mm512_srlv_epi64, _mm512_shrdv_epi64,);
}
