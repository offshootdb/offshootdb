//! Settings: one file per area, combined here (contracts A6).
//!
//! Sources, last wins: defaults, `config.toml` in the data folder, environment variables with the
//! branding prefix, SQL `SET` for session settings.

pub mod experimental;
pub mod load;
pub mod memory;

use crate::error::Result;

pub use experimental::{ExperimentalSettings, Feature};
pub use load::{SettingRow, SettingSource, Sources};
pub use memory::MemorySettings;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub memory: MemorySettings,
    pub experimental: ExperimentalSettings,
    /// Where the values came from, for [`Settings::describe`].
    pub sources: Sources,
}

/// What one setting is, how to set it and how to read it.
#[derive(Clone, Copy, Debug)]
pub struct SettingDef {
    /// `area.name`, as in `config.toml`.
    pub key: &'static str,
    /// One line for `--print-settings`.
    pub help: &'static str,
    /// As it is written in `config.toml`.
    pub default: &'static str,
    /// The type and the range.
    pub kind: SettingKind,
    /// Whether SQL `SET` may change it.
    pub session: bool,
    /// Takes a value of `kind`. The loader checks the range first.
    pub set: fn(&mut Settings, SettingValue) -> Result<()>,
    pub get: fn(&Settings) -> SettingValue,
}

/// The type of a setting and the values it may take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SettingKind {
    Bool,
    Int {
        min: i64,
        max: i64,
    },
    Float {
        min: f64,
        max: f64,
    },
    /// A number of bytes, which may be written with KB, MB, GB or TB.
    Bytes {
        min: u64,
        max: u64,
    },
    Text {
        max_len: usize,
    },
    Choice(&'static [&'static str]),
}

/// The value of a setting. A `Choice` is a `Text`.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    Bytes(u64),
    Text(String),
}

/// Every setting, one table per area.
pub const DEFS: &[&[SettingDef]] = &[memory::DEFS, experimental::DEFS];
