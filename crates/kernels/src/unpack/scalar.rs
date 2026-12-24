//! The plain loops.

use super::{Lane, Table, VALUES};

pub(super) fn table() -> Table {
    Table {
        name: "scalar",
        u16: unpack::<u16>,
        u32: unpack::<u32>,
        u64: unpack::<u64>,
    }
}

fn unpack<L: Lane>(width: u8, reference: L, packed: &[u8], out: &mut [L; VALUES]) {
    if width == 0 {
        out.fill(reference);
        return;
    }
    let t = usize::from(L::BITS);
    let lanes = VALUES / t;
    let width = usize::from(width);
    let mask = u64::MAX >> (64 - width);
    for (i, number) in out.iter_mut().enumerate() {
        let (lane, row) = (i % lanes, i / lanes);
        let (word, shift) = (row * width / t, row * width % t);
        let mut x = read::<L>(packed, word * lanes + lane) >> shift;
        if shift + width > t {
            x |= read::<L>(packed, (word + 1) * lanes + lane) << (t - shift);
        }
        *number = reference.wrapping_add(L::from_u64(x & mask));
    }
}

/// `out` holds exactly `128 * width` bytes.
pub(super) fn pack<L: Lane>(width: u8, values: &[L; VALUES], out: &mut [u8]) {
    out.fill(0);
    if width == 0 {
        return;
    }
    let t = usize::from(L::BITS);
    let lanes = VALUES / t;
    let width = usize::from(width);
    let mask = u64::MAX >> (64 - width);
    for (i, value) in values.iter().enumerate() {
        let (lane, row) = (i % lanes, i / lanes);
        let (word, shift) = (row * width / t, row * width % t);
        let x = value.to_u64() & mask;
        or::<L>(out, word * lanes + lane, x << shift);
        if shift + width > t {
            or::<L>(out, (word + 1) * lanes + lane, x >> (t - shift));
        }
    }
}

/// Word `index` of the T-bit little-endian words.
fn read<L: Lane>(bytes: &[u8], index: usize) -> u64 {
    let size = usize::from(L::BITS / 8);
    let mut word = [0; 8];
    word[..size].copy_from_slice(&bytes[index * size..][..size]);
    u64::from_le_bytes(word)
}

/// Sets the bits of `bits` in word `index`; those above `T` fall away.
fn or<L: Lane>(bytes: &mut [u8], index: usize, bits: u64) {
    let size = usize::from(L::BITS / 8);
    let word = &mut bytes[index * size..][..size];
    for (byte, new) in word.iter_mut().zip(bits.to_le_bytes()) {
        *byte |= new;
    }
}
