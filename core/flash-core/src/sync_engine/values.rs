//! Canonical JSON encoding/decoding for synced item values, unknown-member preservation, BLAKE3
//! digests, and conflict preview formatting.

use std::collections::BTreeMap;

use flash_types::sync::{Conflict, ItemKey, ItemKind};
use serde_json::{Map, Value as JsonValue};

use super::{CONFLICT_PREVIEW_CHARS, SyncConflictEntry};
use crate::sync_engine::ids::os_scope_str;

/// Computes the 32-byte BLAKE3 digest of canonical value bytes.
#[must_use]
pub fn value_digest(value: &str) -> [u8; 32] {
    *blake3::hash(value.as_bytes()).as_bytes()
}

/// Stored byte size of one live item (key bytes + value bytes), or 0 for a tombstone.
#[must_use]
pub fn stored_size(key: &str, value: Option<&str>) -> u64 {
    match value {
        Some(v) => (key.len() + v.len()) as u64,
        None => 0,
    }
}

/// Decoded payload for a `setting` item.
#[derive(Clone, PartialEq, Eq)]
pub struct SettingPayload {
    /// Canonical TOML value fragment.
    pub value: String,
    /// Unknown JSON members from newer builds, preserved across round-trips.
    pub extra: BTreeMap<String, JsonValue>,
}

/// Decoded payload for a `snippet` item.
#[derive(Clone, PartialEq, Eq)]
pub struct SnippetPayload {
    /// Snippet display name.
    pub name: String,
    /// Snippet expansion keyword (may be empty).
    pub keyword: String,
    /// Snippet expansion body text.
    pub text: String,
    /// Tag names.
    pub tags: Vec<String>,
    /// Unknown JSON members from newer builds, preserved across round-trips.
    pub extra: BTreeMap<String, JsonValue>,
}

/// Decoded payload for a `quicklink` item.
#[derive(Clone, PartialEq, Eq)]
pub struct QuicklinkPayload {
    /// Quicklink display name.
    pub name: String,
    /// URL or path template.
    pub link: String,
    /// Tag names.
    pub tags: Vec<String>,
    /// Per-OS `open_with` map (`"macos"`, `"windows"`, etc.), so each OS reads/writes only its own
    /// entry and preserves other OS entries untouched.
    pub open_with: BTreeMap<String, String>,
    /// Unknown JSON members from newer builds, preserved across round-trips.
    pub extra: BTreeMap<String, JsonValue>,
}

/// Encodes a `setting` payload into canonical JSON text (known member first, then sorted extras).
#[must_use]
pub fn encode_setting(fragment: &str, extra_json: &str) -> String {
    let mut map = Map::new();
    map.insert("value".into(), JsonValue::String(fragment.to_owned()));
    append_extra(&mut map, extra_json, &["value"]);
    serde_json::to_string(&JsonValue::Object(map)).unwrap_or_else(|_| "{}".into())
}

/// Decodes a `setting` payload from JSON text.
#[must_use]
pub fn decode_setting(raw: &str) -> Option<SettingPayload> {
    let JsonValue::Object(mut map) = serde_json::from_str(raw).ok()? else {
        return None;
    };
    let value = map.remove("value")?.as_str()?.to_owned();
    let extra = map.into_iter().collect();
    Some(SettingPayload { value, extra })
}

/// Encodes a `snippet` payload into canonical JSON text.
#[must_use]
pub fn encode_snippet(
    name: &str,
    keyword: &str,
    text: &str,
    tags_lf: &str,
    extra_json: &str,
) -> String {
    let mut map = Map::new();
    map.insert("name".into(), JsonValue::String(name.to_owned()));
    map.insert("keyword".into(), JsonValue::String(keyword.to_owned()));
    map.insert("text".into(), JsonValue::String(text.to_owned()));
    let tags = split_tags(tags_lf)
        .into_iter()
        .map(JsonValue::String)
        .collect();
    map.insert("tags".into(), JsonValue::Array(tags));
    append_extra(&mut map, extra_json, &["name", "keyword", "text", "tags"]);
    serde_json::to_string(&JsonValue::Object(map)).unwrap_or_else(|_| "{}".into())
}

