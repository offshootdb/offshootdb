//! Eight codes at a time, on any processor.
//!
//! Where a chunk has no escape, a code is nothing but the place of its symbol, and [`simple`]
//! expands it with two loads, a store and an addition. A writer that gives every byte of its text a
//! symbol has only such chunks. The others go through [`group`].
//!
//! The codes of all values are one stream, so where a value ends is no branch of the loop. The loop
//! notes where each code starts to write, or for long values only where every eighth does: there are
//! few ends then, and the lengths in front of an end are added up. `x86.rs` has other loops for such
//! chunks, and takes the rest from here. Nor is an escape a branch: whether a code stands behind
//! one is a bit that picks the upper half of the table. In real text up to one code in seven is an
//! escape, and a branch on each cost more than everything else (`docs/decisions/M03-S12.md`).

use super::{CHUNK, ESCAPE, Ends, Growth, MAX_SYMBOL_BYTES, NO_SYMBOL, Symbols, Table, scalar};

/// The codes that are read together.
const GROUP: usize = 8;
const GROUPS: usize = CHUNK / GROUP;
/// From so many codes for each value on, only the places of whole groups are noted.
const LONG_VALUE: usize = 64;
/// The highest bit of each byte of a word.
const HIGH: u64 = 0x8080_8080_8080_8080;

pub(super) fn table() -> Table {
    Table {
        name: "word",
        expand,
    }
}

pub(super) fn expand(
    symbols: &Symbols,
    codes: &[u8],
    lengths: &[u32],
    most: usize,
    bytes: &mut Vec<u8>,
    ends: &mut Vec<u32>,
) -> bool {
    let loops = Loops {
        each: simple::<1>,
        groups: simple::<GROUP>,
    };
    // SAFETY: `simple` asks for nothing but what `Simple` says.
    #[allow(unsafe_code)]
    unsafe {
        expand_by(loops, (symbols, codes, lengths), most, bytes, ends)
    }
}

/// Where the codes of a chunk start to write, and behind the last one where that ends.
pub(super) type Places = [u32; CHUNK + 1];

/// Expands a chunk without an escape from a place of the output on, and gives where it ends.
///
/// # Safety
/// Every code must be below `symbols.dense`, and the output valid for writes of 8 bytes for each code,
/// from that place on. A version may ask for more, which [`expand_by`] hands on.
pub(super) type Simple = unsafe fn(&Symbols, &[u8], *mut u8, usize, &mut Places) -> usize;

/// The loops of a version for chunks without an escape.
#[derive(Clone, Copy)]
pub(super) struct Loops {
    /// Notes the place of every code.
    pub each: Simple,
    /// Notes the places of the codes 0, 8, 16 and so on, and of the end if it is one of those.
    pub groups: Simple,
}

/// [`expand`] with these loops for chunks without an escape.
///
/// # Safety
/// The machine must have what the loops need besides what [`Simple`] says.
#[allow(unsafe_code)]
pub(super) unsafe fn expand_by(
    loops: Loops,
    (symbols, codes, lengths): (&Symbols, &[u8], &[u32]),
    most: usize,
    bytes: &mut Vec<u8>,
    ends: &mut Vec<u32>,
) -> bool {
    let before = (bytes.len(), ends.len());
    // SAFETY: the caller vouches for the machine.
    let done = unsafe { stream(loops, symbols, codes, lengths, most, bytes, ends) };
    if done.is_some() {
        return true;
    }
    // Damaged, or an escaped 255, which text never holds. The plain loop tells them apart.
    bytes.truncate(before.0);
    ends.truncate(before.1);
    scalar::expand(symbols, codes, lengths, most, bytes, ends)
}

/// The highest bit of each byte that is an escape.
#[inline(always)]
fn escapes(codes: u64) -> u64 {
    // A byte of `rest` is zero where the code is 255. Adding 0x7F to its low seven bits sets the
    // highest one unless they are all zero, and carries nothing into the next byte.
    const { assert!(ESCAPE == u8::MAX) };
    let rest = !codes;
    !((rest & !HIGH).wrapping_add(!HIGH) | rest) & HIGH
}

/// Where each group of a chunk starts to write, and how much each of its codes writes, the first
/// one in the lowest byte.
struct Groups {
    starts: [usize; GROUPS + 1],
    lens: [u64; GROUPS + 1],
}

