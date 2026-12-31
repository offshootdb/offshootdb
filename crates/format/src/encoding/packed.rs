//! Packed batches (`docs/format.md` 6): 1,024 unsigned numbers of 16, 32 or 64 bits in `w` bits
//! each, with or without a reference, and patches for the numbers that do not fit.
//!
//! The writer tries every width, and as reference the numbers at ranks 0, 8 and 32 of the batch
//! sorted as signed numbers, and keeps the smallest result; among equals the smaller width, then
//! the lower rank. A short batch is first padded with copies of its last number.

use crate::block::{corrupt, offset_by};
use crate::encoding::bitpack::Integer;
use crate::encoding::patch::{Patches, patches_len, write_patches};
use base::{Error, Result};
use kernels::unpack::{self, Lane};
use std::any::Any;
use std::cell::RefCell;

/// The numbers of one packed batch.
pub const SLOTS: usize = unpack::VALUES;

/// The flag that says a reference follows.
const HAS_REFERENCE: u32 = 1;
/// The bytes in front of the reference.
const HEADER: usize = 8;
/// The ranks whose numbers are tried as reference.
const RANKS: [usize; 3] = [0, 8, 32];

thread_local! {
    /// Work memory for one batch of numbers, by the width of the lanes. It is kept because clearing
    /// 8 KB for every batch takes longer than unpacking many of them. At most two of each are in
    /// use at once, so a thread keeps at most 28 KB.
    static KEPT: [RefCell<Vec<Box<dyn Any>>>; 3] = const { [const { RefCell::new(Vec::new()) }; 3] };
}

/// Calls `work` with room for the numbers of a batch, which hold what the last user left there.
pub(crate) fn with_slots<L: Lane, R>(work: impl FnOnce(&mut [L; SLOTS]) -> R) -> R {
    let place = usize::from(L::BITS / 32);
    let kept = KEPT.with(|kept| kept.get(place).and_then(|kept| kept.borrow_mut().pop()));
    let mut slots = kept
        .and_then(|kept| kept.downcast().ok())
        .unwrap_or_else(|| Box::new([L::default(); SLOTS]));
    let result = work(&mut slots);
    KEPT.with(|kept| {
        if let Some(kept) = kept.get(place) {
            kept.borrow_mut().push(slots);
        }
    });
    result
}

/// The low `T` bits.
fn mask<L: Lane>() -> u64 {
    u64::MAX >> (64 - u32::from(L::BITS))
}

/// A T-bit number as a signed one, its bit `T - 1` repeated above.
fn signed<L: Lane>(number: u64) -> i64 {
    let above = 64 - u32::from(L::BITS);
    (number << above) as i64 >> above
}

/// The bits a number needs.
fn bits_of(number: u64) -> usize {
    (64 - number.leading_zeros()) as usize
}

/// How a batch is best written.
struct Plan {
    width: u8,
    reference: Option<u64>,
    /// Bytes of the whole packed batch.
    len: usize,
}

/// The numbers of a batch, padded to 1,024 with copies of the last.
fn padded<L: Lane>(values: &[L]) -> Result<[L; SLOTS]> {
    match values.last() {
        Some(&last) if values.len() <= SLOTS => {
            let mut slots = [last; SLOTS];
            for (slot, &value) in slots.iter_mut().zip(values) {
                *slot = value;
            }
            Ok(slots)
        }
        _ => Err(Error::InvalidArgument(format!(
            "a packed batch holds 1 to {SLOTS} numbers, not {}",
            values.len()
        ))),
    }
}

