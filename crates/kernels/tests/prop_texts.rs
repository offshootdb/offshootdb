//! Every version of the gathering of short texts equals the plain one.
//!
//! Each input and output lies in an allocation of its own, so that Miri and AddressSanitizer see an
//! access past it.

use kernels::texts::{self, TEXT_BYTES};
use testkit::{TestRng, for_each_seed};

/// Texts of up to `longest` bytes with their lengths. What stands behind a text is not always zero,
/// and must not come out.
fn some_texts(rng: &mut TestRng, longest: u64) -> (Vec<[u8; TEXT_BYTES]>, Vec<u8>) {
    let count = 1 + rng.below(300) as usize;
    let texts = (0..count).map(|_| {
        let mut text = [0; TEXT_BYTES];
        text.copy_from_slice(&rng.bytes(TEXT_BYTES));
        (text, rng.below(longest + 1) as u8)
    });
    texts.unzip()
}

fn check(texts: &[[u8; TEXT_BYTES]], lens: &[u8], codes: &[u16], before: usize) {
    let mut want: Option<(Vec<u8>, Vec<u32>)> = None;
    for version in texts::versions() {
        let (mut bytes, mut ends) = (vec![9; before], Vec::new());
        let done = version.gather(texts, lens, codes, &mut bytes, &mut ends);
        assert_eq!(done, Ok(()));
        let got = (bytes, ends);
        let (want, name) = (want.get_or_insert_with(|| got.clone()), version.name());
        assert!(got == *want, "{name}: {} codes", codes.len());
    }
}

#[test]
fn texts_versions_agree_at_every_length() {
    let mut rng = TestRng::new(1);
    let (texts, lens) = some_texts(&mut rng, 16);
    let lengths: Vec<usize> = if cfg!(miri) {
        (0..=17).chain([1_024]).collect()
    } else {
        (0..=2_100).collect()
    };
    for len in lengths {
        let code = |_| rng.below(texts.len() as u64) as u16;
        let codes: Box<[u16]> = (0..len).map(code).collect();
        check(&texts, &lens, &codes, 0);
    }
}

#[test]
fn texts_versions_agree_at_every_alignment_and_on_any_lengths() {
    for_each_seed(if cfg!(miri) { 1 } else { 8 }, |seed| {
        let mut rng = TestRng::new(seed);
        for before in 0..64 {
            let longest = [0, 1, 7, 16][rng.below(4) as usize];
            let (texts, lens) = some_texts(&mut rng, longest);
            let code = |_| rng.below(texts.len() as u64) as u16;
            let codes: Box<[u16]> = (0..100).map(code).collect();
            check(&texts, &lens, &codes, before);
        }
    });
}
