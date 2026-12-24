//! Reading settings from their sources: the defaults, then the text of `config.toml`, then the
//! environment variables with the branding prefix. The last one wins.
//!
//! An error names the key, the source and what is allowed, never the value: a value may be a
//! secret. Parsing holds no budget reservation, because the budget comes from these settings; the
//! file is refused over 1 MB first.

use super::{DEFS, SettingDef, SettingKind, SettingValue, Settings, experimental};
use crate::branding::ENV_PREFIX;
use crate::error::{Error, Result};
use std::collections::BTreeMap;

const MAX_FILE_BYTES: usize = 1 << 20;
/// An error message shows at most this many characters of a name that is not a setting.
const MAX_SHOWN_CHARS: usize = 200;
const FILE: &str = "config.toml";
/// The parser recurses once per level of nesting and allows thousands of them, enough to overflow
/// a thread's stack and end the process. These two limits keep a file under 70 levels. A setting
/// needs one bracket and one dot.
const MAX_BRACKETS: usize = 4;
const MAX_DOTS: usize = 8;
/// Largest first, so a size is shown in the largest unit that divides it.
const UNITS: [(&str, u64); 4] = [
    ("TB", 1 << 40),
    ("GB", 1 << 30),
    ("MB", 1 << 20),
    ("KB", 1 << 10),
];

/// Where each value that is not a default came from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sources {
    changed: BTreeMap<&'static str, SettingSource>,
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
        let mut settings = Settings::default();
        if let Some(text) = file {
            settings.apply_file(text)?;
        }
        for (name, value) in vars {
            settings.apply_variable(name, value)?;
        }
        // Checked on the result, so a later source can turn a switch off again.
        experimental::refuse_unbuilt(&settings)?;
        Ok(settings)
    }

    /// One row per setting, in key order.
    pub fn describe(&self) -> Vec<SettingRow> {
        let mut rows: Vec<SettingRow> = defs()
            .map(|def| SettingRow {
                key: def.key,
                value: show(&(def.get)(self)),
                default: def.default,
                range: allowed(def.kind),
                source: self
                    .sources
                    .changed
                    .get(def.key)
                    .copied()
                    .unwrap_or(SettingSource::Default),
                help: def.help,
            })
            .collect();
        rows.sort_by_key(|row| row.key);
        rows
    }

    fn apply_file(&mut self, text: &str) -> Result<()> {
        if text.len() > MAX_FILE_BYTES {
            return Err(invalid(format!("{FILE} is over 1 MB")));
        }
        check_shape(text)?;
        // The parser's own message quotes the line, values and all: only the position is used.
        let table: toml::Table = text.parse().map_err(|error: toml::de::Error| {
            match error
                .span()
                .and_then(|span| text.as_bytes().get(..span.start))
            {
                Some(before) => not_toml(before),
                None => invalid(format!("{FILE} is not valid TOML")),
            }
        })?;
        self.apply_table("", &table)
    }

    /// Applies a table whose keys start with `prefix`. It goes only as deep as the settings do, so
    /// a deeply nested file cannot use up the stack here.
    fn apply_table(&mut self, prefix: &str, table: &toml::Table) -> Result<()> {
        for (name, value) in table {
            let key = dotted(prefix, name);
            // A quoted name may hold a dot. It is one name, not the path to a setting.
            if !name.contains('.') {
                // A table with something in it names keys under this one, which no setting has.
                let names_more = matches!(value, toml::Value::Table(t) if !t.is_empty());
                if !names_more && let Some(def) = defs().find(|def| def.key == key) {
                    let value = from_toml(def.kind, value);
                    self.apply(def, value, SettingSource::File, FILE)?;
                    continue;
                }
                if let toml::Value::Table(inner) = value
                    && is_area(&key)
                {
                    self.apply_table(&key, inner)?;
                    continue;
                }
            }
            return Err(unknown_key(key, value));
        }
        Ok(())
    }

    fn apply_variable(&mut self, name: &str, text: &str) -> Result<()> {
        if !name.starts_with(ENV_PREFIX) {
            return Ok(());
        }
        let Some(def) = defs().find(|def| variable_name(def.key) == name) else {
            return Err(invalid(format!(
                "no setting has the variable {}",
                shown(name)
            )));
        };
        let origin = format!("the variable {name}");
        let value = from_text(def.kind, text);
        self.apply(def, value, SettingSource::Variable, &origin)
    }

    /// Sets a value that was read and is in range; `None` is one that was not.
    fn apply(
        &mut self,
        def: &SettingDef,
        value: Option<SettingValue>,
        source: SettingSource,
        origin: &str,
    ) -> Result<()> {
        let Some(value) = value else {
            return Err(invalid(format!(
                "{} in {origin}: allowed is {}",
                def.key,
                allowed(def.kind)
            )));
        };
        (def.set)(self, value)?;
        self.sources.changed.insert(def.key, source);
        Ok(())
    }
}

