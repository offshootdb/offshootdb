//! The plain loop, slicing by 8: eight bytes a step through eight tables of 256 entries. For a
//! machine without the CPU's instruction, and for `KERNELS=scalar`.

use super::Table;

/// `0x1EDC6F41` with its bits reversed, for a checksum that takes the low bit first.
const POLYNOMIAL: u32 = 0x82F6_3B78;

/// `TABLES[0][b]` is what the low byte `b` of the checksum adds after eight more bits.
/// `TABLES[k][b]` is the same with `k` further bytes behind it.
static TABLES: [[u32; 256]; 8] = tables();

const fn tables() -> [[u32; 256]; 8] {
    let mut tables = [[0; 256]; 8];
    let mut byte = 0;
    while byte < 256 {
        let mut crc = byte as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = (crc >> 1) ^ if crc & 1 == 1 { POLYNOMIAL } else { 0 };
            bit += 1;
        }
        tables[0][byte] = crc;
        byte += 1;
    }
    let mut behind = 1;
    while behind < 8 {
        let mut byte = 0;
        while byte < 256 {
            let before = tables[behind - 1][byte];
            tables[behind][byte] = (before >> 8) ^ tables[0][(before & 0xFF) as usize];
            byte += 1;
        }
        behind += 1;
    }
    tables
}

pub(super) fn table() -> Table {
    Table {
        name: "scalar",
        crc32c,
    }
}

fn crc32c(seed: u32, bytes: &[u8]) -> u32 {
    let [t0, t1, t2, t3, t4, t5, t6, t7] = &TABLES;
    let of = |table: &[u32; 256], byte: u8| table[usize::from(byte)];
    let (words, rest) = bytes.as_chunks::<8>();
    let mut crc = !seed;
    for &[b0, b1, b2, b3, b4, b5, b6, b7] in words {
        let [c0, c1, c2, c3] = (crc ^ u32::from_le_bytes([b0, b1, b2, b3])).to_le_bytes();
        crc = of(t7, c0)
            ^ of(t6, c1)
            ^ of(t5, c2)
            ^ of(t4, c3)
            ^ of(t3, b4)
            ^ of(t2, b5)
            ^ of(t1, b6)
            ^ of(t0, b7);
    }
    !rest
        .iter()
        .fold(crc, |crc, &byte| (crc >> 8) ^ of(t0, crc as u8 ^ byte))
}
