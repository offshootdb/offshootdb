//! Making the real [`Env`]. Built in M01-S4.

use crate::Env;
use base::{Error, Result};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RealOptions {
    /// Do not use `io_uring`, even where it works.
    pub force_pread: bool,
    /// Threads that read when `io_uring` is not used.
    pub read_threads: usize,
    /// Entries of one `io_uring` ring.
    pub ring_entries: u32,
    /// The stack of each background task's thread. 512 KB by default: the server's query workers
    /// are such tasks (contracts B11).
    pub task_stack_bytes: usize,
}

impl Default for RealOptions {
    fn default() -> RealOptions {
        RealOptions {
            force_pread: false,
            read_threads: 8,
            ring_entries: 64,
            task_stack_bytes: 512 << 10,
        }
    }
}

/// How the real [`Env`] came out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RealInfo {
    /// Whether reads go through `io_uring`.
    pub uring: bool,
    /// Why the system refused `io_uring`, when it did.
    pub uring_refused: Option<String>,
}

/// The real machine with the data folder at `root`.
pub fn real_with(root: &Path, opts: RealOptions) -> Result<(Env, RealInfo)> {
    let _ = (root, opts);
    Err(Error::NotSupported("M01-S4"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The server's query workers are tasks of this `Env`, and contracts B11 gives them 512 KB.
    #[test]
    fn a_task_gets_the_stack_of_a_query_worker() {
        assert_eq!(RealOptions::default().task_stack_bytes, 512 << 10);
    }
}
