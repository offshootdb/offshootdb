//! The made-up words of the text columns: 30,000 of them, put together from syllables and drawn
//! by Zipf's law. No word list is copied from anywhere.

use crate::rng::DataRng;
use std::sync::OnceLock;

/// How many words [`word`] has.
pub const WORDS: usize = 30_000;

/// The weight of the first rank of a [`Zipf`]; rank `r`, from 1, weighs this divided by `r`.
const FIRST_WEIGHT: u64 = 1 << 40;

/// Ranks that follow Zipf's law with exponent 1: the r-th most frequent comes about 1/r as often
/// as the first. Ranks are numbered from 0, the most frequent first.
#[derive(Clone, Debug)]
pub struct Zipf {
    /// Entry `i` is the sum of the weights of ranks 0 to `i`.
    cumulative: Vec<u64>,
}

impl Zipf {
    /// # Panics
    ///
    /// When `ranks` is 0.
    pub fn new(ranks: usize) -> Zipf {
        assert!(ranks > 0, "a distribution needs at least one rank");
        let mut sum = 0;
        let cumulative = (1..=ranks as u64)
            .map(|rank| {
                sum += FIRST_WEIGHT / rank;
                sum
            })
            .collect();
        Zipf { cumulative }
    }

    pub fn ranks(&self) -> usize {
        self.cumulative.len()
    }

    /// The weight of a rank below [`Zipf::ranks`]. Its share of the draws is this over
    /// [`Zipf::total`].
    pub fn weight(&self, rank: usize) -> u64 {
        FIRST_WEIGHT / (rank as u64 + 1)
    }

    /// The sum of the weights.
    pub fn total(&self) -> u64 {
        self.cumulative.last().copied().unwrap_or_default()
    }

    /// A rank, drawn by its weight.
    pub fn sample(&self, rng: &mut DataRng) -> usize {
        let at = rng.below(self.total());
        self.cumulative.partition_point(|&sum| sum <= at)
    }
}

const ONSETS: [char; 18] = [
    'b', 'd', 'f', 'g', 'h', 'j', 'k', 'l', 'm', 'n', 'p', 'r', 's', 't', 'v', 'w', 'y', 'z',
];
const VOWELS: [char; 5] = ['a', 'e', 'i', 'o', 'u'];
const CODAS: [char; 9] = ['d', 'k', 'l', 'm', 'n', 'p', 'r', 's', 't'];

/// A syllable of an onset and a vowel.
const OPEN: bool = false;
/// The same with a coda after it.
const CLOSED: bool = true;

/// How many words have which syllables, the most frequent first, so that frequent words are
/// short. The shapes have 2 to 7 letters, each another length, so two shapes never give one word.
const SHAPES: [(usize, &[bool]); 6] = [
    (20, &[OPEN]),
    (130, &[CLOSED]),
    (850, &[OPEN, OPEN]),
    (4_000, &[OPEN, CLOSED]),
    (10_000, &[CLOSED, CLOSED]),
    (15_000, &[OPEN, OPEN, CLOSED]),
];

/// Words with letters of two bytes in UTF-8: every vowel is one.
const ACCENTED_ONSETS: [char; 8] = ['b', 'd', 'm', 'r', 't', 'ç', 'ł', 'ñ'];
const ACCENTED_VOWELS: [char; 8] = ['á', 'é', 'í', 'ó', 'ú', 'ü', 'ø', 'å'];
/// Words with letters of three bytes in UTF-8.
const KANA: [char; 16] = [
    'か', 'き', 'く', 'け', 'こ', 'さ', 'し', 'す', 'な', 'に', 'ぬ', 'ま', 'み', 'む', 'ら', 'り',
];
/// How many words of each of the two kinds.
const NON_ASCII_OF_A_KIND: u64 = 64;

/// A prime, and so without a factor in common with the number of words of any shape: walking the
/// words of a shape in these steps meets none twice, and neighbours do not look alike.
const STEP: u64 = 1_000_003;

