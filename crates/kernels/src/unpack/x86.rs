//! The AVX2 version: the code of `scalar.rs`, compiled for AVX2, so that its loops over the
//! lanes work on 256 bits.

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
