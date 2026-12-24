//! Real datasets, shaped into our tables (M04-S3). This crate reads no files, so the rows come
//! from a [`RawSource`] that the caller gives.

use crate::{Dataset, Kind, RowIter, Scale, WriteClock};
use base::{Error, Result, TableSchema};
use std::sync::Arc;

/// The rows of a real dataset as its files hold them.
pub trait RawSource: Send + Sync {
    /// Every row, in the order of the files, with the columns of the dataset's schema.
    fn rows(&self) -> Result<RowIter<'_>>;
}

/// What the rows of a real dataset are ordered by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RealKey {
    /// The key columns of the schema.
    Columns,
    /// The number of the row in the files: the dataset gets a first column `row` for it.
    RowNumber,
}

/// A real dataset.
pub struct RealDataset {
    name: String,
    kind: Kind,
    schema: Arc<TableSchema>,
    key: RealKey,
    clock: Option<WriteClock>,
    source: Arc<dyn RawSource>,
}

impl RealDataset {
    pub fn new(
        name: &str,
        kind: Kind,
        schema: Arc<TableSchema>,
        key: RealKey,
        clock: Option<WriteClock>,
        source: Arc<dyn RawSource>,
    ) -> RealDataset {
        RealDataset {
            name: name.to_owned(),
            kind,
            schema,
            key,
            clock,
            source,
        }
    }
}

impl Dataset for RealDataset {
    fn name(&self) -> &str {
        &self.name
    }

    fn kind(&self) -> Kind {
        self.kind
    }

    fn is_real(&self) -> bool {
        true
    }

    fn schema(&self) -> Arc<TableSchema> {
        match self.key {
            RealKey::Columns => Arc::clone(&self.schema),
            // The schema with the column `row` in front is not built yet.
            RealKey::RowNumber => unimplemented!("M04-S3"),
        }
    }

    fn clock(&self, _scale: Scale) -> Option<WriteClock> {
        self.clock
    }

    /// Not yet: sorting and numbering the rows of `source` is M04-S3.
    fn rows(&self, _seed: u64, _scale: Scale) -> Result<RowIter<'_>> {
        let _unused_until_then = &self.source;
        Err(Error::NotSupported("M04-S3"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::{ColumnDef, ColumnId, ColumnType, TableId};

    struct NoRows;

    impl RawSource for NoRows {
        fn rows(&self) -> Result<RowIter<'_>> {
            Ok(Box::new(std::iter::empty()))
        }
    }

    #[test]
    fn a_real_dataset_says_what_it_is_and_gives_no_rows_yet() {
        let schema = Arc::new(TableSchema {
            table: TableId(1_000),
            version: 1,
            columns: vec![ColumnDef {
                id: ColumnId(1),
                ty: ColumnType::I64,
                nullable: false,
                missing: None,
            }],
            key: vec![ColumnId(1)],
            key_desc: Vec::new(),
            domain_column: None,
            block_bytes: base::DEFAULT_BLOCK_BYTES,
        });
        let dataset = RealDataset::new(
            "taxi",
            Kind::Table,
            Arc::clone(&schema),
            RealKey::Columns,
            None,
            Arc::new(NoRows),
        );
        assert_eq!(dataset.name(), "taxi");
        assert_eq!(dataset.kind(), Kind::Table);
        assert!(dataset.is_real());
        assert_eq!(dataset.schema(), schema);
        assert_eq!(dataset.clock(Scale(1)), None);
        let rows = dataset.rows(1, Scale(0));
        assert_eq!(rows.err(), Some(Error::NotSupported("M04-S3")));
    }
}
