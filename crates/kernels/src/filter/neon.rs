//! The NEON version: the comparisons of 64 values are narrowed to a byte each, and the bytes
//! then add bit weights, as NEON has no instruction that gathers one bit of each.

use super::Table;

/// `None` on a machine that is not aarch64, which always has NEON.
pub(super) fn table() -> Option<Table> {
    #[cfg(target_arch = "aarch64")]
    {
        Some(Table {
            name: "neon",
            i16: wide::i16,
            i32: wide::i32,
            i64: wide::i64,
            f32: wide::f32,
            f64: wide::f64,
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

    use super::super::scalar::{BLOCK, FloatTest, IntegerTest, fill, float_test, integer_test};
    use crate::filter::{CmpOp, WORDS};
    use std::arch::aarch64::*;
    use std::array::from_fn;

    macro_rules! load {
        ($name:ident, $type:ty, $n:literal, $register:ty, $load:ident) => {
            #[target_feature(enable = "neon")]
            #[inline]
            fn $name(from: &[$type; $n]) -> $register {
                // SAFETY: the array holds the 16 bytes that are read, and the load takes any
                // alignment.
                unsafe { $load(from.as_ptr()) }
            }
        };
    }

    load!(load_u8, u8, 16, uint8x16_t, vld1q_u8);
    load!(load_i16, i16, 8, int16x8_t, vld1q_s16);
    load!(load_i32, i32, 4, int32x4_t, vld1q_s32);
    load!(load_i64, i64, 2, int64x2_t, vld1q_s64);
    load!(load_f32, f32, 4, float32x4_t, vld1q_f32);
    load!(load_f64, f64, 2, float64x2_t, vld1q_f64);

    /// Bit i of the result is the low bit of byte i of the four masks, which are all ones or all
    /// zeros. Each byte keeps the bit of its place among eight, and three rounds of adding
    /// neighbours leave eight of them in one byte.
    #[target_feature(enable = "neon")]
    #[inline]
    fn gather(masks: [uint8x16_t; 4]) -> u64 {
        const WEIGHTS: [u8; 16] = [1, 2, 4, 8, 16, 32, 64, 128, 1, 2, 4, 8, 16, 32, 64, 128];
        let weights = load_u8(&WEIGHTS);
        let [a, b, c, d] = masks.map(|mask| vandq_u8(mask, weights));
        let pairs = vpaddq_u8(vpaddq_u8(a, b), vpaddq_u8(c, d));
        vgetq_lane_u64(vreinterpretq_u64_u8(vpaddq_u8(pairs, pairs)), 0)
    }

    /// The bits of 64 values of 16 bits.
    #[target_feature(enable = "neon")]
    #[inline]
    fn word16(block: &[i16; BLOCK], test: impl Fn(int16x8_t) -> uint16x8_t) -> u64 {
        let (registers, _) = block.as_chunks::<8>();
        let narrow = |i: usize| vmovn_u16(test(load_i16(&registers[i])));
        gather(from_fn(|i| vcombine_u8(narrow(2 * i), narrow(2 * i + 1))))
    }

    /// The bits of 64 values of 32 bits, whose masks `test` gives four at a time.
    #[target_feature(enable = "neon")]
    #[inline]
    fn word32(test: impl Fn(usize) -> uint32x4_t) -> u64 {
        // The low half of each mask: eight values, then sixteen.
        let halves = |i: usize| {
            vreinterpretq_u8_u16(vuzp1q_u16(
                vreinterpretq_u16_u32(test(i)),
                vreinterpretq_u16_u32(test(i + 1)),
            ))
        };
        gather(from_fn(|i| vuzp1q_u8(halves(4 * i), halves(4 * i + 2))))
    }

    /// The bits of 64 values of 64 bits, whose masks `test` gives two at a time.
    #[target_feature(enable = "neon")]
    #[inline]
    fn word64(test: impl Fn(usize) -> uint64x2_t) -> u64 {
        word32(|i| {
            vuzp1q_u32(
                vreinterpretq_u32_u64(test(2 * i)),
                vreinterpretq_u32_u64(test(2 * i + 1)),
            )
        })
    }

    macro_rules! integer {
        ($type:ident, $dup:ident, $eq:ident, $lt:ident, $gt:ident, $word:expr) => {
            pub(super) fn $type(op: CmpOp, values: &[$type], with: $type, out: &mut [u64; WORDS]) {
                #[target_feature(enable = "neon")]
                fn wide(op: CmpOp, values: &[$type], with: $type, out: &mut [u64; WORDS]) {
                    let with = $dup(with);
                    fill(values, integer_test(op), out, |test, block| match test {
                        IntegerTest::Eq => $word(block, |v| $eq(v, with)),
                        IntegerTest::Lt => $word(block, |v| $lt(v, with)),
                        IntegerTest::Gt => $word(block, |v| $gt(v, with)),
                    });
                }

                // SAFETY: every aarch64 processor has NEON.
                unsafe { wide(op, values, with, out) }
            }
        };
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn values32(block: &[i32; BLOCK], test: impl Fn(int32x4_t) -> uint32x4_t) -> u64 {
        let (registers, _) = block.as_chunks::<4>();
        word32(|i| test(load_i32(&registers[i])))
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn values64(block: &[i64; BLOCK], test: impl Fn(int64x2_t) -> uint64x2_t) -> u64 {
        let (registers, _) = block.as_chunks::<2>();
        word64(|i| test(load_i64(&registers[i])))
    }

    integer!(i16, vdupq_n_s16, vceqq_s16, vcltq_s16, vcgtq_s16, word16);
    integer!(i32, vdupq_n_s32, vceqq_s32, vcltq_s32, vcgtq_s32, values32);
    integer!(i64, vdupq_n_s64, vceqq_s64, vcltq_s64, vcgtq_s64, values64);

    /// `$nan` marks the values of a register that are not themselves.
    macro_rules! float {
        ($type:ident, $n:literal, $load:ident, $dup:ident, $eq:ident, $lt:ident, $le:ident,
         $gt:ident, $ge:ident, $or:ident, $nan:ident, $word:ident) => {
            pub(super) fn $type(op: CmpOp, values: &[$type], with: $type, out: &mut [u64; WORDS]) {
                #[target_feature(enable = "neon")]
                fn wide(op: CmpOp, values: &[$type], with: $type, out: &mut [u64; WORDS]) {
                    let test = float_test(op, with.is_nan());
                    let with = $dup(with);
                    fill(values, test, out, |test, block| {
                        let (registers, _) = block.as_chunks::<$n>();
                        let v = |i: usize| $load(&registers[i]);
                        match test {
                            FloatTest::Eq => $word(|i| $eq(v(i), with)),
                            FloatTest::Lt => $word(|i| $lt(v(i), with)),
                            FloatTest::Le => $word(|i| $le(v(i), with)),
                            FloatTest::GtOrNan => $word(|i| $or($gt(v(i), with), $nan(v(i)))),
                            FloatTest::GeOrNan => $word(|i| $or($ge(v(i), with), $nan(v(i)))),
                            FloatTest::Nan => $word(|i| $nan(v(i))),
                            FloatTest::All => u64::MAX,
                        }
                    });
                }

                // SAFETY: every aarch64 processor has NEON.
                unsafe { wide(op, values, with, out) }
            }
        };
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn nan32(v: float32x4_t) -> uint32x4_t {
        vmvnq_u32(vceqq_f32(v, v))
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn nan64(v: float64x2_t) -> uint64x2_t {
        vceqzq_u64(vceqq_f64(v, v))
    }

    float!(
        f32,
        4,
        load_f32,
        vdupq_n_f32,
        vceqq_f32,
        vcltq_f32,
        vcleq_f32,
        vcgtq_f32,
        vcgeq_f32,
        vorrq_u32,
        nan32,
        word32
    );
    float!(
        f64,
        2,
        load_f64,
        vdupq_n_f64,
        vceqq_f64,
        vcltq_f64,
        vcleq_f64,
        vcgtq_f64,
        vcgeq_f64,
        vorrq_u64,
        nan64,
        word64
    );
}
