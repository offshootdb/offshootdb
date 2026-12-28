//! Squeezed batches (`docs/format.md` 6.4): what the encodings of cold blocks store instead of a
//! packed batch. Up to 1,024 unsigned numbers of the same few bytes each, either as byte planes
//! (the lowest byte of every number, then the next byte of every number) or one after another,
//! whichever is smaller. A part that zstd makes smaller is a zstd frame without its magic number,
//! and any other is stored as it is.
//!
//! A packed batch takes the same bits for every number and always holds 1,024 of them. This one
//! takes less for a byte that is often the same, and holds no padding.

use crate::block::{corrupt, offset_by};
use crate::encoding::packed::SLOTS;
use crate::encoding::zstd::{compress_frame, expand_frame};
use base::{Error, Result};

/// The most bytes of a number, and with that the most planes.
const NUMBER_BYTES: usize = 8;
/// The most bytes of a value that is stored whole, such as a uuid.
pub(super) const VALUE_BYTES: usize = 16;
/// The bytes in front of the sizes.
const HEADER: usize = 2;
const PLANES: u8 = 0;
const WHOLE: u8 = 1;
/// What every zstd frame starts with (RFC 8878 3.1.1). A batch has many small frames, so it leaves
/// these bytes out.
const MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];

/// Appends a part: a zstd frame where that is smaller, else the bytes themselves. Returns the
/// size it took.
fn write_part(part: &[u8], frame: &mut Vec<u8>, out: &mut Vec<u8>) -> Result<u16> {
    let start = out.len();
    frame.clear();
    compress_frame(part, frame)?;
    match frame.strip_prefix(&MAGIC) {
        Some(frame) if frame.len() < part.len() => out.extend_from_slice(frame),
        _ => out.extend_from_slice(part),
    }
    u16::try_from(out.len() - start)
        .map_err(|_| Error::InvalidArgument("a part of a squeezed batch over 64 KB".into()))
}

/// Appends a squeezed batch of parts that are made by `part`.
fn write_parts(
    width: usize,
    form: u8,
    count: usize,
    mut part: impl FnMut(usize, &mut Vec<u8>),
    out: &mut Vec<u8>,
) -> Result<()> {
    out.extend_from_slice(&[width as u8, form]);
    let sizes = out.len();
    out.resize(sizes + 2 * count, 0);
    let (mut bytes, mut frame) = (Vec::new(), Vec::new());
    for index in 0..count {
        bytes.clear();
        part(index, &mut bytes);
        let size = write_part(&bytes, &mut frame, out)?.to_le_bytes();
        if let Some(place) = out
            .get_mut(sizes + 2 * index..)
            .and_then(<[u8]>::first_chunk_mut)
        {
            *place = size;
        }
    }
    Ok(())
}

fn check_count(count: usize) -> Result<()> {
    if (1..=SLOTS).contains(&count) {
        Ok(())
    } else {
        Err(Error::InvalidArgument(format!(
            "a squeezed batch holds 1 to {SLOTS} numbers, not {count}"
        )))
    }
}

/// Appends the squeezed batch of 1 to 1,024 numbers: planes, or whole numbers when those are
/// smaller.
pub(super) fn write_squeezed(numbers: &[u64], out: &mut Vec<u8>) -> Result<()> {
    check_count(numbers.len())?;
    let used = numbers.iter().fold(0, |used, &number| used | number);
    let width = (u64::BITS - used.leading_zeros()).div_ceil(8) as usize;
    let start = out.len();
    let plane = |index: usize, bytes: &mut Vec<u8>| {
        bytes.extend(numbers.iter().map(|number| (number >> (8 * index)) as u8));
    };
    write_parts(width, PLANES, width, plane, out)?;
    // One plane is the same as whole numbers of one byte.
    if width > 1 {
        let mut whole = Vec::new();
        let all = |_, bytes: &mut Vec<u8>| {
            for number in numbers {
                bytes.extend(number.to_le_bytes().iter().take(width));
            }
        };
        write_parts(width, WHOLE, 1, all, &mut whole)?;
        if whole.len() < out.len() - start {
            out.truncate(start);
            out.extend_from_slice(&whole);
        }
    }
    Ok(())
}

/// Appends the squeezed batch of 1 to 1,024 values of 1 to 16 bytes, always whole.
pub(super) fn write_values(values: &[u8], width: usize, out: &mut Vec<u8>) -> Result<()> {
    if !(1..=VALUE_BYTES).contains(&width) || !values.len().is_multiple_of(width) {
        return Err(Error::InvalidArgument(format!(
            "{} bytes are not values of 1 to {VALUE_BYTES} bytes, here {width}",
            values.len()
        )));
    }
    check_count(values.len() / width)?;
    write_parts(
        width,
        WHOLE,
        1,
        |_, bytes| bytes.extend_from_slice(values),
        out,
    )
}

