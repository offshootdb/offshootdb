//! What an approved dataset is: its licence, its files with their hashes, and its columns. A
//! benchmark loads nothing that no manifest approves, or that has changed since it was approved.

use crate::record::{io_error, read_capped, repo_root, safe_reason};
use aws_lc_rs::digest::{Context, SHA256};
use base::{ColumnType, Error, MAX_DECIMAL_PRECISION, Result};
use serde::{Deserialize, Deserializer};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

/// The `key` of a dataset with no key of its own: the number of the row.
pub const ROW_NUMBER: &str = "#row";
/// A dataset file is read and hashed in pieces of this size.
const PIECE: usize = 1 << 20;
const MAX_MANIFEST_BYTES: u64 = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    Table,
    Vectors,
}

/// One file of `lab/datasets/`, in the format of its README.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatasetManifest {
    /// The file's name without `.toml`, and the name of the folder that holds the data.
    pub name: String,
    pub kind: Kind,
    pub licence: String,
    pub licence_url: String,
    #[serde(default)]
    pub approved_by: String,
    #[serde(default)]
    pub approved_on: String,
    pub rows: u64,
    /// Column names, or [`ROW_NUMBER`] alone.
    pub key: Vec<String>,
    pub files: Vec<DataFile>,
    pub columns: Vec<Column>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataFile {
    /// Where it is downloaded from.
    pub url: String,
    pub file: String,
    /// 64 lower-case hexadecimal characters.
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    /// The column's name in the files.
    pub source: String,
    pub name: String,
    #[serde(rename = "type", deserialize_with = "column_type")]
    pub ty: ColumnType,
    pub nullable: bool,
}

impl DatasetManifest {
    /// The manifest `name` of the repository the program runs in.
    pub fn load(name: &str) -> Result<DatasetManifest> {
        let root = repo_root(Path::new("."))?;
        DatasetManifest::load_from(&root.join("lab/datasets"), name)
    }

    /// The manifest `<name>.toml` in `dir`. A manifest that is not approved, that names a file
    /// outside its folder, or that holds anything unknown is refused.
    pub fn load_from(dir: &Path, name: &str) -> Result<DatasetManifest> {
        check_name(name)?;
        let path = dir.join(format!("{name}.toml"));
        let bytes = read_capped(&path, MAX_MANIFEST_BYTES)?;
        let refuse = |why: String| Error::InvalidArgument(format!("{}: {why}", path.display()));
        let text = std::str::from_utf8(&bytes).map_err(|_| refuse("not UTF-8".into()))?;
        let manifest: DatasetManifest = toml::from_str(text).map_err(|e| {
            let at = e.span().map_or(0, |span| span.start);
            let before = bytes.get(..at).unwrap_or(&bytes);
            let line = before.iter().filter(|b| **b == b'\n').count() + 1;
            refuse(format!("line {line}: {}", safe_reason(e.message())))
        })?;
        if manifest.name != name {
            return Err(refuse("name differs from the file's name".into()));
        }
        manifest.check().map_err(refuse)?;
        Ok(manifest)
    }

    fn check(&self) -> std::result::Result<(), String> {
        let approval = [
            ("licence", &self.licence),
            ("licence_url", &self.licence_url),
            ("approved_by", &self.approved_by),
            ("approved_on", &self.approved_on),
        ];
        if let Some((field, _)) = approval.iter().find(|(_, v)| v.trim().is_empty()) {
            return Err(format!("not approved: {field} is missing or empty"));
        }
        if self.files.is_empty() {
            return Err("it lists no file".into());
        }
        let mut files = BTreeSet::new();
        for (number, file) in self.files.iter().enumerate() {
            let at = number + 1;
            if !is_plain_file_name(&file.file) {
                return Err(format!("file {at}: its name has a separator or `..`"));
            }
            if !files.insert(&file.file) {
                return Err(format!("file {at}: its name is listed twice"));
            }
            let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
            if file.sha256.len() != 64 || !file.sha256.bytes().all(hex) {
                return Err(format!(
                    "file {at}: sha256 is not 64 lower-case hex characters"
                ));
            }
            if file.url.is_empty() {
                return Err(format!("file {at}: url is empty"));
            }
        }
        if self.columns.is_empty() {
            return Err("it lists no column".into());
        }
        let mut columns = BTreeSet::new();
        for (number, column) in self.columns.iter().enumerate() {
            let at = number + 1;
            if column.name.is_empty() || column.source.is_empty() {
                return Err(format!("column {at}: name and source must not be empty"));
            }
            if !columns.insert(column.name.as_str()) {
                return Err(format!("column {at}: its name is listed twice"));
            }
        }
        if self.key == [ROW_NUMBER] {
            return Ok(());
        }
        let mut key = BTreeSet::new();
        if self.key.is_empty() {
            return Err("it has no key".into());
        }
        for name in &self.key {
            let Some(column) = self.columns.iter().find(|c| c.name == *name) else {
                return Err("the key names something that is not a column".into());
            };
            if !column.ty.can_be_key() || !key.insert(name) {
                return Err("the key repeats a column, or one of a type that cannot be".into());
            }
        }
        Ok(())
    }

