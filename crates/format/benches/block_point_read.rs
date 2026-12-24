//! The group `block_point_read`. M03-S10 fills it.

use criterion::{Criterion, criterion_group, criterion_main};

fn block_point_read(c: &mut Criterion) {
    c.benchmark_group("block_point_read").finish();
}

criterion_group!(benches, block_point_read);
criterion_main!(benches);
