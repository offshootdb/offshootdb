//! A global allocator that counts, for memory tests.
//!
//! A test installs it and measures a section:
//!
//! ```
//! use testkit::alloc::{CountingAlloc, measure};
//!
//! #[global_allocator]
//! static ALLOCATOR: CountingAlloc = CountingAlloc;
//!
//! let (bytes, report) = measure(|| vec![0u8; 100_000]);
//! assert!(report.peak >= bytes.len() && report.peak < 256 * 1024);
//! ```
//!
//! The counts are of the whole process, so what other threads allocate meanwhile is in them.

// `GlobalAlloc` is an unsafe trait: the one place outside `kernels` and the I/O modules.
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

/// Bytes allocated and not freed.
static CURRENT: AtomicUsize = AtomicUsize::new(0);
/// The most [`CURRENT`] has been since a measured section started.
static PEAK: AtomicUsize = AtomicUsize::new(0);
/// Allocation requests.
static COUNT: AtomicUsize = AtomicUsize::new(0);
/// The largest request since a measured section started.
static LARGEST: AtomicUsize = AtomicUsize::new(0);

/// The system allocator, counting. Counting uses atomics only, so it never allocates.
pub struct CountingAlloc;

fn grew(by: usize) {
    let now = CURRENT.fetch_add(by, Relaxed).wrapping_add(by);
    PEAK.fetch_max(now, Relaxed);
}

fn requested(size: usize) {
    COUNT.fetch_add(1, Relaxed);
    LARGEST.fetch_max(size, Relaxed);
}

// SAFETY: every method passes its arguments on to `System` unchanged and returns what `System`
// returns, so `System`'s guarantees are this allocator's. The counting touches only atomics: it
// cannot unwind, allocate or reach the memory in question.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller keeps the rules of `alloc` for this layout.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            requested(layout.size());
            grew(layout.size());
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller keeps the rules of `alloc_zeroed` for this layout.
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            requested(layout.size());
            grew(layout.size());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: the caller got `pointer` from this allocator, so from `System`, with `layout`.
        unsafe { System.dealloc(pointer, layout) };
        CURRENT.fetch_sub(layout.size(), Relaxed);
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller got `pointer` from this allocator, so from `System`, with `layout`,
        // and keeps the rules of `realloc` for `new_size`.
        let moved = unsafe { System.realloc(pointer, layout, new_size) };
        if !moved.is_null() {
            requested(new_size);
            match new_size.checked_sub(layout.size()) {
                Some(more) => grew(more),
                None => {
                    CURRENT.fetch_sub(layout.size() - new_size, Relaxed);
                }
            }
        }
        moved
    }
}

/// What a measured section did to the heap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AllocReport {
    /// Bytes still allocated at the end, over what was at the start. 0 when it freed more.
    pub current: usize,
    /// The most bytes allocated at any moment, over what was at the start.
    pub peak: usize,
    /// Allocation requests, reallocations among them.
    pub count: usize,
    /// The largest single request.
    pub largest: usize,
}

/// Runs `f` and reports what it allocated. Two measured sections in one process never overlap,
/// so do not call this inside `f`: it would wait for itself.
///
/// Panics when [`CountingAlloc`] is not the global allocator: nothing would be counted, and a
/// memory test would pass whatever it allocated.
pub fn measure<R>(f: impl FnOnce() -> R) -> (R, AllocReport) {
    static SECTION: Mutex<()> = Mutex::new(());
    let _section = SECTION.lock().unwrap_or_else(PoisonError::into_inner);
    let probe = COUNT.load(Relaxed);
    drop(std::hint::black_box(Box::new(0u64)));
    assert!(
        COUNT.load(Relaxed) != probe,
        "measure needs `#[global_allocator] static A: CountingAlloc = CountingAlloc;`"
    );
    let start = CURRENT.load(Relaxed);
    PEAK.store(start, Relaxed);
    LARGEST.store(0, Relaxed);
    let count = COUNT.load(Relaxed);
    let result = f();
    let report = AllocReport {
        current: CURRENT.load(Relaxed).saturating_sub(start),
        peak: PEAK.load(Relaxed).saturating_sub(start),
        count: COUNT.load(Relaxed).wrapping_sub(count),
        largest: LARGEST.load(Relaxed),
    };
    (result, report)
}

// The nightly run checks these under Miri (the `miri` list in Cargo.toml).
#[cfg(test)]
mod tests {
    use super::*;

    // One test: the counters are shared, and this binary does not install the allocator, so
    // only these calls move them.
    #[test]
    fn every_call_is_counted() {
        // Nothing is installed here, so a memory test in this binary would count nothing.
        let refused = std::panic::catch_unwind(|| measure(|| {}));
        let message = refused.expect_err("measured without the allocator");
        assert!(
            message
                .downcast_ref::<&str>()
                .is_some_and(|m| m.starts_with("measure needs")),
        );

        let now = || (CURRENT.load(Relaxed), COUNT.load(Relaxed));
        let (start, count) = now();
        let small = Layout::from_size_align(100, 8).unwrap();
        // SAFETY: the layout has a size over zero, each pointer is checked, used with the
        // layout it has at that moment and freed once.
        unsafe {
            let first = CountingAlloc.alloc(small);
            assert!(!first.is_null());
            first.write_bytes(1, 100);
            assert_eq!(now(), (start + 100, count + 1));

            let grown = CountingAlloc.realloc(first, small, 300);
            assert!(!grown.is_null());
            assert_eq!(*grown.add(99), 1);
            assert_eq!(now(), (start + 300, count + 2));

            let large = Layout::from_size_align(300, 8).unwrap();
            let shrunk = CountingAlloc.realloc(grown, large, 40);
            assert!(!shrunk.is_null());
            assert_eq!(now(), (start + 40, count + 3));

            let zeroed = CountingAlloc.alloc_zeroed(small);
            assert!(!zeroed.is_null());
            assert_eq!(*zeroed.add(99), 0);
            assert_eq!(now(), (start + 140, count + 4));

            CountingAlloc.dealloc(zeroed, small);
            CountingAlloc.dealloc(shrunk, Layout::from_size_align(40, 8).unwrap());
        }
        assert_eq!(now(), (start, count + 4));
        assert!(PEAK.load(Relaxed) >= start + 300);
        assert!(LARGEST.load(Relaxed) >= 300);
    }
}
