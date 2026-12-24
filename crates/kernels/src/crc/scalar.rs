//! The plain loop, one byte a step through a table of 256 entries.

use super::Table;

/// `0x1EDC6F41` with its bits reversed, for a checksum that takes the low bit first.
const POLYNOMIAL: u32 = 0x82F6_3B78;

/// What the low byte of the checksum adds after eight more bits.
const BYTES: [u32; 256] = byte_table();

const fn byte_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut byte = 0;
    while byte < 256 {
        let mut crc = byte as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = (crc >> 1) ^ if crc & 1 == 1 { POLYNOMIAL } else { 0 };
            bit += 1;
        }
        table[byte] = crc;
        byte += 1;
    }
    table
}

pub(super) fn table() -> Table {
    Table {
        name: "scalar",
        crc32c,
    }
}

fn crc32c(seed: u32, bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!seed, |crc, &byte| {
        (crc >> 8) ^ BYTES[usize::from(crc as u8 ^ byte)]
    })
}
