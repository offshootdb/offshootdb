//! One group per kernel. M03-S11 fills them.

use criterion::{Criterion, criterion_group, criterion_main};

fn kernel_unpack(c: &mut Criterion) {
    c.benchmark_group("kernel_unpack").finish();
}

fn kernel_delta(c: &mut Criterion) {
    c.benchmark_group("kernel_delta").finish();
}

fn kernel_filter(c: &mut Criterion) {
    c.benchmark_group("kernel_filter").finish();
}

fn kernel_keycmp(c: &mut Criterion) {
    c.benchmark_group("kernel_keycmp").finish();
}

criterion_group!(
    benches,
    kernel_unpack,
    kernel_delta,
    kernel_filter,
    kernel_keycmp
);
criterion_main!(benches);
