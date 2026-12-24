//! What the program's cgroup says about its memory. M02-S6 fills it.

use base::{Error, Result};

const SLICE: &str = "M02-S6";

/// Bytes, and counts of out-of-memory events.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CgroupUse {
    /// `None`: no limit.
    pub memory_max: Option<u64>,
    pub memory_swap_max: Option<u64>,
    pub memory_peak: u64,
    pub oom: u64,
    pub oom_kill: u64,
}

impl CgroupUse {
    /// Linux only.
    pub fn read() -> Result<CgroupUse> {
        Err(Error::NotSupported(SLICE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_is_not_built() {
        assert!(matches!(CgroupUse::read(), Err(Error::NotSupported(SLICE))));
    }
}
