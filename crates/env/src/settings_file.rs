//! Loading the settings of a data folder: `config.toml` and the environment (contracts A6).

use crate::{AlignedBuf, DbPath, Disk, Env, OpenOpts, ReadReq};
use base::branding::ENV_PREFIX;
use base::{Error, Result, Settings};
use std::ffi::OsString;
use std::io::ErrorKind;

const FILE_NAME: &str = "config.toml";
/// Checked before the file is read into memory. No budget exists yet: it comes from these
/// settings.
const MAX_FILE_BYTES: u64 = 1 << 20;

/// The settings of the data folder `dir`: defaults, then its `config.toml` if it has one, then
/// the environment variables with the branding prefix.
pub fn load_settings(env: &Env, dir: &DbPath) -> Result<Settings> {
    let file = read_config(env.disk.as_ref(), dir)?;
    let vars = branded_vars(std::env::vars_os())?;
    Settings::from_sources(file.as_deref(), &vars)
}

/// The text of `config.toml`, or `None` when the folder has none.
fn read_config(disk: &dyn Disk, dir: &DbPath) -> Result<Option<String>> {
    let file = match disk.open(&dir.join(FILE_NAME)?, OpenOpts::default()) {
        Ok(file) => file,
        Err(Error::Io {
            kind: ErrorKind::NotFound,
            ..
        }) => return Ok(None),
        Err(error) => return Err(error),
    };
    let len = file.len()?;
    if len > MAX_FILE_BYTES {
        return Err(invalid(format!("{FILE_NAME} is over 1 MB")));
    }
    // At most `MAX_FILE_BYTES`, which fits a `usize`.
    let buf = AlignedBuf::zeroed(len as usize)?;
    let mut done = file.read_many(vec![ReadReq { offset: 0, buf }])?;
    let Some(read) = done.pop() else {
        return Err(invalid(format!(
            "the disk returned no bytes of {FILE_NAME}"
        )));
    };
    match String::from_utf8(read.buf.to_vec()) {
        Ok(text) => Ok(Some(text)),
        Err(_) => Err(invalid(format!("{FILE_NAME} is not UTF-8"))),
    }
}

/// The variables that start with the branding prefix, sorted by name. Errors name the variable,
/// never its value.
fn branded_vars(vars: impl Iterator<Item = (OsString, OsString)>) -> Result<Vec<(String, String)>> {
    let mut branded = Vec::new();
    for (name, value) in vars {
        if !name.as_encoded_bytes().starts_with(ENV_PREFIX.as_bytes()) {
            continue;
        }
        let Ok(name) = name.into_string() else {
            return Err(invalid("a variable name is not UTF-8".into()));
        };
        let Ok(value) = value.into_string() else {
            return Err(invalid(format!("the variable {name} is not UTF-8")));
        };
        branded.push((name, value));
    }
    branded.sort();
    Ok(branded)
}

