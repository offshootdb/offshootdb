//! One load and one store of 16 bytes for each row, on any processor.

use super::{TEXT_BYTES, Table};

pub(super) fn table() -> Table {
    Table {
        name: "word",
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
    bytes.reserve(TEXT_BYTES * (codes.len() + 1));
    let to = bytes.as_mut_ptr();
    let mut at = bytes.len();
    ends.extend(codes.iter().map(|&code| {
        let code = usize::from(code);
        let text = texts.get(code).copied().unwrap_or_default();
        // SAFETY: the rows in front of this one moved `at` by at most 16 each, as `min` says below,
        // and `reserve` made room for 16 bytes for each row and 16 more. So the 16 bytes here lie
        // within the memory of `bytes`. The write needs no alignment.
        #[allow(unsafe_code)]
        unsafe {
            to.add(at).cast::<[u8; TEXT_BYTES]>().write_unaligned(text);
        }
        let len = usize::from(lens.get(code).copied().unwrap_or(0));
        at = at.wrapping_add(len.min(TEXT_BYTES));
        at as u32
    }));
    // SAFETY: each row wrote the bytes from where the one before it ended, so all up to `at` are
    // written, and `at` is within the capacity, as above.
    #[allow(unsafe_code)]
    unsafe {
        bytes.set_len(at);
    }
}
