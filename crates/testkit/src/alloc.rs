//! A global allocator that counts, for memory tests. Built in M01-S6.

// `GlobalAlloc` is an unsafe trait: the one place outside `kernels` and the I/O modules.
#![allow(unsafe_code)]