fn plan<L: Lane>(slots: &[L; SLOTS], with_reference: bool) -> Plan {
    // For each reference to try, how many numbers need each number of bits.
    let mut candidates: Vec<(Option<u64>, [usize; 65])> = Vec::with_capacity(RANKS.len());
    let references: [Option<u64>; 3] = if with_reference {
        let mut sorted = slots.map(|slot| signed::<L>(slot.to_u64()));
        sorted.sort_unstable();
        RANKS.map(|rank| sorted.get(rank).map(|&number| number as u64 & mask::<L>()))
    } else {
        [Some(0), None, None]
    };
    for reference in references.into_iter().flatten() {
        let mut needs = [0; 65];
        for slot in slots {
            let number = slot.to_u64().wrapping_sub(reference) & mask::<L>();
            if let Some(count) = needs.get_mut(bits_of(number)) {
                *count += 1;
            }
        }
        candidates.push((with_reference.then_some(reference), needs));
    }

    let value_bytes = usize::from(L::BITS / 8);
    let mut best = Plan {
        width: L::BITS,
        reference: None,
        len: usize::MAX,
    };
    for width in 0..=L::BITS {
        for &(reference, ref needs) in &candidates {
            let patches: usize = needs.iter().skip(usize::from(width) + 1).sum();
            let len = HEADER
                + if with_reference { 8 } else { 0 }
                + unpack::packed_bytes(width)
                + patches_len(patches, value_bytes);
            if len < best.len {
                best = Plan {
                    width,
                    reference,
                    len,
                };
            }
        }
    }
    best
}

/// The bytes [`write_packed`] would write, without writing them.
pub fn packed_size<L: Lane>(values: &[L], with_reference: bool) -> Result<usize> {
    Ok(plan(&padded(values)?, with_reference).len)
}

/// Appends the packed batch of 1 to 1,024 numbers.
pub fn write_packed<L: Lane>(values: &[L], with_reference: bool, out: &mut Vec<u8>) -> Result<()> {
    let slots = padded(values)?;
    let plan = plan(&slots, with_reference);
    let reference = plan.reference.unwrap_or(0);
    let width = usize::from(plan.width);

    let mut patches = Vec::new();
    let mut numbers = [L::default(); SLOTS];
    for (position, (number, slot)) in numbers.iter_mut().zip(&slots).enumerate() {
        let x = slot.to_u64().wrapping_sub(reference) & mask::<L>();
        if bits_of(x) > width {
            // The patch holds the complete number, and its slot packs 0.
            patches.push((position as u16, slot.to_u64()));
        } else {
            *number = L::from_u64(x);
        }
    }

    out.push(L::BITS);
    out.push(plan.width);
    out.extend_from_slice(&(patches.len() as u16).to_le_bytes());
    let flags = if with_reference { HAS_REFERENCE } else { 0 };
    out.extend_from_slice(&flags.to_le_bytes());
    if with_reference {
        out.extend_from_slice(&signed::<L>(reference).to_le_bytes());
    }
    let words = out.len();
    out.resize(words + unpack::packed_bytes(plan.width), 0);
    let words = out
        .get_mut(words..)
        .ok_or_else(|| Error::InvalidArgument("no room for the packed words".into()))?;
    unpack::pack(plan.width, &numbers, words)?;
    write_patches(&patches, usize::from(L::BITS / 8), out)
}

/// A packed batch that has been checked, over lanes of `L`.
#[derive(Clone, Copy, Debug)]
pub struct Packed<'a, L> {
    /// At most 64. A byte among larger fields makes the compiler copy the others in pieces.
    width: usize,
    /// Zero when there is none.
    reference: L,
    words: &'a [u8],
    patches: Patches<'a>,
    len: usize,
}

