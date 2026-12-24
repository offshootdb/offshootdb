//! The simulated world. Built in M01-S5.

use super::Faults;
use crate::Env;
use base::{Error, Result};
use std::time::Duration;

/// A disk, a clock, randomness and tasks, all decided by one seed.
pub struct Sim {
    _private: (),
}

impl Sim {
    pub fn new(seed: u64, faults: Faults) -> Sim {
        let _ = (seed, faults);
        unimplemented!("M01-S5")
    }

    /// The [`Env`] of this world.
    pub fn env(&self) -> Env {
        unimplemented!("M01-S5")
    }

    /// Lets the tasks run for `steps` turns, or until everything is idle with no timer.
    pub fn run(&self, steps: u64) -> Result<()> {
        let _ = steps;
        Err(Error::NotSupported("M01-S5"))
    }

    /// A new world with the disk as a crash at this moment could leave it. This one is dead.
    pub fn crash(&self) -> Sim {
        unimplemented!("M01-S5")
    }

    /// Freezes the disk after `disk_ops` more calls that change it, also in the middle of a
    /// step.
    pub fn cut_power_after(&self, disk_ops: u64) {
        let _ = disk_ops;
        unimplemented!("M01-S5")
    }

    /// Moves the clock forward.
    pub fn advance(&self, by: Duration) {
        let _ = by;
        unimplemented!("M01-S5")
    }

    /// One line per disk call, step, clock move and fault.
    pub fn trace(&self) -> String {
        unimplemented!("M01-S5")
    }
}
