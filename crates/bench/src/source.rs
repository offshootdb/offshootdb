//! Real datasets, opened from the files that their manifests approve (M04-S3).

use crate::manifest::{DatasetManifest, hex};
use aws_lc_rs::digest::{SHA256, digest};
use base::{Error, Result};
use datagen::Dataset;
use std::path::Path;

/// The dataset of an approved manifest, whose files lie in `dir`, the folder that
/// [`DatasetManifest::verify`] takes.
pub fn open_real(_manifest: &DatasetManifest, _dir: &Path) -> Result<Box<dyn Dataset>> {
    Err(Error::NotSupported("M04-S3"))
}

/// What a record says about where a real dataset comes from: the page that the manifest names for
/// it, and one SHA-256 for all its files, taken over their listed hashes, as written, in the
/// manifest's order.
pub fn origin(manifest: &DatasetManifest) -> (String, String) {
    let hashes: String = manifest.files.iter().map(|f| f.sha256.as_str()).collect();
    let sha256 = hex(digest(&SHA256, hashes.as_bytes()).as_ref());
    (manifest.licence_url.clone(), sha256)
}
