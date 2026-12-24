//! The plain loop.

use super::Table;

pub(super) fn table() -> Table {
    Table {
        name: "scalar",
        common_prefix,
    }
}

fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}
