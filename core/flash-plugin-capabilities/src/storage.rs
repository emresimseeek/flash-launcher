//! Durable per-plugin key-value storage (`<state_dir>/storage.json`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use flash_plugin_protocol::limits::{
    CAP_KEY_MAX_BYTES, CAP_VALUE_MAX_BYTES, STORAGE_BYTES, STORAGE_MAX_KEYS,
};

use crate::CapError;
use crate::budget::WriteBudget;

const STORAGE_FILE: &str = "storage.json";
const STORAGE_TMP: &str = "storage.json.tmp";
const STORAGE_CORRUPT: &str = "storage.json.corrupt";

/// Atomic write via sibling `.tmp` + rename.
pub(crate) fn atomic_write(
    dir: &Path,
    tmp_name: &str,
    final_path: &Path,
    bytes: &[u8],
) -> Result<(), CapError> {
    fs::create_dir_all(dir).map_err(|_| CapError::internal("cannot create directory"))?;
    let tmp_path = dir.join(tmp_name);
    fs::write(&tmp_path, bytes).map_err(|_| CapError::internal("write failed"))?;
    if fs::rename(&tmp_path, final_path).is_err() {
        let _ = fs::remove_file(&tmp_path);
        return Err(CapError::internal("rename failed"));
    }
    Ok(())
}

/// Validates a storage or cache key (1..=256 UTF-8 bytes).
pub(crate) fn check_key(key: &str) -> Result<(), CapError> {
    if key.is_empty() || key.len() > CAP_KEY_MAX_BYTES {
        return Err(CapError::invalid_params("invalid key length"));
    }
    Ok(())
}

/// Validates a storage or cache value (at most 512 KiB).
pub(crate) fn check_value(value: &str) -> Result<(), CapError> {
    if value.len() > CAP_VALUE_MAX_BYTES {
        return Err(CapError::quota("value exceeds 512 KiB limit"));
    }
    Ok(())
}

/// Per-plugin durable storage loaded lazily on the plugin's lane thread.
pub struct StorageStore {
    state_dir: PathBuf,
    loaded: bool,
    entries: BTreeMap<String, String>,
    corrupt_recoveries: usize,
}

impl StorageStore {
    /// Creates an unloaded store pointing at `state_dir`.
    #[must_use]
    pub fn new(state_dir: PathBuf) -> Self {
        StorageStore {
            state_dir,
            loaded: false,
            entries: BTreeMap::new(),
            corrupt_recoveries: 0,
        }
    }

    /// Number of times a corrupt `storage.json` was renamed aside.
    #[must_use]
    pub fn corrupt_recoveries(&self) -> usize {
        self.corrupt_recoveries
    }

    fn ensure_loaded(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        let path = self.state_dir.join(STORAGE_FILE);
        let Ok(bytes) = fs::read(&path) else {
            return;
        };
        if let Ok(map) = serde_json::from_slice::<BTreeMap<String, String>>(&bytes) {
            self.entries = map;
        } else {
            let aside = self.state_dir.join(STORAGE_CORRUPT);
            let _ = fs::rename(&path, aside);
            self.corrupt_recoveries += 1;
            self.entries.clear();
        }
    }

    /// Reads one key.
    pub fn get(&mut self, key: &str) -> Result<Option<String>, CapError> {
        check_key(key)?;
        self.ensure_loaded();
        Ok(self.entries.get(key).cloned())
    }

    /// Writes one key, checking key count, serialized size cap, and write budget before touching
    /// disk.
    pub fn set(
        &mut self,
        key: &str,
        value: &str,
        budget: &mut WriteBudget,
    ) -> Result<(), CapError> {
        check_key(key)?;
        check_value(value)?;
        self.ensure_loaded();
        if self.entries.get(key).is_some_and(|v| v == value) {
            return Ok(());
        }
        if !self.entries.contains_key(key) && self.entries.len() >= STORAGE_MAX_KEYS {
            return Err(CapError::quota("storage key limit exceeded"));
        }
        let mut candidate = self.entries.clone();
        candidate.insert(key.to_owned(), value.to_owned());
        let bytes =
            serde_json::to_vec(&candidate).map_err(|_| CapError::internal("encode failed"))?;
        if bytes.len() > STORAGE_BYTES {
            return Err(CapError::quota("storage byte limit exceeded"));
        }
        budget.try_charge(bytes.len() as u64)?;
        let final_path = self.state_dir.join(STORAGE_FILE);
        atomic_write(&self.state_dir, STORAGE_TMP, &final_path, &bytes)?;
        self.entries = candidate;
        Ok(())
    }

    /// Deletes one key if present.
    pub fn delete(&mut self, key: &str, budget: &mut WriteBudget) -> Result<(), CapError> {
        check_key(key)?;
        self.ensure_loaded();
        if !self.entries.contains_key(key) {
            return Ok(());
        }
        let mut candidate = self.entries.clone();
        candidate.remove(key);
        let bytes =
            serde_json::to_vec(&candidate).map_err(|_| CapError::internal("encode failed"))?;
        budget.try_charge(bytes.len() as u64)?;
        let final_path = self.state_dir.join(STORAGE_FILE);
        atomic_write(&self.state_dir, STORAGE_TMP, &final_path, &bytes)?;
        self.entries = candidate;
        Ok(())
    }

    /// Returns all keys in sorted order.
    pub fn keys(&mut self) -> Vec<String> {
        self.ensure_loaded();
        self.entries.keys().cloned().collect()
    }
}
