//! The plain loop of the checksum equals the crate `crc32c`, which uses the CPU's instruction,
//! on every length and alignment, and both go on from a seed wherever the input is split.

use kernels::crc::{Table, versions};
use testkit::{TestRng, for_each_seed};

/// The longest input (contracts A7).
const MAX_LEN: usize = 2_100;
/// The alignments are 0 to 63.
const ALIGNMENTS: usize = 64;

/// Bytes at an address that is a multiple of 64.
#[repr(C, align(64))]
struct Aligned([u8; ALIGNMENTS + MAX_LEN]);

impl Aligned {
    fn random(rng: &mut TestRng) -> Aligned {
        let mut aligned = Aligned([0; ALIGNMENTS + MAX_LEN]);
        aligned.0.copy_from_slice(&rng.bytes(ALIGNMENTS + MAX_LEN));
        aligned
    }
}

fn plain_and_library() -> (Table, Table) {
    let all = versions();
    assert_eq!(all[0].name(), "scalar");
    assert_eq!(all[1].name(), "crc32c");
    (all[0], all[1])
}

/// Every number of a range, or under Miri, which interprets each step, a few around the sizes
/// where the loop changes.
fn sampled(all: std::ops::RangeInclusive<usize>, few: &[usize]) -> Vec<usize> {
    if cfg!(miri) {
        few.to_vec()
    } else {
        all.collect()
    }
}

#[test]
fn crc_scalar_equals_the_library_at_every_length_and_alignment() {
    let lengths = sampled(0..=MAX_LEN, &[0, 1, 7, 8, 9, 15, 16, 17, 64, MAX_LEN]);
    let starts = sampled(0..=ALIGNMENTS - 1, &[0, 1, 7, 8, 63]);
    let (scalar, library) = plain_and_library();
    for_each_seed(1, |seed| {
        let mut rng = TestRng::new(seed);
        let buffer = Aligned::random(&mut rng);
        for &len in &lengths {
            for &start in &starts {
                let bytes = &buffer.0[start..start + len];
                let before = rng.next_u64() as u32;
                assert_eq!(
                    scalar.crc32c(before, bytes),
                    library.crc32c(before, bytes),
                    "{len} bytes at alignment {start}, going on from {before:#010x}"
                );
            }
        }
    });
}

#[test]
fn crc_of_two_parts_is_that_of_the_whole_wherever_the_cut_is() {
    // Every length up to a few steps of eight bytes, and the longest.
    let mut lengths = sampled(0..=80, &[0, 1, 8, 9, 17]);
    lengths.push(MAX_LEN);
    let (scalar, library) = plain_and_library();
    for_each_seed(3, |seed| {
        let mut rng = TestRng::new(seed);
        let buffer = Aligned::random(&mut rng);
        for &len in &lengths {
            let start = rng.below(ALIGNMENTS as u64) as usize;
            let bytes = &buffer.0[start..start + len];
            let before = rng.next_u64() as u32;
            let whole = library.crc32c(before, bytes);
            let step = if cfg!(miri) && len == MAX_LEN { 97 } else { 1 };
            for cut in (0..=len).step_by(step) {
                let (first, rest) = bytes.split_at(cut);
                // Either version may go on from the other's answer.
                for (one, two) in [(scalar, scalar), (scalar, library), (library, scalar)] {
                    assert_eq!(
                        two.crc32c(one.crc32c(before, first), rest),
                        whole,
                        "{len} bytes cut at {cut}: {} then {}",
                        one.name(),
                        two.name()
                    );
                }
            }
        }
    });
}

/// A version of its own, where this machine has one, against the crate.
#[test]
fn crc_other_versions_equal_the_library_at_every_length_and_alignment() {
    let (_, library) = plain_and_library();
    for_each_seed(1, |seed| {
        let mut rng = TestRng::new(seed);
        let buffer = Aligned::random(&mut rng);
        let long = rng.bytes(100_000);
        for version in versions().split_off(2) {
            for len in 0..=MAX_LEN {
                for start in 0..ALIGNMENTS {
                    let bytes = &buffer.0[start..start + len];
                    let before = rng.next_u64() as u32;
                    assert_eq!(
                        version.crc32c(before, bytes),
                        library.crc32c(before, bytes),
                        "{}: {len} bytes at alignment {start}, going on from {before:#010x}",
                        version.name()
                    );
                }
            }
            // As long as a block and longer.
            for _ in 0..200 {
                let from = rng.below(50_000) as usize;
                let bytes = &long[from..][..rng.below(50_000) as usize];
                let before = rng.next_u64() as u32;
                assert_eq!(
                    version.crc32c(before, bytes),
                    library.crc32c(before, bytes),
                    "{}: {} bytes from {from}, going on from {before:#010x}",
                    version.name(),
                    bytes.len()
                );
            }
        }
    });
}
