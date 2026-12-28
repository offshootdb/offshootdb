//! The plain loop: one text after the other.

use super::{TEXT_BYTES, Table};

pub(super) fn table() -> Table {
    Table {
        name: "scalar",
        gather,
    }
}

fn gather(
    texts: &[[u8; TEXT_BYTES]],
    lens: &[u8],
    codes: &[u16],
    bytes: &mut Vec<u8>,
    ends: &mut Vec<u32>,
) {
    for &code in codes {
        let code = usize::from(code);
        let len = lens.get(code).copied().unwrap_or(0);
        let text = texts
            .get(code)
            .and_then(|text| text.get(..usize::from(len)));
        bytes.extend_from_slice(text.unwrap_or_default());
        ends.push(bytes.len() as u32);
    }
}
