//! Portable sync item keys, 128-bit record ids, deterministic seed ids, and reference
//! translation between local SQLite ids (`snippets:7`) and portable sync ids (`snippets:@<hex>`).

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::devtools::random::{ByteSource, RandomStream};
use crate::settings::{ItemRefs, Value};

const SEED_DOMAIN: &[u8] = b"flash quicklink seed v1";
const RECORD_ID_BYTES: usize = 16;

/// OS scope segment for settings items on this build (`"macos"` or `"windows"`).
#[must_use]
pub const fn os_scope_str() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else {
        "macos"
    }
}

/// Draws a fresh 128-bit lowercase hex record id from the core's keyed BLAKE3 random stream.
#[must_use]
pub fn next_record_id(random: &RandomStream) -> String {
    let mut bytes = [0u8; RECORD_ID_BYTES];
    random.made_reader().fill(&mut bytes);
    hex_lower(&bytes)
}

/// Deterministic 128-bit lowercase hex record id for a seeded quicklink so every device shares
/// the same item identity for built-in seeds.
#[must_use]
pub fn seed_quicklink_id(seed_name: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(SEED_DOMAIN);
    hasher.update(&[0x00]);
    hasher.update(seed_name.as_bytes());
    let hash = hasher.finalize();
    let mut bytes = [0u8; RECORD_ID_BYTES];
    bytes.copy_from_slice(&hash.as_bytes()[..RECORD_ID_BYTES]);
    hex_lower(&bytes)
}

/// Formats `setting/<os>/<section>.<key>`.
#[must_use]
pub fn setting_item_key(section: &str, key: &str) -> String {
    format!("setting/{}/{section}.{key}", os_scope_str())
}

/// Formats `snippet/<record id>`.
#[must_use]
pub fn snippet_item_key(sync_id: &str) -> String {
    format!("snippet/{sync_id}")
}

/// Formats `quicklink/<record id>`.
#[must_use]
pub fn quicklink_item_key(sync_id: &str) -> String {
    format!("quicklink/{sync_id}")
}

/// Formats `plugin/<author>/<name>`.
#[must_use]
pub fn plugin_item_key(plugin_id: &str) -> String {
    format!("plugin/{plugin_id}")
}

/// Formats `note/<record id>`.
#[must_use]
pub fn note_item_key(note_id: &str) -> String {
    format!("note/{note_id}")
}

/// Formats `task/<record id>`.
#[must_use]
pub fn task_item_key(task_id: &str) -> String {
    format!("task/{task_id}")
}

/// Bidirectional lookup between local SQLite ids and portable sync record ids.
#[derive(Debug, Default)]
pub struct RecordIdMap {
    snippet_to_sync: HashMap<i64, String>,
    sync_to_snippet: HashMap<String, i64>,
    quicklink_to_sync: HashMap<i64, String>,
    sync_to_quicklink: HashMap<String, i64>,
}

impl RecordIdMap {
    /// Registers a snippet's `(local_id, sync_id)` pair.
    pub fn insert_snippet(&mut self, local_id: i64, sync_id: String) {
        self.sync_to_snippet.insert(sync_id.clone(), local_id);
        self.snippet_to_sync.insert(local_id, sync_id);
    }

    /// Registers a quicklink's `(local_id, sync_id)` pair.
    pub fn insert_quicklink(&mut self, local_id: i64, sync_id: String) {
        self.sync_to_quicklink.insert(sync_id.clone(), local_id);
        self.quicklink_to_sync.insert(local_id, sync_id);
    }

    /// Translates one local item key (`snippets:7`, `quicklinks:12`) to portable form
    /// (`snippets:@<sync_id>`). Non-record item keys pass through unchanged.
    /// Returns `None` if a record id has no sync id yet.
    #[must_use]
    pub fn to_portable_key(&self, item_key: &str) -> Option<String> {
        if let Some(rest) = item_key.strip_prefix("snippets:") {
            if rest.starts_with('@') {
                return Some(item_key.to_owned());
            }
            let id: i64 = rest.parse().ok()?;
            let sync_id = self.snippet_to_sync.get(&id)?;
            return Some(format!("snippets:@{sync_id}"));
        }
        if let Some(rest) = item_key.strip_prefix("quicklinks:") {
            if rest.starts_with('@') {
                return Some(item_key.to_owned());
            }
            let id: i64 = rest.parse().ok()?;
            let sync_id = self.quicklink_to_sync.get(&id)?;
            return Some(format!("quicklinks:@{sync_id}"));
        }
        Some(item_key.to_owned())
    }

    /// Translates one portable item key (`snippets:@<sync_id>`) back to this device's local id
    /// (`snippets:7`). Returns `None` when the referenced record has not arrived on this device.
    #[must_use]
    pub fn to_local_key(&self, item_key: &str) -> Option<String> {
        if let Some(sync_id) = item_key.strip_prefix("snippets:@") {
            let local_id = self.sync_to_snippet.get(sync_id)?;
            return Some(format!("snippets:{local_id}"));
        }
        if let Some(sync_id) = item_key.strip_prefix("quicklinks:@") {
            let local_id = self.sync_to_quicklink.get(sync_id)?;
            return Some(format!("quicklinks:{local_id}"));
        }
        Some(item_key.to_owned())
    }
}

/// Translates item-key references inside `value` from local ids to portable `@<sync_id>` form.
/// Entries naming a record whose sync id is unknown are dropped from the outgoing value so a
/// deleted record never blocks syncing the rest of a shortcut map or pin list.
#[must_use]
pub fn translate_value_outgoing(value: &Value, refs: ItemRefs, map: &RecordIdMap) -> Value {
    match (refs, value) {
        (ItemRefs::ListValues, Value::Array(items)) => {
            let translated = items
                .iter()
                .filter_map(|v| {
                    let s = v.as_str()?;
                    map.to_portable_key(s).map(Value::String)
                })
                .collect();
            Value::Array(translated)
        }
        (ItemRefs::MapKeys, Value::Table(table)) => {
            let mut out = crate::settings::Table::new();
            for (k, v) in table {
                if let Some(portable) = map.to_portable_key(k) {
                    out.insert(portable, v.clone());
                }
            }
            Value::Table(out)
        }
        _ => value.clone(),
    }
}

/// Translates item-key references inside `value` from portable `@<sync_id>` form back to local
/// SQLite ids. Returns `None` if any referenced record has not arrived yet (so the caller holds
/// the setting until the record arrives).
#[must_use]
pub fn translate_value_incoming(value: &Value, refs: ItemRefs, map: &RecordIdMap) -> Option<Value> {
    match (refs, value) {
        (ItemRefs::ListValues, Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let s = item.as_str()?;
                let local = map.to_local_key(s)?;
                out.push(Value::String(local));
            }
            Some(Value::Array(out))
        }
        (ItemRefs::MapKeys, Value::Table(table)) => {
            let mut out = crate::settings::Table::new();
            for (k, v) in table {
                let local = map.to_local_key(k)?;
                out.insert(local, v.clone());
            }
            Some(Value::Table(out))
        }
        _ => Some(value.clone()),
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}
