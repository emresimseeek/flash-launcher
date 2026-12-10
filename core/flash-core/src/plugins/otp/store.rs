//! Non-secret TOTP account metadata persistence (`<data_dir>/otp/accounts.json`) and OS secret
//! store integration via [`HostServices`].
//!
//! Secret seeds are never written to SQLite, settings files, JSON files, or logs. Seeds are
//! persisted exclusively through [`HostServices::secret_write`] under opaque ASCII keys
//! (`otp.<id>`) and held in RAM only inside [`SecretBytes`] while the OTP scope is active.

use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex};

use flash_plugin_host::SecretBytes;
use serde::{Deserialize, Serialize};

use super::totp::{OtpAlgorithm, OtpUri, TotpCode, format_account_display, generate_totp};
use crate::cloud::{HostServices, HostStatus, SecretReadResult};
use crate::plugins::json_store::JsonStoreFile;

const STORE_VERSION: u32 = 1;
/// Maximum number of saved TOTP accounts accepted in one store.
pub const MAX_OTP_ACCOUNTS: usize = 256;

/// Non-secret metadata for one saved TOTP account.
///
/// Structurally carries no secret field so secret bytes cannot be serialized to disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtpAccountMeta {
    /// Opaque lowercase hex identifier.
    pub id: String,
    /// Service or provider name (for example `"GitHub"`).
    pub issuer: String,
    /// Account label (for example `"user@example.com"`).
    pub label: String,
    /// Code digits (6, 7, or 8).
    pub digits: u8,
    /// Time step period in seconds.
    pub period: u64,
    /// HMAC digest algorithm.
    pub algorithm: OtpAlgorithm,
    /// Opaque ASCII key used with [`HostServices`] (for example `"otp.0123456789abcdef"`).
    pub secret_key_id: String,
}

impl OtpAccountMeta {
    /// Concise human-readable title combining issuer and label.
    #[must_use]
    pub fn display_name(&self) -> String {
        format_account_display(&self.issuer, &self.label)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AccountsFile {
    version: u32,
    accounts: Vec<OtpAccountMeta>,
}

/// Errors produced by [`OtpStore`] persistence or OS secret store calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OtpStoreError {
    /// No OS secret store was configured; saving plaintext secrets is refused.
    KeychainUnavailable,
    /// The OS secret store denied access or returned an error.
    KeychainFailed(HostStatus),
    /// Account list reached [`MAX_OTP_ACCOUNTS`].
    LimitReached,
    /// Account id was not found.
    NotFound,
    /// Failed to write the non-secret metadata file.
    IoFailed,
}

impl fmt::Display for OtpStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::KeychainUnavailable => f.write_str("OS keychain is unavailable"),
            Self::KeychainFailed(HostStatus::Denied) => f.write_str("OS keychain access denied"),
            Self::KeychainFailed(_) => f.write_str("OS keychain operation failed"),
            Self::LimitReached => f.write_str("maximum 2FA account limit reached"),
            Self::NotFound => f.write_str("2FA account not found"),
            Self::IoFailed => f.write_str("failed to persist 2FA account metadata"),
        }
    }
}

struct StoreState {
    loaded: bool,
    accounts: Vec<OtpAccountMeta>,
    ram_secrets: HashMap<String, SecretBytes>,
    seq: u64,
}

impl Drop for StoreState {
    fn drop(&mut self) {
        for (_, mut secret) in self.ram_secrets.drain() {
            secret.clear();
        }
    }
}

/// Manages TOTP account metadata and keychain-backed secret seeds.
pub struct OtpStore {
    file: JsonStoreFile,
    host: Option<Arc<dyn HostServices>>,
    state: Mutex<StoreState>,
}

impl fmt::Debug for OtpStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OtpStore")
            .field("has_host", &self.host.is_some())
            .finish_non_exhaustive()
    }
}

impl OtpStore {
    /// Creates a store rooted at `<data_dir>/otp/accounts.json` using `host` for secrets.
    #[must_use]
    pub fn new(data_dir: &Path, host: Option<Arc<dyn HostServices>>) -> Self {
        let meta_path = data_dir.join("otp").join("accounts.json");
        Self {
            file: JsonStoreFile::new(meta_path, "otp"),
            host,
            state: Mutex::new(StoreState {
                loaded: false,
                accounts: Vec::new(),
                ram_secrets: HashMap::new(),
                seq: 0,
            }),
        }
    }

    /// Returns a snapshot of all saved account metadata, lazily loading from disk once.
    #[must_use]
    pub fn list_accounts(&self) -> Vec<OtpAccountMeta> {
        let Ok(mut state) = self.state.lock() else {
            return Vec::new();
        };
        self.ensure_loaded(&mut state);
        state.accounts.clone()
    }

