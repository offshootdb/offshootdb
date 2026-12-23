//! The only error type that crosses a crate boundary (contracts A2).
//!
//! Messages never contain row values, keys or key material. They name files, offsets, ids and counts.

use crate::budget::BudgetLine;
use crate::ids::DomainId;
use std::io::ErrorKind;

/// The result of every call that crosses a crate boundary.
pub type Result<T> = std::result::Result<T, Error>;

/// Every error of the product. [`Error::code`] gives its stable number.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// A bad checksum, a bad length or an impossible value.
    #[error("corrupt {what} in {file} at offset {offset}")]
    Corrupt {
        what: &'static str,
        file: String,
        offset: u64,
    },
    /// Written by a newer program.
    #[error("{what} has version {found}, newer than the supported {max}")]
    VersionTooNew {
        what: &'static str,
        found: u16,
        max: u16,
    },
    /// A failed disk or system call.
    #[error("{op} failed on {path}: {kind}")]
    Io {
        op: &'static str,
        path: String,
        kind: ErrorKind,
    },
    /// The engine stops accepting writes. The sync is never retried.
    #[error("sync failed on {path}")]
    SyncFailed { path: String },
    /// The memory budget refused a reservation.
    #[error("memory budget exceeded on {line:?}: wanted {wanted} bytes")]
    OverBudget { line: BudgetLine, wanted: u64 },
    #[error("disk full")]
    DiskFull,
    #[error("read only: {why}")]
    ReadOnly { why: &'static str },
    #[error("shutting down")]
    ShuttingDown,
    #[error("cancelled")]
    Cancelled,
    #[error("timed out")]
    Timeout,
    /// The first commit wins. The caller may retry.
    #[error("conflict: {why}")]
    Conflict { why: &'static str },
    #[error("the key of domain {} was destroyed", domain.0)]
    KeyDestroyed { domain: DomainId },
    #[error("{what} not found")]
    NotFound { what: &'static str },
    #[error("{what} already exists")]
    AlreadyExists { what: &'static str },
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    /// Unfinished or switched off.
    #[error("not supported: {0}")]
    NotSupported(&'static str),
    /// An error with a PostgreSQL SQLSTATE code.
    #[error("{0}")]
    Sql(Box<SqlError>),
}

impl Error {
    /// The stable number of this error, used in logs and by support (contracts B21).
    pub fn code(&self) -> u16 {
        match self {
            Error::Corrupt { .. } => 100,
            Error::VersionTooNew { .. } => 101,
            Error::Io { .. } => 110,
            Error::SyncFailed { .. } => 111,
            Error::DiskFull => 112,
            Error::OverBudget { .. } => 120,
            Error::ReadOnly { .. } => 130,
            Error::ShuttingDown => 131,
            Error::Cancelled => 132,
            Error::Timeout => 133,
            Error::Conflict { .. } => 140,
            Error::KeyDestroyed { .. } => 150,
            Error::NotFound { .. } => 160,
            Error::AlreadyExists { .. } => 161,
            Error::InvalidArgument(_) => 170,
            Error::NotSupported(_) => 180,
            Error::Sql(_) => 190,
        }
    }

    /// The error of a failed system call. A full disk or a used-up quota is [`Error::DiskFull`].
    pub fn io(op: &'static str, path: &str, error: &std::io::Error) -> Error {
        match error.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Error::DiskFull,
            kind => Error::Io {
                op,
                path: path.to_owned(),
                kind,
            },
        }
    }
}

/// A five-character SQLSTATE code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SqlState(pub [u8; 5]);

impl SqlState {
    /// Our own code: the encryption key was destroyed.
    pub const KEY_DESTROYED: SqlState = SqlState(*b"KD001");
    /// Our own code: the tenant domain does not exist.
    pub const NO_SUCH_DOMAIN: SqlState = SqlState(*b"KD002");
}

/// An error as an SQL client sees it. `schema`, `table`, `column` and `constraint` hold names,
/// never values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlError {
    pub state: SqlState,
    pub message: String,
    pub detail: Option<String>,
    pub hint: Option<String>,
    /// The character of the statement the error points at, counted from 1.
    pub position: Option<u32>,
    pub schema: Option<String>,
    pub table: Option<String>,
    pub column: Option<String>,
    pub constraint: Option<String>,
}

impl SqlError {
    /// An error with a code and a message. Every other field is `None`.
    pub fn new(state: SqlState, message: impl Into<String>) -> SqlError {
        SqlError {
            state,
            message: message.into(),
            detail: None,
            hint: None,
            position: None,
            schema: None,
            table: None,
            column: None,
            constraint: None,
        }
    }
}

impl std::fmt::Display for SqlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = String::from_utf8_lossy(&self.state.0);
        write!(f, "{} (SQLSTATE {state})", self.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// One error of every variant, with its code from contracts B21 and the slice.
    fn every_variant() -> Vec<(Error, u16)> {
        vec![
            (
                Error::Corrupt {
                    what: "block",
                    file: "f".into(),
                    offset: 1,
                },
                100,
            ),
            (
                Error::VersionTooNew {
                    what: "block",
                    found: 2,
                    max: 1,
                },
                101,
            ),
            (
                Error::Io {
                    op: "open",
                    path: "f".into(),
                    kind: ErrorKind::NotFound,
                },
                110,
            ),
            (Error::SyncFailed { path: "f".into() }, 111),
            (Error::DiskFull, 112),
            (
                Error::OverBudget {
                    line: BudgetLine::Query,
                    wanted: 1,
                },
                120,
            ),
            (Error::ReadOnly { why: "test" }, 130),
            (Error::ShuttingDown, 131),
            (Error::Cancelled, 132),
            (Error::Timeout, 133),
            (Error::Conflict { why: "test" }, 140),
            (
                Error::KeyDestroyed {
                    domain: DomainId(7),
                },
                150,
            ),
            (Error::NotFound { what: "table" }, 160),
            (Error::AlreadyExists { what: "table" }, 161),
            (Error::InvalidArgument("x".into()), 170),
            (Error::NotSupported("x"), 180),
            (
                Error::Sql(Box::new(SqlError::new(SqlState(*b"42601"), "syntax"))),
                190,
            ),
        ]
    }

    /// Stops compiling when a variant is added, so it gets a line in `every_variant`.
    fn variant_index(error: &Error) -> usize {
        match error {
            Error::Corrupt { .. } => 0,
            Error::VersionTooNew { .. } => 1,
            Error::Io { .. } => 2,
            Error::SyncFailed { .. } => 3,
            Error::DiskFull => 4,
            Error::OverBudget { .. } => 5,
            Error::ReadOnly { .. } => 6,
            Error::ShuttingDown => 7,
            Error::Cancelled => 8,
            Error::Timeout => 9,
            Error::Conflict { .. } => 10,
            Error::KeyDestroyed { .. } => 11,
            Error::NotFound { .. } => 12,
            Error::AlreadyExists { .. } => 13,
            Error::InvalidArgument(_) => 14,
            Error::NotSupported(_) => 15,
            Error::Sql(_) => 16,
        }
    }

    #[test]
    fn every_variant_has_its_own_code() {
        let all = every_variant();
        let variants: BTreeSet<usize> = all.iter().map(|(e, _)| variant_index(e)).collect();
        assert_eq!(variants.len(), 17, "a variant is missing from the list");
        for (error, code) in &all {
            assert_eq!(error.code(), *code, "{error}");
        }
        let codes: BTreeSet<u16> = all.iter().map(|(e, _)| e.code()).collect();
        assert_eq!(codes.len(), all.len(), "two variants share a code");
    }

    #[test]
    fn a_full_disk_becomes_disk_full() {
        // ENOSPC is 28 on Linux and macOS alike.
        let full = std::io::Error::from_raw_os_error(28);
        assert_eq!(Error::io("write", "log/1", &full), Error::DiskFull);
        for kind in [ErrorKind::StorageFull, ErrorKind::QuotaExceeded] {
            let error = std::io::Error::from(kind);
            assert_eq!(Error::io("write", "log/1", &error), Error::DiskFull);
        }
    }

    #[test]
    fn any_other_failure_keeps_its_kind() {
        let denied = std::io::Error::from(ErrorKind::PermissionDenied);
        assert_eq!(
            Error::io("open", "seg/1", &denied),
            Error::Io {
                op: "open",
                path: "seg/1".into(),
                kind: ErrorKind::PermissionDenied
            }
        );
    }

    #[test]
    fn a_new_sql_error_has_only_a_code_and_a_message() {
        let error = SqlError::new(SqlState::KEY_DESTROYED, "gone");
        assert_eq!(error.state, SqlState(*b"KD001"));
        assert_eq!(error.message, "gone");
        assert_eq!(
            (error.detail, error.hint, error.position),
            (None, None, None)
        );
        assert_eq!(
            (error.schema, error.table, error.column, error.constraint),
            (None, None, None, None)
        );
    }
}
