use flash_store::StoreError;
use thiserror::Error as ThisError;

/// The error kinds the bridge reports, one status number each.
///
/// The numbers are part of the ABI: append new kinds at the end, never renumber.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    /// A caller passed a value the core cannot accept.
    InvalidArgument = 1,
    /// The requested item does not exist (or no longer exists).
    NotFound = 2,
    /// The OS refused access.
    PermissionDenied = 3,
    /// The database stayed locked after retries.
    DatabaseBusy = 4,
    /// The database file is damaged.
    DatabaseCorrupt = 5,
    /// A file or folder operation failed.
    Io = 6,
    /// config.toml could not be parsed or holds a bad value.
    ConfigInvalid = 7,
    /// A newer query replaced this one, or the core is shutting down.
    Cancelled = 8,
    /// A plugin ran past its time budget.
    Timeout = 9,
    /// A bug in the core, including a caught panic.
    Internal = 10,
    /// flash.db was written by a newer flash and is left untouched.
    DatabaseTooNew = 11,
}

impl ErrorKind {
    /// Every kind, in number order.
    pub const ALL: [ErrorKind; 11] = [
        ErrorKind::InvalidArgument,
        ErrorKind::NotFound,
        ErrorKind::PermissionDenied,
        ErrorKind::DatabaseBusy,
        ErrorKind::DatabaseCorrupt,
        ErrorKind::Io,
        ErrorKind::ConfigInvalid,
        ErrorKind::Cancelled,
        ErrorKind::Timeout,
        ErrorKind::Internal,
        ErrorKind::DatabaseTooNew,
    ];

    /// The kind with this ABI number, if there is one.
    #[must_use]
    pub fn from_u32(value: u32) -> Option<ErrorKind> {
        Self::ALL.into_iter().find(|kind| kind.as_u32() == value)
    }

    /// The ABI number of this kind.
    #[must_use]
    pub fn as_u32(self) -> u32 {
        self as u32
    }
}

/// Every error the core can return.
#[derive(Debug, ThisError)]
pub enum Error {
    /// A caller passed a value the core cannot accept; `what` names the refused argument, or the
    /// limit it broke.
    #[error("invalid argument: {what}")]
    InvalidArgument {
        /// Names the refused argument, or the limit it broke.
        what: &'static str,
    },
    /// A plugin folder cannot be installed; `reason` names the field or the rule, never a path.
    #[error("plugin refused: {reason}")]
    PluginRefused {
        /// The field of plugin.json or the install rule that refused it.
        reason: String,
    },
    /// The requested item does not exist (or no longer does); `what` names it.
    #[error("not found: {what}")]
    NotFound {
        /// What was looked up.
        what: &'static str,
    },
    /// The OS refused access while performing an operation.
    #[error("permission denied while {context}")]
    PermissionDenied {
        /// What the core was doing.
        context: &'static str,
    },
    /// A file or folder operation failed.
    #[error("i/o error while {context}")]
    Io {
        /// What the core was doing.
        context: &'static str,
        /// The OS error.
        #[source]
        source: std::io::Error,
    },
    /// A bug in the core; `message` carries what is known about it.
    #[error("internal error")]
    Internal {
        /// What went wrong, for logs and bug reports.
        message: String,
    },
    /// The core is being freed, so new background work is refused: no callback may run after free.
    #[error("the core is shutting down")]
    ShuttingDown,
    /// Produced only by the `flash_test_force_error` hook.
    #[error("forced error")]
    Forced {
        /// The kind the test asked for.
        kind: ErrorKind,
    },
    /// The database stayed locked after `busy_timeout` and the retries.
    #[error("the database stayed locked")]
    DatabaseBusy,
    /// The database file is damaged; `context` says where it showed.
    #[error("the database file is damaged")]
    DatabaseCorrupt {
        /// What the core was doing.
        context: &'static str,
    },
    /// A damaged flash.db was moved aside at start-up and a fresh one is in use.
    #[error("flash.db was damaged; it was moved aside and flash started with a fresh one")]
    DatabaseMovedAside {
        /// The new file name of the old database (a name, never a full path).
        file: String,
    },
    /// Rows that cannot be read (a text that is not UTF-8) were skipped at start-up; they stay on
    /// disk. Only the per-table counts are carried, never ids or text.
    #[error("unreadable rows skipped")]
    RowsSkipped {
        /// Snippet rows.
        snippets: u64,
        /// Quicklink rows.
        quicklinks: u64,
        /// Clipboard rows.
        clips: u64,
        /// Ranking rows.
        ranking: u64,
        /// Window command rows.
        window_commands: u64,
        /// Window layout and entry rows.
        window_layouts: u64,
    },
    /// flash.db was written by a newer version of flash; the file is untouched.
    #[error("flash.db was written by a newer version of flash")]
    DatabaseTooNew {
        /// The database's schema version.
        found: u32,
        /// The newest schema version this build knows.
        known: u32,
    },
    /// config.toml does not parse or holds a bad value. Line and column are
    /// 1-based.
    #[error("config.toml line {line}: {reason}")]
    ConfigInvalid {
        /// Line of the problem.
        line: u32,
        /// Column of the problem.
        column: u32,
        /// What is wrong, without the value itself.
        reason: String,
    },
    /// A bounded wait ran out.
    #[error("timed out while {what}")]
    Timeout {
        /// What the core waited for.
        what: &'static str,
    },
    /// Any other storage failure.
    #[error(transparent)]
    Store(StoreError),
}

