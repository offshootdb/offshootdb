//! The one memory budget every large allocation goes through (contracts B2). Built in M01-S9.

use crate::error::{Error, Result};
use crate::sync::Arc;

/// What memory is used for (spec 6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BudgetLine {
    WriteBuffer,
    BranchMeta,
    VectorCentres,
    TopIndex,
    Process,
    Cache,
    Query,
    Connections,
}

#[derive(Debug)]
pub struct Budget {
    _private: (),
}

/// Bytes held on one line. Dropping it gives them back.
#[derive(Debug)]
pub struct Reservation {
    _private: (),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineUsage {
    pub line: BudgetLine,
    pub floor: u64,
    pub used: u64,
    pub peak: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BudgetUsage {
    pub total: u64,
    pub used_total: u64,
    pub peak_total: u64,
    pub lines: Vec<LineUsage>,
}

impl Budget {
    /// A budget of `total` bytes, with the bytes each line is sure to get.
    pub fn new(total: u64, floors: &[(BudgetLine, u64)]) -> Arc<Budget> {
        let _ = (total, floors);
        unimplemented!("M01-S9")
    }

    /// Reserves bytes, or fails with `OverBudget` after asking the cache to shrink.
    pub fn try_reserve(self: &Arc<Self>, line: BudgetLine, bytes: u64) -> Result<Reservation> {
        let _ = (line, bytes);
        Err(Error::NotSupported("M01-S9"))
    }

    /// Sets the hook that frees memory: it gets the bytes wanted and returns the bytes freed.
    pub fn on_pressure(&self, shrink: Box<dyn Fn(u64) -> u64 + Send + Sync>) {
        let _ = shrink;
        unimplemented!("M01-S9")
    }

    /// Used and peak bytes of every line.
    pub fn usage(&self) -> BudgetUsage {
        unimplemented!("M01-S9")
    }
}

impl Reservation {
    /// Holds `by` more bytes. On failure the reservation keeps its old size.
    pub fn grow(&mut self, by: u64) -> Result<()> {
        let _ = by;
        Err(Error::NotSupported("M01-S9"))
    }

    /// Gives back `by` bytes, or everything if it holds less.
    pub fn shrink(&mut self, by: u64) {
        let _ = by;
        unimplemented!("M01-S9")
    }

    pub fn bytes(&self) -> u64 {
        unimplemented!("M01-S9")
    }
}
