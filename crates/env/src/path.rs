//! A path inside the data folder.

use base::{Error, Result};

const MAX_PART_BYTES: usize = 255;

/// A relative path of parts joined with `/`. Each part is 1 to 255 bytes of `A-Z a-z 0-9 . _ -`
/// and is never `.` or `..`, so a path can never leave the data folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DbPath(String);

impl DbPath {
    /// A path of at least one part. Anything else is `InvalidArgument`.
    pub fn new(path: &str) -> Result<DbPath> {
        if path.split('/').all(is_part) {
            Ok(DbPath(path.to_owned()))
        } else {
            // The text is not repeated: it may be anything a user typed.
            Err(Error::InvalidArgument(
                "not a path in the data folder".into(),
            ))
        }
    }

    /// The data folder itself.
    pub fn root() -> DbPath {
        DbPath::default()
    }

    /// This path followed by `path`, which is checked as in [`DbPath::new`].
    pub fn join(&self, path: &str) -> Result<DbPath> {
        let below = DbPath::new(path)?;
        if self.0.is_empty() {
            return Ok(below);
        }
        Ok(DbPath(format!("{}/{}", self.0, below.0)))
    }

    /// The folder that holds this path. `None` for the data folder itself.
    pub fn parent(&self) -> Option<DbPath> {
        if self.0.is_empty() {
            return None;
        }
        match self.0.rsplit_once('/') {
            Some((parent, _)) => Some(DbPath(parent.to_owned())),
            None => Some(DbPath::root()),
        }
    }

    /// The last part, empty for the data folder itself.
    pub fn name(&self) -> &str {
        self.0.rsplit_once('/').map_or(&self.0, |(_, name)| name)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for DbPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn is_part(part: &str) -> bool {
    (1..=MAX_PART_BYTES).contains(&part.len())
        && part != "."
        && part != ".."
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_what_could_leave_the_folder() {
        let long = "a".repeat(256);
        for bad in [
            "../x", "/x", "", "a//b", "a\0b", "\0", "a/", "a/..", "./a", ".", "..", "a b", "a\\b",
            "é", "c:", &long,
        ] {
            let result = DbPath::new(bad);
            assert!(
                matches!(result, Err(Error::InvalidArgument(_))),
                "{bad:?} gave {result:?}"
            );
            assert!(DbPath::root().join(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn accepts_names_the_engine_uses() {
        let long = "a".repeat(255);
        for good in [
            "CURRENT",
            "manifest/000001.man",
            "keys/keyring",
            "a.b-c_D9",
            "...",
            &long,
        ] {
            assert_eq!(DbPath::new(good).unwrap().as_str(), good);
        }
    }

    #[test]
    fn join_parent_and_name_agree() {
        let root = DbPath::root();
        assert_eq!((root.as_str(), root.name(), root.parent()), ("", "", None));
        let dir = root.join("seg").unwrap();
        let file = dir.join("000001.seg").unwrap();
        assert_eq!(file, DbPath::new("seg/000001.seg").unwrap());
        assert_eq!(file.to_string(), "seg/000001.seg");
        assert_eq!(file.name(), "000001.seg");
        assert_eq!(file.parent(), Some(dir.clone()));
        assert_eq!(dir.parent(), Some(root));
    }
}
