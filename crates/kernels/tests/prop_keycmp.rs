//! Every version of the key comparison equals the plain loop of M03-S3, which is copied here so
//! that it stays what it was.
//!
//! Each slice ends where its allocation ends, so that Miri and AddressSanitizer see any read
//! past it. The sweeps over every length use fixed bytes and run once: what the bytes hold does
//! not matter to a prefix, only where they differ, and a debug build reads them one by one.

use kernels::keycmp;
use testkit::{TestRng, for_each_seed};

/// The longest string tested.
const LONGEST: usize = 2100;
/// The first difference is put at every position up to this one.
const EVERY_POSITION: usize = 100;

/// The loop of M03-S3: what every version must equal.
fn reference_common_prefix(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

/// Both ways round, against the plain loop and the order of byte slices.
fn check(a: &[u8], b: &[u8]) {
    let want = reference_common_prefix(a, b);
    for version in keycmp::versions() {
        for (x, y) in [(a, b), (b, a)] {
            assert_eq!(
                version.common_prefix(x, y),
                want,
                "{} lengths {} and {}",
                version.name(),
                x.len(),
                y.len()
            );
            assert_eq!(
                version.compare(x, y),
                x.cmp(y),
                "{} lengths {} and {}, first difference at {want}",
                version.name(),
                x.len(),
                y.len()
            );
        }
    }
}

/// An allocation of exactly these bytes.
fn exact(bytes: &[u8]) -> Box<[u8]> {
    bytes.into()
}

/// Bytes of every value, `len` of them, in an allocation of exactly that size.
fn fixed(len: usize) -> Box<[u8]> {
    (0..len).map(|i| (i * 37 + len) as u8).collect()
}

fn lengths() -> Vec<usize> {
    if cfg!(miri) {
        (0..=65).chain([127, 128, 129, LONGEST]).collect()
    } else {
        (0..=LONGEST).collect()
    }
}

/// `b` is `a` with the byte at `at` changed, by the top bit for one, so that a signed comparison
/// of the two bytes would get the order wrong.
fn check_difference_at(a: &[u8], b: &mut [u8], at: usize) {
    for flip in [0x80, 0x01] {
        b[at] ^= flip;
        check(a, b);
        b[at] ^= flip;
    }
}

#[test]
fn keycmp_finds_every_first_difference_up_to_100() {
    let step = if cfg!(miri) { 17 } else { 1 };
    for len in lengths() {
        let a = fixed(len);
        let mut b = a.clone();
        check(&a, &b);
        for at in (0..len.min(EVERY_POSITION + 1)).step_by(step) {
            b[at] ^= 0x80;
            check(&a, &b);
            b[at] ^= 0x80;
        }
    }
}

/// The last bytes are where a tail shorter than a register is handled. Short strings, which
/// hold every length a tail can have, try 33 last positions, and long ones two.
#[test]
fn keycmp_finds_a_difference_in_the_last_bytes() {
    for len in lengths() {
        let a = fixed(len);
        let mut b = a.clone();
        let last = if cfg!(miri) || len > 3 * EVERY_POSITION {
            2
        } else {
            33
        };
        for at in len.saturating_sub(last)..len {
            check_difference_at(&a, &mut b, at);
        }
    }
}

#[test]
fn keycmp_of_random_strings_that_differ_anywhere() {
    for_each_seed(if cfg!(miri) { 1 } else { 4 }, |seed| {
        let mut rng = TestRng::new(seed);
        for _ in 0..if cfg!(miri) { 8 } else { 100 } {
            let len = rng.range(1, LONGEST as u64 + 1) as usize;
            let a = rng.bytes(len).into_boxed_slice();
            let mut b = a.clone();
            let at = rng.below(len as u64) as usize;
            b[at] ^= rng.range(1, 256) as u8;
            check(&a, &b);
            // Another length as well: the shorter one then ends before or after the difference.
            let other = rng.below(len as u64 + 1) as usize;
            check(&a, &exact(&b[..other]));
        }
    });
}

#[test]
fn keycmp_of_a_string_and_one_that_starts_it() {
    for len in lengths() {
        let long = fixed(len);
        let mut cuts = vec![0, 1.min(len), len.saturating_sub(1), len / 2, len];
        if len <= EVERY_POSITION {
            cuts.extend(0..=len);
        }
        for cut in cuts {
            check(&exact(&long[..cut]), &long);
        }
    }
}

/// The two strings start at any of 64 offsets into their allocations, each its own, and have
/// the lengths at which the tail is read in another way.
#[test]
fn keycmp_at_every_alignment() {
    for_each_seed(1, |seed| {
        let mut rng = TestRng::new(seed);
        let offsets: Vec<usize> = if cfg!(miri) {
            vec![0, 1, 15, 63]
        } else {
            (0..64).collect()
        };
        for &first in &offsets {
            for &second in &offsets {
                for len in [0, 1, 3, 15, 16, 17, 31, 32, 33, 63, 65, 100] {
                    let shared = rng.bytes(len);
                    let mut a = rng.bytes(first);
                    a.extend_from_slice(&shared);
                    let mut b = rng.bytes(second);
                    b.extend_from_slice(&shared);
                    let a = exact(&a);
                    let mut b = exact(&b);
                    check(&a[first..], &b[second..]);
                    if len > 0 {
                        let at = rng.below(len as u64) as usize;
                        b[second + at] ^= rng.range(1, 256) as u8;
                        check(&a[first..], &b[second..]);
                    }
                }
            }
        }
    });
}

#[test]
fn keycmp_of_empty_slices() {
    for other in [&[][..], &[0], &[255; 40]] {
        check(&[], &exact(other));
    }
}
