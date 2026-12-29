//! Every version of the FSST expansion equals the loop below, which is written from
//! `docs/format.md` 7.9 alone.
//!
//! Codes and output each lie in an allocation of their own, so that Miri and AddressSanitizer see
//! an access past either.

use kernels::fsst::{self, ESCAPE, Symbols};
use testkit::{TestRng, for_each_seed};

/// The most codes of the sweep over every length.
const LONGEST: usize = 2100;

/// The symbols of a table by their code.
type List = Vec<Vec<u8>>;

fn table(list: &List) -> Symbols {
    let (mut words, mut lens) = ([0; 256], [0; 256]);
    for (code, symbol) in list.iter().enumerate() {
        let mut word = [0; 8];
        word[..symbol.len()].copy_from_slice(symbol);
        words[code] = u64::from_le_bytes(word);
        lens[code] = symbol.len() as u8;
    }
    Symbols::new(&words, &lens).unwrap()
}

/// What the values stand for, and where each ends. `None` when the codes are damaged.
fn reference(list: &List, codes: &[u8], lengths: &[u32]) -> Option<(Vec<u8>, Vec<u32>)> {
    let (mut bytes, mut ends, mut rest) = (Vec::new(), Vec::new(), codes);
    for &len in lengths {
        let (value, after) = rest.split_at(len as usize);
        rest = after;
        let mut at = 0;
        while at < value.len() {
            if value[at] == ESCAPE {
                bytes.push(*value.get(at + 1)?);
                at += 2;
            } else {
                bytes.extend_from_slice(list.get(usize::from(value[at]))?);
                at += 1;
            }
        }
        ends.push(bytes.len() as u32);
    }
    Some((bytes, ends))
}

/// Every version against the reference, at exactly the most bytes and at one less.
fn check(list: &List, codes: &[u8], lengths: &[u32]) {
    let symbols = table(list);
    let want = reference(list, codes, lengths);
    for version in fsst::versions() {
        let name = version.name();
        let run = |most| {
            let (mut bytes, mut ends) = (Vec::new(), Vec::new());
            let good = version.expand(&symbols, codes, lengths, most, &mut bytes, &mut ends);
            let good = good.unwrap();
            assert!(good || (bytes.is_empty() && ends.is_empty()), "{name}");
            // What the kernel promises about memory.
            assert!(
                bytes.capacity() <= (8 * codes.len()).min(most + 8192).max(8),
                "{name}"
            );
            good.then_some((bytes, ends))
        };
        let size = want.as_ref().map_or(1 << 20, |(bytes, _)| bytes.len());
        assert!(run(size) == want, "{name}: {} codes", codes.len());
        if want.is_some() && size > 0 {
            assert!(run(size - 1).is_none(), "{name}: over the most");
        }
    }
}

fn symbols(rng: &mut TestRng) -> List {
    let count = 1 + rng.below(255) as usize;
    let symbol = |rng: &mut TestRng| {
        let len = 1 + rng.below(8) as usize;
        rng.bytes(len)
    };
    (0..count).map(|_| symbol(rng)).collect()
}

/// Symbols without a zero byte, as those of text are, which one version has a loop of its own for.
/// They have at most `longest` bytes.
fn text_symbols(rng: &mut TestRng, longest: u64) -> List {
    let count = 1 + rng.below(255) as usize;
    let symbol = |rng: &mut TestRng| {
        let len = 1 + rng.below(longest);
        (0..len).map(|_| 1 + rng.below(255) as u8).collect()
    };
    (0..count).map(|_| symbol(rng)).collect()
}

/// [`value`] without an escape in front of a zero or of 255, which text never has.
fn text_value(rng: &mut TestRng, list: &List, len: usize, every: u64) -> Vec<u8> {
    let mut codes = value(rng, list, len, every);
    let mut at = 0;
    while at < codes.len() {
        if codes[at] == ESCAPE {
            codes[at + 1] = codes[at + 1].clamp(1, 254);
            at += 1;
        }
        at += 1;
    }
    codes
}

/// Codes of the table with an escape in front of about one in `every`, never cut in half.
fn value(rng: &mut TestRng, list: &List, len: usize, every: u64) -> Vec<u8> {
    let mut codes = Vec::with_capacity(len);
    while codes.len() < len {
        if codes.len() + 1 < len && rng.below(every) == 0 {
            // Now and then the byte behind it looks like an escape itself.
            let byte = if rng.below(40) == 0 {
                ESCAPE
            } else {
                rng.below(255) as u8
            };
            codes.extend([ESCAPE, byte]);
        } else {
            codes.push(rng.below(list.len() as u64) as u8);
        }
    }
    codes
}

#[test]
fn fsst_equals_the_reference_at_every_length() {
    let mut rng = TestRng::new(1);
    let list = symbols(&mut rng);
    let lengths: Vec<usize> = if cfg!(miri) {
        (0..=33).chain([1023, 1024, 1025, 2048, 2051]).collect()
    } else {
        (0..=LONGEST).collect()
    };
    for len in lengths {
        let codes = value(&mut rng, &list, len, 7).into_boxed_slice();
        check(&list, &codes, &[len as u32]);
    }
}

