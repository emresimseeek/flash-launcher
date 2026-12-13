//! `.flashbackup` v1 encrypted archive format, atomic writer, retention pruner, and preview.

use std::fs;
use std::path::{Path, PathBuf};

use flash_plugin_host::SecretString;
use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::export::{BackupQuicklink, BackupSnippet, current_os_tag, utc_file_stamp};
use crate::focus::state::FocusCategory;
use crate::themes::ThemeDocument;

use super::crypto::{
    DEFAULT_PBKDF2_ITERATIONS, MIN_PBKDF2_ITERATIONS, decrypt_payload, encrypt_payload,
    validate_passphrase,
};

/// Envelope format marker for encrypted Flash backups.
pub const ENCRYPTED_BACKUP_FORMAT: &str = "flash-encrypted-backup";
/// Current encrypted backup schema version.
pub const ENCRYPTED_BACKUP_VERSION: u32 = 1;
/// File extension for encrypted Flash backups.
pub const ENCRYPTED_BACKUP_EXT: &str = "flashbackup";
/// Filename prefix for scheduled and manual backups.
pub const ENCRYPTED_BACKUP_PREFIX: &str = "flash-backup-";
/// Maximum encrypted archive file size accepted for read/restore (32 MiB).
pub const MAX_ENCRYPTED_BACKUP_BYTES: usize = 32 * 1024 * 1024;

/// KDF descriptor stored in the unencrypted outer envelope header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupKdfHeader {
    /// Always `"pbkdf2-hmac-sha256"`.
    pub alg: String,
    /// PBKDF2 iteration count.
    pub iterations: u32,
    /// Standard base64-encoded 16-byte random salt.
    pub salt: String,
}

/// Cipher descriptor stored in the unencrypted outer envelope header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupCipherHeader {
    /// Always `"chacha20-poly1305"`.
    pub alg: String,
    /// Standard base64-encoded 12-byte random nonce.
    pub nonce: String,
}

/// Item count summary stored in the outer envelope and returned on preview.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupMetaCounts {
    /// Number of snippets in the archive.
    pub snippets: usize,
    /// Number of quicklinks in the archive.
    pub quicklinks: usize,
    /// Number of local notes in the archive.
    pub notes: usize,
    /// Number of local tasks in the archive.
    pub tasks: usize,
    /// Number of custom `.flashtheme` files in the archive.
    pub themes: usize,
    /// Number of custom AI commands in the archive.
    pub ai_commands: usize,
    /// Number of Focus categories in the archive.
    #[serde(default)]
    pub focus_categories: usize,
}

/// Outer unencrypted JSON envelope of a `.flashbackup` v1 file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedBackupEnvelope {
    /// Always `"flash-encrypted-backup"`.
    pub format: String,
    /// Always `1`.
    pub version: u32,
    /// Creation time in Unix milliseconds.
    pub created_ms: i64,
    /// `"macos"` or `"windows"`.
    pub os: String,
    /// Flash version that created the backup.
    pub app_version: String,
    /// Key derivation header.
    pub kdf: BackupKdfHeader,
    /// AEAD cipher header.
    pub cipher: BackupCipherHeader,
    /// Non-sensitive item count summary (authenticated via AAD).
    pub meta: BackupMetaCounts,
    /// Standard base64-encoded ChaCha20-Poly1305 ciphertext + 16B authentication tag.
    pub ciphertext: String,
}

/// Local Markdown note snapshot inside an encrypted backup payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupNote {
    /// Stable note id.
    pub id: String,
    /// Note title.
    pub title: String,
    /// Markdown body.
    pub body: String,
    /// Pinned flag.
    #[serde(default)]
    pub pinned: bool,
    /// Last modification timestamp in Unix ms.
    pub updated_ms: i64,
}

/// Local task snapshot inside an encrypted backup payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupTask {
    /// Stable task id.
    pub id: String,
    /// Task title.
    pub title: String,
    /// Optional notes body.
    #[serde(default)]
    pub notes: String,
    /// Priority code (`0..=3`).
    #[serde(default)]
    pub priority: u32,
    /// Optional `YYYY-MM-DD` due date (empty when unset).
    #[serde(default)]
    pub due_date: String,
    /// Completion flag.
    #[serde(default)]
    pub completed: bool,
    /// Last modification timestamp in Unix ms.
    pub updated_ms: i64,
}

