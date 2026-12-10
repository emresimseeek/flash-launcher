//! Canonical folder walk shared by `flash check`, plugin/script install, and the hash cache.
//!
//! Entries are walked sorted by name bytes, `.git` is skipped, links are never followed, and any
//! link that resolves outside the folder or nowhere is refused.

use std::fs;
use std::path::Path;
use std::time::SystemTime;

use crate::rules::Finding;

/// Most files and links a plugin or script folder may hold.
pub const MAX_FILES: usize = 20_000;

/// Most regular-file bytes a plugin or script folder may hold.
pub const MAX_BYTES: u64 = 256 * 1024 * 1024;

const SKIPPED: &str = ".git";

/// Caps enforced during [`walk_with_caps`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WalkCaps {
    /// Maximum number of files and links.
    pub max_files: usize,
    /// Maximum total bytes across regular files.
    pub max_bytes: u64,
}

impl Default for WalkCaps {
    fn default() -> WalkCaps {
        WalkCaps {
            max_files: MAX_FILES,
            max_bytes: MAX_BYTES,
        }
    }
}

/// One walked entry, in canonical relative-path order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// Relative path with `/` separators.
    pub relative: String,
    /// True when the entry is not a regular file (for example a symbolic link).
    pub is_link: bool,
    /// Metadata byte length.
    pub size: u64,
    /// Modification time, when available.
    pub modified: Option<SystemTime>,
    /// Inode change time in nanoseconds on unix; 0 on other platforms.
    pub changed: i64,
}

/// Why a folder walk failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WalkError {
    /// A link resolves outside the folder.
    LinkOutside {
        /// Relative path of the link.
        path: String,
    },
    /// A link resolves nowhere.
    LinkDangling {
        /// Relative path of the link.
        path: String,
    },
    /// Over the file or byte cap.
    TooLarge,
    /// The folder or an entry inside it could not be read.
    Unreadable,
}

impl WalkError {
    /// Converts the walk error to a [`Finding`].
    #[must_use]
    pub fn into_finding(self) -> Finding {
        match self {
            WalkError::LinkOutside { path } => Finding::error(
                "folder/link-outside",
                path,
                0,
                0,
                "a link resolves outside the folder",
            ),
            WalkError::LinkDangling { path } => Finding::error(
                "folder/link-dangling",
                path,
                0,
                0,
                "a link resolves nowhere",
            ),
            WalkError::TooLarge => {
                Finding::error("folder/too-large", "", 0, 0, "the folder is too large")
            }
            WalkError::Unreadable => {
                Finding::error("folder/empty", "", 0, 0, "the folder cannot be read")
            }
        }
    }

    /// Short refusal words that name no path, for the plugin list and install errors.
    #[must_use]
    pub const fn words(&self) -> &'static str {
        match self {
            WalkError::LinkOutside { .. } | WalkError::LinkDangling { .. } => {
                "a link leaves the folder"
            }
            WalkError::TooLarge => "the folder is too large",
            WalkError::Unreadable => "the folder cannot be read",
        }
    }
}

/// Walks `folder` with the production caps ([`MAX_FILES`], [`MAX_BYTES`]).
pub fn walk(folder: &Path) -> Result<Vec<Listed>, WalkError> {
    walk_with_caps(folder, WalkCaps::default())
}

/// Walks `folder` with explicit caps.
pub fn walk_with_caps(folder: &Path, caps: WalkCaps) -> Result<Vec<Listed>, WalkError> {
    let root = fs::canonicalize(folder).map_err(|_| WalkError::Unreadable)?;
    let mut out = Vec::new();
    let mut bytes = 0_u64;
    let mut pending = vec![String::new()];
    while let Some(dir) = pending.pop() {
        let mut names: Vec<String> = fs::read_dir(folder.join(&dir))
            .map_err(|_| WalkError::Unreadable)?
            .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
            .collect::<Result<_, _>>()
            .map_err(|_| WalkError::Unreadable)?;
        names.sort_unstable();
        for name in names {
            if name == SKIPPED {
                continue;
            }
            let relative = if dir.is_empty() {
                name
            } else {
                format!("{dir}/{name}")
            };
            let path = folder.join(&relative);
            let meta = fs::symlink_metadata(&path).map_err(|_| WalkError::Unreadable)?;
            let kind = meta.file_type();
            if kind.is_dir() {
                pending.push(relative);
                continue;
            }
            let is_link = !kind.is_file();
            if is_link {
                check_link(&path, &root, &relative)?;
            }
            bytes = bytes.saturating_add(if is_link { 0 } else { meta.len() });
            if out.len() >= caps.max_files || bytes > caps.max_bytes {
                return Err(WalkError::TooLarge);
            }
            out.push(Listed {
                relative,
                is_link,
                size: meta.len(),
                modified: meta.modified().ok(),
                changed: changed_time(&meta),
            });
        }
    }
    out.sort_unstable_by(|a, b| a.relative.as_bytes().cmp(b.relative.as_bytes()));
    Ok(out)
}

fn check_link(link: &Path, root: &Path, relative: &str) -> Result<(), WalkError> {
    match fs::canonicalize(link) {
        Ok(target) if target.starts_with(root) => Ok(()),
        Ok(_) => Err(WalkError::LinkOutside {
            path: relative.to_owned(),
        }),
        Err(_) => Err(WalkError::LinkDangling {
            path: relative.to_owned(),
        }),
    }
}

/// The inode change time on unix, which `touch -r` cannot set back; Windows has none to read.
#[cfg(unix)]
fn changed_time(meta: &fs::Metadata) -> i64 {
    use std::os::unix::fs::MetadataExt;
    meta.ctime()
        .saturating_mul(1_000_000_000)
        .saturating_add(meta.ctime_nsec())
}

#[cfg(not(unix))]
fn changed_time(_meta: &fs::Metadata) -> i64 {
    0
}
