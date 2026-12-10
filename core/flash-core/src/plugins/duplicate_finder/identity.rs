//! Physical file identity, so two paths that reach one file (a hard link, overlapping roots,
//! another spelling of the same folder) are never treated as two copies of it.

use std::io;
use std::path::Path;

use same_file::Handle;

/// Identity of one file on disk, equal for every path that reaches it.
#[derive(Debug, PartialEq, Eq, Hash)]
pub(super) struct FileIdentity(IdentityKey);

// Unix keeps only the device and inode numbers and closes the file at once: a scan compares
// thousands of files and macOS gives a process 256 descriptors by default, while an inode number
// stays valid as long as the file exists.
#[cfg(unix)]
type IdentityKey = (u64, u64);

// Windows file indexes are only reliable while a handle to the file stays open, so the handle
// itself is kept; a process may hold far more handles than one size group opens.
#[cfg(not(unix))]
type IdentityKey = Handle;

impl FileIdentity {
    /// Opens `path` read-only to learn which file it is.
    pub(super) fn of(path: &Path) -> io::Result<Self> {
        let handle = Handle::from_path(path)?;
        #[cfg(unix)]
        let key = (handle.dev(), handle.ino());
        #[cfg(not(unix))]
        let key = handle;
        Ok(Self(key))
    }
}
