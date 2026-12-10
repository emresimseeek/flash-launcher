//! Grant metadata index persisted at `<data>/oauth/grants.json`.
//!
//! Kept in a sub-folder (the config watcher watches the data-folder root) and written atomically
//! via temporary file + rename. Never stores tokens, codes, URLs, or raw client IDs.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tracing::warn;

use super::pkce::hex_lower;

/// Maximum number of stored grants across all plugins and native features.
pub const GRANTS_MAX: usize = 64;
/// Index schema version.
pub const GRANTS_INDEX_VERSION: u32 = 1;
/// Sub-folder under the data directory holding the grant index.
pub const OAUTH_SUBDIR: &str = "oauth";
/// Index filename inside [`OAUTH_SUBDIR`].
pub const GRANTS_FILENAME: &str = "grants.json";

/// One entry in `<data>/oauth/grants.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantIndexEntry {
    /// 32-character lowercase hex grant identifier.
    pub id: String,
    /// Owner key: `"plugin:<id>"` or `"native:<feature>"`.
    pub owner: String,
    /// Registration id (`"spotify"`, `"github"`, `"custom"`, ...).
    pub registration: String,
    /// First 8 bytes of BLAKE3 over the client ID used, lowercase hex (16 chars).
    pub client: String,
    /// Granted scopes joined by the registration's separator.
    pub scopes: String,
    /// Requested scopes joined by the registration's separator when the grant was created.
    /// Defaults to `scopes` when deserializing older index entries.
    #[serde(default)]
    pub requested_scopes: String,
    /// Unix timestamp in seconds when the grant was created.
    pub signed_in_at: i64,
    /// Set to `true` before revocation/deletion so a crash finishes cleanup on next start.
    #[serde(default)]
    pub removing: bool,
    /// True if the provider granted fewer scopes than requested.
    #[serde(default)]
    pub scopes_partial: bool,
    /// True if the grant was created with a development registration.
    #[serde(default)]
    pub development: bool,
}

impl GrantIndexEntry {
    /// Returns the scopes that were requested when this grant was created, falling back to
    /// `scopes` for older index entries that did not record `requested_scopes`.
    #[must_use]
    pub fn effective_requested_scopes(&self) -> &str {
        if self.requested_scopes.is_empty() {
            &self.scopes
        } else {
            &self.requested_scopes
        }
    }
}

/// On-disk grant index file shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantIndex {
    /// Schema version (`1`).
    pub v: u32,
    /// Active or removing grants.
    pub grants: Vec<GrantIndexEntry>,
}

impl Default for GrantIndex {
    fn default() -> Self {
        Self {
            v: GRANTS_INDEX_VERSION,
            grants: Vec::new(),
        }
    }
}

/// Computes the 16-character lowercase hex client ID fingerprint (first 8 bytes of BLAKE3).
#[must_use]
pub fn client_fingerprint(client_id: &str) -> String {
    let hash = blake3::hash(client_id.as_bytes());
    hex_lower(&hash.as_bytes()[..8])
}

/// Path to `<data_dir>/oauth/grants.json`.
#[must_use]
pub fn grants_path(data_dir: &Path) -> PathBuf {
    data_dir.join(OAUTH_SUBDIR).join(GRANTS_FILENAME)
}

/// Result of reading the grant index from disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedGrantIndex {
    /// Parsed index (empty if missing or corrupt).
    pub index: GrantIndex,
    /// True if an unreadable or corrupt index file was renamed aside.
    pub was_corrupt: bool,
}

/// Loads `<data_dir>/oauth/grants.json`. If the file does not exist, returns an empty index.
/// If the file exists but cannot be parsed or has an unknown version, renames it aside once and
/// returns an empty index with `was_corrupt = true`.
pub fn load_index(data_dir: &Path) -> LoadedGrantIndex {
    let path = grants_path(data_dir);
    let Ok(bytes) = fs::read(&path) else {
        return LoadedGrantIndex {
            index: GrantIndex::default(),
            was_corrupt: false,
        };
    };
    match serde_json::from_slice::<GrantIndex>(&bytes) {
        Ok(index) if index.v == GRANTS_INDEX_VERSION && index.grants.len() <= GRANTS_MAX => {
            LoadedGrantIndex {
                index,
                was_corrupt: false,
            }
        }
        _ => {
            let aside = path.with_extension("json.corrupt");
            let _ = fs::rename(&path, &aside);
            warn!(
                op = "grants_load",
                corrupt = 1,
                "renamed corrupt oauth grants index"
            );
            LoadedGrantIndex {
                index: GrantIndex::default(),
                was_corrupt: true,
            }
        }
    }
}

