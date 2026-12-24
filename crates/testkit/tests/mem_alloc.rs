//! The counting allocator, installed: what a measured section reports.

// Tests start threads (contracts A3).
#![allow(clippy::disallowed_methods)]

use std::hint::black_box;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use testkit::alloc::{CountingAlloc, measure};

#[global_allocator]
static ALLOCATOR: CountingAlloc = CountingAlloc;

const MEGABYTE: usize = 1 << 20;

/// Within 1% of a megabyte. The counts are of the whole process, and the test harness
/// allocates a little of its own.
#[track_caller]
fn about_a_megabyte(bytes: usize) {
    let slack = MEGABYTE / 100;
    assert!(bytes.abs_diff(MEGABYTE) <= slack, "{bytes} bytes");
}

#[track_caller]
fn about_nothing(bytes: usize) {
    assert!(bytes <= MEGABYTE / 100, "{bytes} bytes");
}

// One test, so that no other test of this binary allocates while one measures.
#[test]
fn measure_reports_what_a_section_allocates() {
    let (kept, report) = measure(|| vec![7u8; MEGABYTE]);
    about_a_megabyte(report.current);
    about_a_megabyte(report.peak);
    about_a_megabyte(report.largest);
    assert!(report.count >= 1);

    // Freed inside the section: in the peak only.
    let ((), report) = measure(|| drop(black_box(vec![7u8; MEGABYTE])));
    about_nothing(report.current);
    about_a_megabyte(report.peak);

    // Freeing what the section did not allocate is not negative growth.
    let ((), report) = measure(|| drop(black_box(kept)));
    assert_eq!(report.current, 0);
    about_nothing(report.peak);

    // Growing by reallocation counts the growth once, not each step.
    let (grown, report) = measure(|| {
        let mut bytes = Vec::new();
        for i in 0..MEGABYTE {
            bytes.push(i as u8);
        }
        bytes
    });
    assert_eq!(grown.capacity(), MEGABYTE);
    about_a_megabyte(report.current);
    about_a_megabyte(report.peak);
    assert!(report.count > 10, "{report:?}");

    // The peak and the largest request start again with each section.
    let ((), report) = measure(|| {});
    about_nothing(report.peak);
    about_nothing(report.largest);
    assert!(report.count < 10, "{report:?}");

    // A panic inside a section does not block the next one.
    let failed = std::panic::catch_unwind(|| measure(|| panic!("inside")));
    assert!(failed.is_err());
    let ((), report) = measure(|| {});
    about_nothing(report.peak);

    // Sections on several threads never overlap.
    static INSIDE: AtomicBool = AtomicBool::new(false);
    let section = || {
        for _ in 0..200 {
            measure(|| {
                assert!(!INSIDE.swap(true, SeqCst), "two sections at once");
                std::thread::yield_now();
                INSIDE.store(false, SeqCst);
            });
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(section);
        }
    });
}