struct Vocabulary {
    /// The words one after the other.
    text: String,
    /// Where each word ends.
    ends: Vec<u32>,
    zipf: Zipf,
    non_ascii: Vec<String>,
}

fn vocabulary() -> &'static Vocabulary {
    static VOCABULARY: OnceLock<Vocabulary> = OnceLock::new();
    VOCABULARY.get_or_init(build)
}

fn build() -> Vocabulary {
    let mut text = String::new();
    let mut ends = Vec::with_capacity(WORDS);
    let letters = |syllable: &bool| -> &'static [&'static [char]] {
        if *syllable {
            &[&ONSETS, &VOWELS, &CODAS]
        } else {
            &[&ONSETS, &VOWELS]
        }
    };
    for (count, shape) in SHAPES {
        let tables: Vec<&[char]> = shape.iter().flat_map(letters).copied().collect();
        for index in 0..count as u64 {
            push_spelled(&mut text, &tables, index);
            ends.push(text.len() as u32);
        }
    }

    let accented: [&[char]; 4] = [
        &ACCENTED_ONSETS,
        &ACCENTED_VOWELS,
        &ACCENTED_ONSETS,
        &ACCENTED_VOWELS,
    ];
    let kana: [&[char]; 3] = [&KANA, &KANA, &KANA];
    let mut non_ascii = Vec::new();
    for tables in [&accented[..], &kana[..]] {
        for index in 0..NON_ASCII_OF_A_KIND {
            let mut word = String::new();
            push_spelled(&mut word, tables, index);
            non_ascii.push(word);
        }
    }
    Vocabulary {
        text,
        ends,
        zipf: Zipf::new(WORDS),
        non_ascii,
    }
}

/// Adds word `index` of those that take one letter from each table. Indexes below the number of
/// such words give different words.
fn push_spelled(out: &mut String, tables: &[&[char]], index: u64) {
    let words: u64 = tables.iter().map(|table| table.len() as u64).product();
    let mut rest = (index * STEP) % words;
    let mut left = words;
    for table in tables {
        left /= table.len() as u64;
        out.push(table[(rest / left) as usize]);
        rest %= left;
    }
}

/// The word of a rank below [`WORDS`], rank 0 being the most frequent.
///
/// # Panics
///
/// When the rank is [`WORDS`] or more.
pub fn word(rank: usize) -> &'static str {
    let vocabulary = vocabulary();
    let start = match rank.checked_sub(1) {
        Some(before) => vocabulary.ends[before] as usize,
        None => 0,
    };
    &vocabulary.text[start..vocabulary.ends[rank] as usize]
}

/// A word, drawn by Zipf's law.
pub fn draw(rng: &mut DataRng) -> &'static str {
    word(vocabulary().zipf.sample(rng))
}

/// One of the few words with letters of two or three bytes in UTF-8, each as likely as the others.
pub fn non_ascii_word(rng: &mut DataRng) -> &'static str {
    rng.pick(&vocabulary().non_ascii)
}

/// A sentence of `words` words drawn by Zipf's law, with a capital, some commas and a full stop, a
/// question mark or an exclamation mark at its end. It is empty for no words.
pub fn sentence(rng: &mut DataRng, words: usize) -> String {
    let mut sentence = String::new();
    for i in 0..words {
        if i > 0 {
            if rng.chance(1, 8) {
                sentence.push(',');
            }
            sentence.push(' ');
        }
        let word = draw(rng);
        if i == 0 {
            let mut letters = word.chars();
            sentence.extend(letters.next().map(|first| first.to_ascii_uppercase()));
            sentence.push_str(letters.as_str());
        } else {
            sentence.push_str(word);
        }
    }
    if words > 0 {
        sentence.push(match rng.below(10) {
            0 => '?',
            1 => '!',
            _ => '.',
        });
    }
    sentence
}
