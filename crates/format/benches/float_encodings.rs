//! The group `float_encodings`. M03-S6 fills it.

use criterion::{Criterion, criterion_group, criterion_main};

fn float_encodings(c: &mut Criterion) {
    c.benchmark_group("float_encodings").finish();
}

criterion_group!(benches, float_encodings);
criterion_main!(benches);