/// Refuses, before the parser sees it, a file nested deeper than any settings are.
///
/// Brackets and dots are counted outside strings and comments, which are found exactly as the
/// parser's lexer finds them. A bracket that closes nothing is refused here too, so the parser is
/// never deeper than the count.
fn check_shape(text: &str) -> Result<()> {
    // The parser skips a byte order mark.
    let bytes = text.strip_prefix('\u{FEFF}').unwrap_or(text).as_bytes();
    let mut open = Vec::with_capacity(MAX_BRACKETS + 1);
    let mut dots = 0;
    let mut at = 0;
    while let Some(rest @ &[byte, ..]) = bytes.get(at..) {
        let mut len = 1;
        match byte {
            b'.' => dots += 1,
            b'[' => open.push(b']'),
            b'{' => open.push(b'}'),
            b']' | b'}' => {
                if open.pop() != Some(byte) {
                    return Err(not_toml(bytes.get(..at).unwrap_or_default()));
                }
            }
            b'#' => {
                len = rest
                    .iter()
                    .take_while(|&&b| b != b'\r' && b != b'\n')
                    .count()
            }
            b'"' | b'\'' => len = string_len(rest),
            b' ' | b'\t' | b'=' | b',' | b'\r' | b'\n' => {}
            // A bare word. A quote inside it starts no string.
            _ => len = rest.iter().take_while(|&&b| !ends_word(b)).count(),
        }
        // A dotted key ends at each of these.
        if matches!(
            byte,
            b'=' | b',' | b'\r' | b'\n' | b'[' | b']' | b'{' | b'}'
        ) {
            dots = 0;
        }
        if dots > MAX_DOTS || open.len() > MAX_BRACKETS {
            return Err(invalid(format!("{FILE} is nested too deeply")));
        }
        at += len;
    }
    Ok(())
}

fn ends_word(byte: u8) -> bool {
    b".=,[]{} \t#\r\n".contains(&byte)
}

/// The bytes of the string at the start of `rest`, quoted by its first byte.
fn string_len(rest: &[u8]) -> usize {
    let Some(&quote) = rest.first() else {
        return 0;
    };
    let triple = [quote; 3];
    let multiline = rest.starts_with(&triple);
    let mut at = if multiline { 3 } else { 1 };
    while let Some(tail @ &[byte, ..]) = rest.get(at..) {
        if multiline && tail.starts_with(&triple) {
            // Up to two more quotes belong to the string.
            let more = tail.iter().skip(3).take(2).take_while(|&&b| b == quote);
            return at + 3 + more.count();
        }
        if !multiline && byte == quote {
            return at + 1;
        }
        if !multiline && byte == b'\n' {
            return at;
        }
        // In a basic string a backslash takes a following backslash or quote with it.
        let escape = quote == b'"' && byte == b'\\' && matches!(tail.get(1), Some(b'\\' | b'"'));
        at += if escape { 2 } else { 1 };
    }
    rest.len()
}

/// The error for text that is not TOML, naming the line that follows `before`.
fn not_toml(before: &[u8]) -> Error {
    let line = before.iter().filter(|&&b| b == b'\n').count() + 1;
    invalid(format!("{FILE} is not valid TOML at line {line}"))
}

