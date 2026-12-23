//! `experimental.*`: the switches of contracts B22, all off by default. The switches of M27 and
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

    /// Whether this feature's switch is on, and the key of the switch.
    fn switch(self, switches: &ExperimentalSettings) -> (bool, &'static str) {
        match self {
            Feature::Branches => (switches.branches, "experimental.branches"),
            Feature::Encryption => (switches.encryption, "experimental.encryption"),
            Feature::SafeRetries => (switches.safe_retries, "experimental.safe_retries"),
            Feature::Audit => (switches.audit, "experimental.audit"),
            Feature::Server => (switches.server, "experimental.server"),
            Feature::Serializable => (switches.serializable, "experimental.serializable"),
            Feature::Backup => (switches.backup, "experimental.backup"),
            Feature::RowSecurity => (switches.row_security, "experimental.row_security"),
            Feature::BranchMerge => (switches.branch_merge, "experimental.branch_merge"),
            Feature::Vectors => (switches.vectors, "experimental.vectors"),
            Feature::FullText => (switches.full_text, "experimental.full_text"),
            Feature::Gpu => (switches.gpu, "experimental.gpu"),
        }
    }
}

/// Whether each feature is built, in the order of [`Feature::ALL`]. The scaffold of a milestone
/// flips the flag of its own feature; until then its switch cannot be turned on.
const BUILT: [(Feature, bool); Feature::ALL.len()] = [
    (Feature::Branches, false),
    (Feature::Encryption, false),
    (Feature::SafeRetries, false),
    (Feature::Audit, false),
    (Feature::Server, false),
    (Feature::Serializable, false),
    (Feature::Backup, false),
    (Feature::RowSecurity, false),
    (Feature::BranchMerge, false),
    (Feature::Vectors, false),
    (Feature::FullText, false),
    (Feature::Gpu, false),
];

/// `NotSupported`, naming the switch, when one is on for a feature that is not built.
pub(super) fn refuse_unbuilt(settings: &Settings) -> Result<()> {
    refuse_on_but_not_built(settings, &BUILT)
}

fn refuse_on_but_not_built(settings: &Settings, built: &[(Feature, bool)]) -> Result<()> {
    for &(feature, is_built) in built {
        let (on, key) = feature.switch(&settings.experimental);
        if on && !is_built {
            return Err(Error::NotSupported(key));
        }
    }
    Ok(())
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
        match feature.switch(&self.experimental) {
            (true, _) => Ok(()),
            (false, key) => Err(Error::NotSupported(key)),
        }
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

    /// Settings with only the switch of `feature` on.
    fn only(feature: Feature) -> Settings {
        let mut settings = Settings::default();
        let (_, key) = feature.switch(&settings.experimental);
        let def = DEFS.iter().find(|def| def.key == key).unwrap();
        (def.set)(&mut settings, SettingValue::Bool(true)).unwrap();
        settings
    }

    #[test]
    fn require_names_the_switch_that_is_off() {
        for (index, feature) in Feature::ALL.into_iter().enumerate() {
            let key = DEFS[index].key;
            assert_eq!(
                Settings::default().require(feature),
                Err(Error::NotSupported(key))
            );
            let settings = only(feature);
            assert_eq!((DEFS[index].get)(&settings), SettingValue::Bool(true));
            for other in Feature::ALL {
                assert_eq!(settings.require(other).is_ok(), other == feature, "{key}");
            }
        }
    }

    #[test]
    fn only_a_built_feature_can_be_turned_on() {
        // Holds whatever a later scaffold marks as built.
        for (index, &(feature, is_built)) in BUILT.iter().enumerate() {
            assert_eq!(feature, Feature::ALL[index]);
            let key = DEFS[index].key;
            let expected = if is_built {
                Ok(())
            } else {
                Err(Error::NotSupported(key))
            };
            assert_eq!(refuse_unbuilt(&only(feature)), expected);

            let settings = only(feature);
            let with = |flag| [(feature, flag)];
            assert_eq!(refuse_on_but_not_built(&settings, &with(true)), Ok(()));
            assert_eq!(
                refuse_on_but_not_built(&settings, &with(false)),
                Err(Error::NotSupported(key))
            );
        }
        let none = Feature::ALL.map(|feature| (feature, false));
        assert_eq!(refuse_on_but_not_built(&Settings::default(), &none), Ok(()));
    }

    #[test]
    fn the_loader_refuses_a_switch_that_is_not_built_unless_a_later_source_turns_it_off() {
        for (index, &(_, is_built)) in BUILT.iter().enumerate() {
            let key = DEFS[index].key;
            let on = format!("{key} = true");
            let loaded = Settings::from_sources(Some(&on), &[]);
            match is_built {
                true => assert!(loaded.is_ok(), "{key}"),
                false => assert_eq!(loaded, Err(Error::NotSupported(key))),
            }
            let name = key.to_uppercase().replace('.', "_");
            let off = (
                format!("{}{name}", crate::branding::ENV_PREFIX),
                "false".to_owned(),
            );
            assert!(Settings::from_sources(Some(&on), &[off]).is_ok(), "{key}");
        }
    }
}
