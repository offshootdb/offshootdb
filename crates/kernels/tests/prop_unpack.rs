//! Every version of the unpack kernel equals the plain loop of M03-S3, which is copied here so
//! that it stays what it was.

use base::{Error, Result};
use kernels::unpack::{self, Lane, VALUES};
use testkit::{TestRng, for_each_seed};

/// Byte alignments of the input, past a multiple of 64.
const ALIGNMENTS: usize = 64;

/// The loop of M03-S3, one number at a time: what every version must equal.
fn reference_unpack<L: Lane>(width: u8, reference: L, packed: &[u8]) -> [L; VALUES] {
    let mut out = [L::default(); VALUES];
    if width == 0 {
        out.fill(reference);
        return out;
    }
    let t = usize::from(L::BITS);
    let lanes = VALUES / t;
    let width = usize::from(width);
    let mask = u64::MAX >> (64 - width);
    for (i, number) in out.iter_mut().enumerate() {
        let (lane, row) = (i % lanes, i / lanes);
        let (word, shift) = (row * width / t, row * width % t);
        let mut x = read::<L>(packed, word * lanes + lane) >> shift;
        if shift + width > t {
            x |= read::<L>(packed, (word + 1) * lanes + lane) << (t - shift);
        }
        *number = reference.wrapping_add(L::from_u64(x & mask));
    }
    out
}

/// Word `index` of the T-bit little-endian words.
fn read<L: Lane>(bytes: &[u8], index: usize) -> u64 {
    let size = usize::from(L::BITS / 8);
    let mut word = [0; 8];
    word[..size].copy_from_slice(&bytes[index * size..][..size]);
    u64::from_le_bytes(word)
}

/// Every width, or under Miri, which interprets every step, the ones where the handling of a word
/// changes.
fn widths<L: Lane>() -> Vec<u8> {
    if cfg!(miri) {
        vec![0, 1, 7, L::BITS / 2, L::BITS - 1, L::BITS]
    } else {
        (0..=L::BITS).collect()
    }
}

fn alignments() -> Vec<usize> {
    if cfg!(miri) {
        vec![0, 1, 63]
    } else {
        (0..ALIGNMENTS).collect()
    }
}

fn seeds() -> u64 {
    if cfg!(miri) { 1 } else { 2 }
}

fn every_width_at_every_alignment<L: Lane>() {
    let size = usize::from(L::BITS / 8);
    for_each_seed(seeds(), |seed| {
        let mut rng = TestRng::new(seed);
        // Room to start the input at any alignment, and the output at any element of 64 bytes.
        let mut buffer = vec![0u8; unpack::packed_bytes(L::BITS) + 2 * ALIGNMENTS];
        let start = buffer.as_ptr().align_offset(ALIGNMENTS);
        let mut slots = vec![L::default(); VALUES + ALIGNMENTS / size];
        for width in widths::<L>() {
            let bytes = rng.bytes(unpack::packed_bytes(width));
            let reference = L::from_u64(rng.next_u64());
            let want = reference_unpack(width, reference, &bytes);
            // A copy that ends where its allocation ends, so that a read past it is seen.
            let exact: Box<[u8]> = bytes.as_slice().into();
            for version in unpack::versions() {
                let mut out = [L::default(); VALUES];
                version.unpack(width, reference, &exact, &mut out).unwrap();
                assert_eq!(out, want, "{} width {width}", version.name());
            }
            for align in alignments() {
                let input = &mut buffer[start + align..][..bytes.len()];
                input.copy_from_slice(&bytes);
                let out: &mut [L; VALUES] =
                    (&mut slots[align / size..][..VALUES]).try_into().unwrap();
                for version in unpack::versions() {
                    out.fill(L::default());
                    version.unpack(width, reference, input, out).unwrap();
                    assert!(
                        *out == want,
                        "{} width {width} alignment {align}",
                        version.name()
                    );
                }
            }
        }
    });
}

#[test]
fn unpack_u16_equals_the_plain_loop_at_every_width_and_alignment() {
    every_width_at_every_alignment::<u16>();
}

#[test]
fn unpack_u32_equals_the_plain_loop_at_every_width_and_alignment() {
    every_width_at_every_alignment::<u32>();
}

#[test]
fn unpack_u64_equals_the_plain_loop_at_every_width_and_alignment() {
    every_width_at_every_alignment::<u64>();
}

fn invalid(result: Result<()>) -> bool {
    matches!(result, Err(Error::InvalidArgument(_)))
}

fn a_short_slice_is_refused<L: Lane>() {
    let mut out = [L::default(); VALUES];
    for version in unpack::versions() {
        for width in 1..=L::BITS {
            let short = vec![0; unpack::packed_bytes(width) - 1];
            let result = version.unpack(width, L::default(), &short, &mut out);
            assert!(invalid(result), "{} width {width}", version.name());
        }
        let long = vec![0; unpack::packed_bytes(L::BITS) + 128];
        let result = version.unpack(L::BITS + 1, L::default(), &long, &mut out);
        assert!(invalid(result), "{} too wide", version.name());
    }
}

#[test]
fn unpack_refuses_a_slice_one_byte_short_and_a_width_over_the_lane() {
    a_short_slice_is_refused::<u16>();
    a_short_slice_is_refused::<u32>();
    a_short_slice_is_refused::<u64>();
}

fn pack_comes_back<L: Lane>() {
    for_each_seed(seeds(), |seed| {
        let mut rng = TestRng::new(seed);
        for width in widths::<L>() {
            let mask = u64::MAX.checked_shr(64 - u32::from(width)).unwrap_or(0);
            let values: [L; VALUES] = std::array::from_fn(|_| L::from_u64(rng.next_u64() & mask));
            let mut packed = vec![0; unpack::packed_bytes(width)];
            unpack::pack(width, &values, &mut packed).unwrap();
            let reference = L::from_u64(rng.next_u64());
            let moved = values.map(|value| reference.wrapping_add(value));
            for version in unpack::versions() {
                let mut out = [L::default(); VALUES];
                version
                    .unpack(width, L::default(), &packed, &mut out)
                    .unwrap();
                assert_eq!(out, values, "{} width {width}", version.name());
                version.unpack(width, reference, &packed, &mut out).unwrap();
                assert_eq!(out, moved, "{} width {width}", version.name());
            }
        }
    });
}

#[test]
fn unpack_gives_back_what_pack_packed() {
    pack_comes_back::<u16>();
    pack_comes_back::<u32>();
    pack_comes_back::<u64>();
}