impl From<StoreError> for Error {
    // The store kinds the user can act on get their own variants; the rest stay wrapped.
    fn from(err: StoreError) -> Error {
        match err {
            StoreError::Busy => Error::DatabaseBusy,
            StoreError::Corrupt => Error::DatabaseCorrupt {
                context: "opening flash.db",
            },
            StoreError::TooNew { found, known } => Error::DatabaseTooNew { found, known },
            other => Error::Store(other),
        }
    }
}

fn store_kind(err: &StoreError) -> ErrorKind {
    match err {
        StoreError::Busy => ErrorKind::DatabaseBusy,
        StoreError::Corrupt => ErrorKind::DatabaseCorrupt,
        StoreError::TooNew { .. } => ErrorKind::DatabaseTooNew,
        StoreError::Io { .. } => ErrorKind::Io,
        StoreError::Sqlite { .. } => ErrorKind::Internal,
    }
}

fn source_chain(err: &dyn std::error::Error) -> String {
    let mut out = String::new();
    let mut next = err.source();
    while let Some(source) = next {
        if !out.is_empty() {
            out.push_str(": ");
        }
        out.push_str(&source.to_string());
        next = source.source();
    }
    out
}

impl Error {
    /// The bridge kind of this error.
    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        match self {
            Error::InvalidArgument { .. } | Error::PluginRefused { .. } => {
                ErrorKind::InvalidArgument
            }
            Error::NotFound { .. } => ErrorKind::NotFound,
            Error::PermissionDenied { .. } => ErrorKind::PermissionDenied,
            Error::Io { .. } => ErrorKind::Io,
            Error::Internal { .. } => ErrorKind::Internal,
            Error::ShuttingDown => ErrorKind::Cancelled,
            Error::Forced { kind } => *kind,
            Error::DatabaseBusy => ErrorKind::DatabaseBusy,
            Error::DatabaseCorrupt { .. }
            | Error::DatabaseMovedAside { .. }
            | Error::RowsSkipped { .. } => ErrorKind::DatabaseCorrupt,
            Error::DatabaseTooNew { .. } => ErrorKind::DatabaseTooNew,
            Error::ConfigInvalid { .. } => ErrorKind::ConfigInvalid,
            Error::Timeout { .. } => ErrorKind::Timeout,
            Error::Store(err) => store_kind(err),
        }
    }

    /// Extra context for logs and bug reports; the short message is the `Display` text.
    #[must_use]
    pub fn details(&self) -> String {
        match self {
            Error::InvalidArgument { .. }
            | Error::PluginRefused { .. }
            | Error::NotFound { .. }
            | Error::PermissionDenied { .. }
            | Error::Forced { .. }
            | Error::ShuttingDown
            | Error::DatabaseBusy
            | Error::Timeout { .. } => String::new(),
            Error::Io { source, .. } => source.to_string(),
            Error::Internal { message } => message.clone(),
            Error::DatabaseCorrupt { context } => (*context).to_owned(),
            Error::DatabaseMovedAside { file } => file.clone(),
            Error::RowsSkipped {
                snippets,
                quicklinks,
                clips,
                ranking,
                window_commands,
                window_layouts,
            } => {
                if *window_commands == 0 && *window_layouts == 0 {
                    format!(
                        "snippets {snippets}, quicklinks {quicklinks}, clips {clips}, ranking {ranking}"
                    )
                } else {
                    format!(
                        "snippets {snippets}, quicklinks {quicklinks}, clips {clips}, ranking {ranking}, window_commands {window_commands}, window_layouts {window_layouts}"
                    )
                }
            }
            Error::DatabaseTooNew { found, known } => {
                format!("schema version {found}, this build knows up to {known}")
            }
            Error::ConfigInvalid { line, column, .. } => format!("line {line}, column {column}"),
            Error::Store(err) => source_chain(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Error, ErrorKind};

    #[test]
    fn kind_numbers_are_fixed() {
        let numbers: Vec<u32> = ErrorKind::ALL.iter().map(|k| k.as_u32()).collect();
        assert_eq!(numbers, (1..=11).collect::<Vec<u32>>());
        assert_eq!(ErrorKind::InvalidArgument as u32, 1);
        assert_eq!(ErrorKind::Io as u32, 6);
        assert_eq!(ErrorKind::Internal as u32, 10);
        assert_eq!(ErrorKind::DatabaseTooNew as u32, 11);
    }

    #[test]
    fn from_u32_round_trips_and_rejects_unknown() {
        for kind in ErrorKind::ALL {
            assert_eq!(ErrorKind::from_u32(kind.as_u32()), Some(kind));
        }
        assert_eq!(ErrorKind::from_u32(0), None);
        assert_eq!(ErrorKind::from_u32(11), Some(ErrorKind::DatabaseTooNew));
        assert_eq!(ErrorKind::from_u32(12), None);
        assert_eq!(ErrorKind::from_u32(u32::MAX), None);
    }

    #[test]
    fn every_variant_maps_to_its_kind() {
        assert_eq!(
            Error::InvalidArgument { what: "x" }.kind(),
            ErrorKind::InvalidArgument
        );
        let io = Error::Io {
            context: "reading",
            source: std::io::Error::other("disk gone"),
        };
        assert_eq!(io.kind(), ErrorKind::Io);
        assert_eq!(Error::ShuttingDown.kind(), ErrorKind::Cancelled);
        let missing = Error::NotFound { what: "query" };
        assert_eq!(missing.kind(), ErrorKind::NotFound);
        assert_eq!(missing.to_string(), "not found: query");
        assert_eq!(missing.details(), "");
        assert_eq!(
            Error::Internal {
                message: "boom".into()
            }
            .kind(),
            ErrorKind::Internal
        );
        for kind in ErrorKind::ALL {
            assert_eq!(Error::Forced { kind }.kind(), kind);
        }
    }

    #[test]
    fn message_and_details_are_split() {
        let io = Error::Io {
            context: "creating the data folder",
            source: std::io::Error::other("disk gone"),
        };
        assert_eq!(io.to_string(), "i/o error while creating the data folder");
        assert!(io.details().contains("disk gone"));

        let internal = Error::Internal {
            message: "boom at x.rs:1".into(),
        };
        assert_eq!(internal.to_string(), "internal error");
        assert_eq!(internal.details(), "boom at x.rs:1");

        let forced = Error::Forced {
            kind: ErrorKind::Io,
        };
        assert_eq!(forced.to_string(), "forced error");
        assert_eq!(forced.details(), "");
    }
}

#[cfg(test)]
mod store_tests {
    use flash_store::{StoreError, rusqlite};

    use super::{Error, ErrorKind};

    fn sqlite() -> rusqlite::Error {
        rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL),
            Some("disk full".into()),
        )
    }

    #[test]
    fn every_store_variant_maps_to_its_kind() {
        let io = || StoreError::Io {
            context: "moving",
            source: std::io::Error::other("gone"),
        };
        let cases = [
            (StoreError::Busy, ErrorKind::DatabaseBusy),
            (StoreError::Corrupt, ErrorKind::DatabaseCorrupt),
            (
                StoreError::TooNew { found: 9, known: 1 },
                ErrorKind::DatabaseTooNew,
            ),
            (io(), ErrorKind::Io),
            (
                StoreError::Sqlite {
                    context: "writing",
                    source: sqlite(),
                },
                ErrorKind::Internal,
            ),
        ];
        for (err, kind) in cases {
            let wrapped = Error::Store(err);
            assert_eq!(wrapped.kind(), kind, "{wrapped:?}");
        }
        for (err, kind) in [
            (StoreError::Busy, ErrorKind::DatabaseBusy),
            (StoreError::Corrupt, ErrorKind::DatabaseCorrupt),
            (
                StoreError::TooNew { found: 9, known: 1 },
                ErrorKind::DatabaseTooNew,
            ),
            (io(), ErrorKind::Io),
        ] {
            assert_eq!(Error::from(err).kind(), kind);
        }
        let wrapped = Error::from(StoreError::Sqlite {
            context: "writing",
            source: sqlite(),
        });
        assert_eq!(wrapped.to_string(), "database error while writing");
        assert!(
            wrapped.details().contains("disk full"),
            "{}",
            wrapped.details()
        );
    }

    #[test]
    fn new_variants_have_kinds_messages_and_details() {
        assert_eq!(Error::DatabaseBusy.kind(), ErrorKind::DatabaseBusy);
        let corrupt = Error::DatabaseCorrupt {
            context: "writing ranking rows",
        };
        assert_eq!(corrupt.kind(), ErrorKind::DatabaseCorrupt);
        assert_eq!(corrupt.details(), "writing ranking rows");
        let moved = Error::DatabaseMovedAside {
            file: "flash.db.corrupt-2026-11-25".into(),
        };
        assert_eq!(moved.kind(), ErrorKind::DatabaseCorrupt);
        assert_eq!(moved.details(), "flash.db.corrupt-2026-11-25");
        let skipped = Error::RowsSkipped {
            snippets: 3,
            quicklinks: 0,
            clips: 1,
            ranking: 2,
            window_commands: 0,
            window_layouts: 0,
        };
        assert_eq!(skipped.kind(), ErrorKind::DatabaseCorrupt);
        assert_eq!(skipped.to_string(), "unreadable rows skipped");
        assert_eq!(
            skipped.details(),
            "snippets 3, quicklinks 0, clips 1, ranking 2"
        );
        let too_new = Error::DatabaseTooNew {
            found: 999,
            known: 1,
        };
        assert_eq!(too_new.kind(), ErrorKind::DatabaseTooNew);
        assert_eq!(
            too_new.to_string(),
            "flash.db was written by a newer version of flash"
        );
        assert!(too_new.details().contains("999"));
        let config = Error::ConfigInvalid {
            line: 3,
            column: 17,
            reason: "core.developer_mode must be a boolean".into(),
        };
        assert_eq!(config.kind(), ErrorKind::ConfigInvalid);
        assert_eq!(
            config.to_string(),
            "config.toml line 3: core.developer_mode must be a boolean"
        );
        assert_eq!(config.details(), "line 3, column 17");
        let timeout = Error::Timeout { what: "flushing" };
        assert_eq!(timeout.kind(), ErrorKind::Timeout);
        assert_eq!(timeout.to_string(), "timed out while flushing");
    }
}
