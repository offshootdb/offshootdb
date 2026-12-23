//! The only file that holds the product name (contracts B1, spec 8.2). Everything else reads it
//! from here. The name is never written to disk or sent over the network.

pub const DISPLAY_NAME: &str = "OffshootDB";
pub const BINARY_NAME: &str = "offshootdb";
/// The start of every environment variable the product reads.
pub const ENV_PREFIX: &str = "OFFSHOOTDB_";
pub const DEFAULT_DATA_DIR: &str = "offshootdb-data";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_form_comes_from_one_name() {
        assert_eq!(BINARY_NAME, DISPLAY_NAME.to_lowercase());
        assert_eq!(ENV_PREFIX, format!("{}_", BINARY_NAME.to_uppercase()));
        assert!(DEFAULT_DATA_DIR.starts_with(BINARY_NAME));
    }
}
