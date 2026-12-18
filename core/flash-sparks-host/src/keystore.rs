//! Headless file-backed [`HostServices`] keystore for servers and Linux VPS nodes without a
//! desktop keychain.
//!
//! Secrets are stored under `<data_dir>/secrets/<blake3-hex>.sec` (always 68 bytes, supporting
//! full `SECRET_KEY_BYTES` keys without hitting filesystem filename limits or leaking key names in
//! directory listings) with owner-only permissions (`0700` directory, `0600` files on Unix), written
//! atomically via random temporary files, and verified against symlink TOCTOU races on every read
//! and delete.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use flash_core::{
    HostServices, HostStatus, SECRET_KEY_BYTES, SECRET_VALUE_BYTES, SecretReadResult,
};

/// File-backed secret store implementing [`HostServices`] for headless hosts.
pub struct FileSecretStore {
    dir: PathBuf,
    guard: Mutex<()>,
}

impl FileSecretStore {
    /// Creates or opens `<data_dir>/secrets` with owner-only permissions on Unix.
    pub fn open(data_dir: &Path) -> std::io::Result<Self> {
        fs::create_dir_all(data_dir)?;
        let dir = data_dir.join("secrets");
        create_dir_owner_only(&dir)?;
        if !fs::symlink_metadata(&dir)?.file_type().is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "secrets path must be a real directory (not a symlink or file)",
            ));
        }
        set_dir_owner_only(&dir)?;
        Ok(Self {
            dir,
            guard: Mutex::new(()),
        })
    }

    /// Returns the directory containing encrypted/key-material secret files.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn key_path(&self, key: &str) -> Result<PathBuf, (HostStatus, i32)> {
        if key.is_empty()
            || key.len() > SECRET_KEY_BYTES
            || !key.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err((HostStatus::Failed, 22));
        }
        let digest = blake3::hash(key.as_bytes()).to_hex();
        Ok(self.dir.join(format!("{digest}.sec")))
    }
}

impl HostServices for FileSecretStore {
    fn secret_read(&self, key: &str) -> SecretReadResult {
        let Ok(path) = self.key_path(key) else {
            return SecretReadResult::Failed(22);
        };
        let _lock = self
            .guard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let lstat = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return SecretReadResult::NotFound;
            }
            Err(err) => return SecretReadResult::Failed(os_code(&err)),
        };
        if !lstat.file_type().is_file() {
            return SecretReadResult::Denied(13);
        }
        let file = match File::open(&path) {
            Ok(f) => f,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return SecretReadResult::NotFound;
            }
            Err(err) => return SecretReadResult::Failed(os_code(&err)),
        };
        let fstat = match file.metadata() {
            Ok(m) => m,
            Err(err) => return SecretReadResult::Failed(os_code(&err)),
        };
        if !fstat.is_file() || !same_regular_file(&lstat, &fstat) {
            return SecretReadResult::Denied(13);
        }
        if fstat.len() > SECRET_VALUE_BYTES as u64 {
            return SecretReadResult::TooLarge(34);
        }
        let mut buf = Vec::new();
        let cap = (SECRET_VALUE_BYTES as u64).saturating_add(1);
        match file.take(cap).read_to_end(&mut buf) {
            Ok(_) if buf.len() > SECRET_VALUE_BYTES => SecretReadResult::TooLarge(34),
            Ok(_) => SecretReadResult::Found(buf),
            Err(err) => SecretReadResult::Failed(os_code(&err)),
        }
    }

    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
        if value.len() > SECRET_VALUE_BYTES {
            return Err((HostStatus::TooLarge, 34));
        }
        let path = self.key_path(key)?;
        let _lock = self
            .guard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Ok(meta) = fs::symlink_metadata(&path)
            && !meta.file_type().is_file()
        {
            return Err((HostStatus::Denied, 13));
        }
        let mut nonce = [0_u8; 16];
        getrandom::fill(&mut nonce).map_err(|_| (HostStatus::Failed, 5))?;
        let tmp_path = self.dir.join(format!(".tmp.{}.sec", encode_hex(&nonce)));

        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
        }
        let mut file = opts
            .open(&tmp_path)
            .map_err(|err| (HostStatus::Failed, os_code(&err)))?;
        if let Err(err) = file.write_all(value).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(&tmp_path);
            return Err((HostStatus::Failed, os_code(&err)));
        }
        drop(file);
        if let Err(err) = set_file_owner_only(&tmp_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err((HostStatus::Failed, os_code(&err)));
        }
        if let Err(err) = fs::rename(&tmp_path, &path) {
            let _ = fs::remove_file(&tmp_path);
            return Err((HostStatus::Failed, os_code(&err)));
        }
        Ok(())
    }

    fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
        let path = self.key_path(key)?;
        let _lock = self
            .guard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match fs::symlink_metadata(&path) {
            Ok(lstat) => {
                if !lstat.file_type().is_file() {
                    return Err((HostStatus::Denied, 13));
                }
                // Best-effort zero-overwrite only after verifying the opened fd matches `lstat`.
                let len = usize::try_from(lstat.len())
                    .unwrap_or(0)
                    .min(SECRET_VALUE_BYTES);
                if len > 0
                    && let Ok(mut f) = OpenOptions::new().write(true).open(&path)
                {
                    let verified = f
                        .metadata()
                        .is_ok_and(|fstat| fstat.is_file() && same_regular_file(&lstat, &fstat));
                    if verified {
                        let zeros = vec![0_u8; len];
                        let _ = f.write_all(&zeros).and_then(|()| f.sync_all());
                    }
                    drop(f);
                }
                fs::remove_file(&path).map_err(|err| (HostStatus::Failed, os_code(&err)))
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err((HostStatus::Failed, os_code(&err))),
        }
    }

    fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
        Ok(String::new())
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0f)]));
    }
    out
}

fn os_code(err: &std::io::Error) -> i32 {
    err.raw_os_error().unwrap_or(5)
}

#[cfg(unix)]
fn same_regular_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    a.dev() == b.dev() && a.ino() == b.ino()
}

#[cfg(not(unix))]
fn same_regular_file(_a: &fs::Metadata, _b: &fs::Metadata) -> bool {
    true
}

#[cfg(unix)]
fn create_dir_owner_only(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(err) => Err(err),
    }
}

#[cfg(not(unix))]
fn create_dir_owner_only(path: &Path) -> std::io::Result<()> {
    fs::create_dir_all(path)
}

#[cfg(unix)]
fn set_dir_owner_only(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "matches unix signature which calls fs::set_permissions"
)]
fn set_dir_owner_only(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn set_file_owner_only(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "matches unix signature which calls fs::set_permissions"
)]
fn set_file_owner_only(_path: &Path) -> std::io::Result<()> {
    Ok(())
}
