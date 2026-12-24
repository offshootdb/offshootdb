//! Measuring, rival systems and gate runs (M02).
//!
//! Result records, dataset manifests and saved progress are complete. Measuring and the rivals
//! have their final signatures, and their bodies return `NotSupported` with the slice that fills
//! them.

// bench is exempt from the ban of contracts A3: it reads and writes its own files, reads the
// clock and runs git. None of this reaches the product.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

pub mod baseline;
pub mod cgroup;
pub mod compare;
pub mod latency;
pub mod manifest;
pub mod measure;
pub mod progress;
pub mod record;
pub mod report;
pub mod rivals;
pub mod runs;
