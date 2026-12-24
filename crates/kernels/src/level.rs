//! Whether this process may use the wide kernels: `KERNELS=scalar` says no.

use std::ffi::OsStr;
use std::sync::OnceLock;

/// The variable that forces the plain loops.
const VARIABLE: &str = "KERNELS";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    /// The plain loops of `scalar.rs`.
    Scalar,
    /// The best version this machine can run.
    Best,
}

/// Read from the environment once per process.
fn level() -> Level {
    static LEVEL: OnceLock<Level> = OnceLock::new();
    *LEVEL.get_or_init(|| from_setting(std::env::var_os(VARIABLE).as_deref()))
}

fn from_setting(value: Option<&OsStr>) -> Level {
    if value == Some(OsStr::new("scalar")) {
        Level::Scalar
    } else {
        Level::Best
    }
}

/// The version this process runs: the plain one, or the wide one when this machine has it and
/// `KERNELS` allows it.
pub(crate) fn choose<T>(scalar: T, wide: Option<T>) -> T {
    match level() {
        Level::Scalar => scalar,
        Level::Best => wide.unwrap_or(scalar),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_word_scalar_forces_the_plain_loops() {
        assert_eq!(from_setting(None), Level::Best);
        assert_eq!(from_setting(Some(OsStr::new("scalar"))), Level::Scalar);
        for other in ["", "Scalar", "avx2", "0"] {
            assert_eq!(from_setting(Some(OsStr::new(other))), Level::Best);
        }
    }

    #[test]
    fn the_choice_follows_the_variable_of_this_run() {
        let forced = std::env::var_os(VARIABLE).as_deref() == Some(OsStr::new("scalar"));
        assert_eq!(choose(1, Some(2)), if forced { 1 } else { 2 });
        assert_eq!(choose(1, None), 1);
    }
}
