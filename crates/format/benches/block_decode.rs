//! The group `block_decode`. M03-S10 fills it.

use criterion::{Criterion, criterion_group, criterion_main};

fn block_decode(c: &mut Criterion) {
    c.benchmark_group("block_decode").finish();
}

criterion_group!(benches, block_decode);
criterion_main!(benches);
