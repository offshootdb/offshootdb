//! Errors, ids, settings, column types, batches, keys, the memory budget and metrics.
//!
//! Every other crate builds on this one (contracts A1).

          pub mod batch;
pub mod bitmap;
pub mod branding;
pub mod budget;
pub mod error;
#[cfg(feature = "fuzzing")]
pub mod fuzz;
pub mod ids;
pub mod keyenc;
pub mod metrics;
pub mod numeric;
pub mod settings;
pub mod sync;
pub mod types;

pub use batch::{Batch, ColumnData, ColumnVector, Interval, Selection, VarBytes};
pub use bitmap::Bitmap;
pub use budget::{Budget, BudgetLine, BudgetUsage, LineUsage, Reservation};
pub use error::{Error, Result, SqlError, SqlState};
pub use ids::*;
pub use settings::{Feature, Settings};
pub use types::*;