fn defs() -> impl Iterator<Item = &'static SettingDef> {
    DEFS.iter().flat_map(|area| area.iter())
}

fn dotted(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}.{name}")
    }
}

/// Whether some setting is under `key`.
fn is_area(key: &str) -> bool {
    defs().any(|def| {
        def.key
            .strip_prefix(key)
            .is_some_and(|rest| rest.starts_with('.'))
    })
}

/// The variable that sets `key`.
fn variable_name(key: &str) -> String {
    format!("{ENV_PREFIX}{}", key.to_ascii_uppercase().replace('.', "_"))
}

/// Names the whole key: down an unknown table to its first value.
fn unknown_key(mut key: String, mut value: &toml::Value) -> Error {
    while let toml::Value::Table(table) = value
        && let Some((name, inner)) = table.iter().next()
    {
        key = dotted(&key, name);
        value = inner;
    }
    invalid(format!("unknown setting {} in {FILE}", shown(&key)))
}

/// A name from a user, fit for a message: no control characters and not too long.
fn shown(name: &str) -> String {
    name.chars()
        .take(MAX_SHOWN_CHARS)
        .flat_map(char::escape_debug)
        .collect()
}

/// The value of a TOML item for a setting of `kind`, if it has the type and is in range.
fn from_toml(kind: SettingKind, value: &toml::Value) -> Option<SettingValue> {
    use toml::Value as Toml;
    let value = match (kind, value) {
        (SettingKind::Bool, Toml::Boolean(on)) => SettingValue::Bool(*on),
        (SettingKind::Int { .. }, Toml::Integer(n)) => SettingValue::Int(*n),
        (SettingKind::Float { .. }, Toml::Float(x)) => SettingValue::Float(*x),
        (SettingKind::Float { .. }, Toml::Integer(n)) => SettingValue::Float(*n as f64),
        (SettingKind::Bytes { .. }, Toml::Integer(n)) => {
            SettingValue::Bytes(u64::try_from(*n).ok()?)
        }
        (SettingKind::Bytes { .. }, Toml::String(text)) => SettingValue::Bytes(parse_bytes(text)?),
        (SettingKind::Text { .. } | SettingKind::Choice(_), Toml::String(text)) => {
            SettingValue::Text(text.clone())
        }
        _ => return None,
    };
    in_range(kind, value)
}

/// The value of a variable for a setting of `kind`, if it can be read and is in range.
fn from_text(kind: SettingKind, text: &str) -> Option<SettingValue> {
    let value = match kind {
        SettingKind::Bool => SettingValue::Bool(text.parse().ok()?),
        SettingKind::Int { .. } => SettingValue::Int(text.parse().ok()?),
        SettingKind::Float { .. } => SettingValue::Float(text.parse().ok()?),
        SettingKind::Bytes { .. } => SettingValue::Bytes(parse_bytes(text)?),
        SettingKind::Text { .. } | SettingKind::Choice(_) => SettingValue::Text(text.to_owned()),
    };
    in_range(kind, value)
}

fn in_range(kind: SettingKind, value: SettingValue) -> Option<SettingValue> {
    let fits = match (kind, &value) {
        (SettingKind::Bool, SettingValue::Bool(_)) => true,
        (SettingKind::Int { min, max }, SettingValue::Int(n)) => (min..=max).contains(n),
        // A NaN is in no range.
        (SettingKind::Float { min, max }, SettingValue::Float(x)) => (min..=max).contains(x),
        (SettingKind::Bytes { min, max }, SettingValue::Bytes(n)) => (min..=max).contains(n),
        (SettingKind::Text { max_len }, SettingValue::Text(text)) => text.len() <= max_len,
        (SettingKind::Choice(all), SettingValue::Text(text)) => all.contains(&text.as_str()),
        _ => false,
    };
    fits.then_some(value)
}

