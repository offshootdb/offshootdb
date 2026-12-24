//! The plain loops, and what every version shares: one word of the result for every 64 values,
//! made by one comparison, and complemented for an operator that is its opposite.

use super::{CmpOp, Table, WORDS};

/// The values that one word of the result stands for.
pub(super) const BLOCK: usize = 64;

/// The comparisons of signed integers that a version computes.
#[derive(Clone, Copy, Debug)]
pub(super) enum IntegerTest {
    Eq,
    Lt,
    Gt,
}

/// The comparisons of floats that a version computes. A NaN value fails the first three.
#[derive(Clone, Copy, Debug)]
pub(super) enum FloatTest {
    Eq,
    Lt,
    Le,
    /// Greater, or NaN.
    GtOrNan,
    /// Greater or equal, or NaN.
    GeOrNan,
    /// NaN.
    Nan,
    /// Every value.
    All,
}

/// The comparison for `op`, and whether the bits of `op` are its complement.
pub(super) fn integer_test(op: CmpOp) -> (IntegerTest, bool) {
    match op {
        CmpOp::Eq => (IntegerTest::Eq, false),
        CmpOp::Ne => (IntegerTest::Eq, true),
        CmpOp::Lt => (IntegerTest::Lt, false),
        CmpOp::Ge => (IntegerTest::Lt, true),
        CmpOp::Gt => (IntegerTest::Gt, false),
        CmpOp::Le => (IntegerTest::Gt, true),
    }
}

/// The same for floats, in PostgreSQL's order: NaN equals NaN and is greater than everything
/// else, and -0 equals 0, as the processor has it.
pub(super) fn float_test(op: CmpOp, constant_is_nan: bool) -> (FloatTest, bool) {
    if constant_is_nan {
        // Every value is a NaN, which equals the constant, or is below it.
        return match op {
            CmpOp::Eq | CmpOp::Ge => (FloatTest::Nan, false),
            CmpOp::Ne | CmpOp::Lt => (FloatTest::Nan, true),
            CmpOp::Le => (FloatTest::All, false),
            CmpOp::Gt => (FloatTest::All, true),
        };
    }
    match op {
        CmpOp::Eq => (FloatTest::Eq, false),
        CmpOp::Ne => (FloatTest::Eq, true),
        CmpOp::Lt => (FloatTest::Lt, false),
        CmpOp::Le => (FloatTest::Le, false),
        CmpOp::Gt => (FloatTest::GtOrNan, false),
        CmpOp::Ge => (FloatTest::GeOrNan, false),
    }
}

/// Writes the words of at most 1,024 values. `word` gives the bits of 64 values under `test`;
/// `invert` complements them; the bits from the last value on are zero.
#[inline(always)]
pub(super) fn fill<V: Copy + Default, T: Copy>(
    values: &[V],
    (test, invert): (T, bool),
    out: &mut [u64; WORDS],
    word: impl Fn(T, &[V; BLOCK]) -> u64,
) {
    let flip = if invert { u64::MAX } else { 0 };
    out.fill(0);
    let (blocks, rest) = values.as_chunks::<BLOCK>();
    for (slot, block) in out.iter_mut().zip(blocks) {
        *slot = word(test, block) ^ flip;
    }
    if !rest.is_empty() {
        // The rest, filled up with zeros whose bits are then cleared.
        let mut block = [V::default(); BLOCK];
        block[..rest.len()].copy_from_slice(rest);
        out[blocks.len()] = (word(test, &block) ^ flip) & (u64::MAX >> (BLOCK - rest.len()));
    }
}

/// Bit i is set when `holds` is true of value i.
#[inline(always)]
fn bits<V: Copy>(block: &[V; BLOCK], holds: impl Fn(V) -> bool) -> u64 {
    // A byte for each value first, which the compiler fills with wide comparisons.
    let mut bytes = [0u8; BLOCK];
    for (byte, &value) in bytes.iter_mut().zip(block) {
        *byte = u8::from(holds(value));
    }
    let (eights, _) = bytes.as_chunks::<8>();
    eights.iter().enumerate().fold(0, |word, (i, &eight)| {
        // The product has byte j's bit at bit 56 + j, and nothing else up there.
        let packed = u64::from_le_bytes(eight).wrapping_mul(0x0102_0408_1020_4080) >> 56;
        word | packed << (8 * i)
    })
}

macro_rules! integer {
    ($type:ident) => {
        fn $type(op: CmpOp, values: &[$type], with: $type, out: &mut [u64; WORDS]) {
            fill(values, integer_test(op), out, |test, block| match test {
                IntegerTest::Eq => bits(block, |v| v == with),
                IntegerTest::Lt => bits(block, |v| v < with),
                IntegerTest::Gt => bits(block, |v| v > with),
            });
        }
    };
}

macro_rules! float {
    ($type:ident) => {
        fn $type(op: CmpOp, values: &[$type], with: $type, out: &mut [u64; WORDS]) {
            let test = float_test(op, with.is_nan());
            fill(values, test, out, |test, block| match test {
                FloatTest::Eq => bits(block, |v| v == with),
                FloatTest::Lt => bits(block, |v| v < with),
                FloatTest::Le => bits(block, |v| v <= with),
                FloatTest::GtOrNan => bits(block, |v| (v > with) | v.is_nan()),
                FloatTest::GeOrNan => bits(block, |v| (v >= with) | v.is_nan()),
                FloatTest::Nan => bits(block, |v| v.is_nan()),
                FloatTest::All => u64::MAX,
            });
        }
    };
}

integer!(i16);
integer!(i32);
integer!(i64);
float!(f32);
float!(f64);

pub(super) fn table() -> Table {
    Table {
        name: "scalar",
        i16,
        i32,
        i64,
        f32,
        f64,
    }
}