/// A squeezed batch whose sizes have been checked. Its frames have not.
#[derive(Clone, Copy, Debug)]
pub(super) struct Squeezed<'a> {
    /// The numbers it holds.
    count: usize,
    /// The bytes of each.
    width: usize,
    form: u8,
    sizes: &'a [[u8; 2]],
    parts: &'a [u8],
}

impl<'a> Squeezed<'a> {
    /// Reads the squeezed batch of `count` numbers at the start of `bytes`, which may go on behind
    /// it, and gives what is behind it. Errors count their offset from the start of the batch.
    pub(super) fn parse(bytes: &'a [u8], count: usize) -> Result<(Squeezed<'a>, &'a [u8])> {
        check_count(count)?;
        let short = || corrupt("a squeezed batch past its end", bytes.len() as u64);
        let (&[width, form], rest) = bytes.split_first_chunk::<HEADER>().ok_or_else(short)?;
        let width = usize::from(width);
        let (parts, most) = match form {
            PLANES => (width, NUMBER_BYTES),
            WHOLE => (1, VALUE_BYTES),
            _ => return Err(Error::NotSupported("an unknown form of a squeezed batch")),
        };
        if width > most || (form == WHOLE && width == 0) {
            return Err(corrupt("an impossible width of a squeezed batch", 0));
        }
        let (sizes, rest) = rest.split_at_checked(2 * parts).ok_or_else(short)?;
        let sizes = sizes.as_chunks().0;
        let whole = if form == PLANES { count } else { count * width };
        let mut total = 0;
        for (index, &size) in sizes.iter().enumerate() {
            let size = usize::from(u16::from_le_bytes(size));
            if size > whole {
                return Err(corrupt(
                    "a part of a squeezed batch that is larger than its numbers",
                    (HEADER + 2 * index) as u64,
                ));
            }
            total += size;
        }
        let (parts, rest) = rest.split_at_checked(total).ok_or_else(short)?;
        let squeezed = Squeezed {
            count,
            width,
            form,
            sizes,
            parts,
        };
        Ok((squeezed, rest))
    }

    /// Each part in turn, whole. `scratch` holds one that was a frame.
    fn each_part(&self, mut take: impl FnMut(usize, &[u8])) -> Result<()> {
        let whole = if self.form == PLANES {
            self.count
        } else {
            self.count * self.width
        };
        let (mut frame, mut scratch) = (Vec::new(), Vec::new());
        let mut at = 0;
        for (index, &size) in self.sizes.iter().enumerate() {
            let size = usize::from(u16::from_le_bytes(size));
            let part = self.parts.get(at..at + size).unwrap_or_default();
            if size == whole {
                take(index, part);
            } else {
                frame.clear();
                frame.extend_from_slice(&MAGIC);
                frame.extend_from_slice(part);
                scratch.clear();
                expand_frame(&frame, whole, &[], &mut scratch)
                    .map_err(|error| offset_by(error, HEADER + 2 * self.sizes.len() + at))?;
                take(index, &scratch);
            }
            at += size;
        }
        Ok(())
    }

    /// The numbers, into the first places of `out`, whose other places are left as they are. Values
    /// of more than 8 bytes are `Corrupt`: they are no numbers.
    pub(super) fn unpack(&self, out: &mut [u64; SLOTS]) -> Result<()> {
        if self.width > NUMBER_BYTES {
            return Err(corrupt("an impossible width of a squeezed batch", 0));
        }
        let numbers = out.get_mut(..self.count).unwrap_or_default();
        numbers.fill(0);
        let planes = self.form == PLANES;
        self.each_part(|index, part| {
            if planes {
                for (number, &byte) in numbers.iter_mut().zip(part) {
                    *number |= u64::from(byte) << (8 * index);
                }
            } else {
                for (number, bytes) in numbers.iter_mut().zip(part.chunks_exact(self.width)) {
                    let little = bytes.iter().rev();
                    *number = little.fold(0, |number, &byte| number << 8 | u64::from(byte));
                }
            }
        })
    }