    /// Saves a parsed `otpauth://totp/...` URI.
    ///
    /// Writes the raw secret seed exclusively to [`HostServices::secret_write`] first; if no host
    /// secret store is configured or the write fails, nothing is written to disk.
    pub fn add_account(&self, uri: &OtpUri, now_ms: i64) -> Result<OtpAccountMeta, OtpStoreError> {
        let host = self
            .host
            .as_ref()
            .ok_or(OtpStoreError::KeychainUnavailable)?;
        let Ok(mut state) = self.state.lock() else {
            return Err(OtpStoreError::IoFailed);
        };
        self.ensure_loaded(&mut state);
        if state.accounts.len() >= MAX_OTP_ACCOUNTS {
            return Err(OtpStoreError::LimitReached);
        }

        state.seq = state.seq.saturating_add(1);
        let id = derive_account_id(&uri.issuer, &uri.label, now_ms, state.seq);
        let secret_key_id = format!("otp.{id}");

        host.secret_write(&secret_key_id, uri.secret.as_bytes())
            .map_err(|(status, _os)| OtpStoreError::KeychainFailed(status))?;

        let meta = OtpAccountMeta {
            id: id.clone(),
            issuer: uri.issuer.clone(),
            label: uri.label.clone(),
            digits: uri.digits,
            period: uri.period,
            algorithm: uri.algorithm,
            secret_key_id: secret_key_id.clone(),
        };

        state.accounts.push(meta.clone());
        if let Err(err) = write_accounts(&self.file, &state.accounts) {
            state.accounts.pop();
            let _ = host.secret_delete(&secret_key_id);
            return Err(err);
        }
        state
            .ram_secrets
            .insert(id, SecretBytes::from_slice(uri.secret.as_bytes()));
        Ok(meta)
    }

    /// Deletes account `id` from RAM cache, OS secret store, and non-secret metadata file.
    pub fn delete_account(&self, id: &str) -> Result<OtpAccountMeta, OtpStoreError> {
        let Ok(mut state) = self.state.lock() else {
            return Err(OtpStoreError::IoFailed);
        };
        self.ensure_loaded(&mut state);
        let Some(pos) = state.accounts.iter().position(|acc| acc.id == id) else {
            return Err(OtpStoreError::NotFound);
        };
        let removed = state.accounts.remove(pos);
        if let Some(mut secret) = state.ram_secrets.remove(id) {
            secret.clear();
        }
        if let Some(host) = &self.host {
            let _ = host.secret_delete(&removed.secret_key_id);
        }
        if let Err(err) = write_accounts(&self.file, &state.accounts) {
            state.accounts.insert(pos, removed);
            return Err(err);
        }
        Ok(removed)
    }

    /// Generates a live RFC 6238 TOTP code for account `id` at Unix timestamp `now_secs`.
    pub fn generate_for_account(&self, id: &str, now_secs: u64) -> Result<TotpCode, OtpStoreError> {
        let Ok(mut state) = self.state.lock() else {
            return Err(OtpStoreError::IoFailed);
        };
        self.ensure_loaded(&mut state);
        let Some(meta) = state.accounts.iter().find(|acc| acc.id == id).cloned() else {
            return Err(OtpStoreError::NotFound);
        };

        if !state.ram_secrets.contains_key(id) {
            let host = self
                .host
                .as_ref()
                .ok_or(OtpStoreError::KeychainUnavailable)?;
            match host.secret_read(&meta.secret_key_id) {
                SecretReadResult::Found(bytes) => {
                    state
                        .ram_secrets
                        .insert(id.to_owned(), SecretBytes::from_vec(bytes));
                }
                SecretReadResult::NotFound => return Err(OtpStoreError::NotFound),
                SecretReadResult::Denied(_) => {
                    return Err(OtpStoreError::KeychainFailed(HostStatus::Denied));
                }
                SecretReadResult::TooLarge(_) => {
                    return Err(OtpStoreError::KeychainFailed(HostStatus::TooLarge));
                }
                SecretReadResult::Failed(_) => {
                    return Err(OtpStoreError::KeychainFailed(HostStatus::Failed));
                }
            }
        }

        let Some(secret) = state.ram_secrets.get(id) else {
            return Err(OtpStoreError::NotFound);
        };
        generate_totp(
            secret.as_bytes(),
            now_secs,
            meta.digits,
            meta.period,
            meta.algorithm,
        )
        .map_err(|_| OtpStoreError::KeychainFailed(HostStatus::Failed))
    }

    /// Wipes all cached decrypted seeds from RAM (called on `scope_left`).
    pub fn clear_ram_cache(&self) {
        if let Ok(mut state) = self.state.lock() {
            for (_, mut secret) in state.ram_secrets.drain() {
                secret.clear();
            }
        }
    }

