//! Each number as its two halves, on any processor. No processor has numbers of 128 bits, so a compiler
//! that is told to store one takes it out of the wide registers first. It stores two halves from them.

use super::Table;
use std::mem::MaybeUninit;

pub(super) fn table() -> Table {
    Table {
        name: "word",
        append,
    }
}

/// The halves of a number as they lie in memory, on the processors that this is built for.
type Halves = [i64; 2];
const _: () = assert!(cfg!(target_endian = "little") && size_of::<Halves>() == size_of::<i128>());

fn append(reference: i64, differences: &[u64], out: &mut Vec<i128>) {
    out.reserve(differences.len());
    let places = out.spare_capacity_mut().as_mut_ptr();
    // SAFETY: `reserve` made room for one number for each difference behind the length, and nothing
    // else can reach that room while `out` is borrowed here. The halves are as large as the number, as
    // asserted above, and their alignment is not larger.
    #[allow(unsafe_code)]
    let places: &mut [MaybeUninit<Halves>] =
        unsafe { std::slice::from_raw_parts_mut(places.cast(), differences.len()) };
    for (place, &difference) in places.iter_mut().zip(differences) {
        let low = reference.wrapping_add_unsigned(difference);
        place.write([low, low >> 63]);
    }
    // SAFETY: the loop wrote both halves of a number for each difference, and every pattern of bits is
    // a number.
    #[allow(unsafe_code)]
    unsafe {
        out.set_len(out.len() + differences.len());
    }
}
