//! Choosing the encodings of a column from a sample. M03-S8 writes it.

use crate::block::{EncodingId, Temperature};
use base::{ColumnVector, Error, Result};

/// The two encodings that a writer tries in full for this column, best first.
pub fn pick(_column: &ColumnVector, _temperature: Temperature) -> Result<Vec<EncodingId>> {
    Err(Error::NotSupported("M03-S8"))
}
