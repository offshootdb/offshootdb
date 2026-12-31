//! The plain loops.

use super::Table;
use crate::unpack::{Lane, Slots, VALUES};

pub(super) fn table() -> Table {
    Table {
        name: "scalar",
        u16: undelta::<u16>,
        u32: undelta::<u32>,
        u64: undelta::<u64>,
    }
}

fn undelta<L: Lane>(bases: &[L], deltas: &[L; VALUES], out: &mut Slots<L>) {
    let t = usize::from(L::BITS);
    let lanes = VALUES / t;
    for ((lane, &base), values) in bases.iter().enumerate().zip(out.chunks_exact_mut(t)) {
        let mut value = base;
        for (row, slot) in values.iter_mut().enumerate() {
            value = value.wrapping_add(deltas[row * lanes + lane]);
            slot.write(value);
        }
    }
}
