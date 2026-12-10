//! File change batch validation and copying for the indexer thread.

use std::path::{Path, is_separator};

use super::indexer::{OwnedBatch, OwnedChange};
use super::{MAX_CHANGE_PATH_BYTES, MAX_CHANGE_TEXT_BYTES, MAX_CHANGES};
use crate::error::Error;

/// What one change record says. Numbers are the bridge's `FlashFileChangeKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileChangeKind {
    /// A file or folder appeared.
    Created = 1,
    /// A file or folder is gone.
    Removed = 2,
    /// `old_path` became `path`.
    Renamed = 3,
    /// The folder's contents may have changed in any way; walk it again.
    RescanDir = 4,
    /// Events were lost; scan everything again.
    RescanAll = 5,
}

impl FileChangeKind {
    /// The kind with this ABI number, if there is one.
    #[must_use]
    pub fn from_u32(value: u32) -> Option<FileChangeKind> {
        match value {
            1 => Some(FileChangeKind::Created),
            2 => Some(FileChangeKind::Removed),
            3 => Some(FileChangeKind::Renamed),
            4 => Some(FileChangeKind::RescanDir),
            5 => Some(FileChangeKind::RescanAll),
            _ => None,
        }
    }
}

/// One file change from the OS, as the app hands it over.
#[derive(Debug, Clone, Copy)]
pub struct FileChange<'a> {
    /// What happened.
    pub kind: FileChangeKind,
    /// Whether the entry is a folder, as the OS reported it.
    pub is_dir: bool,
    /// The absolute path; empty only for `RescanAll`.
    pub path: &'a str,
    /// The old absolute path of a `Renamed`; empty otherwise.
    pub old_path: &'a str,
}

/// True for an absolute path with no empty, `.` or `..` component.
#[must_use]
pub fn is_clean_absolute(path: &str) -> bool {
    if !Path::new(path).is_absolute() {
        return false;
    }
    let after_prefix = match Path::new(path).components().next() {
        Some(std::path::Component::Prefix(p)) => &path[p.as_os_str().len()..],
        _ => path,
    };
    let Some(rest) = after_prefix.strip_prefix(is_separator) else {
        return false;
    };
    rest.is_empty()
        || rest
            .split(is_separator)
            .all(|c| !c.is_empty() && c != "." && c != "..")
}

/// Checks the kind-to-path presence rules shared by the C bridge (before UTF-8 decoding) and
/// `own_batch`.
pub fn check_change_shape(
    kind: FileChangeKind,
    path_len: usize,
    old_len: usize,
) -> Result<(), Error> {
    let is_rename = kind == FileChangeKind::Renamed;
    if is_rename == (old_len == 0) {
        return Err(Error::InvalidArgument {
            what: "change.old_path",
        });
    }
    if (kind == FileChangeKind::RescanAll) != (path_len == 0) {
        return Err(Error::InvalidArgument {
            what: "change.path",
        });
    }
    Ok(())
}

/// Copies `changes` into one owned batch: one text buffer and one record vector, after the
/// record checks. Any bad record refuses the whole batch.
pub(crate) fn own_batch(changes: &[FileChange<'_>], cursor: u64) -> Result<OwnedBatch, Error> {
    if changes.len() > MAX_CHANGES {
        return Err(Error::InvalidArgument {
            what: "batch.count",
        });
    }
    let mut text_len = 0_usize;
    for c in changes {
        check_change_shape(c.kind, c.path.len(), c.old_path.len())?;
        if c.kind == FileChangeKind::RescanAll {
            continue;
        }
        if c.path.len() > MAX_CHANGE_PATH_BYTES || !is_clean_absolute(c.path) {
            return Err(Error::InvalidArgument {
                what: "change.path",
            });
        }
        if c.kind == FileChangeKind::Renamed
            && (c.old_path.len() > MAX_CHANGE_PATH_BYTES || !is_clean_absolute(c.old_path))
        {
            return Err(Error::InvalidArgument {
                what: "change.old_path",
            });
        }
        text_len += c.path.len() + c.old_path.len();
    }
    if text_len > MAX_CHANGE_TEXT_BYTES {
        return Err(Error::InvalidArgument {
            what: "batch.text_len",
        });
    }
    let mut batch = OwnedBatch {
        text: String::with_capacity(text_len),
        changes: Vec::with_capacity(changes.len()),
        cursor,
    };
    for c in changes {
        let path = batch.push_text(c.path);
        let old = batch.push_text(c.old_path);
        batch.changes.push(OwnedChange {
            kind: c.kind,
            is_dir: c.is_dir,
            path,
            old,
        });
    }
    Ok(batch)
}
