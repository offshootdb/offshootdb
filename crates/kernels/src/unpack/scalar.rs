//! The plain code, row by row, after the FastLanes layout.
//!
//! Row r of a lane starts at bit r*w of it, so the word and the shift are the same for all lanes
//! of a row. The width is fixed when this is compiled and the rows are written out, so both are
//! constants, and the loop over the lanes is one the compiler turns into wide instructions by
//! itself. `x86.rs` compiles the same code for AVX2.

use super::{Lane, Table, VALUES};

/// Calls `$then!` with the tokens after it, followed by every width of the lane type, `0` to `T`.
macro_rules! with_widths {
    (u16 $then:ident $($head:tt)*) => {
        $then!($($head)* 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16);
    };
    (u32 $then:ident $($head:tt)*) => {
        $then!($($head)* 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27
            28 29 30 31 32);
    };
    (u64 $then:ident $($head:tt)*) => {
        $then!($($head)* 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27
            28 29 30 31 32 33 34 35 36 37 38 39 40 41 42 43 44 45 46 47 48 49 50 51 52 53 54 55 56
            57 58 59 60 61 62 63 64);
    };
}
pub(super) use with_widths;

/// Runs `row::<W, R>` for each row R from 0 to 63. A lane of T bits has T rows, and a row from T
/// on does nothing.
macro_rules! each_row {
    (@ $width:ident $reference:ident $words:ident $out:ident; $($r:literal)*) => {
        $(row::<$width, $r>($reference, $words, $out);)*
    };
    ($width:ident, $reference:ident, $words:ident, $out:ident) => {
        each_row!(@ $width $reference $words $out;
            0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31
            32 33 34 35 36 37 38 39 40 41 42 43 44 45 46 47 48 49 50 51 52 53 54 55 56 57 58 59
            60 61 62 63)
    };
}
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
pub(super) use each_row;

macro_rules! lane {
    ($module:ident, $type:ty, $($width:literal)*) => {
        pub(super) mod $module {
            use super::VALUES;
            use crate::unpack::Slots;

            /// `T`, the bits of a lane.
            const BITS: usize = <$type>::BITS as usize;
            /// `S`, the lanes of a batch.
            const LANES: usize = VALUES / BITS;

            type Unpack = fn($type, &[u8], &mut Slots<$type>);
            /// One function for each width.
            const WIDTHS: [Unpack; BITS + 1] = [$(unpack::<$width>),*];

            /// The caller has checked that `width` is at most `T` and the length of `packed`.
            pub(super) fn dispatch(
                width: u8,
                reference: $type,
                packed: &[u8],
                out: &mut Slots<$type>,
            ) {
                WIDTHS[usize::from(width)](reference, packed, out);
            }

            fn unpack<const W: usize>(reference: $type, packed: &[u8], out: &mut Slots<$type>) {
                body::<W>(reference, packed, out);
            }

            /// The numbers of `W` bits. It is inlined into each version, so that each one is
            /// compiled for the instructions it may use.
            #[inline(always)]
            pub(in crate::unpack) fn body<const W: usize>(
                reference: $type,
                packed: &[u8],
                out: &mut Slots<$type>,
            ) {
                if W == 0 {
                    for slot in out {
                        slot.write(reference);
                    }
                    return;
                }
                // Word k of all the lanes is one run of 128 bytes.
                let (words, _) = packed.as_chunks::<128>();
                let words: &[[u8; 128]; W] = words
                    .first_chunk()
                    .expect("Table::unpack checked the length");
                if W == BITS {
                    // A number is a whole word, and number i is word i.
                    let (numbers, _) = words.as_flattened().as_chunks();
                    for (slot, &number) in out.iter_mut().zip(numbers) {
                        slot.write(reference.wrapping_add(<$type>::from_le_bytes(number)));
                    }
                    return;
                }
                each_row!(W, reference, words, out);
            }

            /// Row `R` of every lane, for a width from 1 to `T - 1`.
            #[inline(always)]
            fn row<const W: usize, const R: usize>(
                reference: $type,
                words: &[[u8; 128]; W],
                out: &mut Slots<$type>,
            ) {
                if R >= BITS {
                    return;
                }
                let first = R * W / BITS;
                let shift = R * W % BITS;
                let mask = <$type>::MAX >> (BITS - W);
                let slots = &mut out[R * LANES..][..LANES];
                let (low, _) = words[first].as_chunks::<{ size_of::<$type>() }>();
                if shift + W > BITS {
                    // The number goes on in the next word of its lane.
                    let (high, _) = words[first + 1].as_chunks::<{ size_of::<$type>() }>();
                    if BITS == 64 {
                        // Both processors shift a pair of 64-bit words in one instruction, and
                        // the compiler then does 64-bit lanes one at a time. In two passes it
                        // keeps them in wide registers.
                        let mut lower = [0; LANES];
                        for (lower, &low) in lower.iter_mut().zip(low) {
                            *lower = <$type>::from_le_bytes(low) >> shift;
                        }
                        for ((slot, &lower), &high) in slots.iter_mut().zip(&lower).zip(high) {
                            let x = lower | (<$type>::from_le_bytes(high) << (BITS - shift));
                            slot.write(reference.wrapping_add(x & mask));
                        }
                    } else {
                        for ((slot, &low), &high) in slots.iter_mut().zip(low).zip(high) {
                            let x = (<$type>::from_le_bytes(low) >> shift)
                                | (<$type>::from_le_bytes(high) << (BITS - shift));
                            slot.write(reference.wrapping_add(x & mask));
                        }
                    }
                } else {
                    for (slot, &low) in slots.iter_mut().zip(low) {
                        let x = <$type>::from_le_bytes(low) >> shift;
                        slot.write(reference.wrapping_add(x & mask));
                    }
                }
            }
        }
    };
}

with_widths!(u16 lane lanes_u16, u16,);
with_widths!(u32 lane lanes_u32, u32,);
with_widths!(u64 lane lanes_u64, u64,);

pub(super) fn table() -> Table {
    Table {
        name: "scalar",
        u16: lanes_u16::dispatch,
        u32: lanes_u32::dispatch,
        u64: lanes_u64::dispatch,
    }
}

/// `out` holds exactly `128 * width` bytes.
pub(super) fn pack<L: Lane>(width: u8, values: &[L; VALUES], out: &mut [u8]) {
    out.fill(0);
    if width == 0 {
        return;
    }
    let t = usize::from(L::BITS);
    let lanes = VALUES / t;
    let width = usize::from(width);
    let mask = u64::MAX >> (64 - width);
    for (i, value) in values.iter().enumerate() {
        let (lane, row) = (i % lanes, i / lanes);
        let (word, shift) = (row * width / t, row * width % t);
        let x = value.to_u64() & mask;
        or::<L>(out, word * lanes + lane, x << shift);
        if shift + width > t {
            or::<L>(out, (word + 1) * lanes + lane, x >> (t - shift));
        }
    }
}

/// Sets the bits of `bits` in word `index`; those above `T` fall away.
fn or<L: Lane>(bytes: &mut [u8], index: usize, bits: u64) {
    let size = usize::from(L::BITS / 8);
    let word = &mut bytes[index * size..][..size];
    for (byte, new) in word.iter_mut().zip(bits.to_le_bytes()) {
        *byte |= new;
    }
}
