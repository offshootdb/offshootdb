//! Every version of the lookup of numbers equals the plain one.
//!
//! Each input and output lies in an allocation of its own, so that Miri and AddressSanitizer see an
//! access past it.

use kernels::lookup::{self, Number};
use testkit::{TestRng, for_each_seed};

/// The numbers of entries where the versions change how they work, and some between.
const ENTRIES: [usize; 16] = [
    1, 2, 7, 8, 9, 15, 16, 17, 31, 32, 33, 63, 64, 65, 300, 65_536,
];

/// `count` entries of random bytes behind `skipped` bytes, so that they start at any alignment.
fn entries<const W: usize>(rng: &mut TestRng, count: usize, skipped: usize) -> Vec<u8> {
    rng.bytes(skipped + count * W)
}

fn check<const W: usize, T: Number<W>>(
    entries: &[[u8; W]],
    codes: &[u16],
    before: usize,
    zero: T,
    bits: impl Fn(T) -> u64,
) {
    let mut want: Option<Vec<u64>> = None;
    for version in lookup::versions() {
        let mut out = vec![zero; before];
        assert_eq!(version.append(entries, codes, &mut out), Ok(()));
        let got: Vec<u64> = out.into_iter().map(&bits).collect();
        let (want, name) = (want.get_or_insert_with(|| got.clone()), version.name());
        assert!(got == *want, "{name}: {} codes", codes.len());
    }
}

/// All four kinds of numbers, from entries that start `skipped` bytes behind an allocation.
fn check_all(rng: &mut TestRng, count: usize, len: usize, before: usize, skipped: usize) {
    let codes: Box<[u16]> = (0..len).map(|_| rng.below(count as u64) as u16).collect();
    let four = entries::<4>(rng, count, skipped);
    let four = four[skipped..].as_chunks().0;
    check(four, &codes, before, 0i32, |n| n as u64);
    check(four, &codes, before, 0f32, |n| n.to_bits().into());
    let eight = entries::<8>(rng, count, skipped);
    let eight = eight[skipped..].as_chunks().0;
    check(eight, &codes, before, 0i64, i64::cast_unsigned);
    check(eight, &codes, before, 0f64, f64::to_bits);
}

#[test]
fn lookup_versions_agree_at_every_length() {
    let mut rng = TestRng::new(1);
    let lengths: Vec<usize> = if cfg!(miri) {
        (0..=17).chain([1_024]).collect()
    } else {
        (0..=2_100).collect()
    };
    for len in lengths {
        let count = [3, 8, 13, 16, 30, 40, 64, 500][rng.below(8) as usize];
        check_all(&mut rng, count, len, 0, 0);
    }
}

#[test]
fn lookup_versions_agree_for_every_number_of_entries() {
    let mut rng = TestRng::new(2);
    let counts = if cfg!(miri) {
        ENTRIES[..15].to_vec()
    } else {
        (1..=140).chain(ENTRIES).collect()
    };
    for count in counts {
        check_all(&mut rng, count, 200, 0, 0);
    }
}

#[test]
fn lookup_versions_agree_at_every_alignment() {
    for_each_seed(if cfg!(miri) { 1 } else { 8 }, |seed| {
        let mut rng = TestRng::new(seed);
        for at in 0..64 {
            let count = ENTRIES[rng.below(15) as usize];
            check_all(&mut rng, count, 100, at, at);
        }
    });
}
