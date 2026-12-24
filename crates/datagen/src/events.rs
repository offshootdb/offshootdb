//! The Events dataset (M04-S3).

use crate::{Dataset, Kind, RowIter, Scale, WriteClock};
use base::{Error, Result, TableSchema};
use std::sync::Arc;

/// Readings of sensors.
pub struct Events;

impl Dataset for Events {
    fn name(&self) -> &str {
        "events"
    }

    fn kind(&self) -> Kind {
        Kind::Table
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
