//! Stored cloud session secret (keychain JSON) and non-secret marker file (`<data>/cloud/session.json`).

use std::fmt;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use flash_plugin_host::{SecretBytes, SecretString};
use serde::{Deserialize, Serialize};
use tracing::warn;

/// Maximum UTF-8 byte length of a keychain key passed to the host secret store.
pub const SECRET_KEY_BYTES: usize = 256;
/// Maximum UTF-8 byte length of a keychain value passed to the host secret store.
/// Stays below Windows `CREDENTIALW`'s 2560-byte blob cap so one limit holds on both OSes.
pub const SECRET_VALUE_BYTES: usize = 2048;
/// Maximum byte length of an OAuth access or refresh token accepted from the server.
pub const TOKEN_MAX_BYTES: usize = 512;

/// Keychain schema version for stored cloud sessions.
const STORED_SESSION_VERSION: u32 = 1;
/// Marker file schema version.
const MARKER_VERSION: u32 = 1;
/// Sub-folder under `<data_dir>` so the config watcher on the data-folder root ignores marker writes.
const CLOUD_DIR_NAME: &str = "cloud";
const MARKER_FILE_NAME: &str = "session.json";
const MARKER_TMP_NAME: &str = "session.json.tmp";

/// Keychain payload for one signed-in API origin.
///
/// Tokens are backed by [`SecretString`] (volatile-zeroed on drop), and hand-written `Debug`
/// redacts both tokens and the email address so secrets never leak via debug formatting.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredSession {
    /// Schema version (`1`).
    pub v: u32,
    /// OAuth refresh token.
    pub refresh_token: SecretString,
    /// OAuth access token.
    pub access_token: SecretString,
    /// Access token expiry in Unix seconds.
    pub access_expires_at: i64,
    /// Last known account email address for offline display.
    pub email: String,
}

impl fmt::Debug for StoredSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredSession")
            .field("v", &self.v)
            .field("refresh_token", &"***")
            .field("access_token", &"***")
            .field("access_expires_at", &self.access_expires_at)
            .field("email", &"***")
            .finish()
    }
}

impl StoredSession {
    /// Constructs a v1 stored session.
    #[must_use]
    pub fn new(
        refresh_token: SecretString,
        access_token: SecretString,
        access_expires_at: i64,
        email: String,
    ) -> Self {
        Self {
            v: STORED_SESSION_VERSION,
            refresh_token,
            access_token,
            access_expires_at,
            email,
        }
    }

    /// Serializes to UTF-8 JSON in a volatile-zeroed [`SecretBytes`] buffer and verifies it fits
    /// within [`SECRET_VALUE_BYTES`].
    pub fn encode(&self) -> Result<SecretBytes, &'static str> {
        let bytes = SecretBytes::from_vec(
            serde_json::to_vec(self).map_err(|_| "failed to encode session")?,
        );
        if bytes.is_empty() || bytes.len() > SECRET_VALUE_BYTES {
            return Err("encoded session exceeds secret store limit");
        }
        Ok(bytes)
    }

    /// Decodes a keychain JSON payload and checks schema version and token text rules.
    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > SECRET_VALUE_BYTES {
            return Err("stored session exceeds size limit");
        }
        let parsed: Self =
            serde_json::from_slice(bytes).map_err(|_| "stored session is not valid json")?;
        if parsed.v != STORED_SESSION_VERSION {
            return Err("unsupported stored session version");
        }
        if !is_valid_token_text(&parsed.refresh_token) || !is_valid_token_text(&parsed.access_token)
        {
            return Err("stored session contains invalid token text");
        }
        Ok(parsed)
    }
}

/// Non-secret session marker kept on disk so a signed-out start never touches the OS keychain.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionMarker {
    /// Schema version (`1`).
    pub v: u32,
    /// Canonical API origin this session belongs to.
    pub api_origin: String,
    /// `requested_at` of the recovery notice already posted, or `0` if none.
    #[serde(default)]
    pub notified_recovery_at: i64,
    /// `requested_at` of the recovery-due notice already posted, or `0` if none.
    #[serde(default)]
    pub notified_recovery_due_at: i64,
}

