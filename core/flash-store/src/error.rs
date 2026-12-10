use rusqlite::ErrorCode;
use thiserror::Error;

/// Every error flash-store returns. Each variant maps to exactly one bridge error kind in
/// flash-core.
#[derive(Debug, Error)]
pub enum StoreError {
    /// `SQLITE_BUSY` or `SQLITE_LOCKED` that outlasted `busy_timeout`.
    #[error("the database stayed locked")]
    Busy,
    /// The database file is damaged, also after it was moved aside once.
    #[error("the database file is damaged")]
    Corrupt,
    /// `user_version` is above the steps this build knows; the file was left untouched.
    #[error("flash.db was written by a newer version of flash")]
    TooNew {
        /// The database's `user_version`.
        found: u32,
        /// Steps this build knows.
        known: u32,
    },
    /// A file operation around the database failed.
    #[error("i/o error while {context}")]
    Io {
        /// What the store was doing.
        context: &'static str,
        /// The OS error.
        #[source]
        source: std::io::Error,
    },
    /// Any other SQLite failure.
    #[error("database error while {context}")]
    Sqlite {
        /// What the store was doing.
        context: &'static str,
        /// The SQLite error.
        #[source]
        source: rusqlite::Error,
    },
}

/// True for the two codes that mean "this file is not a sound database".
pub(crate) fn is_corrupt(err: &rusqlite::Error) -> bool {
    matches!(
        err.sqlite_error_code(),
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
    )
}

impl StoreError {
    /// Sorts a SQLite error into busy, corrupt or other.
    pub(crate) fn sqlite(context: &'static str, source: rusqlite::Error) -> StoreError {
        if is_corrupt(&source) {
            return StoreError::Corrupt;
        }
        match source.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => StoreError::Busy,
            _ => StoreError::Sqlite { context, source },
        }
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::ffi;

    use super::StoreError;

    fn failure(code: std::ffi::c_int) -> rusqlite::Error {
        rusqlite::Error::SqliteFailure(ffi::Error::new(code), None)
    }

    #[test]
    fn codes_sort_into_variants() {
        assert!(matches!(
            StoreError::sqlite("x", failure(ffi::SQLITE_BUSY)),
            StoreError::Busy
        ));
        assert!(matches!(
            StoreError::sqlite("x", failure(ffi::SQLITE_LOCKED)),
            StoreError::Busy
        ));
        assert!(matches!(
            StoreError::sqlite("x", failure(ffi::SQLITE_CORRUPT)),
            StoreError::Corrupt
        ));
        assert!(matches!(
            StoreError::sqlite("x", failure(ffi::SQLITE_NOTADB)),
            StoreError::Corrupt
        ));
        assert!(matches!(
            StoreError::sqlite("x", failure(ffi::SQLITE_FULL)),
            StoreError::Sqlite { context: "x", .. }
        ));
    }
}
