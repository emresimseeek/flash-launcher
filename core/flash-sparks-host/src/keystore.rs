//! Headless file-backed [`HostServices`] keystore for servers and Linux VPS nodes without a
//! desktop keychain.
//!
//! Secrets are stored under `<data_dir>/secrets/<hex-encoded-key>.sec` with owner-only
//! permissions (`0700` directory, `0600` files on Unix), written atomically via random temporary
//! files, never logged, and protected against symlink traversal.

use std::fs::{self, OpenOptions};
use std::io::Write;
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
        let dir = data_dir.join("secrets");
        fs::create_dir_all(&dir)?;
        if fs::symlink_metadata(&dir)?.file_type().is_symlink() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "secrets directory must not be a symlink",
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
        let hex = encode_hex(key.as_bytes());
        Ok(self.dir.join(format!("{hex}.sec")))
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
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return SecretReadResult::NotFound;
            }
            Err(err) => return SecretReadResult::Failed(os_code(&err)),
        };
        if !meta.file_type().is_file() {
            return SecretReadResult::Denied(13);
        }
        if meta.len() > SECRET_VALUE_BYTES as u64 {
            return SecretReadResult::TooLarge(34);
        }
        match fs::read(&path) {
            Ok(bytes) if bytes.len() > SECRET_VALUE_BYTES => SecretReadResult::TooLarge(34),
            Ok(bytes) => SecretReadResult::Found(bytes),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => SecretReadResult::NotFound,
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
            Ok(meta) => {
                if !meta.file_type().is_file() {
                    return Err((HostStatus::Denied, 13));
                }
                // Best-effort zero-overwrite before unlinking secret material.
                let len = usize::try_from(meta.len())
                    .unwrap_or(0)
                    .min(SECRET_VALUE_BYTES);
                if len > 0
                    && let Ok(mut f) = OpenOptions::new().write(true).open(&path)
                {
                    let zeros = vec![0_u8; len];
                    let _ = f.write_all(&zeros).and_then(|()| f.sync_all());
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
fn set_dir_owner_only(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn set_dir_owner_only(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn set_file_owner_only(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn set_file_owner_only(_path: &Path) -> std::io::Result<()> {
    Ok(())
}
