//! On-disk envelope formats, atomic writers, device identity, and folder path guards for
//! BYO-Folder sync.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::encrypted_backup::{BackupAiCommand, BackupNote, BackupTask};
use crate::error::Error;
use crate::themes::ThemeDocument;

/// Format tag written into `<folder>/manifest.json` and `<folder>/flash-sync-v1.json`.
pub const BYO_SYNC_FORMAT: &str = "flash-byo-sync";
/// Schema version of BYO-Folder sync envelopes.
pub const BYO_SYNC_VERSION: u32 = 1;
/// Max item file size accepted from a sync folder (512 KiB).
pub const MAX_BYO_ITEM_BYTES: usize = 512 * 1024;

/// Top-level manifest stored at `<folder>/manifest.json` and mirrored at `<folder>/flash-sync-v1.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByoManifest {
    /// Always `"flash-byo-sync"`.
    pub format: String,
    /// Schema version (`1`).
    pub version: u32,
    /// Last modification timestamp across any synced device (Unix ms).
    pub updated_ms: i64,
    /// Map of `device_id -> last_seen_ms`.
    #[serde(default)]
    pub devices: BTreeMap<String, i64>,
}

/// Versioned per-item envelope written to `<folder>/items/<kind>/<id>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByoItemEnvelope<T> {
    /// Stable item identifier.
    pub id: String,
    /// Last modification timestamp (Unix ms).
    pub updated_ms: i64,
    /// Originating device identifier (used as deterministic LWW tie-breaker).
    pub device_id: String,
    /// Tombstone flag when an item was deleted.
    #[serde(default)]
    pub deleted: bool,
    /// Item payload (`None` when `deleted == true`).
    #[serde(default = "none_payload", skip_serializing_if = "Option::is_none")]
    pub payload: Option<T>,
}

const fn none_payload<T>() -> Option<T> {
    None
}

/// Portable snippet record stored in BYO-Folder sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByoSnippetItem {
    /// Display name.
    pub name: String,
    /// Keyword trigger.
    #[serde(default)]
    pub keyword: String,
    /// Expansion body.
    pub text: String,
    /// Tags.
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Portable quicklink record stored in BYO-Folder sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByoQuicklinkItem {
    /// Display name.
    pub name: String,
    /// URL or path template.
    pub link: String,
    /// Optional Open With app id.
    #[serde(default)]
    pub open_with: String,
    /// Tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Opens-in target (`0` = default browser, `1` = Flash web panel).
    #[serde(default)]
    pub opens_in: u32,
    /// Prefer focusing an existing matching browser tab.
    #[serde(default)]
    pub prefer_existing_tab: bool,
}

/// Preserved losing copy saved under `<folder>/conflicts/<conflict_id>.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ByoConflictRecord {
    /// Unique conflict file stem (`<kind>-<id>-<stamp>-<device>`).
    pub conflict_id: String,
    /// Item kind (`"settings"`, `"snippets"`, `"quicklinks"`, `"notes"`, `"tasks"`, `"themes"`, `"ai_commands"`).
    pub kind: String,
    /// Stable item id.
    pub item_id: String,
    /// Timestamp when conflict was recorded (Unix ms).
    pub detected_ms: i64,
    /// Losing device id.
    pub losing_device_id: String,
    /// Losing item's `updated_ms`.
    pub losing_updated_ms: i64,
    /// Winning device id.
    pub winning_device_id: String,
    /// Losing item JSON payload for lossless inspection or restore.
    pub losing_payload: serde_json::Value,
}

/// Complete local dataset handed to [`super::merge::sync_folder_once`] and returned after merging.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ByoDataset {
    /// Syncable `section.key -> TOML fragment` map (never includes `SyncRule::Never` or secrets).
    pub settings: BTreeMap<String, String>,
    /// Snippets keyed by `sync_id`.
    pub snippets: BTreeMap<String, ByoSnippetItem>,
    /// Quicklinks keyed by `sync_id`.
    pub quicklinks: BTreeMap<String, ByoQuicklinkItem>,
    /// Local Markdown notes keyed by `note.id`.
    pub notes: BTreeMap<String, BackupNote>,
    /// Local tasks keyed by `task.id`.
    pub tasks: BTreeMap<String, BackupTask>,
    /// Custom `.flashtheme` documents keyed by `theme.id`.
    pub themes: BTreeMap<String, ThemeDocument>,
    /// Custom AI commands keyed by `cmd.id`.
    pub ai_commands: BTreeMap<String, BackupAiCommand>,
}

/// Per-item last-synced tracking state stored under `<data_dir>/byo_sync/state.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByoTrackedEntry {
    /// BLAKE3 hex hash of canonical payload at last sync.
    pub hash: String,
    /// `updated_ms` at last sync.
    pub updated_ms: i64,
    /// Whether the item was deleted at last sync.
    #[serde(default)]
    pub deleted: bool,
}

/// Local per-device BYO-Sync bookkeeping stored in `<data_dir>/byo_sync/state.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByoLocalState {
    /// Stable random 16-hex device id generated once per Flash `data_dir`.
    pub device_id: String,
    /// Timestamp of last completed sync (Unix ms).
    pub last_sync_ms: i64,
    /// Known baseline per `"<kind>/<id>"` key.
    #[serde(default)]
    pub known: BTreeMap<String, ByoTrackedEntry>,
}