impl Groups {
    /// Where code `at` of the chunk starts to write.
    #[inline(always)]
    fn start_of(&self, at: usize) -> Option<usize> {
        let (start, lens) = (self.starts.get(at / GROUP)?, self.lens.get(at / GROUP)?);
        // The lengths of the codes in front of it, which add up to at most 7 x 8.
        let mask = (1u64 << (8 * (at % GROUP))).wrapping_sub(1);
        Some(start.wrapping_add(sum(lens & mask)))
    }
}

/// Expands one group whose first `count` codes count, the others being 0. `behind` is 0x80 when
/// the code in front of the group is an escape, and is then what it is for the next group.
///
/// Gives how much each code wrote, or `None` when the group has to be looked at more closely.
///
/// # Safety
/// `to` must be valid for writes of `8 * count` bytes.
#[allow(unsafe_code)]
#[inline(always)]
unsafe fn group(
    symbols: &Symbols,
    codes: [u8; GROUP],
    count: usize,
    behind: &mut u64,
    to: *mut u8,
) -> Option<u64> {
    let codes = u64::from_le_bytes(codes);
    let escapes = escapes(codes);
    let literals = escapes << 8 | *behind;
    if escapes & literals != 0 {
        return None;
    }
    *behind = escapes >> 56;

    let places: [usize; GROUP] = std::array::from_fn(|code| {
        let byte = codes >> (8 * code) & 0xFF;
        (byte | (literals >> (8 * code + 7) & 1) << 8) as usize
    });
    // Both tables have 512 places, and a place is a byte and one bit above it.
    let len_of = |place: usize| symbols.lens.get(place).copied().unwrap_or(NO_SYMBOL);
    let mut lens = places.map(len_of);
    if let Some(lens) = lens.get_mut(count..) {
        lens.fill(0);
    }
    let packed = u64::from_le_bytes(lens);
    const { assert!(NO_SYMBOL == 0x80) };
    if packed & HIGH != 0 {
        return None;
    }
    let mut at = 0usize;
    for (&place, len) in places.iter().zip(lens).take(count) {
        let word = symbols.words.get(place).copied().unwrap_or(0).to_le();
        // SAFETY: `at` is the sum of the lengths of the codes in front of this one. Each is at
        // most 8, as `Symbols` holds no other length but `NO_SYMBOL`, and a group with
        // that one was refused above. So `at + 8 <= 8 * count`, which the caller vouches for.
        // The write needs no alignment.
        unsafe { to.add(at).cast::<u64>().write_unaligned(word) };
        at = at.wrapping_add(usize::from(len));
    }
    Some(packed)
}

/// [`Simple`] with two loads, a store and an addition for each code. `EVERY` is 1 or [`GROUP`]: which
/// codes have their places noted.
///
/// # Safety
/// As [`Simple`] says, and no more.
#[allow(unsafe_code)]
unsafe fn simple<const EVERY: usize>(
    symbols: &Symbols,
    chunk: &[u8],
    to: *mut u8,
    mut at: usize,
    places: &mut Places,
) -> usize {
    let write = |code: u8, at: usize| {
        let code = usize::from(code);
        let word = symbols.words.get(code).copied().unwrap_or(0);
        // SAFETY: the codes in front of this one moved `at` by at most 8 each, as `Symbols` holds no
        // other length but `NO_SYMBOL`, which no code below `dense` has. So the 8 bytes here are
        // among those the caller vouches for. The write needs no alignment.
        unsafe { to.add(at).cast::<u64>().write_unaligned(word.to_le()) };
        at.wrapping_add(usize::from(symbols.lens.get(code).copied().unwrap_or(0)))
    };
    let (groups, rest) = chunk.as_chunks::<GROUP>();
    let (whole, others) = places.split_at_mut(GROUP * groups.len());
    for (group, places) in groups.iter().zip(whole.as_chunks_mut::<GROUP>().0) {
        // One load for the eight codes, as the loop has two more for each of them.
        let mut codes = u64::from_le_bytes(*group);
        for (code, place) in places.iter_mut().enumerate() {
            if code % EVERY == 0 {
                *place = at as u32;
            }
            at = write(codes as u8, at);
            codes >>= 8;
        }
    }
    let mut others = others.iter_mut();
    for (&code, place) in rest.iter().zip(&mut others) {
        *place = at as u32;
        at = write(code, at);
    }
    if let Some(end) = others.next() {
        *end = at as u32;
    }
    at
}

