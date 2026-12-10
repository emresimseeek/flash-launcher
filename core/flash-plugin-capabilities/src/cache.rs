//! Evictable per-plugin LRU cache (`<state_dir>/cache/`).

use std::fs;
use std::path::{Path, PathBuf};

use flash_plugin_protocol::limits::CACHE_BYTES;
use serde::{Deserialize, Serialize};

use crate::CapError;
use crate::budget::WriteBudget;
use crate::storage::{atomic_write, check_key, check_value};

const INDEX_FILE: &str = "cache.index";
const INDEX_TMP: &str = "cache.index.tmp";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntryMeta {
    key: String,
    file: String,
    size: u64,
    last_use: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct CacheIndex {
    next_id: u64,
    tick: u64,
    entries: Vec<CacheEntryMeta>,
}

/// Per-plugin LRU cache stored in `<state_dir>/cache/` with an index file and one file per entry.
pub struct CacheStore {
    cache_dir: PathBuf,
    cap_bytes: u64,
    loaded: bool,
    dirty_index: bool,
    index: CacheIndex,
    corrupt_resets: usize,
}

impl CacheStore {
    /// Creates an unloaded cache store with the default `CACHE_BYTES` (10 MiB) capacity.
    #[must_use]
    pub fn new(state_dir: &Path) -> Self {
        Self::with_cap(state_dir, CACHE_BYTES)
    }

    /// Creates an unloaded cache store with a custom byte capacity (for tests).
    #[must_use]
    pub fn with_cap(state_dir: &Path, cap_bytes: u64) -> Self {
        CacheStore {
            cache_dir: state_dir.join("cache"),
            cap_bytes,
            loaded: false,
            dirty_index: false,
            index: CacheIndex::default(),
            corrupt_resets: 0,
        }
    }

    /// Number of times a corrupt index caused the cache to be emptied.
    #[must_use]
    pub fn corrupt_resets(&self) -> usize {
        self.corrupt_resets
    }

    fn ensure_loaded(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        let idx_path = self.cache_dir.join(INDEX_FILE);
        let Ok(bytes) = fs::read(&idx_path) else {
            return;
        };
        if let Ok(index) = serde_json::from_slice::<CacheIndex>(&bytes) {
            self.index = index;
        } else {
            let _ = fs::remove_dir_all(&self.cache_dir);
            self.index = CacheIndex::default();
            self.corrupt_resets += 1;
        }
    }

    fn total_bytes(&self) -> u64 {
        self.index.entries.iter().map(|e| e.size).sum()
    }

    fn persist_index(&mut self, budget: &mut WriteBudget) -> Result<(), CapError> {
        let bytes = serde_json::to_vec(&self.index)
            .map_err(|_| CapError::internal("index encode failed"))?;
        budget.try_charge(bytes.len() as u64)?;
        let final_path = self.cache_dir.join(INDEX_FILE);
        atomic_write(&self.cache_dir, INDEX_TMP, &final_path, &bytes)?;
        self.dirty_index = false;
        Ok(())
    }

    /// Reads one cached value, advancing its LRU recency in RAM.
    pub fn get(&mut self, key: &str) -> Result<Option<String>, CapError> {
        check_key(key)?;
        self.ensure_loaded();
        let Some(pos) = self.index.entries.iter().position(|e| e.key == key) else {
            return Ok(None);
        };
        let file_name = self.index.entries[pos].file.clone();
        let path = self.cache_dir.join(&file_name);
        let Ok(value) = fs::read_to_string(&path) else {
            self.index.entries.remove(pos);
            self.dirty_index = true;
            return Ok(None);
        };
        self.index.tick = self.index.tick.saturating_add(1);
        self.index.entries[pos].last_use = self.index.tick;
        self.dirty_index = true;
        Ok(Some(value))
    }

    /// Writes one cached value, evicting least-recently-used entries until it fits.
    pub fn set(
        &mut self,
        key: &str,
        value: &str,
        budget: &mut WriteBudget,
    ) -> Result<(), CapError> {
        check_key(key)?;
        check_value(value)?;
        let val_size = value.len() as u64;
        if val_size > self.cap_bytes {
            return Err(CapError::quota("cache entry exceeds cache capacity"));
        }
        self.ensure_loaded();
        // Check write budget before mutating or evicting any existing entries.
        budget.try_charge(val_size)?;

        // Remove existing entry for the same key before computing evictions.
        if let Some(pos) = self.index.entries.iter().position(|e| e.key == key) {
            let old = self.index.entries.remove(pos);
            let _ = fs::remove_file(self.cache_dir.join(&old.file));
        }
        while self.total_bytes().saturating_add(val_size) > self.cap_bytes {
            let Some((victim_idx, _)) = self
                .index
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, e)| e.last_use)
            else {
                break;
            };
            let victim = self.index.entries.remove(victim_idx);
            let _ = fs::remove_file(self.cache_dir.join(&victim.file));
        }

        self.index.next_id = self.index.next_id.saturating_add(1);
        self.index.tick = self.index.tick.saturating_add(1);
        let file = format!("e{}", self.index.next_id);
        let tmp = format!("{file}.tmp");

        let entry_path = self.cache_dir.join(&file);
        atomic_write(&self.cache_dir, &tmp, &entry_path, value.as_bytes())?;

        self.index.entries.push(CacheEntryMeta {
            key: key.to_owned(),
            file,
            size: val_size,
            last_use: self.index.tick,
        });
        self.persist_index(budget)?;
        Ok(())
    }

    /// Deletes one cached key if present.
    pub fn delete(&mut self, key: &str, budget: &mut WriteBudget) -> Result<(), CapError> {
        check_key(key)?;
        self.ensure_loaded();
        if let Some(pos) = self.index.entries.iter().position(|e| e.key == key) {
            let old = self.index.entries.remove(pos);
            let _ = fs::remove_file(self.cache_dir.join(&old.file));
            self.persist_index(budget)?;
        }
        Ok(())
    }

    /// Empties the entire cache directory.
    pub fn clear(&mut self) {
        self.loaded = true;
        self.dirty_index = false;
        self.index = CacheIndex::default();
        let _ = fs::remove_dir_all(&self.cache_dir);
    }

    /// Persists in-RAM recency updates when the lane winds down.
    pub fn flush(&mut self, budget: &mut WriteBudget) {
        if self.dirty_index && self.loaded {
            let _ = self.persist_index(budget);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use flash_plugin_protocol::limits::CAP_WRITE_BYTES_PER_MIN;
    use flash_plugin_protocol::message::error_code;
    use flash_testkit::Scratch;

    use super::CacheStore;
    use crate::budget::{SystemCapClock, WriteBudget};

    #[test]
    fn cache_set_busy_does_not_evict_or_delete_existing_entries() {
        let dir = Scratch::new("flash-cap", "cache-busy-no-evict");
        let mut store = CacheStore::with_cap(dir.path(), 64);
        let mut budget = WriteBudget::new(Arc::new(SystemCapClock::default()));
        store
            .set("k1", "12345678901234567890", &mut budget)
            .unwrap();

        // Exhaust the remaining write budget so the next set fails with BUSY.
        let mut exhaust = WriteBudget::new(Arc::new(SystemCapClock::default()));
        exhaust.try_charge(CAP_WRITE_BYTES_PER_MIN - 10).unwrap();
        let err = store
            .set("k1", "replacement-value-longer-than-10", &mut exhaust)
            .unwrap_err();
        assert_eq!(err.code, error_code::BUSY);
        assert_eq!(
            store.get("k1").unwrap().as_deref(),
            Some("12345678901234567890")
        );
    }
}
