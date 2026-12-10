//! The file behind a plugin's JSON store: read once, replaced whole on every save, and never
//! overwritten while it may still hold something the user saved.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::de::DeserializeOwned;
use tracing::warn;

use crate::plugins::no_clobber::rename_no_clobber;

/// Ends the name of a store file moved aside because it could not be read or parsed.
const SET_ASIDE_SUFFIX: &str = ".corrupt";
/// Ends the name of the copy a save writes before it replaces the store file.
const STAGED_SUFFIX: &str = ".tmp";
/// Highest numbered copy tried when earlier ones exist. Past it the file stays where it is and
/// saves are refused, so a folder full of old copies never costs the user the newest file.
pub(crate) const MAX_SET_ASIDE_COPIES: u32 = 1000;

/// One plugin's JSON store file.
#[derive(Debug)]
pub(crate) struct JsonStoreFile {
    path: PathBuf,
    store: &'static str,
    // Set when the file could neither be read nor moved aside: a save would replace content
    // nobody has seen, so saves fail until the next start.
    is_save_blocked: AtomicBool,
}

impl JsonStoreFile {
    /// `store` is a fixed label for log lines; the path itself is never logged.
    pub(crate) fn new(path: PathBuf, store: &'static str) -> Self {
        Self {
            path,
            store,
            is_save_blocked: AtomicBool::new(false),
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Reads and parses the file. `None` means start empty: the file is missing, or it could not
    /// be read or parsed and was moved aside (or kept in place with saves blocked).
    pub(crate) fn load<T: DeserializeOwned>(&self) -> Option<T> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return None,
            Err(err) => {
                warn!(target: "flash::core", store = self.store, kind = ?err.kind(), "a store file could not be read");
                self.set_aside();
                return None;
            }
        };
        match serde_json::from_slice(&bytes) {
            Ok(parsed) => Some(parsed),
            Err(err) => {
                // Only the category: the error's text can quote values from the file.
                warn!(target: "flash::core", store = self.store, category = ?err.classify(), "a store file could not be parsed");
                self.set_aside();
                None
            }
        }
    }

    /// Whether saves are refused because the file could neither be read nor moved aside. A store
    /// checks it before changing anything in memory, so a refused save leaves nothing half done.
    pub(crate) fn is_save_blocked(&self) -> bool {
        self.is_save_blocked.load(Ordering::Relaxed)
    }

    /// Moves the file to the first free `<name>.corrupt`, `<name>.2.corrupt`, ... next to it and
    /// keeps it there. A rename replaces an existing target, so only free names are tried.
    pub(crate) fn set_aside(&self) {
        for copy in 1..=MAX_SET_ASIDE_COPIES {
            let target = set_aside_path(&self.path, copy);
            match rename_no_clobber(&self.path, &target) {
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
                Ok(()) => {
                    warn!(target: "flash::core", store = self.store, copy, "a damaged store file was moved aside");
                    return;
                }
                Err(err) => {
                    warn!(target: "flash::core", store = self.store, kind = ?err.kind(), "a damaged store file could not be moved aside");
                    break;
                }
            }
        }
        self.is_save_blocked.store(true, Ordering::Relaxed);
        warn!(target: "flash::core", store = self.store, "a damaged store file was kept in place; saves are refused");
    }

    /// Writes `bytes` to a staged sibling and renames it over the file, so a crash leaves the old
    /// file or the new one, never half of either.
    pub(crate) fn replace(&self, bytes: &[u8]) -> io::Result<()> {
        if self.is_save_blocked() {
            return Err(io::Error::other(
                "the store file could not be read or moved aside, so it is not replaced",
            ));
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let staged = sibling_with_suffix(&self.path, STAGED_SUFFIX);
        fs::write(&staged, bytes)?;
        fs::rename(&staged, &self.path).inspect_err(|_| {
            let _ = fs::remove_file(&staged);
        })
    }
}

fn set_aside_path(path: &Path, copy: u32) -> PathBuf {
    if copy == 1 {
        sibling_with_suffix(path, SET_ASIDE_SUFFIX)
    } else {
        sibling_with_suffix(path, &format!(".{copy}{SET_ASIDE_SUFFIX}"))
    }
}

fn sibling_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde::Deserialize;

    use super::JsonStoreFile;

    #[derive(Debug, PartialEq, Eq, Deserialize)]
    struct Sample {
        count: u32,
    }

    fn file_in(dir: &std::path::Path) -> JsonStoreFile {
        JsonStoreFile::new(dir.join("sample.json"), "sample")
    }

    #[test]
    fn a_missing_file_starts_empty_and_moves_nothing() {
        let dir = flash_testkit::Scratch::new("json-store", "missing");
        let file = file_in(dir.path());
        assert_eq!(file.load::<Sample>(), None);
        assert!(!dir.path().join("sample.json.corrupt").exists());
        file.replace(br#"{"count":1}"#).unwrap();
        assert_eq!(file.load::<Sample>(), Some(Sample { count: 1 }));
    }

    #[test]
    fn each_damaged_file_gets_its_own_aside_copy() {
        let dir = flash_testkit::Scratch::new("json-store", "two-copies");
        let path = dir.path().join("sample.json");
        fs::write(&path, b"{\"count\":").unwrap();
        assert_eq!(file_in(dir.path()).load::<Sample>(), None);
        fs::write(&path, b"[not json").unwrap();
        assert_eq!(file_in(dir.path()).load::<Sample>(), None);
        assert_eq!(
            fs::read(dir.path().join("sample.json.corrupt")).unwrap(),
            b"{\"count\":"
        );
        assert_eq!(
            fs::read(dir.path().join("sample.json.2.corrupt")).unwrap(),
            b"[not json"
        );
        assert!(!path.exists());
    }

    #[test]
    fn a_store_path_that_cannot_be_read_is_moved_aside() {
        let dir = flash_testkit::Scratch::new("json-store", "unreadable");
        let path = dir.path().join("sample.json");
        fs::create_dir_all(path.join("inner")).unwrap();
        let file = file_in(dir.path());
        assert_eq!(file.load::<Sample>(), None);
        assert!(
            dir.path()
                .join("sample.json.corrupt")
                .join("inner")
                .is_dir()
        );
        file.replace(br#"{"count":2}"#).unwrap();
        assert_eq!(fs::read(&path).unwrap(), br#"{"count":2}"#);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_can_neither_be_read_nor_moved_is_never_replaced() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = flash_testkit::Scratch::new("json-store", "held");
        let path = dir.path().join("sample.json");
        fs::write(&path, br#"{"count":7}"#).unwrap();
        // No sharing: this handle stops every other open and rename until it closes.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let file = file_in(dir.path());
        assert_eq!(file.load::<Sample>(), None);
        drop(held);
        assert!(file.replace(br#"{"count":0}"#).is_err());
        assert_eq!(fs::read(&path).unwrap(), br#"{"count":7}"#);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_can_neither_be_read_nor_moved_is_never_replaced() {
        use std::os::unix::fs::PermissionsExt;

        let dir = flash_testkit::Scratch::new("json-store", "held");
        let folder = dir.path().join("store");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("sample.json");
        fs::write(&path, br#"{"count":7}"#).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        let file = file_in(&folder);
        assert_eq!(file.load::<Sample>(), None);
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(file.replace(br#"{"count":0}"#).is_err());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), br#"{"count":7}"#);
    }
}
