//! Reading settings from their sources. Built in M01-S9.

use super::Settings;
use crate::error::{Error, Result};

/// Where each value that is not a default came from. M01-S9 fills it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sources {
    _private: (),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingSource {
    Default,
    File,
    Variable,
}

/// One setting as `--print-settings` shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingRow {
    pub key: &'static str,
    pub value: String,
    pub default: &'static str,
    pub range: String,
    pub source: SettingSource,
    pub help: &'static str,
}

impl Settings {
    /// The settings of `config.toml` text and environment variables over the defaults. Variables
    /// without the branding prefix are ignored. An unknown key is an error.
    pub fn from_sources(file: Option<&str>, vars: &[(String, String)]) -> Result<Settings> {
        let _ = (file, vars);
        Err(Error::NotSupported("M01-S9"))
    }

    /// One row per setting, in key order.
    pub fn describe(&self) -> Vec<SettingRow> {
        unimplemented!("M01-S9")
    }
}

#[cfg(test)]
mod tests {
    use crate::settings::DEFS;
    use std::collections::BTreeSet;

    #[test]
    fn keys_are_unique_and_give_distinct_variable_names() {
        let defs: Vec<_> = DEFS.iter().flat_map(|area| area.iter()).collect();
        let keys: BTreeSet<_> = defs.iter().map(|d| d.key).collect();
        let names: BTreeSet<_> = keys
            .iter()
            .map(|k| k.to_uppercase().replace('.', "_"))
            .collect();
        assert_eq!(keys.len(), defs.len());
        assert_eq!(names.len(), defs.len());
        for def in defs {
            assert!(!def.help.is_empty(), "{}", def.key);
            assert!(!def.default.is_empty(), "{}", def.key);
        }
    }
}
