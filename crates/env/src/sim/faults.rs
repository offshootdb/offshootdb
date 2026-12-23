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
        Faults {
            torn_writes: false,
            reorder_unsynced: false,
            drop_unsynced: false,
            sync_error_rate: 0.0,
            read_error_rate: 0.0,
            bit_flip_rate: 0.0,
            disk_full_at: None,
            short_reads: false,
            lost_renames: false,
        }
    }

    /// Everything a crash can do, and no errors while running.
    pub fn crashes() -> Faults {
        Faults {
            torn_writes: true,
            reorder_unsynced: true,
            drop_unsynced: true,
            lost_renames: true,
            ..Faults::none()
        }
    }
}
