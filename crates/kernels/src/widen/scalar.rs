//! The plain loop: one number of 128 bits after the other.

use super::Table;

pub(super) fn table() -> Table {
    Table {
        name: "scalar",
        append,
    }
}

fn append(reference: i64, differences: &[u64], out: &mut Vec<i128>) {
    out.extend(
        differences
            .iter()
            .map(|&difference| i128::from(reference.wrapping_add_unsigned(difference))),
    );
}
