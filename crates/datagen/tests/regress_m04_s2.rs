//! Bugs found once in M04-S2.

use datagen::toolcalls::ToolCalls;
use datagen::{Dataset, Scale, raw_bytes};

/// The sizes of the logs made `Scale(1)` of this seed 1.225 MiB: how many logs a MiB of rows held
/// was left to chance.
#[test]
fn toolcalls_of_seed_4998_are_within_20_percent_of_their_scale() {
    let batches = ToolCalls.rows(4998, Scale(1)).unwrap();
    let bytes: u64 = batches.map(|batch| raw_bytes(&batch.unwrap())).sum();
    let mib = 1 << 20;
    assert!(
        (mib * 4 / 5..=mib * 6 / 5).contains(&bytes),
        "seed 4998: {bytes} raw bytes at scale 1"
    );
}