/// Custom AI command snapshot inside an encrypted backup payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupAiCommand {
    /// Stable command id.
    pub id: String,
    /// Display title.
    pub title: String,
    /// Prompt template.
    pub prompt: String,
    /// Optional icon key.
    #[serde(default)]
    pub icon: String,
    /// Optional provider override.
    #[serde(default)]
    pub provider: String,
    /// Optional model override.
    #[serde(default)]
    pub model: String,
    /// Optional temperature override.
    #[serde(default)]
    pub temperature: String,
    /// Updated timestamp in Unix ms.
    #[serde(default)]
    pub updated_at: i64,
}

/// Inner decrypted payload of a `.flashbackup` v1 archive. Never contains raw secrets or API keys.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EncryptedBackupPayload {
    /// Raw `config.toml` contents.
    pub config_toml: String,
    /// Snippets.
    #[serde(default)]
    pub snippets: Vec<BackupSnippet>,
    /// Quicklinks.
    #[serde(default)]
    pub quicklinks: Vec<BackupQuicklink>,
    /// Seeded quicklink markers.
    #[serde(default)]
    pub quicklink_seeds: Vec<String>,
    /// Local Markdown notes.
    #[serde(default)]
    pub notes: Vec<BackupNote>,
    /// Local tasks.
    #[serde(default)]
    pub tasks: Vec<BackupTask>,
    /// Custom `.flashtheme` documents.
    #[serde(default)]
    pub custom_themes: Vec<ThemeDocument>,
    /// Custom AI commands.
    #[serde(default)]
    pub ai_commands: Vec<BackupAiCommand>,
    /// Saved Focus categories.
    #[serde(default)]
    pub focus_categories: Vec<FocusCategory>,
}

/// Directory listing entry for stored `.flashbackup` files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedBackupFileInfo {
    /// File name (`flash-backup-YYYY-MM-DDTHH-MM-SSZ.flashbackup`).
    pub file_name: String,
    /// Full file path.
    pub path: String,
    /// File size in bytes.
    pub size_bytes: u64,
    /// Creation timestamp from envelope header (Unix ms).
    pub created_ms: i64,
    /// Source OS tag (`"macos"` or `"windows"`).
    pub os: String,
    /// Source app version.
    pub app_version: String,
    /// Item counts from envelope metadata.
    pub counts: BackupMetaCounts,
}

/// Preview summary returned after decrypting and authenticating a `.flashbackup` file in memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupPreviewSummary {
    /// Creation timestamp in Unix ms.
    pub created_ms: i64,
    /// Source OS tag (`"macos"` or `"windows"`).
    pub os: String,
    /// Whether the backup was created on this OS (`config.toml` is only replaced on same-OS restore).
    pub is_same_os: bool,
    /// Source Flash version.
    pub app_version: String,
    /// Authenticated item counts from the decrypted payload.
    pub counts: BackupMetaCounts,
}

impl EncryptedBackupPayload {
    /// Computes exact item counts for this payload.
    #[must_use]
    pub fn counts(&self) -> BackupMetaCounts {
        BackupMetaCounts {
            snippets: self.snippets.len(),
            quicklinks: self.quicklinks.len(),
            notes: self.notes.len(),
            tasks: self.tasks.len(),
            themes: self.custom_themes.len(),
            ai_commands: self.ai_commands.len(),
            focus_categories: self.focus_categories.len(),
        }
    }
}

/// Encrypts `payload` into a canonical `.flashbackup` v1 JSON string using production KDF iterations.
pub fn seal_backup_json(
    payload: &EncryptedBackupPayload,
    passphrase: &SecretString,
    now_ms: i64,
    app_version: &str,
) -> Result<String, Error> {
    seal_backup_json_with_iterations(
        payload,
        passphrase,
        now_ms,
        app_version,
        DEFAULT_PBKDF2_ITERATIONS,
    )
}