impl fmt::Debug for SessionMarker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionMarker")
            .field("v", &self.v)
            .field("api_origin", &"***")
            .field("notified_recovery_at", &self.notified_recovery_at)
            .field("notified_recovery_due_at", &self.notified_recovery_due_at)
            .finish()
    }
}

impl SessionMarker {
    /// Creates a fresh marker for `api_origin`.
    #[must_use]
    pub fn new(api_origin: String) -> Self {
        Self {
            v: MARKER_VERSION,
            api_origin,
            notified_recovery_at: 0,
            notified_recovery_due_at: 0,
        }
    }
}

/// Builds the opaque keychain key for `api_origin` (`cloud-session <api origin>`).
#[must_use]
pub fn secret_key(api_origin: &str) -> String {
    format!("cloud-session {api_origin}")
}

/// Validates that `token` is 1..=512 printable ASCII bytes with no spaces.
#[must_use]
pub fn is_valid_token_text(token: &str) -> bool {
    let bytes = token.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= TOKEN_MAX_BYTES
        && bytes.iter().all(|&b| (0x21..=0x7E).contains(&b))
}

/// Validates a `user_code` (1..=32 printable ASCII characters).
#[must_use]
pub fn is_valid_user_code(code: &str) -> bool {
    let bytes = code.as_bytes();
    !bytes.is_empty() && bytes.len() <= 32 && bytes.iter().all(|&b| (0x20..=0x7E).contains(&b))
}

/// Returns `<data_dir>/cloud/session.json`.
#[must_use]
pub fn marker_path(data_dir: &Path) -> PathBuf {
    data_dir.join(CLOUD_DIR_NAME).join(MARKER_FILE_NAME)
}

/// Result of reading the marker file at start-up.
#[derive(Debug, PartialEq, Eq)]
pub enum MarkerRead {
    /// No marker file exists.
    Missing,
    /// Valid marker file loaded.
    Present(SessionMarker),
    /// Marker file existed but could not be parsed and was removed.
    CorruptDeleted,
}

/// Reads `<data_dir>/cloud/session.json`. A corrupt marker is deleted and logged once.
#[must_use]
pub fn read_marker(data_dir: &Path) -> MarkerRead {
    let path = marker_path(data_dir);
    let bytes = match fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return MarkerRead::Missing,
        Err(_) => {
            warn!(target: "flash::cloud", "cloud marker unreadable");
            return MarkerRead::Missing;
        }
    };
    match serde_json::from_slice::<SessionMarker>(&bytes) {
        Ok(m) if m.v == MARKER_VERSION && !m.api_origin.is_empty() => MarkerRead::Present(m),
        _ => {
            let _ = fs::remove_file(&path);
            warn!(target: "flash::cloud", "corrupt cloud marker removed");
            MarkerRead::CorruptDeleted
        }
    }
}

/// Writes `<data_dir>/cloud/session.json` atomically via a temporary file + rename.
pub fn write_marker_atomic(data_dir: &Path, marker: &SessionMarker) -> std::io::Result<()> {
    let dir = data_dir.join(CLOUD_DIR_NAME);
    fs::create_dir_all(&dir)?;
    let tmp = dir.join(MARKER_TMP_NAME);
    let dest = dir.join(MARKER_FILE_NAME);
    let bytes = serde_json::to_vec(marker)
        .map_err(|_| std::io::Error::other("failed to serialize cloud marker"))?;
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
    }
    fs::rename(&tmp, &dest)
}

/// Deletes `<data_dir>/cloud/session.json` if present.
pub fn delete_marker(data_dir: &Path) {
    let path = marker_path(data_dir);
    let _ = fs::remove_file(path);
}
