//! Patch lists (`docs/format.md` 6.2): the patches of a packed batch and the exceptions of
//! encodings 12 and 13. The positions come first as u16, rising, then on the next multiple of 8
//! the values, of 2, 4 or 8 bytes each. A list of none has no bytes at all.

use crate::block::{corrupt, round8};
use base::{Error, Result};

/// Positions are below this.
const POSITIONS: usize = base::BATCH_ROWS;

/// The bytes of a list of `count` patches with values of `value_bytes` bytes.
pub const fn patches_len(count: usize, value_bytes: usize) -> usize {
    if count == 0 {
        0
    } else {
        round8(2 * count) + count * value_bytes
    }
}

fn check_value_bytes(value_bytes: usize) -> Result<()> {
    if matches!(value_bytes, 2 | 4 | 8) {
        Ok(())
    } else {
        Err(Error::InvalidArgument(format!(
            "patch values of {value_bytes} bytes"
        )))
    }
}

/// Appends the list of `patches`, each a position and a value of which the low `value_bytes`
/// bytes are written. Positions that do not rise or reach 1,024 are `InvalidArgument`, and
/// nothing is written.
pub fn write_patches(patches: &[(u16, u64)], value_bytes: usize, out: &mut Vec<u8>) -> Result<()> {
    check_value_bytes(value_bytes)?;
    let rising = patches.windows(2).all(|pair| {
        let &[(before, _), (after, _)] = pair else {
            return false;
        };
        before < after
    });
    let in_range = patches
        .last()
        .is_none_or(|&(position, _)| usize::from(position) < POSITIONS);
    if !rising || !in_range {
        return Err(Error::InvalidArgument(
            "patch positions must rise and stay under 1,024".into(),
        ));
    }
    if patches.is_empty() {
        return Ok(());
    }
    let start = out.len();
    for &(position, _) in patches {
        out.extend_from_slice(&position.to_le_bytes());
    }
    out.resize(start + round8(2 * patches.len()), 0);
    for &(_, value) in patches {
        let bytes = value.to_le_bytes();
        out.extend(bytes.iter().take(value_bytes));
    }
    Ok(())
}

/// A patch list that has been checked: its length, and positions that rise and stay under 1,024.
#[derive(Clone, Copy, Debug)]
pub struct Patches<'a> {
    positions: &'a [[u8; 2]],
    values: &'a [u8],
    value_bytes: usize,
}