impl<'a, L: Lane> Packed<'a, L> {
    /// Reads the packed batch at the start of `bytes`, which may go on behind it. It must have
    /// lanes of `L`, and a reference exactly when `with_reference`, else it is `Corrupt`. Errors
    /// count their offset from the start of the batch.
    #[inline]
    pub fn parse(bytes: &'a [u8], with_reference: bool) -> Result<Packed<'a, L>> {
        let short = || corrupt("a packed batch past its end", bytes.len() as u64);
        let header: &[u8; HEADER] = bytes.first_chunk().ok_or_else(short)?;
        let &[lane, width, p0, p1, f0, f1, f2, f3] = header;
        let flags = u32::from_le_bytes([f0, f1, f2, f3]);
        if flags & !HAS_REFERENCE != 0 {
            return Err(Error::NotSupported("an unknown flag of a packed batch"));
        }
        if lane != L::BITS {
            return Err(corrupt("a packed batch with other lanes", 0));
        }
        if width > L::BITS {
            return Err(corrupt("a packed width over its lanes", 1));
        }
        if (flags == HAS_REFERENCE) != with_reference {
            return Err(corrupt("a reference that should not be or is missing", 4));
        }
        let mut reference = 0;
        let mut words_at = HEADER;
        if with_reference {
            let field = bytes.get(HEADER..).and_then(<[u8]>::first_chunk);
            let stored = i64::from_le_bytes(*field.ok_or_else(short)?);
            reference = stored as u64 & mask::<L>();
            if signed::<L>(reference) != stored {
                return Err(corrupt("a reference wider than its lanes", HEADER as u64));
            }
            words_at += 8;
        }
        let patches_at = words_at + unpack::packed_bytes(width);
        let words = bytes.get(words_at..patches_at).ok_or_else(short)?;
        let rest = bytes.get(patches_at..).ok_or_else(short)?;
        let count = usize::from(u16::from_le_bytes([p0, p1]));
        let patches = Patches::parse(rest, count, usize::from(L::BITS / 8))
            .map_err(|error| offset_by(error, patches_at))?;
        Ok(Packed {
            width: usize::from(width),
            reference: L::from_u64(reference),
            words,
            len: patches_at + patches.encoded_len(),
            patches,
        })
    }

    /// The bytes of the whole packed batch.
    pub fn encoded_len(&self) -> usize {
        self.len
    }

    pub fn width(&self) -> u8 {
        self.width as u8
    }

    pub fn patch_count(&self) -> usize {
        self.patches.len()
    }

    /// The largest number that a batch without a reference can hold: what its width allows, or a
    /// patch.
    pub fn largest(&self) -> u64 {
        let packed = u64::MAX.checked_shr(64 - self.width as u32);
        let patches = self.patches.iter().map(|(_, value)| value);
        patches.fold(packed.unwrap_or(0), u64::max)
    }

    /// The patches of a batch of width 0: every other number is the reference.
    pub fn only_patches(&self) -> Option<Patches<'a>> {
        (self.width == 0).then_some(self.patches)
    }

    /// All 1,024 numbers.
    #[inline]
    pub fn unpack(&self, out: &mut [L; SLOTS]) -> Result<()> {
        unpack::unpack(self.width(), self.reference, self.words, out)?;
        for (position, value) in self.patches.iter() {
            if let Some(number) = out.get_mut(position) {
                *number = L::from_u64(value);
            }
        }
        Ok(())
    }

    /// Appends the first `rows` numbers, as signed ones.
    #[inline]
    pub(crate) fn append(&self, rows: usize, out: &mut Vec<L::Signed>) -> Result<()>
    where
        L::Signed: Integer<Lane = L>,
    {
        let start = out.len();
        unpack::append(self.width(), self.reference, self.words, rows, out)?;
        let numbers = out.get_mut(start..).unwrap_or_default();
        for (position, value) in self.patches.iter() {
            // A position past the rows of a short batch is a slot that is not read.
            if let Some(number) = numbers.get_mut(position) {
                *number = Integer::from_lane(L::from_u64(value));
            }
        }
        Ok(())
    }

    /// Number `index`, without unpacking the others. An index past 1,023 is `InvalidArgument`.
    pub fn get(&self, index: usize) -> Result<L> {
        if index >= SLOTS {
            return Err(Error::InvalidArgument(format!(
                "number {index} of a packed batch of {SLOTS}"
            )));
        }
        if let Some(value) = self.patches.get(index) {
            return Ok(L::from_u64(value));
        }
        let width = self.width;
        if width == 0 {
            return Ok(self.reference);
        }
        let t = usize::from(L::BITS);
        let lanes = SLOTS / t;
        let (lane, row) = (index % lanes, index / lanes);
        let (word, shift) = (row * width / t, row * width % t);
        let mut x = self.word(word * lanes + lane)? >> shift;
        if shift + width > t {
            x |= self.word((word + 1) * lanes + lane)? << (t - shift);
        }
        x &= u64::MAX >> (64 - width);
        Ok(self.reference.wrapping_add(L::from_u64(x)))
    }

    /// The T-bit little-endian word `index` of the packed numbers.
    fn word(&self, index: usize) -> Result<u64> {
        let size = usize::from(L::BITS / 8);
        let bytes = self.words.get(index * size..).and_then(|b| b.get(..size));
        let bytes = bytes.ok_or_else(|| corrupt("a packed word past the batch", 0))?;
        Ok(bytes
            .iter()
            .rev()
            .fold(0, |word, &byte| word << 8 | u64::from(byte)))
    }
}

