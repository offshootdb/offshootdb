//! `experimental.*`: the switches of contracts B22. Built out in M01-S9. The switches of M27 and
//! later are added by their own scaffolds.

use super::{SettingDef, SettingKind, SettingValue, Settings};
use crate::error::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    Branches,
    Encryption,
    SafeRetries,
    Audit,
    Server,
    Serializable,
    Backup,
    RowSecurity,
    BranchMerge,
    Vectors,
    FullText,
    Gpu,
}

impl Feature {
    pub const ALL: [Feature; 12] = [
        Feature::Branches,
        Feature::Encryption,
        Feature::SafeRetries,
        Feature::Audit,
        Feature::Server,
        Feature::Serializable,
        Feature::Backup,
        Feature::RowSecurity,
        Feature::BranchMerge,
        Feature::Vectors,
        Feature::FullText,
        Feature::Gpu,
    ];
}

/// All off by default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExperimentalSettings {
    pub branches: bool,
    pub encryption: bool,
    pub safe_retries: bool,
    pub audit: bool,
    pub server: bool,
    pub serializable: bool,
    pub backup: bool,
    pub row_security: bool,
    pub branch_merge: bool,
    pub vectors: bool,
    pub full_text: bool,
    pub gpu: bool,
}

macro_rules! switch {
    ($name:ident, $help:literal) => {
        SettingDef {
            key: concat!("experimental.", stringify!($name)),
            help: $help,
            default: "false",
            kind: SettingKind::Bool,
            session: false,
            set: |settings, value| {
                let SettingValue::Bool(on) = value else {
                    return Err(Error::InvalidArgument(
                        concat!("experimental.", stringify!($name), " takes true or false").into(),
                    ));
                };
                settings.experimental.$name = on;
                Ok(())
            },
            get: |settings| SettingValue::Bool(settings.experimental.$name),
        }
    };
}

/// In the order of [`Feature::ALL`].
pub const DEFS: &[SettingDef] = &[
    switch!(branches, "Branches"),
    switch!(encryption, "Encryption with one key per domain"),
    switch!(safe_retries, "Idempotency keys and conditional writes"),
    switch!(audit, "Actor and run ids on commits"),
    switch!(server, "The PostgreSQL protocol server"),
    switch!(serializable, "The SERIALIZABLE isolation level"),
    switch!(backup, "Online backup and restore"),
    switch!(row_security, "Row-level security"),
    switch!(branch_merge, "Row-level diff and merge of branches"),
    switch!(vectors, "Vector columns and search"),
    switch!(full_text, "Full-text search"),
    switch!(gpu, "The GPU module"),
];

impl Settings {
    /// `NotSupported`, naming the switch, when the feature is off.
    pub fn require(&self, feature: Feature) -> Result<()> {
        let _ = feature;
        Err(Error::NotSupported("M01-S9"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_feature_has_one_switch_that_is_off_and_can_be_turned_on() {
        assert_eq!(DEFS.len(), Feature::ALL.len());
        let mut settings = Settings::default();
        for def in DEFS {
            assert!(def.key.starts_with("experimental."), "{}", def.key);
            assert_eq!(
                (def.get)(&settings),
                SettingValue::Bool(false),
                "{}",
                def.key
            );
        }
        // Turning on one switch moves no other.
        for (on, def) in DEFS.iter().enumerate() {
            assert_eq!((def.set)(&mut settings, SettingValue::Bool(true)), Ok(()));
            for (index, other) in DEFS.iter().enumerate() {
                let expected = SettingValue::Bool(index <= on);
                assert_eq!((other.get)(&settings), expected, "{}", other.key);
            }
            assert!((def.set)(&mut settings, SettingValue::Int(0)).is_err());
        }
    }
}
