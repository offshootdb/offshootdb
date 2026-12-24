//! The random numbers of every generator.
//!
//! The same seed gives the same data on every platform. So no file of this crate may call `ln`,
//! `exp`, `powf`, `sin` or any other function whose result depends on the system's maths library.
//! On floats only `+ - * /` and `sqrt` are allowed: IEEE 754 fixes their results.

use crate::fingerprint::fnv1a;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng as _, SeedableRng as _};

/// ChaCha with 8 rounds. Its output does not depend on the platform.
pub struct DataRng(ChaCha8Rng);

impl DataRng {
    /// The numbers of part `part` of what `label` names, under this seed. Another seed, label or
    /// part gives other numbers, so a part can be made without the parts before it.
    pub fn new(seed: u64, label: &str, part: u64) -> DataRng {
        let words = [seed, fnv1a(label.as_bytes()), part, 0];
        let mut key = [0; 32];
        for (bytes, word) in key.as_chunks_mut::<8>().0.iter_mut().zip(words) {
            *bytes = word.to_le_bytes();
        }
        DataRng(ChaCha8Rng::from_seed(key))
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0.next_u64()
    }

    /// A number below `n`, each as likely as the others.
    ///
    /// # Panics
    ///
    /// When `n` is 0.
    pub fn below(&mut self, n: u64) -> u64 {
        assert!(n > 0, "no number is below 0");
        // Lemire, "Fast Random Integer Generation in an Interval", 2019: the high half of a
        // product is the number, and the few low halves that would favour some are drawn again.
        let mut product = u128::from(self.next_u64()) * u128::from(n);
        if (product as u64) < n {
            let unfair = n.wrapping_neg() % n;
            while (product as u64) < unfair {
                product = u128::from(self.next_u64()) * u128::from(n);
            }
        }
        (product >> 64) as u64
    }

    /// True `num` times in `den`.
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.below(den) < num
    }

    /// One of the items.
    ///
    /// # Panics
    ///
    /// When there is none.
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len() as u64) as usize]
    }
}