/// A whole number of bytes, or a whole number with KB, MB, GB or TB (powers of 1,024), with or
/// without spaces before the unit.
fn parse_bytes(text: &str) -> Option<u64> {
    let (number, unit) = UNITS
        .iter()
        .find_map(|&(name, unit)| Some((text.strip_suffix(name)?.trim_end_matches(' '), unit)))
        .unwrap_or((text, 1));
    // `u64::from_str` would also take a plus sign.
    if !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    number.parse::<u64>().ok()?.checked_mul(unit)
}

fn show_bytes(bytes: u64) -> String {
    match UNITS
        .iter()
        .find(|(_, unit)| bytes != 0 && bytes.is_multiple_of(*unit))
    {
        Some((name, unit)) => format!("{} {name}", bytes / unit),
        None => bytes.to_string(),
    }
}

fn show(value: &SettingValue) -> String {
    match value {
        SettingValue::Bool(on) => on.to_string(),
        SettingValue::Int(n) => n.to_string(),
        SettingValue::Float(x) => x.to_string(),
        SettingValue::Bytes(n) => show_bytes(*n),
        SettingValue::Text(text) => text.clone(),
    }
}

fn allowed(kind: SettingKind) -> String {
    match kind {
        SettingKind::Bool => "true or false".to_owned(),
        SettingKind::Int { min, max } => format!("{min} to {max}"),
        SettingKind::Float { min, max } => format!("{min} to {max}"),
        SettingKind::Bytes { min, max } => format!("{} to {}", show_bytes(min), show_bytes(max)),
        SettingKind::Text { max_len } => format!("at most {max_len} bytes"),
        SettingKind::Choice(all) => format!("one of {}", all.join(", ")),
    }
}

fn invalid(message: String) -> Error {
    Error::InvalidArgument(message)
}

#[cfg(test)]
mod tests {
    use super::*;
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

    fn var(rest: &str, value: &str) -> (String, String) {
        (format!("{ENV_PREFIX}{rest}"), value.to_owned())
    }

    fn message(result: Result<Settings>) -> String {
        match result {
            Err(Error::InvalidArgument(message)) => message,
            other => panic!("expected InvalidArgument, got {other:?}"),
        }
    }

    fn from_file(text: &str) -> Result<Settings> {
        Settings::from_sources(Some(text), &[])
    }

    #[test]
    fn nothing_gives_the_defaults_and_each_default_is_written_as_it_is_shown() {
        let settings = Settings::from_sources(None, &[]).unwrap();
        assert_eq!(settings, Settings::default());
        for row in settings.describe() {
            assert_eq!(row.value, row.default, "{}", row.key);
            assert_eq!(row.source, SettingSource::Default, "{}", row.key);
        }
    }

    #[test]
    fn describe_gives_one_row_per_setting_in_key_order() {
        let rows = Settings::default().describe();
        let keys: Vec<_> = rows.iter().map(|row| row.key).collect();
        let mut sorted: Vec<_> = defs().map(|def| def.key).collect();
        sorted.sort_unstable();
        assert_eq!(keys, sorted);

        let settings = Settings::from_sources(None, &[var("MEMORY_TOTAL_BYTES", "1GB")]).unwrap();
        let row = settings
            .describe()
            .into_iter()
            .find(|row| row.key == "memory.total_bytes")
            .unwrap();
        assert_eq!(row.value, "1 GB");
        assert_eq!(row.default, "64 MB");
        assert_eq!(row.range, "64 MB to 16 TB");
        assert_eq!(row.source, SettingSource::Variable);
        assert_eq!(row.help, "All the memory the database may use");
    }

    #[test]
    fn a_table_a_dotted_key_and_an_inline_table_are_one_key() {
        for text in [
            "[memory]\ntotal_bytes = \"1 GB\"\n",
            "memory.total_bytes = 1073741824",
            "memory = { total_bytes = \"1048576KB\" }",
        ] {
            let settings = from_file(text).unwrap();
            assert_eq!(settings.memory.total_bytes, 1 << 30, "{text}");
            let from_the_file = settings
                .describe()
                .iter()
                .filter(|row| row.source == SettingSource::File)
                .count();
            assert_eq!(from_the_file, 1, "{text}");
        }
    }

