//! The plain version: the standard library's.

use super::Table;

pub(super) fn table() -> Table {
    Table {
        name: "scalar",
        is_utf8,
    }
}

/// Also what the wide versions run for less than a block.
pub(super) fn is_utf8(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_ok()
}
