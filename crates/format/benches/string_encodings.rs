//! The group `string_encodings`. M03-S5 fills it.

use criterion::{Criterion, criterion_group, criterion_main};

fn string_encodings(c: &mut Criterion) {
    c.benchmark_group("string_encodings").finish();
}

criterion_group!(benches, string_encodings);
criterion_main!(benches);
