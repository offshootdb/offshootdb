//! Settings written as TOML and as variables load the same values, the last source wins, and a
//! bad key or value is refused without the value being shown.
//!
//! Built from `DEFS`, so the settings of later milestones are covered when they are added.
//! `TEST_SEED=<n>` replays a failure.

use base::Error;
use base::branding::ENV_PREFIX;
use base::settings::{DEFS, SettingDef, SettingKind, SettingSource, Settings};
use proptest::prelude::*;
use proptest::sample::select;
use proptest::test_runner::{Config, RngSeed, TestCaseResult, TestRunner};
use std::collections::{BTreeMap, BTreeSet};

fn check<S: Strategy>(strategy: S, test: impl Fn(S::Value) -> TestCaseResult) {
    let seed: u64 =
        std::env::var("TEST_SEED").map_or(1, |text| text.parse().expect("TEST_SEED is a number"));
    let config = Config {
        rng_seed: RngSeed::Fixed(seed),
        failure_persistence: None,
        ..Config::default()
    };
    if let Err(error) = TestRunner::new(config).run(&strategy, test) {
        panic!("TEST_SEED={seed}: {error}");
    }
}

fn defs() -> Vec<&'static SettingDef> {
    DEFS.iter().flat_map(|area| area.iter()).collect()
}

fn variable(key: &str) -> String {
    format!("{ENV_PREFIX}{}", key.to_uppercase().replace('.', "_"))
}

/// One value of one setting, written both ways, and as `--print-settings` shows it.
#[derive(Clone, Debug)]
struct Written {
    key: &'static str,
    toml: String,
    variable: String,
    /// `None` when the loader may write it another way than it was given.
    shown: Option<String>,
}

fn written(key: &'static str, toml: String, variable: String, shown: Option<String>) -> Written {
    Written {
        key,
        toml,
        variable,
        shown,
    }
}

fn plain(key: &'static str, text: String) -> Written {
    written(key, text.clone(), text.clone(), Some(text))
}

fn quoted(key: &'static str, text: String) -> Written {
    let toml = toml::Value::String(text.clone()).to_string();
    written(key, toml, text.clone(), Some(text))
}

/// A size in range: a plain number of bytes, or a number with a unit.
fn size(key: &'static str, min: u64, max: u64) -> BoxedStrategy<Written> {
    let plain_bytes = (min..=max.min(i64::MAX as u64)).prop_map(move |n| {
        let text = n.to_string();
        written(key, text.clone(), text, None)
    });
    let units = [("KB", 10), ("MB", 20), ("GB", 30), ("TB", 40)];
    let with_unit: Vec<_> = units
        .into_iter()
        .filter_map(|(name, shift)| {
            let unit = 1u64 << shift;
            let (low, high) = (min.div_ceil(unit), max / unit);
            (low <= high).then(|| {
                (low..=high, select(&["", " "][..])).prop_map(move |(n, gap)| {
                    let text = format!("{n}{gap}{name}");
                    written(key, format!("\"{text}\""), text, None)
                })
            })
        })
        .map(Strategy::boxed)
        .collect();
    if with_unit.is_empty() {
        return plain_bytes.boxed();
    }
    prop_oneof![plain_bytes, proptest::strategy::Union::new(with_unit)].boxed()
}

/// A value in range for the setting. A switch that is not built is only ever off.
fn valid(def: &'static SettingDef) -> BoxedStrategy<Written> {
    let key = def.key;
    match def.kind {
        SettingKind::Bool => {
            let can_be_on = Settings::from_sources(Some(&format!("{key} = true")), &[]).is_ok();
            any::<bool>()
                .prop_map(move |on| plain(key, (on && can_be_on).to_string()))
                .boxed()
        }
        SettingKind::Int { min, max } => (min..=max)
            .prop_map(move |n| plain(key, n.to_string()))
            .boxed(),
        SettingKind::Float { min, max } => (min..=max)
            .prop_map(move |x| written(key, format!("{x:?}"), format!("{x:?}"), None))
            .boxed(),
        SettingKind::Bytes { min, max } => size(key, min, max),
        SettingKind::Text { max_len } => proptest::string::string_regex("[ -~]{0,40}")
            .expect("a valid expression")
            .prop_map(move |mut text| {
                text.truncate(max_len);
                quoted(key, text)
            })
            .boxed(),
        SettingKind::Choice(all) => select(all)
            .prop_map(move |text| quoted(key, text.to_owned()))
            .boxed(),
    }
}