/// Decodes a `snippet` payload from JSON text.
#[must_use]
pub fn decode_snippet(raw: &str) -> Option<SnippetPayload> {
    let JsonValue::Object(mut map) = serde_json::from_str(raw).ok()? else {
        return None;
    };
    let name = map.remove("name")?.as_str()?.to_owned();
    let keyword = map.remove("keyword")?.as_str()?.to_owned();
    let text = map.remove("text")?.as_str()?.to_owned();
    let tags = match map.remove("tags") {
        Some(JsonValue::Array(arr)) => arr
            .into_iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()?,
        None => Vec::new(),
        Some(_) => return None,
    };
    let extra = map.into_iter().collect();
    Some(SnippetPayload {
        name,
        keyword,
        text,
        tags,
        extra,
    })
}

/// Encodes a `quicklink` payload into canonical JSON text, updating only this OS's `open_with`
/// entry while preserving other OS entries stored in `extra_json`.
#[must_use]
pub fn encode_quicklink(
    name: &str,
    link: &str,
    tags_lf: &str,
    local_open_with: &str,
    extra_json: &str,
) -> String {
    let mut open_with = extract_open_with_from_extra(extra_json);
    let os = os_scope_str().to_owned();
    if local_open_with.is_empty() {
        open_with.remove(&os);
    } else {
        open_with.insert(os, local_open_with.to_owned());
    }

    let mut map = Map::new();
    map.insert("name".into(), JsonValue::String(name.to_owned()));
    map.insert("link".into(), JsonValue::String(link.to_owned()));
    let tags = split_tags(tags_lf)
        .into_iter()
        .map(JsonValue::String)
        .collect();
    map.insert("tags".into(), JsonValue::Array(tags));
    let mut ow_map = Map::new();
    for (k, v) in open_with {
        ow_map.insert(k, JsonValue::String(v));
    }
    map.insert("open_with".into(), JsonValue::Object(ow_map));
    append_extra(
        &mut map,
        extra_json,
        &["name", "link", "tags", "open_with", "__open_with"],
    );
    serde_json::to_string(&JsonValue::Object(map)).unwrap_or_else(|_| "{}".into())
}

/// Decodes a `quicklink` payload from JSON text.
#[must_use]
pub fn decode_quicklink(raw: &str) -> Option<QuicklinkPayload> {
    let JsonValue::Object(mut map) = serde_json::from_str(raw).ok()? else {
        return None;
    };
    let name = map.remove("name")?.as_str()?.to_owned();
    let link = map.remove("link")?.as_str()?.to_owned();
    let tags = match map.remove("tags") {
        Some(JsonValue::Array(arr)) => arr
            .into_iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()?,
        None => Vec::new(),
        Some(_) => return None,
    };
    let mut open_with = BTreeMap::new();
    if let Some(ow) = map.remove("open_with") {
        let JsonValue::Object(ow_obj) = ow else {
            return None;
        };
        for (k, v) in ow_obj {
            if let Some(s) = v.as_str() {
                open_with.insert(k, s.to_owned());
            }
        }
    }
    let extra = map.into_iter().collect();
    Some(QuicklinkPayload {
        name,
        link,
        tags,
        open_with,
        extra,
    })
}

/// Encodes a `plugin` item payload (`{}` plus any preserved unknown members).
#[must_use]
pub fn encode_plugin(extra_json: &str) -> String {
    let mut map = Map::new();
    append_extra(&mut map, extra_json, &[]);
    serde_json::to_string(&JsonValue::Object(map)).unwrap_or_else(|_| "{}".into())
}

/// Serializes preserved extra fields (and optional other-OS `open_with` map) into a canonical JSON
/// string for `sync_known.extra`.
#[must_use]
pub fn serialize_extra(
    extra: &BTreeMap<String, JsonValue>,
    other_open_with: Option<&BTreeMap<String, String>>,
) -> String {
    let mut map = Map::new();
    for (k, v) in extra {
        map.insert(k.clone(), v.clone());
    }
    if let Some(ow) = other_open_with
        && !ow.is_empty()
    {
        let mut ow_obj = Map::new();
        for (k, v) in ow {
            ow_obj.insert(k.clone(), JsonValue::String(v.clone()));
        }
        map.insert("__open_with".into(), JsonValue::Object(ow_obj));
    }
    if map.is_empty() {
        "{}".into()
    } else {
        serde_json::to_string(&JsonValue::Object(map)).unwrap_or_else(|_| "{}".into())
    }
}

