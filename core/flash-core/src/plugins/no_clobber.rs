//! Moves, renames and copies that never replace a file already at the target.
//!
//! `std::fs::rename` and `std::fs::copy` both replace an existing target on every platform, and
//! std has no rename that refuses to replace. Each rename here checks the target immediately
//! before the call, so only the gap between two system calls is left for a racing writer.
//! Copies claim the target with `create_new`, which is atomic.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::Path;

/// Fails with `AlreadyExists` when anything, a dangling symlink included, sits at `path`.
pub(crate) fn ensure_vacant(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "target already exists",
        )),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

/// Renames `from` to `to` only when `to` is vacant.
pub(crate) fn rename_no_clobber(from: &Path, to: &Path) -> io::Result<()> {
    ensure_vacant(to)?;
    fs::rename(from, to)
}

/// Copies the regular file `from` to `to`, which must not exist yet.
pub(crate) fn copy_no_clobber(from: &Path, to: &Path) -> io::Result<u64> {
    // Claiming the name first means a file that appears at `to` later is ours, so the copy
    // below can only overwrite the empty file this call created.
    OpenOptions::new().write(true).create_new(true).open(to)?;
    fs::copy(from, to).inspect_err(|_| {
        let _ = fs::remove_file(to);
    })
}

/// Moves the regular file `from` to `to` without replacing anything at `to`.
pub(crate) fn move_file_no_clobber(from: &Path, to: &Path) -> io::Result<()> {
    match rename_no_clobber(from, to) {
        Err(err) if err.kind() == io::ErrorKind::CrossesDevices => {
            copy_no_clobber(from, to)?;
            // A source that cannot be removed would leave two copies and an undo entry for a
            // move that did not happen, so the copy is taken back instead.
            fs::remove_file(from).inspect_err(|_| {
                let _ = fs::remove_file(to);
            })
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{copy_no_clobber, move_file_no_clobber, rename_no_clobber};
    use crate::test_support::start::temp_dir_in;

    #[test]
    fn rename_refuses_an_occupied_target_and_keeps_both_files() {
        let dir = temp_dir_in("flash-core-no-clobber", "rename-occupied");
        let from = dir.join("a.txt");
        let to = dir.join("b.txt");
        fs::write(&from, b"source").unwrap();
        fs::write(&to, b"bystander").unwrap();

        let err = rename_no_clobber(&from, &to).unwrap_err();

        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&from).unwrap(), b"source");
        assert_eq!(fs::read(&to).unwrap(), b"bystander");
    }

    #[test]
    fn move_refuses_an_occupied_target_and_keeps_both_files() {
        let dir = temp_dir_in("flash-core-no-clobber", "move-occupied");
        let from = dir.join("a.txt");
        let to = dir.join("b.txt");
        fs::write(&from, b"source").unwrap();
        fs::write(&to, b"bystander").unwrap();

        let err = move_file_no_clobber(&from, &to).unwrap_err();

        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&from).unwrap(), b"source");
        assert_eq!(fs::read(&to).unwrap(), b"bystander");
    }

    #[test]
    fn copy_refuses_an_occupied_target_and_keeps_its_bytes() {
        let dir = temp_dir_in("flash-core-no-clobber", "copy-occupied");
        let from = dir.join("a.txt");
        let to = dir.join("b.txt");
        fs::write(&from, b"source").unwrap();
        fs::write(&to, b"bystander").unwrap();

        let err = copy_no_clobber(&from, &to).unwrap_err();

        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&to).unwrap(), b"bystander");
    }

    #[test]
    fn move_to_a_vacant_target_moves_the_bytes() {
        let dir = temp_dir_in("flash-core-no-clobber", "move-vacant");
        let from = dir.join("a.txt");
        let to = dir.join("b.txt");
        fs::write(&from, b"source").unwrap();

        move_file_no_clobber(&from, &to).unwrap();

        assert!(!from.exists());
        assert_eq!(fs::read(&to).unwrap(), b"source");
    }
}
