//! Bugs found in M01-S9, kept fixed. The two races of the memory budget need loom, so their tests
//! are in `loom_budget.rs`.

use base::{Error, Settings};

/// The TOML parser keeps to its own limit on nesting and still overflows the stack, which ends the
/// process: a key of 79 names over 10 inline tables did so in a debug build on a 2 MB stack.
#[test]
#[allow(clippy::disallowed_methods)]
fn a_nested_config_file_is_an_error_and_not_a_stack_overflow() {
    let key = vec!["a"; 79].join(".");
    let open = format!("{{{key}=").repeat(79);
    let close = "}".repeat(79);
    let text = format!("[{key}]\n{key}={open}1{close}\n");
    // As small as the stack of a background task.
    let thread = std::thread::Builder::new()
        .stack_size(512 << 10)
        .spawn(move || Settings::from_sources(Some(&text), &[]));
    let loaded = thread.unwrap().join().unwrap();
    assert!(
        matches!(loaded, Err(Error::InvalidArgument(_))),
        "{loaded:?}"
    );
}
