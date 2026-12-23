//! What the simulator may do to the disk. Built in M01-S5.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Faults {
    /// A crash may keep only some 512-byte sectors of an unsynced write.
    pub torn_writes: bool,
    /// A crash may keep a later unsynced write and lose an earlier one.
    pub reorder_unsynced: bool,
    /// A crash may lose unsynced writes.
    pub drop_unsynced: bool,
    /// The fraction of syncs that fail.
    pub sync_error_rate: f64,
    /// The fraction of reads that fail.
    pub read_error_rate: f64,
    /// The fraction of reads that return one flipped bit.
    pub bit_flip_rate: f64,
    /// The disk is full after this many bytes.
    pub disk_full_at: Option<u64>,
    /// Some reads end before the buffer is full.
    pub short_reads: bool,
    /// A crash may undo names that were not synced.
    pub lost_renames: bool,
}

impl Faults {
    /// Nothing goes wrong.
    pub fn none() -> Faults {
        unimplemented!("M01-S5")
    }

    /// Everything a crash can do, and no errors while running.
    pub fn crashes() -> Faults {
        unimplemented!("M01-S5")
    }
}
