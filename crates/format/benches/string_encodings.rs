//! The group `string_encodings`: decoding a batch of 1,024 values of short names, chat-like
//! sentences and JSON with each encoding of variable bytes, in bytes of the values per second,
//! and reading one value with the encodings that hot blocks use. The size of each encoded column
//! is printed first.
//!
//! The values come from a generator here, from a fixed seed. Names repeat, so a dictionary suits
//! them. Sentences and JSON are all but distinct, so the writer would not choose a dictionary for
//! them; its numbers there show what it costs.

use base::{ColumnType, ColumnVector, Value};
use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use format::block::EncodingId;
use format::encoding::by_id;
use std::hint::black_box;
use std::time::Duration;
use testkit::TestRng;

/// The rows of one batch.
const BATCH: usize = 1024;
/// Four batches: the most rows at which a dictionary takes every kind of value.
const ROWS: usize = 4 * BATCH;

const ENCODINGS: [EncodingId; 7] = [
    EncodingId::PLAIN,
    EncodingId::DICTIONARY,
    EncodingId::FSST,
    EncodingId::ZSTD,
    EncodingId::ZSTD_DICT,
    EncodingId::SQUEEZED_DICT,
    EncodingId::SQUEEZED_TEXT,
];
/// The encodings that read one value without the rest of its batch.
const ONE: [EncodingId; 3] = [EncodingId::PLAIN, EncodingId::DICTIONARY, EncodingId::FSST];

const SYLLABLES: [&str; 8] = ["an", "bel", "cor", "da", "el", "fi", "mar", "vi"];
const WORDS: [&str; 64] = [
    "the", "a", "to", "and", "of", "in", "is", "it", "you", "that", "was", "for", "on", "are",
    "with", "we", "be", "this", "have", "from", "can", "not", "but", "what", "all", "when", "your",
    "said", "there", "use", "how", "meeting", "tomorrow", "please", "thanks", "sorry", "great",
    "ready", "review", "deploy", "branch", "update", "today", "later", "maybe", "sure", "check",
    "send", "call", "team", "project", "release", "question", "answer", "problem", "fixed",
    "works", "broken", "again", "still", "really", "about", "before", "after",
];

/// A short name, one of 512.
fn name(rng: &mut TestRng) -> String {
    let mut part = || *rng.pick(&SYLLABLES);
    format!("{}{} {}son", part(), part(), part())
}

fn sentence(rng: &mut TestRng) -> String {
    let words: Vec<&str> = (0..rng.range(4, 20)).map(|_| *rng.pick(&WORDS)).collect();
    words.join(" ") + rng.pick(&[".", "?", "!", " :)"])
}

fn json(rng: &mut TestRng) -> String {
    let (id, score, active) = (rng.below(1_000_000), rng.below(100), rng.chance(0.5));
    let (user, note) = (name(rng), sentence(rng));
    let (first, second) = (rng.pick(&WORDS), rng.pick(&WORDS));
    format!(
        "{{\"id\":{id},\"user\":\"{user}\",\"active\":{active},\"score\":{score},\
         \"tags\":[\"{first}\",\"{second}\"],\"note\":\"{note}\"}}"
    )
}

/// A generator of one value.
type Make = fn(&mut TestRng) -> String;

/// A column of values from `make`, the bytes of all of them and those of its first batch.
fn column(make: Make) -> (ColumnVector, usize, u64) {
    let mut rng = TestRng::new(1);
    let mut column = ColumnVector::new(ColumnType::Bytes);
    let (mut total, mut first_batch) = (0, 0);
    for row in 0..ROWS {
        let value = make(&mut rng).into_bytes();
        total += value.len();
        if row < BATCH {
            first_batch += value.len() as u64;
        }
        column.push(&Value::Bytes(value.into())).unwrap();
    }
    (column, total, first_batch)
}

fn string_encodings(c: &mut Criterion) {
    let mut group = c.benchmark_group("string_encodings");
    group
        .warm_up_time(Duration::from_secs(1))
        .measurement_time(Duration::from_secs(3));
    let kinds: [(&str, Make); 3] = [("names", name), ("chat", sentence), ("json", json)];
    for (kind, make) in kinds {
        let (column, total, first_batch) = column(make);
        for id in ENCODINGS {
            let encoding = by_id(id).unwrap();
            let label = format!("{kind}/{}", encoding.name());
            let mut data = Vec::new();
            encoding.encode(&column, &mut data).unwrap();
            println!("{label}: {total} bytes of values in {} bytes", data.len());

            let mut out = ColumnVector::new(ColumnType::Bytes);
            group.throughput(Throughput::Bytes(first_batch));
            group.bench_function(format!("decode_batch/{label}"), |b| {
                b.iter(|| {
                    encoding
                        .decode_batch(black_box(&data), 0, &mut out)
                        .unwrap();
                    black_box(&out);
                });
            });

            if ONE.contains(&id) {
                let mut rng = TestRng::new(2);
                let rows: Vec<u32> = (0..BATCH).map(|_| rng.below(ROWS as u64) as u32).collect();
                let mut next = rows.iter().cycle();
                group.throughput(Throughput::Elements(1));
                group.bench_function(format!("decode_one/{label}"), |b| {
                    b.iter(|| {
                        let row = *next.next().unwrap();
                        black_box(encoding.decode_one(black_box(&data), row).unwrap())
                    });
                });
            }
        }
    }
    group.finish();
}

criterion_group!(benches, string_encodings);
criterion_main!(benches);
