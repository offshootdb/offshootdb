//! One small interface over the other databases. The adapters need the feature `rivals`, which
//! takes long and much memory to build.

use base::{Batch, ColumnId, Error, Result, TableSchema, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[cfg(feature = "rivals")]
pub mod duckdb;
#[cfg(feature = "rivals")]
pub mod parquet;
#[cfg(feature = "rivals")]
pub mod postgres;
#[cfg(feature = "rivals")]
pub mod rocksdb;
#[cfg(feature = "rivals")]
pub mod sqlite;

/// Every rival there is.
pub const ALL: &[&str] = &["rocksdb", "sqlite", "duckdb", "parquet", "postgres"];

pub trait Rival: Send {
    fn name(&self) -> &'static str;
    fn version(&self) -> Result<String>;
    /// Every value in use, read back from the system where it can be.
    fn settings(&self) -> Result<BTreeMap<String, String>>;
    /// Loads rows that arrive sorted by key, and returns how many there were.
    fn load(
        &mut self,
        schema: &TableSchema,
        rows: &mut dyn Iterator<Item = Result<Batch>>,
    ) -> Result<u64>;
    /// Finishes all background work, so that the size on disk is final.
    fn settle(&mut self) -> Result<()>;
    fn size_on_disk(&self) -> Result<u64>;
    fn reader(&self) -> Result<Box<dyn RivalReader>>;
}

pub trait RivalReader: Send {
    fn point_read(&mut self, key: &[Value], columns: &[ColumnId]) -> Result<Option<Vec<Value>>>;
    /// Hands every batch to `each` and returns the number of rows.
    fn scan(
        &mut self,
        columns: &[ColumnId],
        each: &mut dyn FnMut(&Batch) -> Result<()>,
    ) -> Result<u64>;
    /// Decodes from memory into the rival's own arrays, and returns the number of rows.
    fn decode_native(&mut self, _columns: &[ColumnId]) -> Result<u64> {
        Err(Error::NotSupported("this rival has no native decoding"))
    }
}

#[derive(Clone, Debug, Default)]
pub struct RivalOpts {
    /// Where the rival keeps its files. Loading into a folder that is not empty fails.
    pub dir: PathBuf,
    /// One of [`profiles`].
    pub profile: String,
    pub cache_bytes: u64,
    pub threads: usize,
    pub postgres_bin: PathBuf,
}

#[cfg(feature = "rivals")]
pub fn open(name: &str, opts: &RivalOpts) -> Result<Box<dyn Rival>> {
    match name {
        "rocksdb" => rocksdb::open(opts),
        "sqlite" => sqlite::open(opts),
        "duckdb" => duckdb::open(opts),
        "parquet" => parquet::open(opts),
        "postgres" => postgres::open(opts),
        _ => Err(unknown(name)),
    }
}

/// The settings tried for a rival, the default first.
#[cfg(feature = "rivals")]
pub fn profiles(name: &str) -> Result<&'static [&'static str]> {
    let profiles = match name {
        "rocksdb" => rocksdb::PROFILES,
        "sqlite" => sqlite::PROFILES,
        "duckdb" => duckdb::PROFILES,
        "parquet" => parquet::PROFILES,
        "postgres" => postgres::PROFILES,
        _ => return Err(unknown(name)),
    };
    match profiles {
        [] => Err(Error::NotSupported("M02-S5")),
        _ => Ok(profiles),
    }
}

#[cfg(feature = "rivals")]
fn unknown(name: &str) -> Error {
    Error::InvalidArgument(format!("no rival `{name}`"))
}

#[cfg(not(feature = "rivals"))]
const NO_FEATURE: &str = "bench feature rivals";

#[cfg(not(feature = "rivals"))]
pub fn open(_name: &str, _opts: &RivalOpts) -> Result<Box<dyn Rival>> {
    Err(Error::NotSupported(NO_FEATURE))
}

/// The settings tried for a rival, the default first.
#[cfg(not(feature = "rivals"))]
pub fn profiles(_name: &str) -> Result<&'static [&'static str]> {
    Err(Error::NotSupported(NO_FEATURE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(feature = "rivals"))]
    #[test]
    fn without_the_feature_no_rival_opens() {
        for name in ALL {
            let result = open(name, &RivalOpts::default());
            assert!(matches!(result, Err(Error::NotSupported(NO_FEATURE))));
            let result = profiles(name);
            assert!(matches!(result, Err(Error::NotSupported(NO_FEATURE))));
        }
    }

    #[cfg(feature = "rivals")]
    #[test]
    fn an_unknown_rival_is_refused() {
        let result = open("oracle", &RivalOpts::default());
        assert!(matches!(result, Err(Error::InvalidArgument(_))));
        assert!(matches!(profiles("oracle"), Err(Error::InvalidArgument(_))));
    }

    struct NoDecoding;

    impl RivalReader for NoDecoding {
        fn point_read(&mut self, _: &[Value], _: &[ColumnId]) -> Result<Option<Vec<Value>>> {
            Ok(None)
        }
        fn scan(&mut self, _: &[ColumnId], _: &mut dyn FnMut(&Batch) -> Result<()>) -> Result<u64> {
            Ok(0)
        }
    }

    #[test]
    fn native_decoding_is_not_supported_unless_a_rival_has_it() {
        let result = NoDecoding.decode_native(&[]);
        assert!(matches!(result, Err(Error::NotSupported(_))));
    }
}
