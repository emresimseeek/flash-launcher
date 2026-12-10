//! Whether two names reach one directory entry, learned without reading the entry: opening a
//! FIFO for reading blocks until a writer appears, and a file nobody may read or a dangling
//! symlink must still be recognised as itself.

use std::fs;
use std::io;
use std::path::Path;

/// `Ok(true)` when `a` and `b` name the same entry. A symlink is compared as the link itself,
/// never as its target.
pub(super) fn is_same_entry(a: &Path, b: &Path) -> io::Result<bool> {
    let meta_a = fs::symlink_metadata(a)?;
    let meta_b = fs::symlink_metadata(b)?;
    if meta_a.file_type() != meta_b.file_type() {
        return Ok(false);
    }
    // Unix keeps the identity in the link-level metadata, so nothing is opened at all.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(meta_a.dev() == meta_b.dev() && meta_a.ino() == meta_b.ino())
    }
    // std exposes no stable file index on Windows, so each entry is opened for it instead.
    #[cfg(windows)]
    {
        Ok(entry_handle(a)? == entry_handle(b)?)
    }
}

/// Opens the entry itself with no access rights: a file the user may not read still opens and no
/// sharing lock blocks it. A folder needs backup semantics, and a reparse point such as a symlink
/// is opened as the link rather than followed.
#[cfg(windows)]
fn entry_handle(path: &Path) -> io::Result<same_file::Handle> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    let file = fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    same_file::Handle::from_file(file)
}
