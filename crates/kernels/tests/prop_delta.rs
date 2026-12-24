//! Every version of the delta kernel equals the plain loop of M03-S3, which is copied here so
//! that it stays what it was.

use base::Error;
use kernels::delta;
use kernels::unpack::{Lane, VALUES};
use testkit::{TestRng, for_each_seed};

/// The loop of M03-S3, one lane after another: what every version must equal.
fn reference_undelta<L: Lane>(bases: &[L], deltas: &[L; VALUES]) -> [L; VALUES] {
    let mut out = [L::default(); VALUES];
    let t = usize::from(L::BITS);
    let lanes = VALUES / t;
    for ((lane, &base), values) in bases.iter().enumerate().zip(out.chunks_exact_mut(t)) {
        let mut value = base;
        for (row, slot) in values.iter_mut().enumerate() {
            value = value.wrapping_add(deltas[row * lanes + lane]);
            *slot = value;
        }
    }
    out
}

/// Numbers that wrap often: all their bits, the ends of the type, and small steps.
fn number<L: Lane>(rng: &mut TestRng) -> L {
    L::from_u64(match rng.below(4) {
        0 => rng.next_u64(),
        1 => u64::MAX - rng.below(3),
        2 => 1u64 << (L::BITS - 1),
        _ => rng.below(5),
    })
}

/// Bases and deltas at every element of 64 bytes, so that every alignment of the type is met.
fn equals_the_plain_loop<L: Lane>() {
    let lanes = VALUES / usize::from(L::BITS);
    let offsets = 64 / usize::from(L::BITS / 8);
    for_each_seed(if cfg!(miri) { 1 } else { 4 }, |seed| {
        let mut rng = TestRng::new(seed);
        let step = if cfg!(miri) { offsets / 2 + 1 } else { 1 };
        for offset in (0..offsets).step_by(step) {
            let bases: Vec<L> = (0..offset + lanes).map(|_| number(&mut rng)).collect();
            let bases = &bases[offset..];
            let deltas: Vec<L> = (0..offset + VALUES).map(|_| number(&mut rng)).collect();
            let deltas: &[L; VALUES] = deltas[offset..].try_into().unwrap();
            let want = reference_undelta(bases, deltas);
            let mut slots = vec![L::default(); offset + VALUES];
            let out: &mut [L; VALUES] = (&mut slots[offset..]).try_into().unwrap();
            for version in delta::versions() {
                out.fill(L::default());
                version.undelta(bases, deltas, out).unwrap();
                assert!(*out == want, "{} offset {offset}", version.name());
            }
        }
    });
}

#[test]
fn delta_u16_equals_the_plain_loop() {
    equals_the_plain_loop::<u16>();
}

#[test]
fn delta_u32_equals_the_plain_loop() {
    equals_the_plain_loop::<u32>();
}

#[test]
fn delta_u64_equals_the_plain_loop() {
    equals_the_plain_loop::<u64>();
}

fn a_wrong_number_of_bases_is_refused<L: Lane>() {
    let lanes = VALUES / usize::from(L::BITS);
    let deltas = [L::default(); VALUES];
    for version in delta::versions() {
        for count in [0, 1, lanes - 1, lanes + 1, 2 * lanes, VALUES] {
            let mut out = [L::default(); VALUES];
            let result = version.undelta(&vec![L::default(); count], &deltas, &mut out);
            assert!(
                matches!(result, Err(Error::InvalidArgument(_))),
                "{} {count} bases",
                version.name()
            );
        }
    }
}

#[test]
fn delta_refuses_a_wrong_number_of_bases() {
    a_wrong_number_of_bases_is_refused::<u16>();
    a_wrong_number_of_bases_is_refused::<u32>();
    a_wrong_number_of_bases_is_refused::<u64>();
}