/// Some of the settings, each with a value in range.
fn some_settings() -> impl Strategy<Value = Vec<Written>> {
    let all: Vec<_> = defs()
        .into_iter()
        .map(|def| proptest::option::of(valid(def)))
        .collect();
    all.prop_map(|values| values.into_iter().flatten().collect())
}

/// `config.toml` text: the keys of one area under a header, or every key dotted.
fn as_toml(values: &[Written], headers: bool) -> String {
    if !headers {
        return values
            .iter()
            .map(|v| format!("{} = {}\n", v.key, v.toml))
            .collect();
    }
    let mut areas: BTreeMap<&str, String> = BTreeMap::new();
    for value in values {
        let (area, name) = value.key.split_once('.').expect("area.name");
        let lines = areas.entry(area).or_default();
        lines.push_str(&format!("{name} = {}\n", value.toml));
    }
    areas
        .iter()
        .map(|(area, lines)| format!("[{area}]\n{lines}"))
        .collect()
}

fn as_variables(values: &[Written]) -> Vec<(String, String)> {
    values
        .iter()
        .map(|v| (variable(v.key), v.variable.clone()))
        .collect()
}

fn values_of(settings: &Settings) -> BTreeMap<&'static str, (String, SettingSource)> {
    settings
        .describe()
        .into_iter()
        .map(|row| (row.key, (row.value, row.source)))
        .collect()
}

#[test]
fn toml_and_variables_load_the_same_values() {
    check((some_settings(), any::<bool>()), |(values, headers)| {
        let file = as_toml(&values, headers);
        let from_file = Settings::from_sources(Some(&file), &[]);
        let from_variables = Settings::from_sources(None, &as_variables(&values));
        let (from_file, from_variables) = match (from_file, from_variables) {
            (Ok(file), Ok(variables)) => (file, variables),
            other => return Err(TestCaseError::fail(format!("{other:?} for {file}"))),
        };
        prop_assert_eq!(&from_file.memory, &from_variables.memory);
        prop_assert_eq!(&from_file.experimental, &from_variables.experimental);

        let set: BTreeSet<_> = values.iter().map(|v| v.key).collect();
        for (key, (value, source)) in values_of(&from_file) {
            let expected = match set.contains(key) {
                true => SettingSource::File,
                false => SettingSource::Default,
            };
            prop_assert_eq!(source, expected, "{}", key);
            let given = values.iter().find(|v| v.key == key);
            if let Some(shown) = given.and_then(|v| v.shown.as_ref()) {
                prop_assert_eq!(&value, shown, "{}", key);
            }
        }
        // What is shown can be read again, and means the same.
        let again: Vec<_> = values_of(&from_file)
            .into_iter()
            .map(|(key, (value, _))| (variable(key), value))
            .collect();
        let again = Settings::from_sources(None, &again).expect("shown values load");
        prop_assert_eq!(&again.memory, &from_file.memory);
        prop_assert_eq!(&again.experimental, &from_file.experimental);
        Ok(())
    });
}

#[test]
fn the_last_source_wins() {
    let strategy = (some_settings(), some_settings(), any::<bool>());
    check(strategy, |(file, variables, headers)| {
        let text = as_toml(&file, headers);
        let both = Settings::from_sources(Some(&text), &as_variables(&variables));
        let both = both.map_err(|error| TestCaseError::fail(format!("{error} for {text}")))?;
        // Each key alone, from whichever of the two should have set it.
        let alone = |value: &Written| {
            let one = as_variables(std::slice::from_ref(value));
            let settings = Settings::from_sources(None, &one).expect("a valid value");
            values_of(&settings)[value.key].0.clone()
        };
        let loaded = values_of(&both);
        let defaults = values_of(&Settings::default());
        for def in defs() {
            let (value, source) = &loaded[def.key];
            let in_variables = variables.iter().find(|v| v.key == def.key);
            let in_file = file.iter().find(|v| v.key == def.key);
            let (expected, from) = match (in_variables, in_file) {
                (Some(v), _) => (alone(v), SettingSource::Variable),
                (None, Some(v)) => (alone(v), SettingSource::File),
                (None, None) => (defaults[def.key].0.clone(), SettingSource::Default),
            };
            prop_assert_eq!(value, &expected, "{}", def.key);
            prop_assert_eq!(*source, from, "{}", def.key);
        }
        Ok(())
    });
}

