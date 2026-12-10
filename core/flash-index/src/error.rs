//! What can go wrong with the index. Messages never carry a path or a name.

use std::io;

/// An index failure.
#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    /// A file operation failed.
    #[error("{context} failed")]
    Io {
        /// What was being done, for logs.
        context: &'static str,
        /// The OS error.
        #[source]
        source: io::Error,
    },
    /// The index file is damaged.
    #[error("the file index is damaged ({context})")]
    Corrupt {
        /// Which check failed.
        context: &'static str,
    },
    /// The index file was written in another format version.
    #[error("the file index has format version {found}")]
    Format {
        /// The version the file names.
        found: u32,
    },
    /// More entries than [`crate::MAX_ENTRIES`].
    #[error("the file index is full")]
    TooLarge,
    /// A newer request stopped the work.
    #[error("the work was cancelled")]
    Cancelled,
}

impl IndexError {
    /// A `map_err` adapter that names what was being done.
    pub fn io(context: &'static str) -> impl FnOnce(io::Error) -> IndexError {
        move |source| IndexError::Io { context, source }
    }
}
