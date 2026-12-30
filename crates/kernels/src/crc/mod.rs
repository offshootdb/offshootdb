//! CRC32C (Castagnoli), the checksum of a block (`docs/format.md` 3): polynomial `0x1EDC6F41`,
//! input and output reflected, start value and final XOR `0xFFFFFFFF`.

mod scalar;
mod x86;

use crate::level;
use std::sync::OnceLock;

/// The checksum of `bytes`, going on from `seed`: the checksum of what came before, or 0 at the
/// start. So `crc32c(crc32c(0, a), b)` is the checksum of `a` followed by `b`.
pub fn crc32c(seed: u32, bytes: &[u8]) -> u32 {
    active().crc32c(seed, bytes)
}

/// One version of the kernel.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Table {
    pub(crate) name: &'static str,
    pub(crate) crc32c: fn(u32, &[u8]) -> u32,
}

impl Table {
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// [`crc32c`] with this version.
    pub fn crc32c(&self, seed: u32, bytes: &[u8]) -> u32 {
        (self.crc32c)(seed, bytes)
    }
}

/// The versions this machine can run, the plain one first. For tests.
#[doc(hidden)]
pub fn versions() -> Vec<Table> {
    [
        Some(scalar::table()),
        Some(library()),
        x86::table_256(),
        x86::table(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The crate `crc32c`, which uses the CPU's instruction where there is one.
fn library() -> Table {
    Table {
        name: "crc32c",
        crc32c: ::crc32c::crc32c_append,
    }
}

fn active() -> &'static Table {
    static ACTIVE: OnceLock<Table> = OnceLock::new();
    ACTIVE.get_or_init(|| {
        let wide = x86::table().or_else(x86::table_256).unwrap_or_else(library);
        level::choose(scalar::table(), Some(wide))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_check_value_of_the_format_document() {
        assert_eq!(crc32c(0, b"123456789"), 0xE306_9283);
        for version in versions() {
            assert_eq!(
                version.crc32c(0, b"123456789"),
                0xE306_9283,
                "{}",
                version.name()
            );
        }
    }

    #[test]
    fn every_version_goes_on_from_a_seed() {
        let bytes: Vec<u8> = (0..200u32).map(|i| (i * 31 + 7) as u8).collect();
        let plain = scalar::table();
        let whole = plain.crc32c(0, &bytes);
        for version in versions() {
            assert_eq!(version.crc32c(0, &bytes), whole, "{}", version.name());
            for cut in [0, 1, 7, 8, 9, 100, 199, 200] {
                let (first, rest) = bytes.split_at(cut);
                let seed = version.crc32c(0, first);
                assert_eq!(
                    version.crc32c(seed, rest),
                    whole,
                    "{} at {cut}",
                    version.name()
                );
            }
            assert_eq!(version.crc32c(0, &[]), 0);
            assert_eq!(version.crc32c(7, &[]), 7);
        }
    }
}
