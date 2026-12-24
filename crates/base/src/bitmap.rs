//! One bit per row: 1 means the value is present.
//!
//! The bits are in `u64` words, lowest bit first. Unused bits of the last word are zero.

use crate::error::{Error, Result};

const WORD_BITS: usize = 64;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bitmap {
    words: Vec<u64>,
    len: usize,
}

impl Bitmap {
    pub fn new() -> Bitmap {
        Bitmap::default()
    }

    /// `len` bits, all present or all absent.
    pub fn filled(len: usize, present: bool) -> Bitmap {
        let fill = if present { u64::MAX } else { 0 };
        let mut words = vec![fill; len.div_ceil(WORD_BITS)];
        if let Some(last) = words.last_mut() {
            *last &= used_bits(len);
        }
        Bitmap { words, len }
    }

    /// A bitmap of `len` bits from its words. A wrong number of words, or a bit set past `len`,
    /// is `InvalidArgument`.
    pub fn from_words(words: Vec<u64>, len: usize) -> Result<Bitmap> {
        let stray = words.last().is_some_and(|w| w & !used_bits(len) != 0);
        if words.len() != len.div_ceil(WORD_BITS) || stray {
            return Err(Error::InvalidArgument(format!(
                "these words are not a bitmap of {len} bits"
            )));
        }
        Ok(Bitmap { words, len })
    }

    /// The number of bits.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Whether the bit is set. False past the end.
    pub fn get(&self, index: usize) -> bool {
        index < self.len
            && self
                .words
                .get(index / WORD_BITS)
                .is_some_and(|w| w >> (index % WORD_BITS) & 1 == 1)
    }

    pub fn set(&mut self, index: usize, present: bool) -> Result<()> {
        let word = self.words.get_mut(index / WORD_BITS);
        let Some(word) = word.filter(|_| index < self.len) else {
            return Err(Error::InvalidArgument(format!(
                "bit {index} is past the {} bits",
                self.len
            )));
        };
        let mask = 1 << (index % WORD_BITS);
        if present {
            *word |= mask;
        } else {
            *word &= !mask;
        }
        Ok(())
    }

    pub fn push(&mut self, present: bool) {
        let bit = self.len % WORD_BITS;
        if bit == 0 {
            self.words.push(0);
        }
        if let Some(last) = self.words.last_mut() {
            *last |= u64::from(present) << bit;
        }
        self.len += 1;
    }

    pub fn clear(&mut self) {
        self.words.clear();
        self.len = 0;
    }

    /// The number of set bits.
    pub fn count_present(&self) -> usize {
        self.words.iter().map(|w| w.count_ones() as usize).sum()
    }

    pub fn words(&self) -> &[u64] {
        &self.words
    }

    pub fn heap_bytes(&self) -> usize {
        self.words.capacity() * size_of::<u64>()
    }
}

/// The bits of the last word that a bitmap of `len` bits uses.
fn used_bits(len: usize) -> u64 {
    match len % WORD_BITS {
        0 => u64::MAX,
        used => (1 << used) - 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LENGTHS: [usize; 6] = [0, 1, 63, 64, 65, 1_024];

    fn pattern(i: usize) -> bool {
        !i.is_multiple_of(3)
    }

    fn unused_bits_are_zero(map: &Bitmap) {
        assert_eq!(map.words().len(), map.len().div_ceil(64));
        for index in map.len()..map.words().len() * 64 {
            assert_eq!(
                map.words()[index / 64] >> (index % 64) & 1,
                0,
                "bit {index}"
            );
        }
    }

    #[test]
    fn push_and_get_at_word_edges() {
        for len in LENGTHS {
            let mut map = Bitmap::new();
            for i in 0..len {
                map.push(pattern(i));
            }
            assert_eq!(map.len(), len);
            assert_eq!(map.is_empty(), len == 0);
            for i in 0..len {
                assert_eq!(map.get(i), pattern(i), "bit {i} of {len}");
            }
            assert!(!map.get(len), "past the end of {len}");
            assert_eq!(
                map.count_present(),
                (0..len).filter(|i| pattern(*i)).count()
            );
            unused_bits_are_zero(&map);
        }
    }

    #[test]
    fn filled_set_and_from_words_at_word_edges() {
        for len in LENGTHS {
            let mut map = Bitmap::filled(len, true);
            assert_eq!((map.len(), map.count_present()), (len, len));
            unused_bits_are_zero(&map);
            assert_eq!(Bitmap::filled(len, false).count_present(), 0);
            assert_eq!(
                Bitmap::from_words(map.words().to_vec(), len),
                Ok(map.clone())
            );
            assert!(map.set(len, false).is_err(), "set past the end of {len}");
            if len > 0 {
                assert_eq!(map.set(len - 1, false), Ok(()));
                assert!(!map.get(len - 1));
                assert_eq!(map.set(len - 1, true), Ok(()));
                assert!(map.get(len - 1));
            }
            map.clear();
            assert_eq!(map, Bitmap::new());
        }
    }

    #[test]
    fn from_words_refuses_wrong_words() {
        assert!(Bitmap::from_words(vec![], 1).is_err());
        assert!(Bitmap::from_words(vec![0], 0).is_err());
        assert!(Bitmap::from_words(vec![0, 0], 64).is_err());
        assert!(Bitmap::from_words(vec![0b10], 1).is_err());
        assert!(Bitmap::from_words(vec![u64::MAX, 0b10], 65).is_err());
        assert!(Bitmap::from_words(vec![u64::MAX, 1], 65).is_ok());
    }
}