/// Encrypts `payload` with an explicit iteration count (production uses [`DEFAULT_PBKDF2_ITERATIONS`]).
pub fn seal_backup_json_with_iterations(
    payload: &EncryptedBackupPayload,
    passphrase: &SecretString,
    now_ms: i64,
    app_version: &str,
    iterations: u32,
) -> Result<String, Error> {
    validate_passphrase(passphrase.as_str())?;
    let plaintext = serde_json::to_vec(payload).map_err(|e| Error::Internal {
        message: format!("serializing backup payload: {e}"),
    })?;
    let os = current_os_tag().to_owned();
    let counts = payload.counts();
    let app_ver = app_version.to_owned();

    let (salt_b64, nonce_b64, ciphertext) = encrypt_payload(
        passphrase,
        iterations,
        |salt, nonce| build_aad_bytes(now_ms, &os, &app_ver, iterations, salt, nonce, &counts),
        &plaintext,
    )?;

    let envelope = EncryptedBackupEnvelope {
        format: ENCRYPTED_BACKUP_FORMAT.to_owned(),
        version: ENCRYPTED_BACKUP_VERSION,
        created_ms: now_ms,
        os,
        app_version: app_ver,
        kdf: BackupKdfHeader {
            alg: "pbkdf2-hmac-sha256".to_owned(),
            iterations,
            salt: salt_b64,
        },
        cipher: BackupCipherHeader {
            alg: "chacha20-poly1305".to_owned(),
            nonce: nonce_b64,
        },
        meta: counts,
        ciphertext,
    };
    let mut json = serde_json::to_string_pretty(&envelope).map_err(|e| Error::Internal {
        message: format!("serializing backup envelope: {e}"),
    })?;
    json.push('\n');
    Ok(json)
}

/// Parses, authenticates, and decrypts a `.flashbackup` v1 JSON archive in memory.
pub fn open_backup_json(
    raw_bytes: &[u8],
    passphrase: &SecretString,
) -> Result<(EncryptedBackupEnvelope, EncryptedBackupPayload), Error> {
    open_backup_json_with_min_iterations(raw_bytes, passphrase, MIN_PBKDF2_ITERATIONS)
}

/// Decrypts a `.flashbackup` v1 JSON archive enforcing `min_iterations`.
pub fn open_backup_json_with_min_iterations(
    raw_bytes: &[u8],
    passphrase: &SecretString,
    min_iterations: u32,
) -> Result<(EncryptedBackupEnvelope, EncryptedBackupPayload), Error> {
    if raw_bytes.is_empty() || raw_bytes.len() > MAX_ENCRYPTED_BACKUP_BYTES {
        return Err(Error::InvalidArgument {
            what: "encrypted backup size out of bounds",
        });
    }
    let env: EncryptedBackupEnvelope =
        serde_json::from_slice(raw_bytes).map_err(|_| Error::InvalidArgument {
            what: "invalid .flashbackup envelope json",
        })?;
    if env.format != ENCRYPTED_BACKUP_FORMAT {
        return Err(Error::InvalidArgument {
            what: "unsupported backup format",
        });
    }
    if env.version != ENCRYPTED_BACKUP_VERSION {
        return Err(Error::InvalidArgument {
            what: "unsupported encrypted backup version",
        });
    }
    if env.kdf.alg != "pbkdf2-hmac-sha256" || env.cipher.alg != "chacha20-poly1305" {
        return Err(Error::InvalidArgument {
            what: "unsupported backup cipher or kdf algorithm",
        });
    }
    let aad = build_aad_bytes(
        env.created_ms,
        &env.os,
        &env.app_version,
        env.kdf.iterations,
        &env.kdf.salt,
        &env.cipher.nonce,
        &env.meta,
    )?;
    let plain = decrypt_payload(
        passphrase,
        env.kdf.iterations,
        &env.kdf.salt,
        &env.cipher.nonce,
        &aad,
        &env.ciphertext,
        min_iterations,
    )?;
    let payload: EncryptedBackupPayload =
        serde_json::from_slice(plain.as_bytes()).map_err(|_| Error::InvalidArgument {
            what: "corrupted decrypted backup payload",
        })?;
    Ok((env, payload))
}

/// Atomically writes an encrypted backup file (`flash-backup-<UTC>.flashbackup`) into `dir`
/// and prunes older scheduled backups beyond `keep_last_n`.
pub fn write_backup_atomic(
    dir: &Path,
    now_ms: i64,
    archive_json: &str,
    keep_last_n: usize,
) -> Result<PathBuf, Error> {
    if dir.exists() {
        let meta = fs::symlink_metadata(dir).map_err(|source| Error::Io {
            context: "checking backup directory",
            source,
        })?;
        if meta.file_type().is_symlink() {
            return Err(Error::InvalidArgument {
                what: "backup directory cannot be a symlink",
            });
        }
    } else {
        fs::create_dir_all(dir).map_err(|source| Error::Io {
            context: "creating backup directory",
            source,
        })?;
    }
    let stamp = utc_file_stamp(now_ms);
    let mut final_path = dir.join(format!(
        "{ENCRYPTED_BACKUP_PREFIX}{stamp}.{ENCRYPTED_BACKUP_EXT}"
    ));
    if final_path.exists() {
        for n in 1_u32..1000 {
            let candidate = dir.join(format!(
                "{ENCRYPTED_BACKUP_PREFIX}{stamp}-{n}.{ENCRYPTED_BACKUP_EXT}"
            ));
            if !candidate.exists() {
                final_path = candidate;
                break;
            }
        }
    }
    let tmp_name = final_path
        .file_name()
        .and_then(|n| n.to_str())
        .map_or_else(|| ".backup.tmp".to_owned(), |n| format!(".{n}.tmp"));
    let tmp_path = dir.join(tmp_name);
    fs::write(&tmp_path, archive_json.as_bytes()).map_err(|source| Error::Io {
        context: "writing encrypted backup temp file",
        source,
    })?;
    fs::rename(&tmp_path, &final_path).map_err(|source| Error::Io {
        context: "committing encrypted backup file",
        source,
    })?;
    if keep_last_n > 0 {
        let _ = prune_backups(dir, keep_last_n);
    }
    Ok(final_path)
}

