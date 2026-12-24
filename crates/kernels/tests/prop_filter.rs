//! Every version of the filter kernel equals the plain loop of M03-S3, which is copied here so
//! that it stays what it was.

use base::Error;
use kernels::filter::{self, CmpOp, Comparable, MAX_VALUES, WORDS};
use std::cmp::Ordering;
use testkit::{TestRng, for_each_seed};

const OPS: [CmpOp; 6] = [
    CmpOp::Eq,
    CmpOp::Ne,
    CmpOp::Lt,
    CmpOp::Le,
    CmpOp::Gt,
    CmpOp::Ge,
];

/// A type the kernel compares, with its order and the values that are easy to get wrong.
trait Tested: Comparable {
    /// The extremes of an integer; NaN with payloads, infinities and both zeros of a float.
    fn edges() -> Vec<Self>;
    /// A value from all the bits of `bits`.
    fn from_bits_of(bits: u64) -> Self;
    /// A whole number near zero, so that equal values are common.
    fn small(n: i8) -> Self;
    /// The order of M03-S3: signed integers, and floats as PostgreSQL orders them.
    fn order(self, other: Self) -> Ordering;
}

macro_rules! integer {
    ($type:ty) => {
        impl Tested for $type {
            fn edges() -> Vec<$type> {
                vec![
                    <$type>::MIN,
                    <$type>::MIN + 1,
                    -1,
                    0,
                    1,
                    <$type>::MAX - 1,
                    <$type>::MAX,
                ]
            }

            fn from_bits_of(bits: u64) -> $type {
                bits as $type
            }

            fn small(n: i8) -> $type {
                <$type>::from(n)
            }

            fn order(self, other: $type) -> Ordering {
                self.cmp(&other)
            }
        }
    };
}

integer!(i16);
integer!(i32);
integer!(i64);

/// NaN equals NaN and comes after every number; -0 equals 0.
fn float_order(a: f64, b: f64) -> Ordering {
    match a.partial_cmp(&b) {
        Some(order) => order,
        // At least one is NaN, and a NaN is the greater side.
        None => a.is_nan().cmp(&b.is_nan()),
    }
}

macro_rules! float {
    ($type:ident, $bits:ty, $nans:expr) => {
        impl Tested for $type {
            fn edges() -> Vec<$type> {
                let mut edges = vec![
                    $type::NEG_INFINITY,
                    $type::MIN,
                    -1.0,
                    -$type::MIN_POSITIVE,
                    -0.0,
                    0.0,
                    $type::from_bits(1),
                    1.0,
                    $type::MAX,
                    $type::INFINITY,
                ];
                let nans: [$bits; 4] = $nans;
                edges.extend(nans.map($type::from_bits));
                edges
            }

            fn from_bits_of(bits: u64) -> $type {
                $type::from_bits(bits as $bits)
            }

            fn small(n: i8) -> $type {
                $type::from(n)
            }

            fn order(self, other: $type) -> Ordering {
                float_order(f64::from(self), f64::from(other))
            }
        }
    };
}

// Quiet and signalling, with and without the sign, with and without a payload.
float!(
    f32,
    u32,
    [0x7FC0_0000, 0xFFC0_0001, 0x7F80_0001, 0x7FFF_FFFF]
);
float!(
    f64,
    u64,
    [
        0x7FF8_0000_0000_0000,
        0xFFF8_0000_0000_0001,
        0x7FF0_0000_0000_0001,
        0x7FFF_FFFF_FFFF_FFFF
    ]
);

/// The loop of M03-S3: what every version must equal.
fn reference_compare<V: Tested>(op: CmpOp, values: &[V], with: V) -> [u64; WORDS] {
    let mut out = [0; WORDS];
    for (i, &value) in values.iter().enumerate() {
        out[i / 64] |= u64::from(op.holds(value.order(with))) << (i % 64);
    }
    out
}

fn value<V: Tested>(rng: &mut TestRng) -> V {
    match rng.below(4) {
        0 => *rng.pick(&V::edges()),
        1 => V::from_bits_of(rng.next_u64()),
        _ => V::small(rng.below(7) as i8 - 3),
    }
}