    /// Checks every file of the dataset in `dir`, the folder that holds its files: the length,
    /// then the SHA-256, read in pieces of 1 MB. Returns the paths in the manifest's order. A
    /// file that differs is `Corrupt`.
    pub fn verify(&self, dir: &Path) -> Result<Vec<PathBuf>> {
        let mut piece = vec![0; PIECE];
        let mut paths = Vec::with_capacity(self.files.len());
        for file in &self.files {
            if !is_plain_file_name(&file.file) {
                return Err(Error::InvalidArgument(format!(
                    "dataset {}: a file name has a separator or `..`",
                    self.name
                )));
            }
            let path = dir.join(&file.file);
            check_file(&path, file, &mut piece)?;
            paths.push(path);
        }
        Ok(paths)
    }
}

fn check_file(path: &Path, expected: &DataFile, piece: &mut [u8]) -> Result<()> {
    let corrupt = |what: &'static str, offset: u64| Error::Corrupt {
        what,
        file: path.display().to_string(),
        offset,
    };
    let check_length = |length: u64| {
        if length == expected.bytes {
            Ok(())
        } else {
            Err(corrupt(
                "length of a dataset file",
                length.min(expected.bytes),
            ))
        }
    };
    // Before opening: opening a pipe would wait for a writer.
    let meta = fs::metadata(path).map_err(|e| io_error("open", path, &e))?;
    if !meta.is_file() {
        return Err(Error::InvalidArgument(format!(
            "{} is not a file",
            path.display()
        )));
    }
    check_length(meta.len())?;
    let mut file = File::open(path).map_err(|e| io_error("open", path, &e))?;
    let mut hash = Context::new(&SHA256);
    let mut length = 0;
    loop {
        let read = match file.read(piece) {
            Ok(0) => break,
            Ok(read) => read,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(io_error("read", path, &e)),
        };
        hash.update(piece.get(..read).unwrap_or_default());
        length += read as u64;
    }
    check_length(length)?;
    if hex(hash.finish().as_ref()) != expected.sha256 {
        return Err(corrupt("SHA-256 of a dataset file", 0));
    }
    Ok(())
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Refuses a name that is not made of `a-z`, `0-9` and `-`, before it is put in a path.
fn check_name(name: &str) -> Result<()> {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    if name.is_empty() || !name.bytes().all(plain) {
        return Err(Error::InvalidArgument(
            "a dataset name has only a-z, 0-9 and `-`".into(),
        ));
    }
    Ok(())
}

fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty() && name != "." && !name.contains(['/', '\\', '\0']) && !name.contains("..")
}

fn column_type<'de, D: Deserializer<'de>>(de: D) -> std::result::Result<ColumnType, D::Error> {
    let text = String::deserialize(de)?;
    parse_type(&text).ok_or_else(|| serde::de::Error::custom("unknown column type"))
}

fn parse_type(text: &str) -> Option<ColumnType> {
    let number = |digits: &str| -> Option<u16> {
        let digits = digits.trim();
        if digits.bytes().all(|b| b.is_ascii_digit()) {
            digits.parse().ok()
        } else {
            None
        }
    };
    let arguments = |name: &str| text.strip_prefix(name)?.strip_suffix(')');
    Some(match text {
        "bool" => ColumnType::Bool,
        "i16" => ColumnType::I16,
        "i32" => ColumnType::I32,
        "i64" => ColumnType::I64,
        "f32" => ColumnType::F32,
        "f64" => ColumnType::F64,
        "text" => ColumnType::Text,
        "json" => ColumnType::Json,
        "date" => ColumnType::Date,
        "timestamp" => ColumnType::Timestamp,
        "timestamptz" => ColumnType::TimestampTz,
        "uuid" => ColumnType::Uuid,
        _ => {
            if let Some(both) = arguments("decimal(") {
                let (precision, scale) = both.split_once(',')?;
                let precision = u8::try_from(number(precision)?).ok()?;
                let scale = u8::try_from(number(scale)?).ok()?;
                let fits = (1..=MAX_DECIMAL_PRECISION).contains(&precision) && scale <= precision;
                return fits.then_some(ColumnType::Decimal { precision, scale });
            }
            let dims = number(arguments("vector(")?)?;
            return (dims > 0).then_some(ColumnType::Vector { dims });
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_type_name_has_its_type() {
        for (text, ty) in [
            ("bool", ColumnType::Bool),
            ("i16", ColumnType::I16),
            ("i32", ColumnType::I32),
            ("i64", ColumnType::I64),
            ("f32", ColumnType::F32),
            ("f64", ColumnType::F64),
            ("text", ColumnType::Text),
            ("json", ColumnType::Json),
            ("date", ColumnType::Date),
            ("timestamp", ColumnType::Timestamp),
            ("timestamptz", ColumnType::TimestampTz),
            ("uuid", ColumnType::Uuid),
            (
                "decimal(38,38)",
                ColumnType::Decimal {
                    precision: 38,
                    scale: 38,
                },
            ),
            (
                "decimal(12, 2)",
                ColumnType::Decimal {
                    precision: 12,
                    scale: 2,
                },
            ),
            ("vector(1536)", ColumnType::Vector { dims: 1536 }),
        ] {
            assert_eq!(parse_type(text), Some(ty), "{text}");
        }
    }

    #[test]
    fn other_type_names_are_unknown() {
        for text in [
            "",
            "int",
            "I32",
            " i32",
            "numeric",
            "decimal",
            "decimal(0,0)",
            "decimal(39,0)",
            "decimal(5,6)",
            "decimal(5)",
            "decimal(+5,1)",
            "decimal(5,1,1)",
            "vector",
            "vector()",
            "vector(0)",
            "vector(-1)",
            "vector(65536)",
            "vector(3",
        ] {
            assert_eq!(parse_type(text), None, "{text}");
        }
    }
}
