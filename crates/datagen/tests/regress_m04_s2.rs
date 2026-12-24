//! Bugs found once in M04-S2.

use base::Value;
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

/// The `^` of a regular expression in a line of code was filled with hex digits, as if it were a
/// place for them.
#[test]
fn a_regex_in_a_line_of_code_keeps_its_anchor() {
    let mut seen = 0;
    for batch in ToolCalls.rows(1, Scale(1)).unwrap() {
        let batch = batch.unwrap();
        // The arguments and the result.
        for column in [7, 8] {
            for row in 0..batch.rows {
                let Value::Json(json) = batch.columns[column].get(row).unwrap() else {
                    panic!("not JSON");
                };
                for (at, start) in json.match_indices(" = /") {
                    let rest = &json[at + start.len()..];
                    assert!(rest.starts_with('^'), "row {row}: {:.20}", rest);
                    seen += 1;
                }
            }
        }
    }
    assert!(seen > 0);
}
