//! The AVX-512 version: 64 codes at a time, without one load from the symbol table.
//!
//! The table is held as eight planes of 256 bytes: plane `b` has byte `b` of every symbol, and zero
//! where a symbol is shorter. A plane fits four registers, so two permutations and a blend look up
//! that byte for 64 codes at once. Three steps that join neighbours, bytes to pairs, pairs to fours
//! and fours to words, then give the 64 symbols, eight in a register. `vpcompressb` closes the gaps
//! between those eight, and one store writes them.
//!
//! The other versions store once for each code, at a place that the codes before decide. That is
//! what held them back: a processor finishes one or two such stores in a clock, and fewer where
//! they pass from one cache line to the next.
//!
//! An escape is a symbol of no bytes, and the byte behind it is taken as it is. A zero byte marks a
//! gap here, so a table with a zero byte in a symbol, and an escaped zero, go to `word.rs`. Text
//! has none.

use super::Table;

/// `None` on a machine without the byte instructions of AVX-512 (VBMI and VBMI2).
pub(super) fn table() -> Option<Table> {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx512f")
        && is_x86_feature_detected!("avx512bw")
        && is_x86_feature_detected!("avx512vl")
        && is_x86_feature_detected!("avx512vbmi")
        && is_x86_feature_detected!("avx512vbmi2")
        && is_x86_feature_detected!("popcnt")
        && is_x86_feature_detected!("bmi2")
    {
        return Some(Table {
            name: "avx512",
            expand: avx512::expand,
        });
    }
    None
}

#[cfg(target_arch = "x86_64")]
mod avx512 {
    #![allow(unsafe_code)]

    use super::super::{CHUNK, ESCAPE, Ends, Growth, MAX_SYMBOL_BYTES, Symbols, word};
    use std::arch::x86_64::*;

    /// The codes of a register, and the symbols of one.
    const BLOCK: usize = 64;
    const GROUP: usize = 8;
    /// The groups of a chunk, and one behind them that says where the chunk ends.
    const PLACES: usize = CHUNK / GROUP + 1;
    /// Fewer codes than these are not worth the planes.
    const FEWEST: usize = 128;
    /// Behind a chunk that gave more bytes than this for each group, the next one stores whole
    /// registers. Then too many groups have over 32 bytes, which nobody can guess.
    const LONG_GROUPS: usize = 18;

    pub(super) fn expand(
        symbols: &Symbols,
        codes: &[u8],
        lengths: &[u32],
        most: usize,
        bytes: &mut Vec<u8>,
        ends: &mut Vec<u32>,
    ) -> bool {
        if codes.len() >= FEWEST && symbols.no_zeros {
            let before = (bytes.len(), ends.len());
            // SAFETY: `table` hands this function out only where it saw all that `stream` needs.
            let done = unsafe { stream(symbols, codes, lengths, most, bytes, ends) };
            if done.is_some() {
                return true;
            }
            // Damaged, or something that text never holds. The other versions tell them apart.
            bytes.truncate(before.0);
            ends.truncate(before.1);
        }
        word::expand(symbols, codes, lengths, most, bytes, ends)
    }

    #[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vbmi,avx512vbmi2,popcnt,bmi2")]
    #[inline]
    fn load(bytes: &[u8; BLOCK]) -> __m512i {
        // SAFETY: the array holds the 64 bytes that are read, and the load takes any alignment.
        unsafe { _mm512_loadu_si512(bytes.as_ptr().cast()) }
    }

    /// The places of a table that `place` gives, as a register.
    #[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vbmi,avx512vbmi2,popcnt,bmi2")]
    #[inline]
    fn indexes(place: impl Fn(usize) -> usize) -> __m512i {
        load(&std::array::from_fn(|at| place(at) as u8))
    }

