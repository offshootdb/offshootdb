//! Every version of the UTF-8 check equals the standard library's.
//!
//! Each slice ends where its allocation ends, so that Miri and AddressSanitizer see any read
//! past it.

use kernels::utf8;
use testkit::{TestRng, for_each_seed};

const LONGEST: usize = 2100;

fn check(bytes: &[u8]) -> bool {
    let want = std::str::from_utf8(bytes).is_ok();
    for version in utf8::versions() {
        let (name, len) = (version.name(), bytes.len());
        assert_eq!(
            version.is_utf8(bytes),
            want,
            "{name}: {len} bytes, {bytes:X?}"
        );
    }
    want
}

/// Letters of 1 to 4 bytes, those of one length more often than the others.
fn text(rng: &mut TestRng, len: usize) -> String {
    let often = rng.below(4);
    let mut text = String::new();
    while text.len() < len {
        let kind = if rng.below(4) > 0 {
            often
        } else {
            rng.below(4)
        };
        let (from, to) = [
            (0, 0x80),
            (0x80, 0x800),
            (0x800, 0x1_0000),
            (0x1_0000, 0x11_0000),
        ][kind as usize];
        // None for half of a UTF-16 pair.
        text.extend(char::from_u32(rng.range(from, to) as u32));
    }
    text
}

#[test]
fn utf8_equals_the_library_at_every_length() {
    let mut rng = TestRng::new(1);
    let text = text(&mut rng, LONGEST + 4);
    let bytes = text.as_bytes();
    let lengths: Vec<usize> = if cfg!(miri) {
        (60..=70).chain([128, 129]).collect()
    } else {
        (0..=LONGEST).collect()
    };
    // Most of them cut a letter in half at one end or the other.
    for len in lengths {
        let cut: Box<[u8]> = bytes[..len].into();
        assert_eq!(check(&cut), text.is_char_boundary(len));
        let cut: Box<[u8]> = bytes[bytes.len() - len..].into();
        check(&cut);
    }
}

#[test]
fn utf8_equals_the_library_at_every_alignment() {
    let mut rng = TestRng::new(2);
    let text = text(&mut rng, 300);
    for shift in 0..if cfg!(miri) { 4 } else { 64 } {
        let mut moved = vec![0xFF; shift];
        moved.extend_from_slice(text.as_bytes());
        assert!(check(&moved[shift..]));
    }
}

#[test]
fn utf8_equals_the_library_on_damaged_text() {
    for_each_seed(if cfg!(miri) { 1 } else { 4 }, |seed| {
        let mut rng = TestRng::new(seed);
        for _ in 0..if cfg!(miri) { 20 } else { 3_000 } {
            let len = rng.range(1, 400) as usize;
            let mut bytes = text(&mut rng, len).into_bytes();
            assert!(check(&bytes));
            // One to three bytes changed, taken out or put in.
            for _ in 0..rng.range(1, 4) {
                let at = rng.below(bytes.len() as u64) as usize;
                match rng.below(4) {
                    0 => bytes[at] ^= 1 << rng.below(8),
                    1 => bytes[at] = rng.below(256) as u8,
                    2 => bytes.insert(at, rng.range(0x80, 0x100) as u8),
                    _ if bytes.len() > 1 => {
                        bytes.remove(at);
                    }
                    _ => {}
                }
            }
            check(&bytes);
        }
    });
}
