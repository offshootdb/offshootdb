//! Properties of the random numbers and the made-up words.

use base::{Batch, ColumnType, ColumnVector, Value};
use datagen::fingerprint::Fingerprint;
use datagen::rng::DataRng;
use datagen::words::{WORDS, Zipf, draw, non_ascii_word, sentence, word};
use std::collections::HashSet;
use testkit::{TestRng, for_each_seed};

const SEEDS: u64 = 25;

/// The fingerprint of 2,000 sentences and 200 non-ASCII words of a seed.
fn text_fingerprint(seed: u64) -> u64 {
    let mut rng = DataRng::new(seed, "prop_words", 0);
    let mut column = ColumnVector::new(ColumnType::Text);
    for _ in 0..2_000 {
        let words = 1 + rng.below(20) as usize;
        let sentence = sentence(&mut rng, words);
        column.push(&Value::Text(sentence.into())).unwrap();
    }
    for _ in 0..200 {
        let word = non_ascii_word(&mut rng);
        column.push(&Value::Text(word.into())).unwrap();
    }
    let mut fingerprint = Fingerprint::new();
    let batch = Batch {
        rows: column.len(),
        columns: vec![column],
        selection: None,
    };
    fingerprint.add_batch(&batch).unwrap();
    fingerprint.finish()
}

/// CI runs this on three platforms: the words are the same on each.
#[test]
fn the_text_of_seeds_1_2_and_3_never_changes() {
    let found = [1, 2, 3].map(|seed| format!("{:016x}", text_fingerprint(seed)));
    // Recorded from this code. A change here changes every generated dataset.
    let recorded = ["400da9f2c738fc59", "5ca8b3ae0ae69371", "65ea995430c7629f"];
    assert_eq!(found, recorded);
}

#[test]
fn below_stays_in_range() {
    for_each_seed(SEEDS, |seed| {
        let mut test = TestRng::new(seed);
        let mut rng = DataRng::new(seed, "below", 0);
        for _ in 0..2_000 {
            // Small and large limits: a random number of its bits is cut away.
            let n = (test.next_u64() >> test.below(64)).max(1);
            let got = rng.below(n);
            assert!(got < n, "below({n}) gave {got}");
        }
        assert_eq!(rng.below(1), 0);
        for n in [2, 1 << 63, (1 << 63) + 1, u64::MAX] {
            assert!(rng.below(n) < n);
        }
    });
}

#[test]
fn below_gives_every_number_about_as_often() {
    for_each_seed(SEEDS, |seed| {
        let mut rng = DataRng::new(seed, "below evenly", 0);
        let mut counts = [0u32; 7];
        for _ in 0..70_000 {
            counts[rng.below(7) as usize] += 1;
        }
        // 10,000 each, and 500 is over five standard deviations.
        assert!(
            counts.iter().all(|&c| (9_500..=10_500).contains(&c)),
            "{counts:?}"
        );
    });
}

#[test]
fn chance_and_pick_follow_their_arguments() {
    for_each_seed(SEEDS, |seed| {
        let mut rng = DataRng::new(seed, "chance", 0);
        let items = ['a', 'b', 'c'];
        let mut seen = HashSet::new();
        let mut hits = 0;
        for _ in 0..8_000 {
            assert!(!rng.chance(0, 9) && rng.chance(9, 9));
            hits += u32::from(rng.chance(1, 4));
            seen.insert(*rng.pick(&items));
        }
        assert!((1_750..=2_250).contains(&hits), "{hits} of 8,000 at 1 in 4");
        assert_eq!(seen.len(), 3);
    });
}

#[test]
fn another_seed_label_or_part_gives_other_numbers() {
    let first = |seed, label, part| {
        let mut rng = DataRng::new(seed, label, part);
        [rng.next_u64(), rng.next_u64()]
    };
    assert_eq!(first(1, "chat", 0), first(1, "chat", 0));
    let others = [
        first(2, "chat", 0),
        first(1, "orders", 0),
        first(1, "chat", 1),
    ];
    for other in others {
        assert_ne!(other, first(1, "chat", 0));
    }
}

#[test]
fn the_most_frequent_word_appears_about_twice_as_often_as_the_second() {
    for_each_seed(SEEDS, |seed| {
        let mut rng = DataRng::new(seed, "zipf", 0);
        let (mut first, mut second) = (0u32, 0u32);
        for _ in 0..200_000 {
            let drawn = draw(&mut rng);
            first += u32::from(drawn == word(0));
            second += u32::from(drawn == word(1));
        }
        let ratio = f64::from(first) / f64::from(second);
        assert!((1.85..=2.15).contains(&ratio), "{first} to {second}");
    });
}

#[test]
fn every_rank_of_a_zipf_is_drawn_and_none_past_the_last() {
    for_each_seed(SEEDS, |seed| {
        let mut rng = DataRng::new(seed, "small zipf", 0);
        let zipf = Zipf::new(5);
        let mut counts = [0u32; 5];
        for _ in 0..10_000 {
            counts[zipf.sample(&mut rng)] += 1;
        }
        assert!(counts.iter().all(|&c| c > 0), "{counts:?}");
        assert!(counts.is_sorted_by(|a, b| a > b), "{counts:?}");
        let weights: u64 = (0..zipf.ranks()).map(|rank| zipf.weight(rank)).sum();
        assert_eq!(weights, zipf.total());
    });
}

#[test]
fn there_are_30_000_different_words_and_the_frequent_ones_are_short() {
    assert_eq!(WORDS, 30_000);
    let words: HashSet<_> = (0..WORDS).map(word).collect();
    assert_eq!(words.len(), WORDS);
    let letters = |rank| word(rank).len();
    assert!((0..20).all(|rank| letters(rank) == 2));
    assert!((15_000..WORDS).all(|rank| letters(rank) == 7));
    assert!((1..WORDS).all(|rank| letters(rank) >= letters(rank - 1)));
    let plain = |w: &&str| w.bytes().all(|b| b.is_ascii_lowercase());
    assert!(words.iter().all(plain));
}

#[test]
fn the_non_ascii_words_have_letters_of_two_and_of_three_bytes() {
    let mut rng = DataRng::new(1, "non ascii", 0);
    let mut widest = HashSet::new();
    let mut seen = HashSet::new();
    for _ in 0..5_000 {
        let word = non_ascii_word(&mut rng);
        widest.insert(word.chars().map(char::len_utf8).max().unwrap());
        seen.insert(word);
    }
    assert_eq!(widest, HashSet::from([2, 3]));
    assert_eq!(seen.len(), 128);
}

#[test]
fn a_sentence_has_its_words_a_capital_and_an_end() {
    for_each_seed(SEEDS, |seed| {
        let mut test = TestRng::new(seed);
        let mut rng = DataRng::new(seed, "sentence", 0);
        assert_eq!(sentence(&mut rng, 0), "");
        for _ in 0..200 {
            let words = 1 + test.below(40) as usize;
            let text = sentence(&mut rng, words);
            assert_eq!(text.split(' ').count(), words, "{text}");
            assert!(text.starts_with(|c: char| c.is_ascii_uppercase()), "{text}");
            assert!(text.ends_with(['.', '?', '!']), "{text}");
        }
    });
}