    /// The symbols as planes: `planes[b][q]` holds byte `b` of the symbols `64 * q` and on.
    #[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vbmi,avx512vbmi2,popcnt,bmi2")]
    fn planes(symbols: &Symbols) -> [[__m512i; 4]; MAX_SYMBOL_BYTES] {
        let mut planes = [[_mm512_setzero_si512(); 4]; MAX_SYMBOL_BYTES];
        // From eight words to the first bytes of all eight, then the second ones, and so on.
        let turn = indexes(|at| GROUP * (at % GROUP) + at / GROUP);
        let (quarters, _) = symbols.words.as_chunks::<BLOCK>();
        for (quarter, words) in quarters.iter().take(4).enumerate() {
            let mut turned = [_mm512_setzero_si512(); GROUP];
            for (turned, words) in turned.iter_mut().zip(words.as_chunks::<GROUP>().0) {
                // SAFETY: the array holds the 64 bytes that are read, and the load takes any
                // alignment.
                let words = unsafe { _mm512_loadu_si512(words.as_ptr().cast()) };
                *turned = _mm512_permutexvar_epi8(turn, words);
            }
            // Eight by eight words change places: word `b` of register `n` goes to place `n` of
            // plane `b`.
            let [a, b, c, d, e, f, g, h] = turned;
            let pairs = [
                [_mm512_unpacklo_epi64(a, b), _mm512_unpackhi_epi64(a, b)],
                [_mm512_unpacklo_epi64(c, d), _mm512_unpackhi_epi64(c, d)],
                [_mm512_unpacklo_epi64(e, f), _mm512_unpackhi_epi64(e, f)],
                [_mm512_unpacklo_epi64(g, h), _mm512_unpackhi_epi64(g, h)],
            ];
            let [ab, cd, ef, gh] = pairs;
            for (odd, (((ab, cd), ef), gh)) in ab.into_iter().zip(cd).zip(ef).zip(gh).enumerate() {
                // Lanes 0 and 2, and lanes 1 and 3, of the first four and of the last four.
                let first = (
                    _mm512_shuffle_i64x2::<0x88>(ab, cd),
                    _mm512_shuffle_i64x2::<0xDD>(ab, cd),
                );
                let last = (
                    _mm512_shuffle_i64x2::<0x88>(ef, gh),
                    _mm512_shuffle_i64x2::<0xDD>(ef, gh),
                );
                let four = [
                    _mm512_shuffle_i64x2::<0x88>(first.0, last.0),
                    _mm512_shuffle_i64x2::<0x88>(first.1, last.1),
                    _mm512_shuffle_i64x2::<0xDD>(first.0, last.0),
                    _mm512_shuffle_i64x2::<0xDD>(first.1, last.1),
                ];
                for (lane, plane) in four.into_iter().enumerate() {
                    if let Some(place) = planes
                        .get_mut(2 * lane + odd)
                        .and_then(|plane| plane.get_mut(quarter))
                    {
                        *place = plane;
                    }
                }
            }
        }
        planes
    }

    /// The groups of a chunk: where each starts to write, and which of its 64 bytes count.
    struct Groups {
        starts: [usize; PLACES],
        kept: [u64; PLACES],
    }

    impl Groups {
        /// Where code `at` of the chunk starts to write.
        #[inline(always)]
        fn start_of(&self, at: usize) -> Option<usize> {
            let (start, kept) = (self.starts.get(at / GROUP)?, self.kept.get(at / GROUP)?);
            // The bytes of the codes in front of it.
            let before = (1u64 << (8 * (at % GROUP))).wrapping_sub(1);
            Some(start.wrapping_add((kept & before).count_ones() as usize))
        }
    }