    #[test]
    fn a_variable_wins_over_the_file_and_the_later_variable_over_the_earlier() {
        let file = "memory.total_bytes = \"1 GB\"";
        let vars = [
            var("MEMORY_TOTAL_BYTES", "2 GB"),
            ("PATH".to_owned(), "/bin".to_owned()),
            var("MEMORY_TOTAL_BYTES", "3 GB"),
        ];
        let settings = Settings::from_sources(Some(file), &vars).unwrap();
        assert_eq!(settings.memory.total_bytes, 3 << 30);
    }

    #[test]
    fn an_unknown_key_is_named_in_full_and_its_value_is_not() {
        for (text, key) in [
            ("nonsense = \"s3cret\"", "nonsense"),
            ("[nonsense]\nx = \"s3cret\"", "nonsense.x"),
            ("[a.b.c]\nd = \"s3cret\"", "a.b.c.d"),
            ("[memory]\nnonsense = \"s3cret\"", "memory.nonsense"),
            ("memory = \"s3cret\"", "memory"),
            ("[memory.total_bytes_more]", "memory.total_bytes_more"),
            (
                "[memory.total_bytes]\nx = \"s3cret\"",
                "memory.total_bytes.x",
            ),
            ("[nonsense]", "nonsense"),
            ("[mem]", "mem"),
            ("\"memory.total_bytes\" = \"s3cret\"", "memory.total_bytes"),
            ("[[memory]]\ntotal_bytes = \"s3cret\"", "memory"),
        ] {
            assert_eq!(
                message(from_file(text)),
                format!("unknown setting {key} in config.toml"),
                "{text}"
            );
        }
        let empty_areas = "[memory]\n[experimental]\n";
        assert_eq!(from_file(empty_areas), Ok(Settings::default()));
    }

    #[test]
    fn an_unknown_variable_is_refused_and_its_value_is_not_shown() {
        for rest in ["", "MEMORY", "MEMORY_TOTAL_BYTES_", "memory_total_bytes"] {
            let vars = [var(rest, "s3cret")];
            let message = message(Settings::from_sources(None, &vars));
            assert_eq!(
                message,
                format!("no setting has the variable {}", vars[0].0)
            );
        }
        let others = [("MEMORY_TOTAL_BYTES".to_owned(), "s3cret".to_owned())];
        assert_eq!(
            Settings::from_sources(None, &others),
            Ok(Settings::default())
        );
    }

    #[test]
    fn a_long_name_or_one_with_control_characters_is_made_safe_for_a_message() {
        let long = "k".repeat(100_000);
        assert!(message(from_file(&format!("{long} = 1"))).len() < 300);
        let message = message(Settings::from_sources(None, &[var("A\nB\u{1b}", "1")]));
        assert!(!message.contains(['\n', '\u{1b}']), "{message}");
    }

    #[test]
    fn a_wrong_type_or_range_names_the_key_the_source_and_the_range() {
        for value in [
            "true",
            "1.5",
            "-1",
            "67108863",
            "\"17 TB\"",
            "\"s3cret\"",
            "[67108864]",
            "{}",
            "1979-05-27",
        ] {
            assert_eq!(
                message(from_file(&format!("memory.total_bytes = {value}"))),
                "memory.total_bytes in config.toml: allowed is 64 MB to 16 TB",
                "{value}"
            );
        }
        let (name, value) = var("MEMORY_TOTAL_BYTES", "s3cret");
        assert_eq!(
            message(Settings::from_sources(None, &[(name.clone(), value)])),
            format!("memory.total_bytes in the variable {name}: allowed is 64 MB to 16 TB")
        );
        assert_eq!(
            message(from_file("experimental.gpu = \"s3cret\"")),
            "experimental.gpu in config.toml: allowed is true or false"
        );
    }

