//! The plain loop: one entry after the other.

use super::Table;
use std::mem::MaybeUninit;

pub(super) fn table() -> Table {
    Table {
        name: "scalar",
        four: lookup,
        eight: lookup,
    }
}

fn lookup<const W: usize>(entries: &[[u8; W]], codes: &[u16], places: &mut [MaybeUninit<[u8; W]>]) {
    for (place, &code) in places.iter_mut().zip(codes) {
        place.write(entries.get(usize::from(code)).copied().unwrap_or([0; W]));
    }
}