    /// The symbols of 64 codes, zeros behind each: in the first four registers their bytes 0 to 3, in
    /// the others 4 to 7. Register `n` of both has groups `2 * n` and `2 * n + 1` of eight codes, in
    /// the lower and in the upper half of every 16 bytes. An escape and a place without a code give
    /// no byte.
    ///
    /// `some` has a bit for each code that counts. `carry` is 1 when the code in front of these is an
    /// escape, and is then what it is for the next 64. `escaped` becomes true when there is an
    /// escape. `None` for a code without a symbol, and for an escaped 255 or zero.
    #[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vbmi,avx512vbmi2,popcnt,bmi2")]
    #[inline]
    fn symbols_of(
        planes: &[[__m512i; 4]; MAX_SYMBOL_BYTES],
        codes: __m512i,
        some: u64,
        dense: __m512i,
        order: __m512i,
        carry: &mut u64,
        escaped: &mut bool,
    ) -> Option<([__m512i; 4], [__m512i; 4])> {
        let past = _mm512_cmpge_epu8_mask(codes, dense) & some;
        let mut literals = 0;
        if past | *carry != 0 {
            let escapes = _mm512_cmpeq_epi8_mask(codes, _mm512_set1_epi8(ESCAPE as i8)) & some;
            literals = (escapes << 1 | *carry) & some;
            *carry = escapes >> 63;
            *escaped = true;
            let zeros = _mm512_testn_epi8_mask(codes, codes);
            if past & !escapes & !literals | literals & (escapes | zeros) != 0 {
                return None;
            }
        }
        let codes = _mm512_permutexvar_epi8(order, codes);
        let upper = _mm512_movepi8_mask(codes);
        // Written out for each plane: a `map` over them is a call that hands the registers over in
        // memory, and cost a fifth of the whole loop.
        let look_up = |&[a, b, c, d]: &[__m512i; 4]| {
            let low = _mm512_permutex2var_epi8(a, codes, b);
            let high = _mm512_permutex2var_epi8(c, codes, d);
            _mm512_mask_blend_epi8(upper, low, high)
        };
        let [a, b, c, d, e, f, g, h] = planes;
        let mut found = [
            look_up(a),
            look_up(b),
            look_up(c),
            look_up(d),
            look_up(e),
            look_up(f),
            look_up(g),
            look_up(h),
        ];
        if literals != 0 {
            let literals = _mm512_permutexvar_epi8(order, _mm512_movm_epi8(literals));
            let literals = _mm512_movepi8_mask(literals);
            let [first, rest @ ..] = &mut found;
            *first = _mm512_mask_mov_epi8(*first, literals, codes);
            for plane in rest {
                *plane = _mm512_maskz_mov_epi8(!literals, *plane);
            }
        }
        let [a, b, c, d, e, f, g, h] = found;
        // Bytes to pairs and pairs to fours; the caller joins the fours to words. Each step takes the
        // lower and the upper half of every 16 bytes, which `order` makes up for.
        let (ab, cd) = (_mm512_unpacklo_epi8(a, b), _mm512_unpacklo_epi8(c, d));
        let (ef, gh) = (_mm512_unpacklo_epi8(e, f), _mm512_unpacklo_epi8(g, h));
        let (ab_up, cd_up) = (_mm512_unpackhi_epi8(a, b), _mm512_unpackhi_epi8(c, d));
        let (ef_up, gh_up) = (_mm512_unpackhi_epi8(e, f), _mm512_unpackhi_epi8(g, h));
        Some((
            [
                _mm512_unpacklo_epi16(ab, cd),
                _mm512_unpackhi_epi16(ab, cd),
                _mm512_unpacklo_epi16(ab_up, cd_up),
                _mm512_unpackhi_epi16(ab_up, cd_up),
            ],
            [
                _mm512_unpacklo_epi16(ef, gh),
                _mm512_unpackhi_epi16(ef, gh),
                _mm512_unpacklo_epi16(ef_up, gh_up),
                _mm512_unpackhi_epi16(ef_up, gh_up),
            ],
        ))
    }

    /// The bytes of eight symbols side by side, where they were in the register, and how many.
    #[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vbmi,avx512vbmi2,popcnt,bmi2")]
    #[inline]
    fn close_gaps(words: __m512i) -> (u64, __m512i, usize) {
        let kept = _mm512_test_epi8_mask(words, words);
        let packed = _mm512_maskz_compress_epi8(kept, words);
        (kept, packed, kept.count_ones() as usize)
    }

    /// The two groups of a pair of registers that `symbols_of` gives.
    #[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vbmi,avx512vbmi2,popcnt,bmi2")]
    #[inline]
    fn both_groups(first: __m512i, last: __m512i) -> [__m512i; 2] {
        [
            _mm512_unpacklo_epi32(first, last),
            _mm512_unpackhi_epi32(first, last),
        ]
    }