/// The sum of the bytes of a word, which is below 256.
#[inline(always)]
fn sum(bytes: u64) -> usize {
    (bytes.wrapping_mul(0x0101_0101_0101_0101) >> 56) as usize
}

/// `None` for what [`expand`] has to look at more closely; `bytes` and `ends` may then hold a
/// part of it.
///
/// # Safety
/// As for [`expand_by`].
#[allow(unsafe_code)]
#[inline(never)]
unsafe fn stream(
    loops: Loops,
    symbols: &Symbols,
    codes: &[u8],
    lengths: &[u32],
    most: usize,
    bytes: &mut Vec<u8>,
    ends: &mut Vec<u32>,
) -> Option<()> {
    let base = bytes.len();
    let growth = Growth::of(bytes, codes.len(), most);
    let long = codes.len() / LONG_VALUE >= lengths.len();
    let mut ends = Ends::new(lengths, ends);
    let mut groups = Groups {
        starts: [0; GROUPS + 1],
        lens: [0; GROUPS + 1],
    };
    let mut places = [0; CHUNK + 1];
    // 0x80 when the last code of the group before is an escape.
    let mut behind = 0;

    for chunk in codes.chunks(CHUNK) {
        growth.reserve(bytes, MAX_SYMBOL_BYTES * chunk.len());
        let to = bytes.as_mut_ptr();
        let mut at = bytes.len();
        let highest = chunk.iter().fold(0, |highest, &code| code.max(highest));
        if behind == 0 && highest < symbols.dense {
            let simple = if long { loops.groups } else { loops.each };
            // SAFETY: the codes are below `dense`, and `reserve` made room for 8 bytes for every
            // code of the chunk. They wrote every byte up to the end without a gap, as each starts
            // where the one before ends. The caller vouches for what else the loop needs.
            unsafe {
                at = simple(symbols, chunk, to, at, &mut places);
                bytes.set_len(at);
            }
            if at - base > most {
                return None;
            }
            if long {
                ends.of_chunk(chunk.len(), |here| {
                    let first = here / GROUP * GROUP;
                    let before = chunk.get(first..here)?.iter();
                    let len = |&code| symbols.lens.get(usize::from(code)).copied();
                    let before = before.filter_map(len).map(usize::from).sum::<usize>();
                    Some(*places.get(first)? as usize + before)
                })?;
            } else {
                ends.of_chunk(chunk.len(), |here| {
                    places.get(here).map(|&place| place as usize)
                })?;
            }
            continue;
        }
        let (whole, rest) = chunk.as_chunks::<GROUP>();
        let mut kept = groups.starts.iter_mut().zip(&mut groups.lens);
        for (codes, (start, lens)) in whole.iter().zip(&mut kept) {
            // SAFETY: the codes of this chunk in front of the group wrote at most 8 bytes each,
            // and `reserve` made room for 8 bytes for every code of the chunk.
            let wrote = unsafe { group(symbols, *codes, GROUP, &mut behind, to.add(at)) }?;
            (*start, *lens) = (at, wrote);
            at = at.wrapping_add(sum(wrote));
        }
        // The last group holds what is left, which may be nothing: it then says where the chunk
        // ends.
        let mut last = [0; GROUP];
        last.get_mut(..rest.len())?.copy_from_slice(rest);
        let (start, lens) = kept.next()?;
        // `behind` stays for the next chunk when nothing is left.
        let mut behind = behind;
        // SAFETY: as above, and only the codes that are left write.
        let wrote = unsafe { group(symbols, last, rest.len(), &mut behind, to.add(at)) }?;
        (*start, *lens) = (at, wrote);
        at = at.wrapping_add(sum(wrote));
        // SAFETY: the codes wrote every byte up to `at` without a gap, as each starts where the
        // one before ends, and `at` is within the capacity, as above.
        unsafe {
            bytes.set_len(at);
        }
        if at - base > most {
            return None;
        }
        ends.of_chunk(chunk.len(), |here| {
            // An escape there takes the first code of the next value, or is itself escaped.
            let before = here.checked_sub(1).and_then(|before| chunk.get(before));
            if before == Some(&ESCAPE) {
                return None;
            }
            groups.start_of(here)
        })?;
    }
    ends.finish(bytes.len())
}