impl<'a> Patches<'a> {
    /// Reads a list of `count` patches from the start of `bytes`, which may go on behind it.
    /// Errors count their offset from the start of the list.
    #[inline]
    pub fn parse(bytes: &'a [u8], count: usize, value_bytes: usize) -> Result<Patches<'a>> {
        check_value_bytes(value_bytes)?;
        if count > POSITIONS {
            return Err(corrupt("more than 1,024 patches", 0));
        }
        let short = || corrupt("a patch list past its end", bytes.len() as u64);
        let values_at = if count == 0 { 0 } else { round8(2 * count) };
        let list = bytes
            .get(..patches_len(count, value_bytes))
            .ok_or_else(short)?;
        let positions = list.get(..2 * count).ok_or_else(short)?.as_chunks().0;
        let values = list.get(values_at..).ok_or_else(short)?;
        if let Some(index) = wrong_position(positions) {
            return Err(corrupt(
                "patch positions that do not rise or reach 1,024",
                2 * index as u64,
            ));
        }
        Ok(Patches {
            positions,
            values,
            value_bytes,
        })
    }

    pub fn len(&self) -> usize {
        self.positions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    /// The bytes of the list.
    pub fn encoded_len(&self) -> usize {
        patches_len(self.len(), self.value_bytes)
    }

    /// Each position with its value, in the order of the positions.
    pub fn iter(&self) -> impl Iterator<Item = (usize, u64)> + 'a {
        let positions = self.positions.iter();
        let values = self.values.chunks_exact(self.value_bytes);
        positions
            .zip(values)
            .map(|(&position, value)| (usize::from(u16::from_le_bytes(position)), little(value)))
    }

    /// The value at a position, found by halving, or `None` when it is not patched.
    pub fn get(&self, position: usize) -> Option<u64> {
        let position = u16::try_from(position).ok()?;
        let index = self
            .positions
            .binary_search_by_key(&position, |&p| u16::from_le_bytes(p))
            .ok()?;
        self.values
            .chunks_exact(self.value_bytes)
            .nth(index)
            .map(little)
    }
}

/// The first position that is not above the one before it, or not under 1,024.
fn wrong_position(positions: &[[u8; 2]]) -> Option<usize> {
    let position = |bytes: &[u8; 2]| u16::from_le_bytes(*bytes);
    let falls = |(before, after): (&[u8; 2], &[u8; 2])| position(before) >= position(after);
    let pairs = || positions.iter().zip(positions.iter().skip(1));
    // All of them without a branch, which wide loops do. As they rise, the last is the highest.
    let wrong = pairs().fold(false, |wrong, pair| wrong | falls(pair));
    let past = |bytes: &[u8; 2]| usize::from(position(bytes)) >= POSITIONS;
    if !wrong && !positions.last().is_some_and(past) {
        return None;
    }
    let fall = pairs().position(falls).map(|index| index + 1);
    let past = positions.iter().position(past);
    fall.into_iter().chain(past).min()
}

/// Up to eight little-endian bytes as a number.
fn little(bytes: &[u8]) -> u64 {
    // The three widths that a patch can have, each in one load.
    match *bytes {
        [a, b] => u16::from_le_bytes([a, b]).into(),
        [a, b, c, d] => u32::from_le_bytes([a, b, c, d]).into(),
        [a, b, c, d, e, f, g, h] => u64::from_le_bytes([a, b, c, d, e, f, g, h]),
        _ => bytes
            .iter()
            .rev()
            .fold(0, |number, &byte| number << 8 | u64::from(byte)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use testkit::{TestRng, for_each_seed};

    #[test]
    fn a_list_is_positions_padding_and_values() {
        let patches = [(1, 7), (700, 1_000_000)];
        let mut out = vec![0xEE];
        write_patches(&patches, 4, &mut out).unwrap();
        assert_eq!(
            out,
            [
                0xEE, 1, 0, 0xBC, 2, 0, 0, 0, 0, 7, 0, 0, 0, 0x40, 0x42, 0x0F, 0
            ]
        );
        let list = &out[1..];
        assert_eq!(patches_len(2, 4), list.len());
        let parsed = Patches::parse(list, 2, 4).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed.encoded_len(), list.len());
        let read: Vec<(usize, u64)> = parsed.iter().collect();
        assert_eq!(read, [(1, 7), (700, 1_000_000)]);
        assert_eq!(parsed.get(700), Some(1_000_000));
        assert_eq!(parsed.get(2), None);
        assert_eq!(parsed.get(70_000), None);
    }

    #[test]
    fn a_list_of_none_has_no_bytes() {
        let mut out = Vec::new();
        write_patches(&[], 8, &mut out).unwrap();
        assert_eq!(out, []);
        let parsed = Patches::parse(&[], 0, 8).unwrap();
        assert!(parsed.is_empty());
        assert_eq!((parsed.encoded_len(), parsed.iter().count()), (0, 0));
    }

    /// The rule read one position after the other, as `docs/format.md` 6 says it.
    fn wrong_one_by_one(positions: &[u16]) -> Option<usize> {
        let mut before = None;
        for (index, &position) in positions.iter().enumerate() {
            if usize::from(position) >= POSITIONS || before.is_some_and(|b| b >= position) {
                return Some(index);
            }
            before = Some(position);
        }
        None
    }

    #[test]
    fn the_first_wrong_position_is_the_one_that_is_named() {
        for_each_seed(200, |seed| {
            let mut rng = TestRng::new(seed);
            let len = rng.below(100) as usize;
            let mut positions: Vec<u16> = (0..len).map(|_| rng.below(1_024) as u16).collect();
            positions.sort_unstable();
            positions.dedup();
            // None wrong, then one or two: an equal or a lower one, and one past the last slot.
            for _ in 0..3 {
                let bytes: Vec<[u8; 2]> = positions.iter().map(|p| p.to_le_bytes()).collect();
                assert_eq!(wrong_position(&bytes), wrong_one_by_one(&positions));
                let at = rng.below(positions.len().max(1) as u64) as usize;
                if let Some(position) = positions.get_mut(at) {
                    *position = rng.below(1_100) as u16;
                }
            }
        });
    }

    #[test]
    fn values_of_every_width_are_read_whole() {
        for (width, value) in [(2, 0xFEDC), (4, 0xFEDC_BA98), (8, 0xFEDC_BA98_7654_3210)] {
            let mut out = Vec::new();
            write_patches(&[(3, value), (9, 1)], width, &mut out).unwrap();
            let parsed = Patches::parse(&out, 2, width).unwrap();
            assert_eq!(parsed.iter().collect::<Vec<_>>(), [(3, value), (9, 1)]);
            assert_eq!(parsed.get(3), Some(value));
        }
    }

    #[test]
    fn bad_lists_are_refused_both_ways() {
        let mut out = Vec::new();
        for patches in [vec![(2, 0), (2, 0)], vec![(3, 0), (2, 0)], vec![(1_024, 0)]] {
            assert!(write_patches(&patches, 2, &mut out).is_err(), "{patches:?}");
        }
        assert!(write_patches(&[(0, 0)], 3, &mut out).is_err());
        assert_eq!(out, []);

        write_patches(&[(0, 1), (1_023, 2)], 2, &mut out).unwrap();
        assert!(Patches::parse(&out, 2, 2).is_ok());
        for cut in 0..out.len() {
            assert!(Patches::parse(&out[..cut], 2, 2).is_err(), "cut at {cut}");
        }
        assert!(Patches::parse(&out, 1_025, 2).is_err());
        for (at, value) in [(2, [0, 0]), (2, [0, 4])] {
            let mut bad = out.clone();
            bad[at..at + 2].copy_from_slice(&value);
            assert!(
                matches!(Patches::parse(&bad, 2, 2), Err(Error::Corrupt { .. })),
                "{value:?}"
            );
        }
    }
}