    /// Writes the bytes of eight symbols side by side. Gives which of the 64 they were, and how many.
    ///
    /// # Safety
    /// `to` must be valid for writes of 64 bytes.
    #[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vbmi,avx512vbmi2,popcnt,bmi2")]
    #[inline]
    unsafe fn write_group(words: __m512i, to: *mut u8, whole: bool) -> (u64, usize) {
        let (kept, packed, wrote) = close_gaps(words);
        // SAFETY: the caller vouches for the 64 bytes that each of these writes at most.
        unsafe {
            if whole {
                _mm512_storeu_si512(to.cast(), packed);
            } else {
                // Half a register passes from one cache line to the next half as often. Where most
                // groups fit one, that saves more than the wrong guesses about the others cost.
                _mm256_storeu_si256(to.cast(), _mm512_castsi512_si256(packed));
                if wrote > 32 {
                    _mm512_storeu_si512(to.cast(), packed);
                }
            }
        }
        (kept, wrote)
    }

    /// `None` for what [`expand`] has to look at more closely; `bytes` and `ends` may then hold a
    /// part of it.
    #[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512vbmi,avx512vbmi2,popcnt,bmi2")]
    fn stream(
        symbols: &Symbols,
        codes: &[u8],
        lengths: &[u32],
        most: usize,
        bytes: &mut Vec<u8>,
        ends: &mut Vec<u32>,
    ) -> Option<()> {
        let planes = planes(symbols);
        // Every code from here on is an escape or has no symbol.
        let dense = _mm512_set1_epi8(symbols.dense as i8);
        // Place `16 * lane + 2 * group + one` takes code `8 * group + 2 * lane + one`, so that the
        // three steps that join neighbours end with the codes of a group side by side.
        let order = indexes(|at| GROUP * (at % 16 / 2) + 2 * (at / 16) + at % 2);
        let base = bytes.len();
        let growth = Growth::of(bytes, codes.len(), most);
        let mut ends = Ends::new(lengths, ends);
        let mut groups = Groups {
            starts: [0; PLACES],
            kept: [0; PLACES],
        };
        let mut carry = 0;
        let mut whole_stores = false;

        for chunk in codes.chunks(CHUNK) {
            growth.reserve(bytes, MAX_SYMBOL_BYTES * chunk.len());
            let to = bytes.as_mut_ptr();
            let before = bytes.len();
            let mut at = before;
            let mut escaped = carry != 0;
            let (blocks, rest) = chunk.as_chunks::<BLOCK>();
            let starts = groups.starts.as_chunks_mut::<GROUP>().0.iter_mut();
            let places = starts.zip(groups.kept.as_chunks_mut::<GROUP>().0);
            for (block, (starts, kept)) in blocks.iter().zip(places) {
                let codes = load(block);
                let (first, last) = symbols_of(
                    &planes,
                    codes,
                    u64::MAX,
                    dense,
                    order,
                    &mut carry,
                    &mut escaped,
                )?;
                let pairs = starts.as_chunks_mut::<2>().0.iter_mut();
                let pairs = pairs.zip(kept.as_chunks_mut::<2>().0);
                // One group is joined, closed up and written before the next is begun. When all are
                // joined first, their masks do not fit the mask registers.
                for ((&first, &last), (starts, kept)) in first.iter().zip(&last).zip(pairs) {
                    let ([start, next_start], [mask, next_mask]) = (starts, kept);
                    let mut wrote;
                    // SAFETY: the codes of this chunk in front of a group wrote at most 8 bytes
                    // each, and `reserve` made room for 8 bytes for every code of the chunk. So
                    // there are 64 bytes from `at` on for each group of whole blocks.
                    unsafe {
                        *start = at;
                        let words = _mm512_unpacklo_epi32(first, last);
                        (*mask, wrote) = write_group(words, to.add(at), whole_stores);
                        at = at.wrapping_add(wrote);
                        *next_start = at;
                        let words = _mm512_unpackhi_epi32(first, last);
                        (*next_mask, wrote) = write_group(words, to.add(at), whole_stores);
                        at = at.wrapping_add(wrote);
                    }
                }
            }
            if !rest.is_empty() {
                let some = (1u64 << rest.len()) - 1;
                // SAFETY: the mask reads as many bytes as `rest` holds. The other places get the
                // escape, which gives no byte.
                let codes = unsafe {
                    let none = _mm512_set1_epi8(ESCAPE as i8);
                    _mm512_mask_loadu_epi8(none, some, rest.as_ptr().cast())
                };
                let (first, last) =
                    symbols_of(&planes, codes, some, dense, order, &mut carry, &mut escaped)?;
                let words = first
                    .iter()
                    .zip(&last)
                    .flat_map(|(&first, &last)| both_groups(first, last));
                let done = blocks.len() * GROUP;
                let places = groups.starts.iter_mut().zip(&mut groups.kept).skip(done);
                let counts = (0..rest.len()).step_by(GROUP).map(|at| rest.len() - at);
                for ((words, (start, kept)), count) in words.zip(places).zip(counts) {
                    let (mask, packed, wrote) = close_gaps(words);
                    let room = u64::MAX >> (BLOCK - GROUP * count.min(GROUP));
                    // SAFETY: as above, but there are only 8 bytes for each code that is left. The
                    // mask writes no others, and `wrote` is not more, as only those codes gave any.
                    unsafe { _mm512_mask_storeu_epi8(to.add(at).cast(), room, packed) };
                    (*start, *kept) = (at, mask);
                    at = at.wrapping_add(wrote);
                }
            }
            // Behind the last code, for a value that ends there.
            let last = chunk.len().div_ceil(GROUP);
            if let (Some(start), Some(kept)) =
                (groups.starts.get_mut(last), groups.kept.get_mut(last))
            {
                (*start, *kept) = (at, 0);
            }
            // SAFETY: the codes wrote every byte up to `at` without a gap, as each group starts
            // where the one before ends, and `at` is within the capacity, as above.
            unsafe {
                bytes.set_len(at);
            }
            if at - base > most {
                return None;
            }
            whole_stores = (at - before) * GROUP > chunk.len() * LONG_GROUPS;
            if escaped {
                ends.of_chunk(chunk.len(), |here| {
                    // An escape there takes the first code of the next value.
                    let before = here.checked_sub(1).and_then(|before| chunk.get(before));
                    if before == Some(&ESCAPE) {
                        return None;
                    }
                    groups.start_of(here)
                })?;
            } else {
                ends.of_chunk(chunk.len(), |here| groups.start_of(here))?;
            }
        }
        ends.finish(bytes.len())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The other versions would hide it if this one gave up on text, as it hands on what it
        /// cannot do.
        #[test]
        fn fsst_text_is_expanded_here_and_not_handed_on() {
            if super::super::table().is_none() {
                return;
            }
            let mut symbols = Symbols::empty();
            symbols.read(&[2, 8, 1], b"ababcdefghc").unwrap();
            let run = |symbols: &Symbols, codes: &[u8], lengths: &[u32]| {
                let (mut bytes, mut ends) = (Vec::new(), Vec::new());
                // SAFETY: `table` has seen all that it needs.
                let done = unsafe { stream(symbols, codes, lengths, 9_999, &mut bytes, &mut ends) };
                done.map(|()| (bytes, ends))
            };
            // Plain codes, and an escape at each place around the end of a register.
            let plain = vec![1; 1_100];
            let (bytes, ends) = run(&symbols, &plain, &[100, 1_000]).unwrap();
            assert_eq!(bytes, b"abcdefgh".repeat(1_100));
            assert_eq!(ends, [800, 8_800]);
            for at in 60..70 {
                let mut codes = vec![2; 300];
                codes[at..at + 2].copy_from_slice(&[ESCAPE, b'z']);
                let mut want = vec![b'c'; 299];
                want[at] = b'z';
                assert_eq!(run(&symbols, &codes, &[300]), Some((want, vec![299])));
                // What text never has goes to the other versions.
                for byte in [0, ESCAPE] {
                    codes[at + 1] = byte;
                    assert_eq!(run(&symbols, &codes, &[300]), None);
                }
                codes[at + 1] = 2;
                let parts = [at as u32 + 1, 299 - at as u32];
                assert_eq!(run(&symbols, &codes, &parts), None, "ends with an escape");
            }
        }
    }
}
