//! The synchronisation types of lock-free code. Under `--cfg loom` they are loom's, so a loom test
//! can try every interleaving.

/// Always the standard one: `self: &Arc<Self>` works with no other.
pub use std::sync::Arc;

#[cfg(loom)]
pub use loom::sync::atomic::{AtomicU64, Ordering};
#[cfg(loom)]
pub use loom::sync::{Mutex, MutexGuard};

#[cfg(not(loom))]
pub use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(not(loom))]
pub use std::sync::{Mutex, MutexGuard};
