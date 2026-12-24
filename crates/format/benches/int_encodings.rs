//! The group `int_encodings`. M03-S4 fills it.

use criterion::{Criterion, criterion_group, criterion_main};

fn int_encodings(c: &mut Criterion) {
    c.benchmark_group("int_encodings").finish();
}

criterion_group!(benches, int_encodings);
criterion_main!(benches);