    fn ensure_loaded(&self, state: &mut StoreState) {
        if state.loaded {
            return;
        }
        state.loaded = true;
        let Some(parsed) = self.file.load::<AccountsFile>() else {
            return;
        };
        if parsed.version != STORE_VERSION {
            // A file from another version is still the user's accounts: keep it, never save over it.
            self.file.set_aside();
            return;
        }
        state.accounts = parsed
            .accounts
            .into_iter()
            .take(MAX_OTP_ACCOUNTS)
            .filter(|acc| is_valid_id(&acc.id) && is_valid_secret_key(&acc.secret_key_id))
            .collect();
    }
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn is_valid_secret_key(key: &str) -> bool {
    key.starts_with("otp.")
        && key.len() <= 40
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.')
}

fn derive_account_id(issuer: &str, label: &str, now_ms: i64, seq: u64) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"flash.otp.account.v1\0");
    hasher.update(issuer.as_bytes());
    hasher.update(b"\0");
    hasher.update(label.as_bytes());
    hasher.update(&now_ms.to_le_bytes());
    hasher.update(&seq.to_le_bytes());
    let hash = hasher.finalize();
    let hex = hash.to_hex();
    hex.as_str()[..16].to_owned()
}

fn write_accounts(file: &JsonStoreFile, accounts: &[OtpAccountMeta]) -> Result<(), OtpStoreError> {
    let payload = AccountsFile {
        version: STORE_VERSION,
        accounts: accounts.to_vec(),
    };
    let bytes = serde_json::to_vec_pretty(&payload).map_err(|_| OtpStoreError::IoFailed)?;
    file.replace(&bytes).map_err(|_| OtpStoreError::IoFailed)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::fs;
    use std::sync::{Arc, Mutex};

    use super::OtpStore;
    use crate::cloud::{HostServices, HostStatus, SecretReadResult};
    use crate::plugins::otp::totp::OtpUri;

    const VALID: &str = r#"{"version":1,"accounts":[{"id":"0123456789abcdef","issuer":"GitHub","label":"alice","digits":6,"period":30,"algorithm":"SHA1","secret_key_id":"otp.0123456789abcdef"}]}"#;

    #[derive(Default)]
    struct SeedHost {
        seeds: Mutex<HashMap<String, Vec<u8>>>,
    }

    impl HostServices for SeedHost {
        fn secret_read(&self, key: &str) -> SecretReadResult {
            match self.seeds.lock().unwrap().get(key) {
                Some(seed) => SecretReadResult::Found(seed.clone()),
                None => SecretReadResult::NotFound,
            }
        }

        fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)> {
            self.seeds
                .lock()
                .unwrap()
                .insert(key.to_owned(), value.to_vec());
            Ok(())
        }

        fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)> {
            self.seeds.lock().unwrap().remove(key);
            Ok(())
        }

        fn proxy_read(&self) -> Result<String, (HostStatus, i32)> {
            Ok(String::new())
        }
    }

    fn store_at(data_dir: &std::path::Path) -> OtpStore {
        OtpStore::new(data_dir, Some(Arc::new(SeedHost::default())))
    }

    fn uri() -> OtpUri {
        OtpUri::parse("otpauth://totp/Bank:me?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ").unwrap()
    }

    #[test]
    fn a_missing_accounts_file_starts_empty() {
        let dir = flash_testkit::Scratch::new("otp-store", "missing");
        assert_eq!(store_at(dir.path()).list_accounts().len(), 0);
        assert!(!dir.path().join("otp").exists());
    }

    #[test]
    fn a_valid_accounts_file_loads() {
        let dir = flash_testkit::Scratch::new("otp-store", "valid");
        fs::create_dir_all(dir.path().join("otp")).unwrap();
        fs::write(dir.path().join("otp").join("accounts.json"), VALID).unwrap();
        let accounts = store_at(dir.path()).list_accounts();
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].id, "0123456789abcdef");
        assert_eq!(accounts[0].issuer, "GitHub");
    }

    #[test]
    fn a_damaged_accounts_file_is_kept_aside_and_survives_the_next_save() {
        let dir = flash_testkit::Scratch::new("otp-store", "damaged");
        let otp_dir = dir.path().join("otp");
        fs::create_dir_all(&otp_dir).unwrap();
        let damaged = &VALID[..VALID.len() - 3];
        fs::write(otp_dir.join("accounts.json"), damaged).unwrap();
        let store = store_at(dir.path());
        assert_eq!(store.list_accounts().len(), 0);
        store.add_account(&uri(), 1).unwrap();
        assert_eq!(
            fs::read_to_string(otp_dir.join("accounts.json.corrupt")).unwrap(),
            damaged
        );
        let saved = fs::read_to_string(otp_dir.join("accounts.json")).unwrap();
        assert!(saved.contains("\"Bank\""), "{saved}");
        assert!(!saved.contains("GitHub"));
    }

    #[test]
    fn an_accounts_file_from_another_version_is_kept_aside() {
        let dir = flash_testkit::Scratch::new("otp-store", "version");
        let otp_dir = dir.path().join("otp");
        fs::create_dir_all(&otp_dir).unwrap();
        let newer = VALID.replace("\"version\":1", "\"version\":2");
        fs::write(otp_dir.join("accounts.json"), &newer).unwrap();
        let store = store_at(dir.path());
        assert_eq!(store.list_accounts().len(), 0);
        store.add_account(&uri(), 1).unwrap();
        assert_eq!(
            fs::read_to_string(otp_dir.join("accounts.json.corrupt")).unwrap(),
            newer
        );
    }
}