/// Atomically writes `index` to `<data_dir>/oauth/grants.json` via temporary file + rename.
pub fn save_index(data_dir: &Path, index: &GrantIndex) -> io::Result<()> {
    let dir = data_dir.join(OAUTH_SUBDIR);
    fs::create_dir_all(&dir)?;
    let path = dir.join(GRANTS_FILENAME);
    let tmp = dir.join(format!("{GRANTS_FILENAME}.tmp.{}", std::process::id()));
    let bytes = serde_json::to_vec(index).map_err(io::Error::other)?;
    fs::write(&tmp, &bytes)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

impl GrantIndex {
    /// Finds the active (non-removing) grant for `owner`.
    #[must_use]
    pub fn find_by_owner(&self, owner: &str) -> Option<&GrantIndexEntry> {
        self.grants.iter().find(|g| g.owner == owner && !g.removing)
    }

    /// Finds a grant by its 32-hex `id`.
    #[must_use]
    pub fn find_by_id(&self, id: &str) -> Option<&GrantIndexEntry> {
        self.grants.iter().find(|g| g.id == id)
    }

    /// Inserts or replaces a grant entry, enforcing [`GRANTS_MAX`]. Returns `false` when full.
    pub fn upsert(&mut self, entry: GrantIndexEntry) -> bool {
        if let Some(existing) = self.grants.iter_mut().find(|g| g.id == entry.id) {
            *existing = entry;
            return true;
        }
        if self.grants.len() >= GRANTS_MAX {
            return false;
        }
        self.grants.push(entry);
        true
    }

    /// Marks `id` as `removing = true`, returning whether it existed.
    pub fn mark_removing(&mut self, id: &str) -> bool {
        if let Some(entry) = self.grants.iter_mut().find(|g| g.id == id) {
            entry.removing = true;
            true
        } else {
            false
        }
    }

    /// Removes `id` from the index, returning whether it existed.
    pub fn remove_by_id(&mut self, id: &str) -> bool {
        let before = self.grants.len();
        self.grants.retain(|g| g.id != id);
        self.grants.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_testkit::Scratch;

    fn sample_entry(id: &str, owner: &str) -> GrantIndexEntry {
        GrantIndexEntry {
            id: id.to_owned(),
            owner: owner.to_owned(),
            registration: "spotify".to_owned(),
            client: client_fingerprint("my-client-id"),
            scopes: "user-read-playback-state".to_owned(),
            requested_scopes: "user-read-playback-state".to_owned(),
            signed_in_at: 1_764_374_400,
            removing: false,
            scopes_partial: false,
            development: false,
        }
    }

    #[test]
    fn write_and_read_round_trip() {
        let scratch = Scratch::new("oauth", "grants_rt");
        let mut idx = GrantIndex::default();
        assert!(idx.upsert(sample_entry(
            "0123456789abcdef0123456789abcdef",
            "plugin:acme/sp",
        )));
        save_index(scratch.path(), &idx).expect("save");
        let loaded = load_index(scratch.path());
        assert!(!loaded.was_corrupt);
        assert_eq!(loaded.index, idx);
    }

    #[test]
    fn corrupt_file_is_renamed_aside_and_counted() {
        let scratch = Scratch::new("oauth", "grants_corrupt");
        let path = grants_path(scratch.path());
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, b"{not valid json").expect("write");

        let loaded = load_index(scratch.path());
        assert!(loaded.was_corrupt);
        assert_eq!(loaded.index.grants.len(), 0);
        assert!(!path.exists());
        assert!(path.with_extension("json.corrupt").exists());
    }

    #[test]
    fn enforces_grants_max() {
        let mut idx = GrantIndex::default();
        for i in 0..GRANTS_MAX {
            assert!(idx.upsert(sample_entry(
                &format!("{i:032x}"),
                &format!("native:cal{i}"),
            )));
        }
        assert!(!idx.upsert(sample_entry(&format!("{GRANTS_MAX:032x}"), "native:extra")));
    }

    #[test]
    fn client_fingerprint_is_16_hex_chars_and_changes_with_input() {
        let a = client_fingerprint("client-a");
        let b = client_fingerprint("client-b");
        assert_eq!(a.len(), 16);
        assert_ne!(a, b);
    }
}