impl ByoLocalState {
    /// Loads `<data_dir>/byo_sync/state.json` or initializes a fresh state with a random device id.
    pub fn load_or_create(data_dir: &Path) -> Result<Self, Error> {
        let path = state_path(data_dir);
        if let Ok(bytes) = fs::read(&path)
            && let Ok(parsed) = serde_json::from_slice::<Self>(&bytes)
            && !parsed.device_id.is_empty()
        {
            return Ok(parsed);
        }
        let st = Self {
            device_id: random_device_id()?,
            last_sync_ms: 0,
            known: BTreeMap::new(),
        };
        st.save(data_dir)?;
        Ok(st)
    }

    /// Atomically persists local state into `<data_dir>/byo_sync/state.json`.
    pub fn save(&self, data_dir: &Path) -> Result<(), Error> {
        let dir = data_dir.join("byo_sync");
        fs::create_dir_all(&dir).map_err(|source| Error::Io {
            context: "creating byo_sync state dir",
            source,
        })?;
        write_json_atomic(&state_path(data_dir), &self.device_id, self)
    }
}

/// Validates a user-selected BYO-Folder path: refuses empty paths, symlinks, and any path inside
/// `<data_dir>/db`, `<data_dir>/backups`, or `<data_dir>/byo_sync`.
pub fn validate_sync_folder(folder: &Path, data_dir: &Path) -> Result<PathBuf, Error> {
    let raw = folder.as_os_str();
    if raw.is_empty() {
        return Err(Error::InvalidArgument {
            what: "byo_sync folder path must not be empty",
        });
    }
    if folder.exists() {
        let meta = fs::symlink_metadata(folder).map_err(|source| Error::Io {
            context: "checking byo_sync folder",
            source,
        })?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(Error::InvalidArgument {
                what: "byo_sync folder must be a real directory (not a symlink)",
            });
        }
    }
    let norm_folder = normalize_path_for_prefix(folder);
    let norm_data = normalize_path_for_prefix(data_dir);
    for forbidden in [
        norm_data.join("db"),
        norm_data.join("backups"),
        norm_data.join("byo_sync"),
    ] {
        if norm_folder == forbidden || norm_folder.starts_with(&forbidden) {
            return Err(Error::InvalidArgument {
                what: "byo_sync folder cannot be inside Flash db, backups, or state directories",
            });
        }
    }
    Ok(folder.to_path_buf())
}

/// Computes a canonical BLAKE3 hex digest of any serializable payload.
pub fn payload_hash<T: Serialize>(value: &T) -> Result<String, Error> {
    let bytes = serde_json::to_vec(value).map_err(|e| Error::Internal {
        message: format!("hashing byo_sync payload: {e}"),
    })?;
    Ok(blake3::hash(&bytes).to_hex().to_string())
}

/// Atomically writes JSON to `path` via `<parent>/.<name>.tmp.<device_id>` -> rename.
pub fn write_json_atomic<T: Serialize>(
    path: &Path,
    device_id: &str,
    value: &T,
) -> Result<(), Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| Error::Io {
            context: "creating byo_sync parent directory",
            source,
        })?;
    }
    if path.exists() {
        let meta = fs::symlink_metadata(path).map_err(|source| Error::Io {
            context: "checking byo_sync target",
            source,
        })?;
        if meta.file_type().is_symlink() {
            return Err(Error::InvalidArgument {
                what: "refusing to overwrite symlink in byo_sync folder",
            });
        }
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("item.json");
    let tmp = path.with_file_name(format!(".{name}.tmp.{device_id}"));
    let mut json = serde_json::to_string_pretty(value).map_err(|e| Error::Internal {
        message: format!("serializing byo_sync json: {e}"),
    })?;
    json.push('\n');
    fs::write(&tmp, json.as_bytes()).map_err(|source| Error::Io {
        context: "writing byo_sync temp file",
        source,
    })?;
    fs::rename(&tmp, path).map_err(|source| Error::Io {
        context: "committing byo_sync file",
        source,
    })
}

/// Reads and parses a JSON file bounded by [`MAX_BYO_ITEM_BYTES`], refusing symlinks.
pub fn read_json_bounded<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, Error> {
    if !path.exists() {
        return Ok(None);
    }
    let meta = fs::symlink_metadata(path).map_err(|source| Error::Io {
        context: "checking byo_sync file",
        source,
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Ok(None);
    }
    if meta.len() > u64::try_from(MAX_BYO_ITEM_BYTES).unwrap_or(u64::MAX) {
        return Ok(None);
    }
    let bytes = fs::read(path).map_err(|source| Error::Io {
        context: "reading byo_sync file",
        source,
    })?;
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| Error::InvalidArgument {
            what: "invalid byo_sync json file",
        })
}

/// Sanitizes an item id into a safe flat filename stem (`[a-zA-Z0-9._-]`).
#[must_use]
pub fn safe_file_stem(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    for ch in id.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out == "." || out == ".." {
        format!("item_{}", &blake3::hash(id.as_bytes()).to_hex()[..12])
    } else {
        out
    }
}

fn state_path(data_dir: &Path) -> PathBuf {
    data_dir.join("byo_sync").join("state.json")
}

fn random_device_id() -> Result<String, Error> {
    let rng = SystemRandom::new();
    let mut bytes = [0_u8; 8];
    rng.fill(&mut bytes).map_err(|_| Error::Internal {
        message: "generating byo_sync device id failed".to_owned(),
    })?;
    let mut hex = String::with_capacity(16);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

fn normalize_path_for_prefix(p: &Path) -> PathBuf {
    fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}
