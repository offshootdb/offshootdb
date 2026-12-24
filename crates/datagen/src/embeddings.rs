//! The Embeddings dataset: vectors of length 1 with 1,536 numbers.
//!
//! The data is made up. It imitates the shape of the embeddings that language models give: an id
//! and one vector of many small floats. It leaves out what makes them useful, the meaning: real
//! embeddings lie in clusters and their numbers depend on one another. These vectors are random.
//! That is fine for measuring size, and useless for measuring recall.

use crate::rng::DataRng;
use crate::{Dataset, Kind, RowIter, Scale, WriteClock};
use base::{
    BATCH_ROWS, Batch, ColumnData, ColumnDef, ColumnId, ColumnType, ColumnVector,
    DEFAULT_BLOCK_BYTES, Result, TableId, TableSchema,
};
use std::sync::Arc;

/// Rows in 1 MiB of raw data: each takes 8 bytes of id and 6,144 of vector.
const ROWS_PER_MIB: u64 = 170;

const DIMS: u16 = 1_536;
/// A number of a vector starts as the sum of this many uniform values from 0 to 1, less half as
/// many. That is near to a normal number with mean 0 and deviation 1.
const UNIFORMS: u32 = 12;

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
        let column = |id, ty| ColumnDef {
            id: ColumnId(id),
            ty,
            nullable: false,
            missing: None,
        };
        Arc::new(TableSchema {
            table: TableId(1_000),
            version: 1,
            columns: vec![
                column(1, ColumnType::I64),
                column(2, ColumnType::Vector { dims: DIMS }),
            ],
            key: vec![ColumnId(1)],
            key_desc: Vec::new(),
            domain_column: None,
            block_bytes: DEFAULT_BLOCK_BYTES,
        })
    }

    fn clock(&self, _scale: Scale) -> Option<WriteClock> {
        None
    }

    fn rows(&self, seed: u64, scale: Scale) -> Result<RowIter<'_>> {
        let rows = scale.0.saturating_mul(ROWS_PER_MIB);
        let starts = (0..rows).step_by(BATCH_ROWS);
        Ok(Box::new(starts.map(move |start| {
            Ok(batch(seed, start, rows.min(start + BATCH_ROWS as u64)))
        })))
    }
}

/// Rows `start` to `end`, not including `end`. The id of a row is its number from 1.
fn batch(seed: u64, start: u64, end: u64) -> Batch {
    let count = (end - start) as usize;
    let mut values = Vec::with_capacity(count * usize::from(DIMS));
    let mut vector = vec![0.0; usize::from(DIMS)];
    for row in start..end {
        unit_vector(seed, row, &mut vector);
        values.extend(vector.iter().map(|&number| number as f32));
    }
    let ids = (start..end).map(|row| row as i64 + 1).collect();
    let column = |data| ColumnVector {
        data,
        validity: None,
    };
    Batch {
        rows: count,
        columns: vec![
            column(ColumnData::I64(ids)),
            column(ColumnData::Vector { dims: DIMS, values }),
        ],
        selection: None,
    }
}

/// The vector of a row, scaled to length 1. A row has random numbers of its own.
fn unit_vector(seed: u64, row: u64, out: &mut [f64]) {
    let mut rng = DataRng::new(seed, "embeddings", row);
    let mut squares = 0.0;
    for number in out.iter_mut() {
        // Two uniform values of 32 bits from each draw. Their sum is a whole number, so no
        // rounding comes into it before the one division.
        let mut sum = 0;
        for _ in 0..UNIFORMS / 2 {
            let both = rng.next_u64();
            sum += (both >> 32) + (both & u64::from(u32::MAX));
        }
        *number = sum as f64 / (1_u64 << 32) as f64 - f64::from(UNIFORMS / 2);
        squares += *number * *number;
    }
    let length = f64::sqrt(squares);
    for number in out {
        *number /= length;
    }
}
