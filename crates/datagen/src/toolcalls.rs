//! The Tool calls dataset (M04-S2).

use crate::{Dataset, Kind, RowIter, Scale, WriteClock};
use base::{Error, Result, TableSchema};
use std::sync::Arc;

/// The calls that agents make to their tools, with arguments and results.
pub struct ToolCalls;

impl Dataset for ToolCalls {
    fn name(&self) -> &str {
        "toolcalls"
    }

    fn kind(&self) -> Kind {
        Kind::Text
    }

    fn is_real(&self) -> bool {
        false
    }

    fn schema(&self) -> Arc<TableSchema> {
        unimplemented!("M04-S2")
    }

    fn clock(&self, _scale: Scale) -> Option<WriteClock> {
        unimplemented!("M04-S2")
    }

    fn rows(&self, _seed: u64, _scale: Scale) -> Result<RowIter<'_>> {
        Err(Error::NotSupported("M04-S2"))
    }
}
