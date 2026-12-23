//! `memory.*`. Built out in M01-S9 and M06.

use super::{SettingDef, SettingKind, SettingValue, Settings};
use crate::error::{Error, Result};

const DEFAULT_TOTAL_BYTES: u64 = 64 << 20;
const MAX_TOTAL_BYTES: u64 = 16 << 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemorySettings {
    pub total_bytes: u64,
}

impl Default for MemorySettings {
    fn default() -> MemorySettings {
        MemorySettings {
            total_bytes: DEFAULT_TOTAL_BYTES,
        }
    }
}

pub const DEFS: &[SettingDef] = &[SettingDef {
    key: "memory.total_bytes",
    help: "All the memory the database may use",
    default: "64 MB",
    kind: SettingKind::Bytes {
        min: DEFAULT_TOTAL_BYTES,
        max: MAX_TOTAL_BYTES,
    },
    session: false,
    set: set_total_bytes,
    get: |settings| SettingValue::Bytes(settings.memory.total_bytes),
}];

fn set_total_bytes(settings: &mut Settings, value: SettingValue) -> Result<()> {
    let SettingValue::Bytes(bytes) = value else {
        return Err(Error::InvalidArgument(
            "memory.total_bytes takes a number of bytes".into(),
        ));
    };
    settings.memory.total_bytes = bytes;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn total_bytes_is_64_mb_by_default_and_can_be_set() {
        let def = DEFS[0];
        let mut settings = Settings::default();
        assert_eq!((def.get)(&settings), SettingValue::Bytes(64 << 20));
        assert_eq!(
            (def.set)(&mut settings, SettingValue::Bytes(1 << 30)),
            Ok(())
        );
        assert_eq!(settings.memory.total_bytes, 1 << 30);
        assert!((def.set)(&mut settings, SettingValue::Int(1)).is_err());
        assert_eq!(settings.memory.total_bytes, 1 << 30);
    }
}