/// Any key, sometimes under a real area or under a real key.
fn unknown_key() -> impl Strategy<Value = String> {
    let known: BTreeSet<&str> = defs().iter().map(|d| d.key).collect();
    let areas: Vec<&str> = known.iter().map(|k| k.split('.').next().unwrap()).collect();
    let keys: Vec<&str> = known.iter().copied().collect();
    let name = "[a-z][a-z0-9_]{0,10}";
    let under = prop_oneof![
        Just(String::new()),
        select(areas).prop_map(|area| format!("{area}.")),
        select(keys).prop_map(|key| format!("{key}.")),
    ];
    let names = proptest::collection::vec(name, 1..4);
    (under, names)
        .prop_map(|(under, names)| format!("{under}{}", names.join(".")))
        .prop_filter("a real key", move |key| !known.contains(key.as_str()))
}

fn message(result: Result<Settings, Error>) -> Result<String, TestCaseError> {
    match result {
        Err(Error::InvalidArgument(message)) => Ok(message),
        other => Err(TestCaseError::fail(format!("{other:?}"))),
    }
}

#[test]
fn an_unknown_key_is_always_refused_and_its_value_is_never_shown() {
    let strategy = (unknown_key(), "s3cr3t-[A-Z0-9]{8}", any::<bool>());
    check(strategy, |(key, value, headers)| {
        let file = match key.rsplit_once('.') {
            Some((area, name)) if headers => format!("[{area}]\n{name} = \"{value}\"\n"),
            _ => format!("{key} = \"{value}\"\n"),
        };
        let text = message(Settings::from_sources(Some(&file), &[]))?;
        prop_assert!(text.contains(&key), "{} lacks {}", text, key);
        prop_assert!(!text.contains(&value), "{}", text);

        // Some other key may map to the variable of a real one: `memory.total.bytes`.
        let name = variable(&key);
        if defs().iter().all(|def| variable(def.key) != name) {
            let vars = [(name.clone(), value.clone())];
            let text = message(Settings::from_sources(None, &vars))?;
            prop_assert!(text.contains(&name), "{} lacks {}", text, name);
            prop_assert!(!text.contains(&value), "{}", text);
        }
        Ok(())
    });
}

/// Values no setting of its kind takes. Numbers are long, so no range can contain their digits.
fn bad_value(kind: SettingKind) -> BoxedStrategy<String> {
    let word = "s3cr3t-[A-Z0-9]{8}";
    match kind {
        SettingKind::Text { max_len } => Just("s".repeat(max_len + 1)).boxed(),
        SettingKind::Bytes { min, .. } if min > 200_000 => {
            prop_oneof![word, (100_000..min).prop_map(|n| n.to_string())].boxed()
        }
        _ => word.boxed(),
    }
}

#[test]
fn a_bad_value_names_the_key_the_source_and_the_range_but_not_itself() {
    let strategy = select(defs()).prop_flat_map(|def| (Just(def), bad_value(def.kind)));
    let ranges: BTreeMap<_, _> = Settings::default()
        .describe()
        .into_iter()
        .map(|row| (row.key, row.range))
        .collect();
    check(strategy, |(def, value)| {
        let file = format!("{} = \"{value}\"", def.key);
        let vars = [(variable(def.key), value.clone())];
        let from_file = message(Settings::from_sources(Some(&file), &[]))?;
        let from_variable = message(Settings::from_sources(None, &vars))?;
        for (text, source) in [(from_file, "config.toml"), (from_variable, &vars[0].0)] {
            prop_assert!(text.contains(def.key), "{}", text);
            prop_assert!(text.contains(source), "{}", text);
            prop_assert!(text.contains(&ranges[def.key]), "{}", text);
            prop_assert!(!text.contains(&value), "{}", text);
        }
        Ok(())
    });
}

/// Also shows that the loader uses these names.
#[test]
fn no_two_keys_map_to_one_variable_name() {
    let names: BTreeSet<String> = defs().iter().map(|d| variable(d.key)).collect();
    assert_eq!(names.len(), defs().len());
    for def in defs() {
        let vars = [(
            variable(def.key),
            values_of(&Settings::default())[def.key].0.clone(),
        )];
        let settings = Settings::from_sources(None, &vars).expect("its own default");
        for (key, (_, source)) in values_of(&settings) {
            assert_eq!(source == SettingSource::Variable, key == def.key, "{key}");
        }
    }
}
