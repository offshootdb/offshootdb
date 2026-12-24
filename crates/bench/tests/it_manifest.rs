//! Dataset manifests: a good one loads, an unapproved or doubtful one is refused, and a file
//! that changed by one byte is found. `bench dataset verify` does the same from the outside.

// Tests are exempt from the ban of contracts A3.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use aws_lc_rs::digest::{SHA256, digest};
use base::{ColumnType, Error};
use bench::manifest::{DatasetManifest, Kind};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// SHA-256 of `abc` and of nothing, from FIPS 180-2.
const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// A folder of one test alone, removed when dropped.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let dir =
            std::env::temp_dir().join(format!("bench-manifest-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }

    fn write(&self, file: &str, bytes: impl AsRef<[u8]>) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A manifest named `good`, of two files: `a.csv` holding `abc` and an empty `b.csv`.
fn good() -> String {
    format!(
        r##"name = "good"
kind = "table"
licence = "MIT"
licence_url = "https://example.invalid/licence"
approved_by = "owner"
approved_on = "2026-12-24"
rows = 3
key = ["id", "at"]

[[files]]
url = "https://example.invalid/a.csv"
file = "a.csv"
sha256 = "{ABC}"
bytes = 3

[[files]]
url = "https://example.invalid/b.csv"
file = "b.csv"
sha256 = "{EMPTY}"
bytes = 0

[[columns]]
source = "Id"
name = "id"
type = "i64"
nullable = false

[[columns]]
source = "At"
name = "at"
type = "timestamptz"
nullable = false

[[columns]]
source = "Price"
name = "price"
type = "decimal(12,2)"
nullable = true

[[columns]]
source = "Embedding"
name = "embedding"
type = "vector(4)"
nullable = true
"##
    )
}

fn load(folder: &Folder, name: &str, text: &str) -> base::Result<DatasetManifest> {
    folder.write(&format!("{name}.toml"), text);
    DatasetManifest::load_from(&folder.0, name)
}

/// The good manifest with `from` replaced once by `to` must be refused, and say why.
#[track_caller]
fn refused(folder: &Folder, from: &str, to: &str, why: &str) {
    let text = good().replacen(from, to, 1);
    assert_ne!(text, good(), "nothing replaced: {from}");
    let result = load(folder, "good", &text);
    let Err(Error::InvalidArgument(message)) = &result else {
        panic!("{why}: not refused: {result:?}");
    };
    assert!(message.contains(why), "{why}: {message}");
    assert!(message.contains("good.toml"), "{message}");
}

/// The data of the good manifest, in a folder of its name.
fn data(folder: &Folder) -> PathBuf {
    folder.write("data/good/a.csv", "abc");
    folder.write("data/good/b.csv", "");
    folder.0.join("data/good")
}

#[test]
fn a_good_manifest_loads() {
    let folder = Folder::new("good");
    let manifest = load(&folder, "good", &good()).unwrap();
    assert_eq!(manifest.name, "good");
    assert_eq!(manifest.kind, Kind::Table);
    assert_eq!(manifest.rows, 3);
    assert_eq!(manifest.key, ["id", "at"]);
    assert_eq!(manifest.files.len(), 2);
    assert_eq!(manifest.files[0].bytes, 3);
    let types: Vec<ColumnType> = manifest.columns.iter().map(|c| c.ty).collect();
    assert_eq!(
        types,
        [
            ColumnType::I64,
            ColumnType::TimestampTz,
            ColumnType::Decimal {
                precision: 12,
                scale: 2
            },
            ColumnType::Vector { dims: 4 },
        ]
    );
    let by_row = good().replace(r#"key = ["id", "at"]"#, r##"key = ["#row"]"##);
    assert_eq!(load(&folder, "good", &by_row).unwrap().key, ["#row"]);
}

#[test]
fn an_unknown_key_is_refused() {
    let folder = Folder::new("unknown");
    refused(
        &folder,
        "rows = 3",
        "rows = 3\ncolour = 1",
        "unknown field `colour`",
    );
    refused(&folder, "bytes = 3", "bytes = 3\nsize = 3", "`size`");
    refused(
        &folder,
        "nullable = false",
        "nullable = false\nunit = 1",
        "`unit`",
    );
}

#[test]
fn a_dataset_that_is_not_approved_is_refused() {
    let folder = Folder::new("approval");
    refused(&folder, "\"owner\"", "\"\"", "approved_by");
    refused(&folder, "\"owner\"", "\"  \"", "approved_by");
    refused(&folder, "approved_by = \"owner\"\n", "", "approved_by");
    refused(&folder, "\"2026-12-24\"", "\"\"", "approved_on");
    refused(&folder, "approved_on = \"2026-12-24\"\n", "", "approved_on");
    refused(&folder, "\"MIT\"", "\"\"", "licence");
    refused(
        &folder,
        "\"https://example.invalid/licence\"",
        "\"\"",
        "licence_url",
    );
}

#[test]
fn a_file_name_that_leaves_its_folder_is_refused() {
    let folder = Folder::new("file-name");
    for name in [
        "'../a.csv'",
        "'..'",
        "'.'",
        "''",
        "'x..y'",
        "'sub/a.csv'",
        "'/etc/passwd'",
        r"'sub\a.csv'",
    ] {
        refused(
            &folder,
            "file = \"a.csv\"",
            &format!("file = {name}"),
            "separator or `..`",
        );
    }
}

#[test]
fn a_name_with_other_characters_is_refused() {
    let folder = Folder::new("name");
    for name in ["Good", "a_b", "a b", "a.b", "", "..", "a/b", "../good", "é"] {
        let result = DatasetManifest::load_from(&folder.0, name);
        let Err(Error::InvalidArgument(message)) = result else {
            panic!("{name}: not refused");
        };
        assert!(message.contains("a-z, 0-9"), "{name}: {message}");
    }
    refused(&folder, "name = \"good\"", "name = \"other\"", "differs");
}

#[test]
fn a_manifest_that_does_not_hold_together_is_refused() {
    let folder = Folder::new("content");
    refused(&folder, "kind = \"table\"", "kind = \"graph\"", "line 2");
    refused(&folder, "rows = 3\n", "", "missing field `rows`");
    refused(&folder, "rows = 3", "rows = -3", "line 7");
    refused(&folder, "b.csv\"\nsha", "a.csv\"\nsha", "listed twice");
    refused(&folder, ABC, &ABC.to_uppercase(), "sha256");
    refused(&folder, ABC, &ABC[..63], "sha256");
    refused(
        &folder,
        "\"https://example.invalid/a.csv\"",
        "\"\"",
        "url is empty",
    );
    refused(&folder, "\"i64\"", "\"int8\"", "unknown column type");
    refused(
        &folder,
        "\"decimal(12,2)\"",
        "\"decimal(2,12)\"",
        "unknown column type",
    );
    refused(
        &folder,
        "\"vector(4)\"",
        "\"vector(0)\"",
        "unknown column type",
    );
    refused(&folder, "name = \"at\"", "name = \"id\"", "listed twice");
    refused(
        &folder,
        "source = \"At\"",
        "source = \"\"",
        "must not be empty",
    );
    let key = r#"["id", "at"]"#;
    refused(&folder, key, "[]", "no key");
    refused(&folder, key, r#"["id", "nope"]"#, "not a column");
    refused(&folder, key, r##"["#row", "id"]"##, "not a column");
    refused(&folder, key, r#"["id", "id"]"#, "repeats");
    refused(&folder, key, r#"["embedding"]"#, "cannot be");
    // Without any file, and without any column.
    let text = good();
    let files = text.find("[[files]]").unwrap();
    let columns = text.find("[[columns]]").unwrap();
    for (broken, why) in [
        (
            format!("{}files = []\n{}", &text[..files], &text[columns..]),
            "no file",
        ),
        (
            format!("{}columns = []\n{}", &text[..files], &text[files..columns]),
            "no column",
        ),
    ] {
        let result = load(&folder, "good", &broken);
        let Err(Error::InvalidArgument(message)) = result else {
            panic!("{why}: not refused");
        };
        assert!(message.contains(why), "{why}: {message}");
    }
}

#[test]
fn a_manifest_that_is_not_there_is_not_found() {
    let folder = Folder::new("absent");
    let result = DatasetManifest::load_from(&folder.0, "absent");
    assert!(matches!(result, Err(Error::Io { .. })), "{result:?}");
    // `load` looks in `lab/datasets` of the repository it runs in.
    let Err(Error::Io { path, .. }) = DatasetManifest::load("no-such-dataset") else {
        panic!("found");
    };
    assert!(
        path.ends_with("lab/datasets/no-such-dataset.toml"),
        "{path}"
    );
}

#[test]
fn files_that_are_as_listed_are_verified_in_order() {
    let folder = Folder::new("verify");
    let manifest = load(&folder, "good", &good()).unwrap();
    let dir = data(&folder);
    let paths = manifest.verify(&dir).unwrap();
    assert_eq!(paths, [dir.join("a.csv"), dir.join("b.csv")]);
}

#[test]
fn a_changed_byte_or_length_is_corrupt() {
    let folder = Folder::new("changed");
    let manifest = load(&folder, "good", &good()).unwrap();
    let dir = data(&folder);
    let what_of = |manifest: &DatasetManifest| match manifest.verify(&dir) {
        Err(Error::Corrupt { what, offset, .. }) => (what, offset),
        other => panic!("not corrupt: {other:?}"),
    };
    folder.write("data/good/a.csv", "abd");
    assert_eq!(what_of(&manifest), ("SHA-256 of a dataset file", 0));
    folder.write("data/good/a.csv", "abcd");
    assert_eq!(what_of(&manifest), ("length of a dataset file", 3));
    folder.write("data/good/a.csv", "ab");
    assert_eq!(what_of(&manifest), ("length of a dataset file", 2));
    folder.write("data/good/a.csv", "abc");
    manifest.verify(&dir).unwrap();

    fs::remove_file(dir.join("b.csv")).unwrap();
    let result = manifest.verify(&dir);
    assert!(matches!(result, Err(Error::Io { .. })), "{result:?}");
    fs::create_dir(dir.join("b.csv")).unwrap();
    let result = manifest.verify(&dir);
    assert!(
        matches!(result, Err(Error::InvalidArgument(_))),
        "{result:?}"
    );
}

/// A file of several pieces of 1 MB, changed in its first, a middle and its last byte.
#[test]
fn a_large_file_is_hashed_whole() {
    let folder = Folder::new("large");
    let length = 3 * (1 << 20) + 5;
    let mut bytes: Vec<u8> = (0..length).map(|i: u32| (i % 251) as u8).collect();
    let sha: String = digest(&SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let text = good()
        .replace(ABC, &sha)
        .replace("bytes = 3", &format!("bytes = {length}"));
    let manifest = load(&folder, "good", &text).unwrap();
    let dir = data(&folder);
    folder.write("data/good/a.csv", &bytes);
    manifest.verify(&dir).unwrap();
    for at in [0, 1 << 20, bytes.len() - 1] {
        bytes[at] ^= 1;
        folder.write("data/good/a.csv", &bytes);
        let result = manifest.verify(&dir);
        assert!(matches!(result, Err(Error::Corrupt { .. })), "byte {at}");
        bytes[at] ^= 1;
    }
}

#[test]
fn every_manifest_of_the_lab_loads() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lab/datasets");
    assert!(dir.is_dir(), "{}", dir.display());
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "toml") {
            let name = path.file_stem().unwrap().to_str().unwrap();
            DatasetManifest::load_from(&dir, name).unwrap();
        }
    }
}

/// `bench dataset verify good`, run in `repo`.
fn verify_command(repo: &Folder) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bench"))
        .args(["dataset", "verify", "good"])
        .current_dir(&repo.0)
        .output()
        .unwrap()
}

#[test]
fn the_program_refuses_an_unapproved_or_altered_dataset() {
    let repo = Folder::new("program");
    let init = Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(&repo.0)
        .status()
        .unwrap();
    assert!(init.success());
    repo.write("lab/datasets/good.toml", good());
    // Without this-machine.toml the data is looked for in lab/datasets/files.
    repo.write("lab/datasets/files/good/a.csv", "abc");
    repo.write("lab/datasets/files/good/b.csv", "");
    let output = verify_command(&repo);
    assert!(output.status.success(), "{output:?}");
    let said = String::from_utf8(output.stdout).unwrap();
    assert!(said.contains("good: 2 files match"), "{said}");

    let fails_with = |why: &str| {
        let output = verify_command(&repo);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let said = String::from_utf8(output.stderr).unwrap();
        assert!(said.contains(why), "{why}: {said}");
    };
    repo.write("lab/datasets/files/good/a.csv", "abd");
    fails_with("corrupt SHA-256 of a dataset file");

    // datasets_dir of this-machine.toml wins, and may be relative to the repository.
    let machine = "work_dir = 'work'\ndatasets_dir = 'elsewhere'\npostgres_bin = 'pg'\n";
    repo.write("lab/machine/this-machine.toml", machine);
    repo.write("elsewhere/good/a.csv", "abc");
    repo.write("elsewhere/good/b.csv", "");
    assert!(verify_command(&repo).status.success());

    repo.write(
        "lab/datasets/good.toml",
        good().replace("approved_by = \"owner\"\n", ""),
    );
    fails_with("not approved: approved_by");
}