fn invalid(message: String) -> Error {
    Error::InvalidArgument(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DirEntry, DiskFile, ReadTicket};
    use std::os::unix::ffi::OsStringExt;
    use std::sync::Arc;

    /// A disk with at most one file, `db/config.toml`.
    struct OneFile(Option<Vec<u8>>);

    struct Contents(Vec<u8>);

    impl Disk for OneFile {
        fn open(&self, path: &DbPath, opts: OpenOpts) -> Result<Arc<dyn DiskFile>> {
            assert_eq!(path.as_str(), "db/config.toml");
            assert_eq!(opts, OpenOpts::default(), "read only, never made");
            match &self.0 {
                Some(bytes) => Ok(Arc::new(Contents(bytes.clone()))),
                None => Err(Error::Io {
                    op: "open",
                    path: path.to_string(),
                    kind: ErrorKind::NotFound,
                }),
            }
        }

        fn list(&self, _: &DbPath) -> Result<Vec<DirEntry>> {
            Err(Error::NotSupported("test"))
        }

        fn rename(&self, _: &DbPath, _: &DbPath) -> Result<()> {
            Err(Error::NotSupported("test"))
        }

        fn remove(&self, _: &DbPath) -> Result<()> {
            Err(Error::NotSupported("test"))
        }

        fn create_dir(&self, _: &DbPath) -> Result<()> {
            Err(Error::NotSupported("test"))
        }

        fn sync_dir(&self, _: &DbPath) -> Result<()> {
            Err(Error::NotSupported("test"))
        }

        fn free_bytes(&self) -> Result<u64> {
            Err(Error::NotSupported("test"))
        }

        fn lock(&self, _: &DbPath) -> Result<Box<dyn Send + Sync>> {
            Err(Error::NotSupported("test"))
        }
    }

    impl DiskFile for Contents {
        fn len(&self) -> Result<u64> {
            Ok(self.0.len() as u64)
        }

        fn write_at(&self, _: u64, _: &[u8]) -> Result<()> {
            Err(Error::NotSupported("test"))
        }

        fn submit_reads(&self, reads: Vec<ReadReq>) -> Result<ReadTicket> {
            Ok(ReadTicket::new(Box::new(reads)))
        }

        fn wait(&self, ticket: ReadTicket) -> Result<Vec<ReadReq>> {
            let mut reads: Vec<ReadReq> = *ticket.downcast()?;
            for read in &mut reads {
                let start = read.offset as usize;
                let end = start + read.buf.len();
                read.buf.copy_from_slice(&self.0[start..end]);
            }
            Ok(reads)
        }

        fn sync_data(&self) -> Result<()> {
            Err(Error::NotSupported("test"))
        }

        fn truncate(&self, _: u64) -> Result<()> {
            Err(Error::NotSupported("test"))
        }
    }

    fn read(contents: Option<&[u8]>) -> Result<Option<String>> {
        let disk = OneFile(contents.map(<[u8]>::to_vec));
        read_config(&disk, &DbPath::new("db").unwrap())
    }

    #[test]
    fn reads_the_file_when_there_is_one() {
        assert_eq!(read(None), Ok(None));
        assert_eq!(read(Some(b"")), Ok(Some(String::new())));
        assert_eq!(read(Some(b"[memory]\n")), Ok(Some("[memory]\n".into())));
        let largest = vec![b' '; 1 << 20];
        assert_eq!(read(Some(&largest)).unwrap().unwrap().len(), 1 << 20);
    }

    #[test]
    fn refuses_a_file_over_1_mb_or_not_utf_8() {
        let large = vec![b' '; (1 << 20) + 1];
        assert!(matches!(read(Some(&large)), Err(Error::InvalidArgument(_))));
        assert!(matches!(
            read(Some(&[b'a', 0xFF])),
            Err(Error::InvalidArgument(_))
        ));
    }

    #[test]
    fn keeps_only_branded_variables_and_never_shows_a_value() {
        let pair = |name: &str, value: &str| (OsString::from(name), OsString::from(value));
        let branded = |name: &str| format!("{ENV_PREFIX}{name}");
        let not_utf8 = || OsString::from_vec(vec![b's', 0xFF]);
        let vars = [
            pair(&branded("B"), "2"),
            pair("PATH", "/bin"),
            (OsString::from("OTHER"), not_utf8()),
            pair(&branded("A"), "1"),
        ];
        assert_eq!(
            branded_vars(vars.into_iter()),
            Ok(vec![(branded("A"), "1".into()), (branded("B"), "2".into())])
        );

        let bad = [(OsString::from(branded("A")), not_utf8())];
        let message = branded_vars(bad.into_iter()).unwrap_err().to_string();
        assert!(message.contains(&branded("A")), "{message}");
        assert!(!message.contains("s\u{FFFD}"), "{message}");

        let mut name = branded("").into_bytes();
        name.push(0xFF);
        let bad = [(OsString::from_vec(name), OsString::from("1"))];
        assert!(branded_vars(bad.into_iter()).is_err());
    }
}
