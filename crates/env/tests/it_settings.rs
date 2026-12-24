//! `load_settings` on the simulator: the defaults, a file, and the files it refuses.
//!
//! It reads the variables of this process too, so none with the branding prefix may be set.

#![cfg(feature = "sim")]

use base::{Error, Result, Settings};
use env::{DbPath, Faults, OpenOpts, Sim, load_settings};

const MEGABYTE: usize = 1 << 20;

fn folder() -> DbPath {
    DbPath::new("db").unwrap()
}

/// Loads the settings of a folder whose `config.toml` holds `contents`, or that has none.
fn load(contents: Option<&[u8]>) -> Result<Settings> {
    let sim = Sim::new(1, Faults::none());
    let env = sim.env();
    env.disk.create_dir(&folder()).unwrap();
    if let Some(bytes) = contents {
        let opts = OpenOpts {
            create: true,
            write: true,
            direct: false,
        };
        let path = folder().join("config.toml").unwrap();
        let file = env.disk.open(&path, opts).unwrap();
        file.write_at(0, bytes).unwrap();
    }
    load_settings(&env, &folder())
}

/// The message of the refusal of a file.
fn refused(contents: &[u8]) -> String {
    match load(Some(contents)) {
        Err(Error::InvalidArgument(message)) => message,
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn without_a_config_file_the_defaults_hold() {
    assert_eq!(load(None), Ok(Settings::default()));
    // The same when the folder itself is missing.
    let sim = Sim::new(1, Faults::none());
    let missing = load_settings(&sim.env(), &folder());
    assert_eq!(missing, Ok(Settings::default()));
}

#[test]
fn a_config_file_is_read() {
    let settings = load(Some(b"[memory]\ntotal_bytes = \"1 GB\"\n")).unwrap();
    assert_eq!(settings.memory.total_bytes, 1 << 30);
}

#[test]
fn an_unknown_key_is_refused_by_name_and_without_its_value() {
    let message = refused(b"[memory]\nno_such_key = \"hunter2\"\n");
    assert!(message.contains("memory.no_such_key"), "{message}");
    assert!(!message.contains("hunter2"), "{message}");
}

#[test]
fn a_file_over_1_mb_is_refused() {
    let largest = vec![b'\n'; MEGABYTE];
    assert_eq!(load(Some(&largest)), Ok(Settings::default()));
    let message = refused(&vec![b'\n'; MEGABYTE + 1]);
    assert_eq!(message, "config.toml is over 1 MB");
}

#[test]
fn a_file_that_is_not_utf_8_is_refused() {
    assert_eq!(refused(b"[memory]\n#\xff\n"), "config.toml is not UTF-8");
}