/// Unpacks the packed batch at the start of `bytes` and returns the bytes it takes. See
/// [`Packed::parse`].
pub fn read_packed<L: Lane>(
    bytes: &[u8],
    with_reference: bool,
    out: &mut [L; SLOTS],
) -> Result<usize> {
    let packed = Packed::<L>::parse(bytes, with_reference)?;
    packed.unpack(out)?;
    Ok(packed.encoded_len())
}

/// Number `index` of the packed batch at the start of `bytes`, without unpacking the others.
pub fn read_packed_one<L: Lane>(bytes: &[u8], with_reference: bool, index: usize) -> Result<L> {
    Packed::<L>::parse(bytes, with_reference)?.get(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written<L: Lane>(values: &[L], with_reference: bool) -> Vec<u8> {
        let mut out = Vec::new();
        write_packed(values, with_reference, &mut out).unwrap();
        assert_eq!(packed_size(values, with_reference), Ok(out.len()));
        out
    }

    fn read<L: Lane>(bytes: &[u8], with_reference: bool) -> Vec<L> {
        let mut out = [L::default(); SLOTS];
        assert_eq!(
            read_packed(bytes, with_reference, &mut out),
            Ok(bytes.len())
        );
        for (i, number) in out.iter().enumerate() {
            let one = read_packed_one::<L>(bytes, with_reference, i);
            assert_eq!(one, Ok(*number), "number {i}");
        }
        out.to_vec()
    }

    /// The 384 bytes of words of `docs/format.md` 13.2, as the document prints them.
    const WORDS_13_2: &str = "\
        d8e514c4b31a829f4e41ec7221f8590dc42ea7209fd510fc720a62970dc1cf6a20763905fcac86e0975310bb6a087e56\
        05b1cb29e0673504bb9c82d85643f0b329885d4e043fab21d8e514c4b31a829f4e41ec7221f8590dc42ea7209fd510fc\
        720a62970dc1cf6a20763905fcac86e0975310bb6a087e5605b1cb29e06735042ea72076d510fcac0a629753c1cf6a08\
        763905b1ac86e0675310bb9c087e5643b1cb29886735043f9c82d8e543f0b31a885d4e413fab21f8e514c42e1a829fd5\
        41ec720af8590dc12ea72076d510fcac0a629753c1cf6a08763905b1ac86e0675310bb9c087e5643b1cb29886735043f\
        9c82d8e543f0b31a885d4e413fab21f83905b1cb86e0673510bb9c827e5643f0cb29885d35043fab82d8e514f0b31a82\
        5d4e41ecab21f85914c42ea7829fd510ec720a62590dc1cfa720763910fcac8662975310cf6a087e3905b1cb86e06735\
        10bb9c827e5643f0cb29885d35043fab82d8e514f0b31a825d4e41ecab21f85914c42ea7829fd510ec720a62590dc1cf";

    fn from_hex(text: &str) -> Vec<u8> {
        let digits: Vec<u8> = text
            .chars()
            .map(|c| c.to_digit(16).unwrap() as u8)
            .collect();
        digits
            .as_chunks()
            .0
            .iter()
            .map(|&[high, low]| high << 4 | low)
            .collect()
    }

    #[test]
    fn the_frame_of_reference_example_of_the_document() {
        let values: Vec<u32> = (0..1_024u32)
            .map(|i| 70_000 + (3 * i + i / 9) % 8)
            .collect();
        let bytes = written(&values, true);
        let mut expected = vec![0x20, 3, 0, 0, 1, 0, 0, 0, 0x70, 0x11, 1, 0, 0, 0, 0, 0];
        expected.extend(from_hex(WORDS_13_2));
        assert_eq!(expected.len(), 400);
        assert_eq!(bytes, expected);
        assert_eq!(read::<u32>(&bytes, true), values);
        assert_eq!(read_packed_one::<u32>(&bytes, true, 100), Ok(70_007));
    }

    /// The words of `docs/format.md` 13.4: 24 rows of 16 bytes. A `*` in the dump stands for
    /// repeats of the row above it.
    fn words_13_4() -> Vec<u8> {
        [
            (8, "88c6fa8888c6fa8888c6fa8888c6fa88"),
            (7, "c6fa88c6c6fa88c6c6fa88c6c6fa88c6"),
            (1, "c6fa8846c6fa88c6c6fa88c6c6fa88c6"),
            (7, "fa88c6fafa88c6fafa88c6fafa88c6fa"),
            (1, "f888c6fafa88c6fafa88c6fafa88c6fa"),
        ]
        .iter()
        .flat_map(|&(rows, hex)| from_hex(hex).repeat(rows))
        .collect()
    }

    #[test]
    fn the_patch_example_of_the_document() {
        let mut values: Vec<u32> = (0..1_024u32).map(|i| 100 + (i / 32) % 8).collect();
        values[700] = 1_000_000;
        let bytes = written(&values, true);
        let mut expected = vec![0x20, 3, 1, 0, 1, 0, 0, 0, 100, 0, 0, 0, 0, 0, 0, 0];
        expected.extend(words_13_4());
        expected.extend([0xBC, 2, 0, 0, 0, 0, 0, 0, 0x40, 0x42, 0x0F, 0]);
        assert_eq!(expected.len(), 412);
        assert_eq!(bytes, expected);
        assert_eq!(read::<u32>(&bytes, true), values);
    }

    #[test]
    fn a_short_batch_is_padded_with_its_last_number() {
        let bytes = written(&[5u16, 9], false);
        let mut out = read::<u16>(&bytes, false);
        assert_eq!(out.remove(0), 5);
        assert_eq!(out, [9; 1_023]);
        let mut out = Vec::new();
        assert!(write_packed::<u16>(&[], false, &mut out).is_err());
        assert!(write_packed(&[0u16; 1_025], false, &mut out).is_err());
        assert!(packed_size::<u16>(&[], false).is_err());
        assert_eq!(out, []);
    }

    #[test]
    fn signed_extremes_and_references_below_zero() {
        let alternate = |a: u64, b: u64| -> Vec<u64> {
            (0..1_024).map(|i| if i % 2 == 0 { a } else { b }).collect()
        };
        let values = alternate(i64::MIN as u64, i64::MAX as u64);
        let bytes = written(&values, true);
        assert_eq!(read::<u64>(&bytes, true), values);
        // A negative reference is stored sign-extended.
        let values: Vec<u16> = alternate(-3i64 as u64, -2i64 as u64)
            .iter()
            .map(|&v| v as u16)
            .collect();
        let bytes = written(&values, true);
        assert_eq!(bytes[1], 1);
        assert_eq!(bytes[8..16], (-3i64).to_le_bytes());
        assert_eq!(read::<u16>(&bytes, true), values);
    }

    #[test]
    fn the_smallest_width_wins_among_equals() {
        // Width 0 with no patch is the smallest, and the reference is rank 0.
        let bytes = written(&[7u32; 1_024], true);
        assert_eq!(bytes.len(), 16);
        assert_eq!(bytes[..4], [32, 0, 0, 0]);
    }

    #[test]
    fn what_does_not_add_up_is_refused() {
        let mut values: Vec<u32> = (0..1_024).collect();
        values[9] = u32::MAX;
        let bytes = written(&values, true);
        let parse = |bytes: &[u8]| Packed::<u32>::parse(bytes, true).map(|p| p.encoded_len());
        assert_eq!(parse(&bytes), Ok(bytes.len()));
        for cut in 0..bytes.len() {
            let result = parse(&bytes[..cut]);
            assert!(matches!(result, Err(Error::Corrupt { .. })), "{cut}");
        }
        let changed = |at: usize, value: u8| {
            let mut bad = bytes.clone();
            bad[at] = value;
            parse(&bad).unwrap_err()
        };
        for (at, value) in [(0, 16), (1, 33), (3, 5), (4, 0), (12, 1)] {
            let error = changed(at, value);
            assert!(matches!(error, Error::Corrupt { .. }), "{at}: {error}");
        }
        assert!(matches!(changed(4, 3), Error::NotSupported(_)));
        assert!(matches!(changed(7, 1), Error::NotSupported(_)));
        assert!(Packed::<u64>::parse(&bytes, true).is_err());
        assert!(Packed::<u32>::parse(&bytes, false).is_err());
        assert!(read_packed_one::<u32>(&bytes, true, 1_024).is_err());
    }
}
