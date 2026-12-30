//! The versions for x86_64: one load for each code, and permutations with AVX-512 where the entries
//! fit into four registers.

use super::Table;

/// One load and one store for each code, on any x86_64 processor.
pub(super) fn loads() -> Option<Table> {
    #[cfg(target_arch = "x86_64")]
    return Some(Table {
        name: "loads",
        four: loads::four,
        eight: loads::eight,
    });
    #[cfg(not(target_arch = "x86_64"))]
    None
}

/// `None` on a machine without AVX-512.
pub(super) fn permutations() -> Option<Table> {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx512f") {
        return Some(Table {
            name: "avx512",
            four: avx512::four,
            eight: avx512::eight,
        });
    }
    None
}

#[cfg(target_arch = "x86_64")]
mod loads {
    #![allow(unsafe_code)]

    use std::mem::MaybeUninit;

    macro_rules! loads {
        ($name:ident, $width:literal, $word:ty) => {
            pub(crate) fn $name(
                entries: &[[u8; $width]],
                codes: &[u16],
                places: &mut [MaybeUninit<[u8; $width]>],
            ) {
                let words: *const $word = entries.as_ptr().cast();
                if !words.is_aligned() {
                    // A volatile load has to be aligned. The entries of a block are, so this is for
                    // a caller that has them elsewhere.
                    let words: Vec<$word> =
                        entries.iter().map(|&e| <$word>::from_le_bytes(e)).collect();
                    return look_up(&words, codes, places);
                }
                // SAFETY: the pointer is aligned, as just seen, and the same bytes are as many words
                // as there were entries. Every pattern of bits is a word.
                let words = unsafe { std::slice::from_raw_parts(words, entries.len()) };
                look_up(words, codes, places);

                fn look_up(
                    words: &[$word],
                    codes: &[u16],
                    places: &mut [MaybeUninit<[u8; $width]>],
                ) {
                    for (place, &code) in places.iter_mut().zip(codes) {
                        let word = words.get(usize::from(code)).map_or(0, |word| {
                            // SAFETY: the pointer comes from a reference. The load is volatile
                            // because the compiler joins no volatile loads to a gather.
                            unsafe { std::ptr::from_ref(word).read_volatile() }
                        });
                        place.write(word.to_le_bytes());
                    }
                }
            }
        };
    }

    loads!(four, 4, u32);
    loads!(eight, 8, u64);
}

#[cfg(target_arch = "x86_64")]
mod avx512 {
    #![allow(unsafe_code)]

    use super::loads;
    use std::arch::x86_64::*;
    use std::mem::MaybeUninit;

    /// The registers that hold the entries. With more of them, one load for each code is as fast.
    const REGISTERS: usize = 4;

    macro_rules! permutations {
        (
            $name:ident, $inner:ident, $width:literal, $lanes:literal, $mask:ty,
            $widen:ident, $codes:ident, $load:ident,
            $one:ident, $two:ident, $blend:ident, $test:ident, $set:ident
        ) => {
            pub(super) fn $name(
                entries: &[[u8; $width]],
                codes: &[u16],
                places: &mut [MaybeUninit<[u8; $width]>],
            ) {
                if entries.len() > REGISTERS * $lanes || entries.is_empty() {
                    return loads::$name(entries, codes, places);
                }
                // SAFETY: `permutations` gives this version only to a machine that has AVX-512F.
                unsafe { $inner(entries, codes, places) }
            }

            /// # Safety
            /// The machine has AVX-512F.
            #[target_feature(enable = "avx512f")]
            fn $inner(
                entries: &[[u8; $width]],
                codes: &[u16],
                places: &mut [MaybeUninit<[u8; $width]>],
            ) {
                let mut table = [_mm512_setzero_si512(); REGISTERS];
                for (register, part) in table.iter_mut().zip(entries.chunks($lanes)) {
                    let present = <$mask>::MAX >> ($lanes - part.len());
                    // SAFETY: the mask has one bit for each entry of the part, and nothing is read
                    // for the others.
                    *register = unsafe { $load(present, part.as_ptr().cast()) };
                }
                let (codes, last_codes) = codes.as_chunks::<$lanes>();
                let (places, last_places) = places.as_chunks_mut::<$lanes>();
                let registers = entries.len().div_ceil($lanes);
                let look_up = |codes: __m512i| match registers {
                    1 => $one(codes, table[0]),
                    2 => $two(table[0], codes, table[1]),
                    _ => {
                        let low = $two(table[0], codes, table[1]);
                        let high = $two(table[2], codes, table[3]);
                        $blend($test(codes, $set(2 * $lanes)), low, high)
                    }
                };
                for (codes, places) in codes.iter().zip(places) {
                    // SAFETY: both point to an array of as many elements as are loaded and stored,
                    // and neither instruction asks for an alignment.
                    unsafe {
                        let codes = $widen($codes(codes.as_ptr().cast()));
                        _mm512_storeu_si512(places.as_mut_ptr().cast(), look_up(codes));
                    }
                }
                loads::$name(entries, last_codes, last_places);
            }
        };
    }

    permutations!(
        eight,
        eight_wide,
        8,
        8,
        u8,
        _mm512_cvtepu16_epi64,
        _mm_loadu_si128,
        _mm512_maskz_loadu_epi64,
        _mm512_permutexvar_epi64,
        _mm512_permutex2var_epi64,
        _mm512_mask_blend_epi64,
        _mm512_test_epi64_mask,
        _mm512_set1_epi64
    );
    permutations!(
        four,
        four_wide,
        4,
        16,
        u16,
        _mm512_cvtepu16_epi32,
        _mm256_loadu_si256,
        _mm512_maskz_loadu_epi32,
        _mm512_permutexvar_epi32,
        _mm512_permutex2var_epi32,
        _mm512_mask_blend_epi32,
        _mm512_test_epi32_mask,
        _mm512_set1_epi32
    );
}
