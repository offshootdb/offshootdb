//! A buffer for direct I/O.

// Allocates and reads raw memory. Each use states why it is sound.
#![allow(unsafe_code)]

use base::{Error, Result};
use std::alloc::{Layout, alloc_zeroed, dealloc};
use std::ops::{Deref, DerefMut};
use std::ptr::NonNull;

const ALIGN: usize = 4096;

/// Bytes at an address that is a multiple of 4,096. The buffer holds no budget reservation; its
/// owner does.
pub struct AlignedBuf {
    ptr: NonNull<u8>,
    len: usize,
    layout: Layout,
}

impl AlignedBuf {
    /// A buffer of `len` zero bytes.
    pub fn zeroed(len: usize) -> Result<AlignedBuf> {
        let too_long = || Error::InvalidArgument(format!("cannot make a buffer of {len} bytes"));
        // Whole pages, and one even for no bytes: the allocator takes no empty layout.
        let size = len
            .max(1)
            .checked_next_multiple_of(ALIGN)
            .ok_or_else(too_long)?;
        let layout = Layout::from_size_align(size, ALIGN).map_err(|_| too_long())?;
        // SAFETY: the layout's size is at least one page, so not zero.
        let raw = unsafe { alloc_zeroed(layout) };
        let ptr = NonNull::new(raw).ok_or_else(|| Error::Io {
            op: "allocate",
            path: String::new(),
            kind: std::io::ErrorKind::OutOfMemory,
        })?;
        Ok(AlignedBuf { ptr, len, layout })
    }
}

impl Deref for AlignedBuf {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        // SAFETY: `ptr` points to `layout.size() >= len` initialised bytes that this value owns,
        // so they live and are not written while `self` is borrowed.
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }
}

impl DerefMut for AlignedBuf {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: as in `deref`, and `&mut self` makes this the only reference to the bytes.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}

impl Drop for AlignedBuf {
    fn drop(&mut self) {
        // SAFETY: `ptr` came from `alloc_zeroed` with this same layout and is freed only here.
        unsafe { dealloc(self.ptr.as_ptr(), self.layout) }
    }
}

// SAFETY: the buffer owns its memory alone, so sending it moves the only way to reach it.
unsafe impl Send for AlignedBuf {}
// SAFETY: a shared reference only reads the bytes.
unsafe impl Sync for AlignedBuf {}

impl std::fmt::Debug for AlignedBuf {
    // The bytes are left out: they may be rows.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AlignedBuf")
            .field("len", &self.len)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligned_and_zeroed() {
        for len in [0, 1, 4_097] {
            let mut buf = AlignedBuf::zeroed(len).unwrap();
            assert_eq!(buf.len(), len);
            assert_eq!(buf.as_ptr() as usize % 4096, 0, "{len} bytes");
            assert!(buf.iter().all(|b| *b == 0), "{len} bytes");
            buf.fill(0xA5);
            assert!(buf.iter().all(|b| *b == 0xA5), "{len} bytes");
        }
    }

    #[test]
    fn a_length_no_allocator_can_give_is_an_error() {
        for len in [usize::MAX, isize::MAX as usize] {
            assert!(AlignedBuf::zeroed(len).is_err());
        }
    }

    #[test]
    fn debug_shows_no_bytes() {
        let mut buf = AlignedBuf::zeroed(4).unwrap();
        buf.fill(b's');
        assert_eq!(format!("{buf:?}"), "AlignedBuf { len: 4, .. }");
    }
}