/// Every version, every operator, with a result that starts with every bit set.
fn check<V: Tested>(values: &[V], with: V) {
    for op in OPS {
        let want = reference_compare(op, values, with);
        for version in filter::versions() {
            let mut out = [u64::MAX; WORDS];
            version.compare(op, values, with, &mut out).unwrap();
            assert!(
                out == want,
                "{} {op:?} {with:?} over {} values, first word {:#018x} and not {:#018x}, \
                 values {values:?}",
                version.name(),
                values.len(),
                out[0],
                want[0],
            );
        }
    }
}

/// The offsets in values that cover the 64 byte alignments a slice of `V` can have.
fn offsets<V>() -> usize {
    64 / size_of::<V>()
}

fn every_length<V: Tested>() {
    for_each_seed(if cfg!(miri) { 1 } else { 2 }, |seed| {
        let mut rng = TestRng::new(seed);
        let buffer: Vec<V> = (0..MAX_VALUES + offsets::<V>())
            .map(|_| value(&mut rng))
            .collect();
        let step = if cfg!(miri) { 251 } else { 1 };
        for len in (0..=MAX_VALUES).step_by(step) {
            let offset = rng.below(offsets::<V>() as u64) as usize;
            check(&buffer[offset..][..len], value(&mut rng));
        }
    });
}

fn every_alignment<V: Tested>() {
    for_each_seed(if cfg!(miri) { 1 } else { 2 }, |seed| {
        let mut rng = TestRng::new(seed);
        let step = if cfg!(miri) { offsets::<V>() - 1 } else { 1 };
        for offset in (0..offsets::<V>()).step_by(step) {
            for len in [1, 7, 8, 9, 15, 16, 17, 31, 32, 33, 63, 64, 65, 129] {
                // It ends where its allocation ends, so that a read past it is seen.
                let buffer: Box<[V]> = (0..offset + len).map(|_| value(&mut rng)).collect();
                check(&buffer[offset..], value(&mut rng));
            }
        }
    });
}

/// Each edge value as the constant, against all of them, at lengths around the word boundaries.
fn every_edge_against_every_edge<V: Tested>() {
    let edges = V::edges();
    let values: Vec<V> = edges.iter().copied().cycle().take(MAX_VALUES).collect();
    let lengths: &[usize] = if cfg!(miri) {
        &[65]
    } else {
        &[0, 63, 64, 65, 1000, 1023, 1024]
    };
    for &with in &edges {
        for &len in lengths {
            check(&values[..len], with);
        }
    }
}

fn one_value_too_many_is_refused<V: Tested>() {
    let values = vec![V::small(0); MAX_VALUES + 1];
    for version in filter::versions() {
        for op in OPS {
            let mut out = [0; WORDS];
            let result = version.compare(op, &values, V::small(0), &mut out);
            assert!(
                matches!(result, Err(Error::InvalidArgument(_))),
                "{}",
                version.name()
            );
        }
    }
}

macro_rules! tests {
    ($type:ty, $lengths:ident, $alignments:ident, $edges:ident) => {
        #[test]
        fn $lengths() {
            every_length::<$type>();
        }

        #[test]
        fn $alignments() {
            every_alignment::<$type>();
        }

        #[test]
        fn $edges() {
            every_edge_against_every_edge::<$type>();
        }
    };
}

tests!(
    i16,
    filter_i16_at_every_length,
    filter_i16_at_every_alignment,
    filter_i16_at_its_edges
);
tests!(
    i32,
    filter_i32_at_every_length,
    filter_i32_at_every_alignment,
    filter_i32_at_its_edges
);
tests!(
    i64,
    filter_i64_at_every_length,
    filter_i64_at_every_alignment,
    filter_i64_at_its_edges
);
tests!(
    f32,
    filter_f32_at_every_length,
    filter_f32_at_every_alignment,
    filter_f32_at_its_edges
);
tests!(
    f64,
    filter_f64_at_every_length,
    filter_f64_at_every_alignment,
    filter_f64_at_its_edges
);

#[test]
fn filter_refuses_1025_values() {
    one_value_too_many_is_refused::<i16>();
    one_value_too_many_is_refused::<i32>();
    one_value_too_many_is_refused::<i64>();
    one_value_too_many_is_refused::<f32>();
    one_value_too_many_is_refused::<f64>();
}
