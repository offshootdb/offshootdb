//! The AVX2 version: 64 comparisons at a time, gathered with the instructions that take one bit
//! of every number (`movemask`).

use super::Table;

/// `None` on a machine without AVX2.
pub(super) fn table() -> Option<Table> {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        return Some(Table {
            name: "avx2",
            i16: avx2::i16,
            i32: avx2::i32,
            i64: avx2::i64,
            f32: avx2::f32,
            f64: avx2::f64,
        });
    }
    None
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    #![allow(unsafe_code)]

    use super::super::scalar::{BLOCK, FloatTest, IntegerTest, fill, float_test, integer_test};
    use crate::filter::{CmpOp, WORDS};
    use std::arch::x86_64::*;

    macro_rules! load {
        ($name:ident, $type:ty, $n:literal, $register:ty, $load:ident) => {
            #[target_feature(enable = "avx2")]
            #[inline]
            fn $name(from: &[$type; $n]) -> $register {
                // SAFETY: the array holds the 32 bytes that are read, and the load takes any
                // alignment.
                unsafe { $load(from.as_ptr().cast()) }
            }
        };
    }

    load!(load_i16, i16, 16, __m256i, _mm256_loadu_si256);
    load!(load_i32, i32, 8, __m256i, _mm256_loadu_si256);
    load!(load_i64, i64, 4, __m256i, _mm256_loadu_si256);
    load!(load_f32, f32, 8, __m256, _mm256_loadu_ps);
    load!(load_f64, f64, 4, __m256d, _mm256_loadu_pd);

    /// The bits of 64 values of 16 bits.
    #[target_feature(enable = "avx2")]
    #[inline]
    fn word16(block: &[i16; BLOCK], test: impl Fn(__m256i) -> __m256i) -> u64 {
        let (registers, _) = block.as_chunks::<16>();
        // Two registers of masks packed to bytes. The packing keeps the two halves apart, as
        // a0 b0 a1 b1, so the middle two are swapped back.
        let half = |i: usize| {
            let a = test(load_i16(&registers[i]));
            let b = test(load_i16(&registers[i + 1]));
            let packed = _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_packs_epi16(a, b));
            u64::from(_mm256_movemask_epi8(packed) as u32)
        };
        half(0) | half(2) << 32
    }

    /// The bits of 64 values whose masks `test` gives `n` at a time.
    #[inline(always)]
    fn word(n: usize, test: impl Fn(usize) -> i32) -> u64 {
        (0..BLOCK / n).fold(0, |word, i| word | u64::from(test(i) as u32) << (n * i))
    }

    #[target_feature(enable = "avx2")]
    #[inline]
    fn word32(block: &[i32; BLOCK], test: impl Fn(__m256i) -> __m256i) -> u64 {
        let (registers, _) = block.as_chunks::<8>();
        word(8, |i| {
            _mm256_movemask_ps(_mm256_castsi256_ps(test(load_i32(&registers[i]))))
        })
    }

    #[target_feature(enable = "avx2")]
    #[inline]
    fn word64(block: &[i64; BLOCK], test: impl Fn(__m256i) -> __m256i) -> u64 {
        let (registers, _) = block.as_chunks::<4>();
        word(4, |i| {
            _mm256_movemask_pd(_mm256_castsi256_pd(test(load_i64(&registers[i]))))
        })
    }

    macro_rules! integer {
        ($type:ident, $set:ident, $eq:ident, $gt:ident, $word:ident) => {
            pub(super) fn $type(op: CmpOp, values: &[$type], with: $type, out: &mut [u64; WORDS]) {
                #[target_feature(enable = "avx2")]
                fn wide(op: CmpOp, values: &[$type], with: $type, out: &mut [u64; WORDS]) {
                    let with = $set(with);
                    fill(values, integer_test(op), out, |test, block| match test {
                        IntegerTest::Eq => $word(block, |v| $eq(v, with)),
                        // AVX2 has no "less than": the constant is greater than the value.
                        IntegerTest::Lt => $word(block, |v| $gt(with, v)),
                        IntegerTest::Gt => $word(block, |v| $gt(v, with)),
                    });
                }

                // SAFETY: `table` hands this function out only where it saw AVX2.
                unsafe { wide(op, values, with, out) }
            }
        };
    }

    integer!(
        i16,
        _mm256_set1_epi16,
        _mm256_cmpeq_epi16,
        _mm256_cmpgt_epi16,
        word16
    );
    integer!(
        i32,
        _mm256_set1_epi32,
        _mm256_cmpeq_epi32,
        _mm256_cmpgt_epi32,
        word32
    );
    integer!(
        i64,
        _mm256_set1_epi64x,
        _mm256_cmpeq_epi64,
        _mm256_cmpgt_epi64,
        word64
    );

    /// The quiet predicates: `_OQ` is false when either side is NaN, and `_UNORD_Q` of a value
    /// with itself is true only for a NaN.
    macro_rules! float {
        ($type:ident, $n:literal, $load:ident, $set:ident, $cmp:ident, $or:ident,
         $movemask:ident) => {
            pub(super) fn $type(op: CmpOp, values: &[$type], with: $type, out: &mut [u64; WORDS]) {
                #[target_feature(enable = "avx2")]
                fn wide(op: CmpOp, values: &[$type], with: $type, out: &mut [u64; WORDS]) {
                    let test = float_test(op, with.is_nan());
                    let with = $set(with);
                    fill(values, test, out, |test, block| {
                        let (registers, _) = block.as_chunks::<$n>();
                        let v = |i: usize| $load(&registers[i]);
                        let nan = |v| $cmp::<_CMP_UNORD_Q>(v, v);
                        match test {
                            FloatTest::Eq => {
                                word($n, |i| $movemask($cmp::<_CMP_EQ_OQ>(v(i), with)))
                            }
                            FloatTest::Lt => {
                                word($n, |i| $movemask($cmp::<_CMP_LT_OQ>(v(i), with)))
                            }
                            FloatTest::Le => {
                                word($n, |i| $movemask($cmp::<_CMP_LE_OQ>(v(i), with)))
                            }
                            FloatTest::GtOrNan => word($n, |i| {
                                $movemask($or($cmp::<_CMP_GT_OQ>(v(i), with), nan(v(i))))
                            }),
                            FloatTest::GeOrNan => word($n, |i| {
                                $movemask($or($cmp::<_CMP_GE_OQ>(v(i), with), nan(v(i))))
                            }),
                            FloatTest::Nan => word($n, |i| $movemask(nan(v(i)))),
                            FloatTest::All => u64::MAX,
                        }
                    });
                }

                // SAFETY: `table` hands this function out only where it saw AVX2.
                unsafe { wide(op, values, with, out) }
            }
        };
    }

    float!(
        f32,
        8,
        load_f32,
        _mm256_set1_ps,
        _mm256_cmp_ps,
        _mm256_or_ps,
        _mm256_movemask_ps
    );
    float!(
        f64,
        4,
        load_f64,
        _mm256_set1_pd,
        _mm256_cmp_pd,
        _mm256_or_pd,
        _mm256_movemask_pd
    );
}
