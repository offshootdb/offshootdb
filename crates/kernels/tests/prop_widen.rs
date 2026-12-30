//! Every version of the widening of decimals equals the plain one.
//!
//! Each input and output lies in an allocation of its own, so that Miri and AddressSanitizer see an
//! access past it.

use kernels::widen;
use testkit::{TestRng, for_each_seed};

fn check(rng: &mut TestRng, len: usize, before: usize) {
    let reference = rng.next_u64().cast_signed() >> rng.below(64);
    let bits = rng.below(64);
    let differences: Box<[u64]> = (0..len).map(|_| rng.next_u64() >> bits).collect();
    let mut want: Option<Vec<i128>> = None;
    for version in widen::versions() {
        let mut got = vec![9; before];
        version.append(reference, &differences, &mut got);
        let (want, name) = (want.get_or_insert_with(|| got.clone()), version.name());
        assert!(got == *want, "{name}: {len} differences");
    }
}

#[test]
fn widen_versions_agree_at_every_length() {
    let mut rng = TestRng::new(1);
    let lengths: Vec<usize> = if cfg!(miri) {
        (0..=17).chain([1_024]).collect()
    } else {
        (0..=2_100).collect()
    };
    for len in lengths {
        check(&mut rng, len, 0);
    }
}

#[test]
fn widen_versions_agree_at_every_alignment() {
    for_each_seed(if cfg!(miri) { 1 } else { 8 }, |seed| {
        let mut rng = TestRng::new(seed);
        for before in 0..64 {
            check(&mut rng, 100, before);
        }
    });
}