/// Formats one server [`Conflict`] into a user-facing [`SyncConflictEntry`] for RAM storage.
#[must_use]
pub fn format_conflict_entry(conflict: &Conflict, current_deleted: bool) -> SyncConflictEntry {
    let parsed = ItemKey::parse_lenient(&conflict.key).ok();
    let kind = parsed.as_ref().map_or(ItemKind::Unknown, ItemKey::kind);
    let (title, preview) = match kind {
        ItemKind::Setting => {
            let key_path = conflict
                .key
                .splitn(3, '/')
                .nth(2)
                .unwrap_or(&conflict.key)
                .to_owned();
            let preview = decode_setting(&conflict.value)
                .map_or_default(|p| truncate_chars(&p.value, CONFLICT_PREVIEW_CHARS));
            (key_path, preview)
        }
        ItemKind::PluginSettings => {
            let plugin_id = conflict
                .key
                .splitn(3, '/')
                .nth(2)
                .unwrap_or(&conflict.key)
                .to_owned();
            (plugin_id, String::from("Plugin settings"))
        }
        ItemKind::Snippet => match decode_snippet(&conflict.value) {
            Some(p) => {
                let first_line = p.text.lines().next().unwrap_or("");
                (p.name, truncate_chars(first_line, CONFLICT_PREVIEW_CHARS))
            }
            None => (conflict.key.clone(), String::new()),
        },
        ItemKind::Quicklink => match decode_quicklink(&conflict.value) {
            Some(p) => (p.name, truncate_chars(&p.link, CONFLICT_PREVIEW_CHARS)),
            None => (conflict.key.clone(), String::new()),
        },
        ItemKind::Plugin => {
            let plugin_id = conflict
                .key
                .strip_prefix("plugin/")
                .unwrap_or(&conflict.key)
                .to_owned();
            (plugin_id, String::from("Installed"))
        }
        ItemKind::Note => super::notes::format_note_conflict(&conflict.key, &conflict.value),
        ItemKind::Task => super::notes::format_task_conflict(&conflict.key, &conflict.value),
        _ => (conflict.key.clone(), String::new()),
    };

    SyncConflictEntry {
        id: conflict.id,
        item_key: conflict.key.clone(),
        kind,
        title,
        preview,
        changed_at: conflict.changed_at,
        lost_at: conflict.lost_at,
        kept_until: conflict.kept_until,
        current_deleted,
        raw_value: conflict.value.clone(),
    }
}

/// Joins tag strings with LF for SQLite storage.
#[must_use]
pub fn join_tags(tags: &[String]) -> String {
    tags.join("\n")
}

/// Splits LF-joined tags from SQLite into a sorted/ordered vector (empty string -> empty vec).
#[must_use]
pub fn split_tags(tags_lf: &str) -> Vec<String> {
    if tags_lf.is_empty() {
        return Vec::new();
    }
    tags_lf
        .split('\n')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(super) fn append_extra(map: &mut Map<String, JsonValue>, extra_json: &str, reserved: &[&str]) {
    if extra_json.is_empty() || extra_json == "{}" {
        return;
    }
    let Ok(JsonValue::Object(extra)) = serde_json::from_str::<JsonValue>(extra_json) else {
        return;
    };
    let sorted: BTreeMap<String, JsonValue> = extra.into_iter().collect();
    for (k, v) in sorted {
        if !reserved.contains(&k.as_str()) {
            map.insert(k, v);
        }
    }
}

fn extract_open_with_from_extra(extra_json: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Ok(JsonValue::Object(extra)) = serde_json::from_str::<JsonValue>(extra_json) else {
        return out;
    };
    let Some(JsonValue::Object(ow)) = extra.get("__open_with") else {
        return out;
    };
    for (k, v) in ow {
        if let Some(s) = v.as_str() {
            out.insert(k.clone(), s.to_owned());
        }
    }
    out
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let out: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{out}…")
    } else {
        out
    }
}
