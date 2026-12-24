//! Measuring, rival systems and gate runs (M02, M04).
//!
//! Result records, dataset manifests and saved progress are complete. A part that is not written
//! yet returns `NotSupported` with the slice that writes it.

// bench is exempt from the ban of contracts A3: it reads and writes its own files, reads the
// clock and runs git. None of this reaches the product.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

pub mod baseline;
pub mod cgroup;
pub mod compare;
pub mod gate1;
pub mod latency;
pub mod manifest;
pub mod measure;
pub mod progress;
pub mod record;
pub mod report;
pub mod rivals;
pub mod runs;
pub mod source;