/// Lists valid `.flashbackup` files in `dir`, newest first.
pub fn list_backups(dir: &Path) -> Result<Vec<EncryptedBackupFileInfo>, Error> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let meta = fs::symlink_metadata(dir).map_err(|source| Error::Io {
        context: "checking backup directory",
        source,
    })?;
    if meta.file_type().is_symlink() {
        return Err(Error::InvalidArgument {
            what: "backup directory cannot be a symlink",
        });
    }
    let read = fs::read_dir(dir).map_err(|source| Error::Io {
        context: "listing encrypted backups",
        source,
    })?;
    let mut out = Vec::new();
    for entry in read.flatten() {
        let path = entry.path();
        let Ok(file_meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if file_meta.file_type().is_symlink() || !file_meta.is_file() {
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some(ENCRYPTED_BACKUP_EXT) {
            continue;
        }
        if file_meta.len() > u64::try_from(MAX_ENCRYPTED_BACKUP_BYTES).unwrap_or(u64::MAX) {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(env) = serde_json::from_slice::<EncryptedBackupEnvelope>(&bytes) else {
            continue;
        };
        if env.format != ENCRYPTED_BACKUP_FORMAT || env.version != ENCRYPTED_BACKUP_VERSION {
            continue;
        }
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        out.push(EncryptedBackupFileInfo {
            file_name,
            path: path.to_string_lossy().into_owned(),
            size_bytes: file_meta.len(),
            created_ms: env.created_ms,
            os: env.os,
            app_version: env.app_version,
            counts: env.meta,
        });
    }
    out.sort_by(|a, b| {
        b.created_ms
            .cmp(&a.created_ms)
            .then_with(|| b.file_name.cmp(&a.file_name))
    });
    Ok(out)
}

/// Keeps at most `keep_last_n` newest `flash-backup-*.flashbackup` files in `dir`.
#[must_use]
pub fn prune_backups(dir: &Path, keep_last_n: usize) -> usize {
    let Ok(read) = fs::read_dir(dir) else {
        return 0;
    };
    let mut files: Vec<String> = read
        .flatten()
        .filter_map(|entry| {
            let meta = fs::symlink_metadata(entry.path()).ok()?;
            if meta.file_type().is_symlink() || !meta.is_file() {
                return None;
            }
            let name = entry.file_name().into_string().ok()?;
            (name.starts_with(ENCRYPTED_BACKUP_PREFIX)
                && Path::new(&name)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(ENCRYPTED_BACKUP_EXT)))
            .then_some(name)
        })
        .collect();
    files.sort();
    let mut removed = 0;
    while files.len() > keep_last_n {
        let oldest = files.remove(0);
        if fs::remove_file(dir.join(oldest)).is_ok() {
            removed += 1;
        }
    }
    removed
}

fn build_aad_bytes(
    created_ms: i64,
    os: &str,
    app_version: &str,
    iterations: u32,
    salt: &str,
    nonce: &str,
    meta: &BackupMetaCounts,
) -> Result<Vec<u8>, Error> {
    let aad = serde_json::json!({
        "format": ENCRYPTED_BACKUP_FORMAT,
        "version": ENCRYPTED_BACKUP_VERSION,
        "created_ms": created_ms,
        "os": os,
        "app_version": app_version,
        "kdf": { "alg": "pbkdf2-hmac-sha256", "iterations": iterations, "salt": salt },
        "cipher": { "alg": "chacha20-poly1305", "nonce": nonce },
        "meta": meta,
    });
    serde_json::to_vec(&aad).map_err(|e| Error::Internal {
        message: format!("serializing backup aad: {e}"),
    })
}
