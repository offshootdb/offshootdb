//! The Embeddings dataset (M04-S3).

use crate::{Dataset, Kind, RowIter, Scale, WriteClock};
use base::{Error, Result, TableSchema};
use std::sync::Arc;

/// Vectors of 1,536 numbers.
pub struct Embeddings;

impl Dataset for Embeddings {
    fn name(&self) -> &str {
        "embeddings"
    }

    fn kind(&self) -> Kind {
        Kind::Vectors
    }

    fn is_real(&self) -> bool {
        false
    }

    fn schema(&self) -> Arc<TableSchema> {
        unimplemented!("M04-S3")
    }

    fn clock(&self, _scale: Scale) -> Option<WriteClock> {
        unimplemented!("M04-S3")
    }

    fn rows(&self, _seed: u64, _scale: Scale) -> Result<RowIter<'_>> {
        Err(Error::NotSupported("M04-S3"))
    }
}