    #[test]
    fn a_bad_file_gives_its_line_and_nothing_it_holds() {
        for (text, line) in [
            ("s3cret", 1),
            ("\n\nmemory.total_bytes = s3cret\n", 3),
            ("a = \"s3cret\"\na = \"s3cret\"", 2),
            ("a = \"é\"\n[memory\n", 2),
            ("a = 1\n]", 2),
            ("a = [1}\n", 1),
        ] {
            assert_eq!(
                message(from_file(text)),
                format!("config.toml is not valid TOML at line {line}"),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_file_over_1_mb_is_refused_before_parsing() {
        let mut text = "#".repeat(MAX_FILE_BYTES);
        assert_eq!(from_file(&text), Ok(Settings::default()));
        text.push('#');
        assert_eq!(message(from_file(&text)), "config.toml is over 1 MB");
        // Not TOML at all: the size is what is refused.
        let junk = "]".repeat(MAX_FILE_BYTES + 1);
        assert_eq!(message(from_file(&junk)), "config.toml is over 1 MB");
    }

    /// Runs on a stack as small as a background task's, so too deep a parse ends the test run.
    fn on_a_small_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
        #[allow(clippy::disallowed_methods)]
        let thread = std::thread::Builder::new()
            .stack_size(512 << 10)
            .spawn(work);
        thread.unwrap().join().unwrap()
    }

    fn dotted_name(parts: usize) -> String {
        vec!["a"; parts].join(".")
    }

    /// A header, then a key whose value is inline tables `levels` deep, each key of `parts` names.
    fn nested(parts: usize, levels: usize) -> String {
        let key = dotted_name(parts);
        let open = format!("{{{key}=").repeat(levels);
        let close = "}".repeat(levels);
        format!("[{key}]\n{key}={open}1{close}\n")
    }

    /// The parser stops a key at 80 names and an array or inline table at 80 levels, but the two
    /// multiply: before the check on the shape, (79, 79) overflowed the stack of a test thread.
    #[test]
    fn a_deeply_nested_file_is_refused_before_it_is_parsed() {
        for (parts, levels) in [
            (79, 79),
            (40, 79),
            (79, 1),
            (2, 1_000),
            (1_000, 1),
            (1, 5),
            (10, 0),
        ] {
            let answer = on_a_small_stack(move || message(from_file(&nested(parts, levels))));
            assert_eq!(
                answer, "config.toml is nested too deeply",
                "{parts} names, {levels} levels"
            );
        }
        let arrays = format!("a={}{}", "[".repeat(100_000), "]".repeat(100_000));
        assert_eq!(
            message(from_file(&arrays)),
            "config.toml is nested too deeply"
        );
    }

    #[test]
    fn the_deepest_file_that_is_let_through_is_parsed_on_a_small_stack() {
        let key = dotted_name(MAX_DOTS + 1);
        let open = format!("{{{key}=").repeat(MAX_BRACKETS);
        let close = "}".repeat(MAX_BRACKETS);
        let text = format!("[[{key}]]\n{key}={open}1{close}\n");
        let answer = on_a_small_stack(move || message(from_file(&text)));
        assert!(answer.starts_with("unknown setting a.a.a"), "{answer}");
    }

    #[test]
    fn dots_and_brackets_in_a_string_or_a_comment_are_not_counted() {
        let many = "[{.".repeat(100);
        for text in [
            format!("# {many}\nx = 1"),
            format!("x = \"{many}\""),
            format!("x = '{many}'"),
            format!("x = \"\"\"\n{many}\"\"\"\n"),
            format!("x = '''\n{many}'''\n"),
            format!(r#"x = "\"{many}\\""#),
            format!(r#"x = """a"" \""" {many}""""""#),
            format!(r"x = 'a\' # {many}"),
            format!("\u{FEFF}\"{many}\" = 1"),
        ] {
            assert_eq!(check_shape(&text), Ok(()), "{text}");
            assert!(text.parse::<toml::Table>().is_ok(), "{text}");
        }
        // Each string ends where the parser ends it, so what follows is counted.
        let deep = "[".repeat(MAX_BRACKETS + 1);
        for start in [
            r#"x = "a""#,
            r"x = 'a\'",
            r#"x = """#,
            "x = ''",
            r#"x = """a""""""#,
            "x = '''a'''''",
            r#"x = "a\\""#,
            "x = \"unterminated\n",
            "x = 'unterminated\n",
            r#"x = a""#,
            "x = 1 # \"\n",
        ] {
            let text = format!("{start}{deep}");
            assert!(check_shape(&text).is_err(), "{text}");
        }
    }

    /// The number of tables and arrays one inside the other.
    fn depth(value: &toml::de::DeValue<'_>) -> usize {
        use toml::de::DeValue;
        match value {
            DeValue::Table(table) => {
                1 + table
                    .iter()
                    .map(|(_, v)| depth(v.get_ref()))
                    .max()
                    .unwrap_or(0)
            }
            DeValue::Array(array) => {
                1 + array.iter().map(|v| depth(v.get_ref())).max().unwrap_or(0)
            }
            _ => 0,
        }
    }

    /// Whatever the check lets through, the parser, which goes on after errors, builds no deeper
    /// than the limits allow.
    #[test]
    fn what_is_let_through_is_never_deep() {
        use proptest::prelude::*;
        use proptest::test_runner::{Config, RngSeed, TestRunner};

        // Headers, the key of a line and one key in each bracket.
        const DEEPEST: usize = 2 * (MAX_DOTS + 1) + (MAX_DOTS + 1) + MAX_BRACKETS * (MAX_DOTS + 2);
        const PIECES: [&str; 20] = [
            "{",
            "}",
            "[",
            "]",
            ".",
            "a",
            "=",
            ",",
            "\n",
            " ",
            "\"",
            "'",
            "\"\"\"",
            "'''",
            "#",
            "\\",
            "a.a.a.a.a.",
            "{a=",
            "x={",
            "\r",
        ];
        let seed: u64 = std::env::var("TEST_SEED")
            .map_or(1, |text| text.parse().expect("TEST_SEED is a number"));
        let config = Config {
            cases: 20_000,
            rng_seed: RngSeed::Fixed(seed),
            failure_persistence: None,
            ..Config::default()
        };
        let pieces = prop::collection::vec(prop::sample::select(&PIECES[..]), 0..120);
        let let_through = std::cell::Cell::new(0);
        let result = TestRunner::new(config).run(&pieces, |pieces| {
            let text = pieces.concat();
            if check_shape(&text).is_ok() {
                let_through.set(let_through.get() + 1);
                let (table, _) = toml::de::DeTable::parse_recoverable(&text);
                let deepest = table
                    .get_ref()
                    .iter()
                    .map(|(_, v)| depth(v.get_ref()))
                    .max()
                    .unwrap_or(0);
                prop_assert!(deepest <= DEEPEST, "{deepest} levels: {text:?}");
            }
            Ok(())
        });
        assert!(result.is_ok(), "TEST_SEED={seed}: {result:?}");
        assert!(
            let_through.get() > 1_000,
            "TEST_SEED={seed}: {}",
            let_through.get()
        );
    }

    #[test]
    fn sizes_are_whole_numbers_with_an_optional_unit() {
        for (text, bytes) in [
            ("0", 0),
            ("5", 5),
            ("1KB", 1 << 10),
            ("2 MB", 2 << 20),
            ("3  GB", 3 << 30),
            ("4TB", 4 << 40),
            ("18446744073709551615", u64::MAX),
            ("16777215 TB", 16_777_215 << 40),
        ] {
            assert_eq!(parse_bytes(text), Some(bytes), "{text}");
        }
        for text in [
            "",
            "MB",
            " 5",
            "5 ",
            "+5",
            "-5",
            "1.5 GB",
            "1 mb",
            "1 B",
            "1MBKB",
            "1\tMB",
            "0x10",
            "1_000",
            "18446744073709551616",
            "16777216 TB",
            "18446744073709551615 KB",
        ] {
            assert_eq!(parse_bytes(text), None, "{text}");
        }
    }

    #[test]
    fn a_size_is_shown_in_the_largest_unit_that_divides_it() {
        for (bytes, shown) in [
            (0, "0"),
            (1, "1"),
            (1024, "1 KB"),
            (1536, "1536"),
            (3 << 19, "1536 KB"),
            (64 << 20, "64 MB"),
            (16 << 40, "16 TB"),
        ] {
            assert_eq!(show_bytes(bytes), shown);
            assert_eq!(parse_bytes(shown), Some(bytes), "{shown}");
        }
    }

    /// M01 has only switches and one size. Later milestones add the other kinds and do not change
    /// this file, so every kind is tried here.
    #[test]
    fn every_kind_reads_its_own_type_from_both_sources() {
        use SettingValue::{Bool, Bytes, Float, Int, Text};
        let int = SettingKind::Int { min: -5, max: 10 };
        let float = SettingKind::Float { min: 0.0, max: 2.0 };
        let bytes = SettingKind::Bytes { min: 10, max: 2048 };
        let text = SettingKind::Text { max_len: 3 };
        let choice = SettingKind::Choice(&["auto", "off"]);
        let toml = |value: &str| -> toml::Value {
            let mut table: toml::Table = format!("x = {value}").parse().unwrap();
            table.remove("x").unwrap()
        };

        for (kind, in_toml, in_variable, expected) in [
            (SettingKind::Bool, "true", "true", Bool(true)),
            (SettingKind::Bool, "false", "false", Bool(false)),
            (int, "-5", "-5", Int(-5)),
            (int, "10", "10", Int(10)),
            (float, "1.5", "1.5", Float(1.5)),
            (float, "2", "2", Float(2.0)),
            (bytes, "10", "10", Bytes(10)),
            (bytes, "\"2 KB\"", "2 KB", Bytes(2048)),
            (text, "\"abc\"", "abc", Text("abc".into())),
            (text, "\"\"", "", Text(String::new())),
            (choice, "\"off\"", "off", Text("off".into())),
        ] {
            let from_the_file = from_toml(kind, &toml(in_toml));
            assert_eq!(from_the_file, Some(expected.clone()), "{in_toml}");
            assert_eq!(
                from_text(kind, in_variable),
                Some(expected),
                "{in_variable}"
            );
        }

        for (kind, in_toml, in_variable) in [
            (SettingKind::Bool, "1", "1"),
            (SettingKind::Bool, "\"true\"", "TRUE"),
            (int, "-6", "-6"),
            (int, "11", "11"),
            (int, "1.0", "1.0"),
            (float, "2.1", "2.1"),
            (float, "-0.1", "-0.1"),
            (float, "nan", "NaN"),
            (float, "inf", "inf"),
            (bytes, "9", "9"),
            (bytes, "\"3 KB\"", "3 KB"),
            (text, "\"abcd\"", "abcd"),
            // Two characters, four bytes.
            (text, "\"éé\"", "éé"),
            (choice, "\"Off\"", "Off"),
            (choice, "\"\"", ""),
        ] {
            assert_eq!(from_toml(kind, &toml(in_toml)), None, "{in_toml}");
            assert_eq!(from_text(kind, in_variable), None, "{in_variable}");
        }
        assert_eq!(from_toml(text, &toml("1")), None);
        assert_eq!(from_toml(choice, &toml("true")), None);
    }

    #[test]
    fn every_kind_says_what_it_allows() {
        for (kind, words) in [
            (SettingKind::Bool, "true or false"),
            (SettingKind::Int { min: -5, max: 10 }, "-5 to 10"),
            (SettingKind::Float { min: 0.5, max: 2.0 }, "0.5 to 2"),
            (SettingKind::Bytes { min: 0, max: 1024 }, "0 to 1 KB"),
            (SettingKind::Text { max_len: 3 }, "at most 3 bytes"),
            (SettingKind::Choice(&["auto", "off"]), "one of auto, off"),
        ] {
            assert_eq!(allowed(kind), words);
        }
        assert_eq!(show(&SettingValue::Int(-3)), "-3");
        assert_eq!(show(&SettingValue::Float(0.25)), "0.25");
        assert_eq!(show(&SettingValue::Text("x".into())), "x");
    }
}