#[test]
fn fsst_equals_the_reference_on_text_at_every_length() {
    let mut rng = TestRng::new(5);
    let lengths: Vec<usize> = if cfg!(miri) {
        (255..=258).chain([1023, 1025, 2051]).collect()
    } else {
        (0..=LONGEST).collect()
    };
    for len in lengths {
        // Without escapes, with some, and at every place where 64 codes end.
        let longest = [2, 8][len % 2];
        let list = text_symbols(&mut rng, longest);
        let every = [u64::MAX, 300, 7][len % 3];
        let codes = text_value(&mut rng, &list, len, every).into_boxed_slice();
        check(&list, &codes, &[len as u32]);
    }
}

#[test]
fn fsst_equals_the_reference_on_many_texts() {
    for_each_seed(if cfg!(miri) { 1 } else { 4 }, |seed| {
        let mut rng = TestRng::new(seed);
        for _ in 0..if cfg!(miri) { 2 } else { 40 } {
            // Symbols of one length after those of another, so that the output of eight codes is now
            // short and now long.
            let longest = 1 + rng.below(8);
            let list = text_symbols(&mut rng, longest);
            let every = [u64::MAX, 1_000, 7, 1][rng.below(4) as usize];
            let longest = [1, 12, 300, 3_000][rng.below(4) as usize];
            let (mut codes, mut lengths) = (Vec::new(), Vec::new());
            for _ in 0..rng.below(if cfg!(miri) { 9 } else { 100 }) {
                let len = rng.below(longest) as usize;
                codes.extend(text_value(&mut rng, &list, len, every));
                lengths.push(len as u32);
            }
            check(&list, &codes, &lengths);
            // One damaged code, or an escape that ends a value.
            if !codes.is_empty() {
                let at = rng.below(codes.len() as u64) as usize;
                codes[at] = [254, ESCAPE][rng.below(2) as usize];
                check(&list, &codes, &lengths);
            }
        }
    });
}

#[test]
fn fsst_equals_the_reference_at_every_alignment() {
    for text in [false, true] {
        at_every_alignment(text);
    }
}

fn at_every_alignment(text: bool) {
    let mut rng = TestRng::new(2);
    let (list, codes) = if text {
        let list = text_symbols(&mut rng, 8);
        let codes = text_value(&mut rng, &list, 1_100, 7);
        (list, codes)
    } else {
        let list = symbols(&mut rng);
        let codes = value(&mut rng, &list, 1_100, 7);
        (list, codes)
    };
    let symbols = table(&list);
    let (want, ends) = reference(&list, &codes, &[1_100]).unwrap();
    for shift in 0..64 {
        // The codes at each place of a cache line, and the output behind as many bytes.
        let mut moved = vec![0; shift];
        moved.extend_from_slice(&codes);
        for version in fsst::versions() {
            let (mut bytes, mut found) = (vec![9; shift], Vec::new());
            let codes = &moved[shift..];
            let good = version.expand(
                &symbols,
                codes,
                &[1_100],
                want.len(),
                &mut bytes,
                &mut found,
            );
            assert_eq!(good, Ok(true));
            assert_eq!(bytes[..shift], vec![9; shift]);
            assert!(bytes[shift..] == want, "{} at {shift}", version.name());
            assert_eq!(found, [ends[0] + shift as u32]);
        }
    }
}

#[test]
fn fsst_equals_the_reference_on_many_values() {
    for_each_seed(if cfg!(miri) { 1 } else { 4 }, |seed| {
        let mut rng = TestRng::new(seed);
        for _ in 0..if cfg!(miri) { 2 } else { 40 } {
            let list = symbols(&mut rng);
            // No escapes, a few, those of real text, and nothing else.
            let every = [u64::MAX, 100, 7, 1][rng.below(4) as usize];
            let longest = [1, 12, 300, 3_000][rng.below(4) as usize];
            let (mut codes, mut lengths) = (Vec::new(), Vec::new());
            for _ in 0..rng.below(60) {
                let len = rng.below(longest) as usize;
                codes.extend(value(&mut rng, &list, len, every));
                lengths.push(len as u32);
            }
            check(&list, &codes, &lengths);
        }
    });
}

#[test]
fn fsst_equals_the_reference_on_any_bytes() {
    for_each_seed(if cfg!(miri) { 1 } else { 4 }, |seed| {
        let mut rng = TestRng::new(seed);
        for _ in 0..if cfg!(miri) { 5 } else { 300 } {
            let list = symbols(&mut rng);
            let len = rng.below(200) as usize;
            let mut codes = rng.bytes(len);
            // Else nearly every one of them has a code without a symbol.
            for code in &mut codes {
                if usize::from(*code) >= list.len() && rng.below(30) > 0 {
                    *code = if rng.below(3) == 0 { ESCAPE } else { 0 };
                }
            }
            let (mut lengths, mut left) = (Vec::new(), len);
            while left > 0 {
                let part = rng.below(left as u64 + 1) as usize;
                lengths.push(part as u32);
                left -= part;
            }
            check(&list, &codes, &lengths);
        }
    });
}