    /// Appends the values of `width` bytes that the batch holds whole. Another width, or planes,
    /// is `Corrupt`.
    pub(super) fn values(&self, width: usize, out: &mut Vec<u8>) -> Result<()> {
        if self.form != WHOLE || self.width != width {
            return Err(corrupt("a squeezed batch of other values", 0));
        }
        self.each_part(|_, part| out.extend_from_slice(part))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(numbers: &[u64]) -> Vec<u8> {
        let mut out = vec![7];
        write_squeezed(numbers, &mut out).unwrap();
        assert_eq!(out.remove(0), 7);
        out
    }

    fn read(bytes: &[u8], count: usize) -> Vec<u64> {
        let mut more = bytes.to_vec();
        more.extend(b"more");
        let (squeezed, rest) = Squeezed::parse(&more, count).unwrap();
        assert_eq!(rest, b"more");
        let mut out = [9; SLOTS];
        squeezed.unpack(&mut out).unwrap();
        assert!(out[count..].iter().all(|&number| number == 9));
        out[..count].to_vec()
    }

    /// Numbers in no order (SplitMix64), of this many bits.
    fn mixed(count: usize, bits: u32) -> Vec<u64> {
        (1..=count as u64)
            .map(|row| {
                let mut z = row.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                (z ^ (z >> 31)) >> (64 - bits)
            })
            .collect()
    }

    /// The example of `docs/format.md` 13.6.
    #[test]
    fn the_example_of_the_document() {
        let numbers = [0x101, 0x102, 0x103];
        // Whole: one size less than in planes, and the same bytes.
        assert_eq!(written(&numbers), [2, 1, 6, 0, 1, 1, 2, 1, 3, 1]);
        let planes = [2, 0, 3, 0, 3, 0, 1, 2, 3, 1, 1, 1];
        assert_eq!(read(&planes, 3), numbers);
        assert_eq!(written(&[0, 0]), [0, 0]);
    }

    #[test]
    fn numbers_of_every_width_come_back() {
        for count in [1, 2, 63, 1_023, 1_024] {
            for bits in [1, 8, 9, 17, 40, 63, 64] {
                let numbers = mixed(count, bits);
                assert_eq!(read(&written(&numbers), count), numbers, "{count}, {bits}");
            }
            assert_eq!(read(&written(&vec![0; count]), count), vec![0; count]);
        }
    }

    #[test]
    fn it_is_never_much_larger_than_the_bytes_of_its_numbers() {
        for bits in [8, 16, 24, 64] {
            let numbers = mixed(1_024, bits);
            let bytes = bits as usize / 8;
            let len = written(&numbers).len();
            assert!(len <= HEADER + 2 * bytes + 1_024 * bytes, "{bits}: {len}");
        }
    }

    #[test]
    fn repeated_wide_numbers_are_stored_whole() {
        let few = mixed(40, 64);
        let numbers: Vec<u64> = mixed(1_024, 10)
            .iter()
            .map(|&n| few[n as usize % 40])
            .collect();
        let bytes = written(&numbers);
        assert_eq!(bytes[1], WHOLE);
        assert_eq!(read(&bytes, 1_024), numbers);
    }

    #[test]
    fn values_of_every_width_come_back() {
        for width in 1..=VALUE_BYTES {
            let values: Vec<u8> = mixed(300 * width, 8).iter().map(|&b| b as u8).collect();
            let mut bytes = Vec::new();
            write_values(&values, width, &mut bytes).unwrap();
            let (squeezed, rest) = Squeezed::parse(&bytes, 300).unwrap();
            let mut out = vec![7];
            squeezed.values(width, &mut out).unwrap();
            assert_eq!((&out[1..], rest), (&values[..], &[][..]), "{width}");
            assert!(squeezed.values(width + 1, &mut Vec::new()).is_err());
        }
        assert!(write_values(&[0; 34], 17, &mut Vec::new()).is_err());
        assert!(write_values(&[0; 5], 2, &mut Vec::new()).is_err());
        assert!(write_values(&[], 2, &mut Vec::new()).is_err());
    }

    #[test]
    fn the_number_of_numbers_is_held() {
        assert!(write_squeezed(&[], &mut Vec::new()).is_err());
        assert!(write_squeezed(&[0; 1_025], &mut Vec::new()).is_err());
        let bytes = written(&[1; 5]);
        assert!(Squeezed::parse(&bytes, 0).is_err());
        assert!(Squeezed::parse(&bytes, 1_025).is_err());
    }

    #[test]
    fn what_does_not_add_up_is_refused() {
        // Two planes: one a frame, one stored.
        let numbers: Vec<u64> = mixed(1_024, 8).iter().map(|&n| n | 0x700).collect();
        let bytes = written(&numbers);
        assert_eq!(bytes[..2], [2, PLANES]);
        let read = |bytes: &[u8]| {
            let mut out = [0; SLOTS];
            Squeezed::parse(bytes, 1_024).and_then(|(squeezed, _)| squeezed.unpack(&mut out))
        };
        assert_eq!(read(&bytes), Ok(()));
        for cut in 0..bytes.len() {
            let result = read(&bytes[..cut]);
            assert!(matches!(result, Err(Error::Corrupt { .. })), "{cut}");
        }
        let changed = |at: usize, value: u8| {
            let mut bad = bytes.clone();
            bad[at] = value;
            read(&bad).unwrap_err()
        };
        // Nine planes; a part above 1,024 bytes; a frame that is one byte short.
        let short_frame = bytes[4].wrapping_sub(1);
        for (at, value) in [(0, 9), (3, 0xFF), (4, short_frame)] {
            let error = changed(at, value);
            assert!(matches!(error, Error::Corrupt { .. }), "{at}: {error}");
        }
        assert!(matches!(changed(1, 2), Error::NotSupported(_)));
        // Whole numbers of no bytes, and of more than a number has.
        for width in [0, 9, 17] {
            let result = read(&[width, WHOLE, 0, 0]);
            assert!(matches!(result, Err(Error::Corrupt { .. })), "{width}");
        }
    }
}
