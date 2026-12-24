//! The plain loop.

use super::{CmpOp, Table, WORDS};
use std::cmp::Ordering;

pub(super) fn table() -> Table {
    Table {
        name: "scalar",
        i16: |op, values, with, out| compare(op, values, |v| v.cmp(&with), out),
        i32: |op, values, with, out| compare(op, values, |v| v.cmp(&with), out),
        i64: |op, values, with, out| compare(op, values, |v| v.cmp(&with), out),
        f32: |op, values, with, out| {
            compare(op, values, |v| float(f64::from(v), f64::from(with)), out);
        },
        f64: |op, values, with, out| compare(op, values, |v| float(v, with), out),
    }
}

/// NaN equals NaN and comes after every number; -0 equals 0.
fn float(a: f64, b: f64) -> Ordering {
    match a.partial_cmp(&b) {
        Some(order) => order,
        // At least one is NaN, and a NaN is the greater side.
        None => a.is_nan().cmp(&b.is_nan()),
    }
}

fn compare<V: Copy>(
    op: CmpOp,
    values: &[V],
    order: impl Fn(V) -> Ordering,
    out: &mut [u64; WORDS],
) {
    out.fill(0);
    for (i, &value) in values.iter().enumerate() {
        out[i / 64] |= u64::from(op.holds(order(value))) << (i % 64);
    }
}
