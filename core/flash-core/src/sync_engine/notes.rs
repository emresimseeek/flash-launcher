//! Sync F2 entity support for first-party Markdown Notes (`note/<id>`) and Flash Tasks
//! (`task/<id>`): canonical JSON encoding/decoding, local record cache, reconciliation, LWW +
//! tombstone remote application, and conflict preview formatting.

use std::collections::{BTreeMap, HashMap, HashSet};

use flash_store::{FlashNoteRow, FlashTaskRow, QuicklinkRow, SnippetRow, SyncKnownRow, WriteOp};
use flash_types::sync::ItemState;
use serde_json::{Map, Value as JsonValue};

use super::apply::{ApplyOutcome, LocalItemValue, differs_from_known, tombstone_known};
use super::ids::{note_item_key, task_item_key};
use super::values::{append_extra, serialize_extra, stored_size, value_digest};
use super::{CONFLICT_PREVIEW_CHARS, HeldReason, SyncLocal};
use crate::error::Error;
use crate::notes::TaskPriority;

/// Decoded payload for a synced `note` item.
#[derive(Clone, PartialEq, Eq)]
pub struct NotePayload {
    /// Note display title.
    pub title: String,
    /// Markdown body.
    pub body: String,
    /// Whether the note is pinned.
    pub pinned: bool,
    /// Creation timestamp in Unix ms.
    pub created_at: i64,
    /// Last modification timestamp in Unix ms.
    pub updated_at: i64,
    /// Unknown JSON members from newer builds, preserved across round-trips.
    pub extra: BTreeMap<String, JsonValue>,
}

/// Decoded payload for a synced `task` item.
#[derive(Clone, PartialEq, Eq)]
pub struct TaskPayload {
    /// Task title.
    pub title: String,
    /// Optional notes text.
    pub notes: String,
    /// Priority (`0..=3`).
    pub priority: u32,
    /// Optional `YYYY-MM-DD` due date.
    pub due_date: String,
    /// Whether the task is completed.
    pub completed: bool,
    /// Optional completion timestamp in Unix ms.
    pub completed_at: Option<i64>,
    /// Creation timestamp in Unix ms.
    pub created_at: i64,
    /// Last modification timestamp in Unix ms.
    pub updated_at: i64,
    /// Unknown JSON members from newer builds, preserved across round-trips.
    pub extra: BTreeMap<String, JsonValue>,
}

/// Snapshot of local syncable records loaded once per push cycle.
pub(crate) struct LocalRecordCache {
    pub(crate) snippets: HashMap<String, SnippetRow>,
    pub(crate) quicklinks: HashMap<String, QuicklinkRow>,
    pub(crate) notes: HashMap<String, FlashNoteRow>,
    pub(crate) tasks: HashMap<String, FlashTaskRow>,
}

impl LocalRecordCache {
    /// Loads all local syncable snippets, quicklinks, notes, and tasks into lookup maps.
    #[must_use]
    pub(crate) fn load(local: &SyncLocal) -> Self {
        let snippets = local.snippets.as_ref().map_or_default(|s| {
            s.sync_rows()
                .into_iter()
                .filter_map(|r| r.sync_id.clone().map(|sid| (sid, r)))
                .collect()
        });
        let quicklinks = local.quicklinks.as_ref().map_or_default(|q| {
            q.sync_rows()
                .into_iter()
                .filter_map(|r| r.sync_id.clone().map(|sid| (sid, r)))
                .collect()
        });
        let notes = local.notes.as_ref().map_or_default(|n| {
            n.sync_note_rows()
                .unwrap_or_default()
                .into_iter()
                .map(|r| (r.id.clone(), r))
                .collect()
        });
        let tasks = local.notes.as_ref().map_or_default(|n| {
            n.sync_task_rows()
                .unwrap_or_default()
                .into_iter()
                .map(|r| (r.id.clone(), r))
                .collect()
        });
        Self {
            snippets,
            quicklinks,
            notes,
            tasks,
        }
    }
}

/// Encodes one note row into canonical JSON text for Sync F2.
#[must_use]
pub fn encode_note(row: &FlashNoteRow, extra_json: &str) -> String {
    let mut map = Map::new();
    map.insert("title".into(), JsonValue::String(row.title.clone()));
    map.insert("body".into(), JsonValue::String(row.body.clone()));
    map.insert("pinned".into(), JsonValue::Bool(row.pinned));
    map.insert("created_at".into(), JsonValue::from(row.created_at));
    map.insert("updated_at".into(), JsonValue::from(row.updated_at));
    append_extra(
        &mut map,
        extra_json,
        &["title", "body", "pinned", "created_at", "updated_at"],
    );
    serde_json::to_string(&JsonValue::Object(map)).unwrap_or_else(|_| "{}".into())
}

/// Decodes a `note` sync payload from JSON text.
#[must_use]
pub fn decode_note(raw: &str) -> Option<NotePayload> {
    let JsonValue::Object(mut map) = serde_json::from_str(raw).ok()? else {
        return None;
    };
    let title = map.remove("title")?.as_str()?.to_owned();
    let body = map.remove("body")?.as_str()?.to_owned();
    let pinned = map
        .remove("pinned")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let created_at = map
        .remove("created_at")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let updated_at = map
        .remove("updated_at")
        .and_then(|v| v.as_i64())
        .unwrap_or(created_at);
    let extra = map.into_iter().collect();
    Some(NotePayload {
        title,
        body,
        pinned,
        created_at,
        updated_at,
        extra,
    })
}

/// Encodes one task row into canonical JSON text for Sync F2.
#[must_use]
pub fn encode_task(row: &FlashTaskRow, extra_json: &str) -> String {
    let mut map = Map::new();
    map.insert("title".into(), JsonValue::String(row.title.clone()));
    map.insert("notes".into(), JsonValue::String(row.notes.clone()));
    map.insert("priority".into(), JsonValue::from(row.priority));
    map.insert("due_date".into(), JsonValue::String(row.due_date.clone()));
    map.insert("completed".into(), JsonValue::Bool(row.completed));
    if let Some(ts) = row.completed_at {
        map.insert("completed_at".into(), JsonValue::from(ts));
    } else {
        map.insert("completed_at".into(), JsonValue::Null);
    }
    map.insert("created_at".into(), JsonValue::from(row.created_at));
    map.insert("updated_at".into(), JsonValue::from(row.updated_at));
    append_extra(
        &mut map,
        extra_json,
        &[
            "title",
            "notes",
            "priority",
            "due_date",
            "completed",
            "completed_at",
            "created_at",
            "updated_at",
        ],
    );
    serde_json::to_string(&JsonValue::Object(map)).unwrap_or_else(|_| "{}".into())
}

/// Decodes a `task` sync payload from JSON text.
#[must_use]
pub fn decode_task(raw: &str) -> Option<TaskPayload> {
    let JsonValue::Object(mut map) = serde_json::from_str(raw).ok()? else {
        return None;
    };
    let title = map.remove("title")?.as_str()?.to_owned();
    let notes = map
        .remove("notes")
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default();
    let priority_u64 = map.remove("priority").and_then(|v| v.as_u64()).unwrap_or(0);
    let priority = u32::try_from(priority_u64).ok()?;
    TaskPriority::from_u32(priority)?;
    let due_date = map
        .remove("due_date")
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default();
    let completed = map
        .remove("completed")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let completed_at = map.remove("completed_at").and_then(|v| v.as_i64());
    let created_at = map
        .remove("created_at")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let updated_at = map
        .remove("updated_at")
        .and_then(|v| v.as_i64())
        .unwrap_or(created_at);
    let extra = map.into_iter().collect();
    Some(TaskPayload {
        title,
        notes,
        priority,
        due_date,
        completed,
        completed_at,
        created_at,
        updated_at,
        extra,
    })
}

/// Reconciles local notes and tasks (including soft-delete tombstones) against `known`.
pub(crate) fn reconcile_notes_and_tasks(
    local: &SyncLocal,
    now_s: i64,
    known: &HashMap<String, SyncKnownRow>,
    existing_pending: &HashSet<String>,
    ops: &mut Vec<WriteOp>,
) {
    let Some(notes_svc) = &local.notes else {
        return;
    };
    if let Ok(rows) = notes_svc.sync_note_rows() {
        for row in rows {
            let item_key = note_item_key(&row.id);
            if existing_pending.contains(&item_key) {
                continue;
            }
            let extra = known.get(&item_key).map_or("{}", |k| k.extra.as_str());
            let live = row.deleted_at.is_none().then(|| encode_note(&row, extra));
            if differs_from_known(live.as_deref(), known.get(&item_key)) {
                let changed_at = if row.updated_at > 0 {
                    row.updated_at / 1000
                } else {
                    now_s
                };
                ops.push(WriteOp::SyncPendingMark {
                    item_key,
                    changed_at,
                });
            }
        }
    }
    if let Ok(rows) = notes_svc.sync_task_rows() {
        for row in rows {
            let item_key = task_item_key(&row.id);
            if existing_pending.contains(&item_key) {
                continue;
            }
            let extra = known.get(&item_key).map_or("{}", |k| k.extra.as_str());
            let live = row.deleted_at.is_none().then(|| encode_task(&row, extra));
            if differs_from_known(live.as_deref(), known.get(&item_key)) {
                let changed_at = if row.updated_at > 0 {
                    row.updated_at / 1000
                } else {
                    now_s
                };
                ops.push(WriteOp::SyncPendingMark {
                    item_key,
                    changed_at,
                });
            }
        }
    }
}

/// Reads one local note value (or `Deleted` for a missing/tombstoned note).
#[must_use]
pub(crate) fn read_local_note(
    item_key: &str,
    extra_json: &str,
    notes: &HashMap<String, FlashNoteRow>,
) -> LocalItemValue {
    let Some(id) = item_key.strip_prefix("note/") else {
        return LocalItemValue::Deleted;
    };
    let Some(row) = notes.get(id) else {
        return LocalItemValue::Deleted;
    };
    if row.deleted_at.is_some() {
        return LocalItemValue::Deleted;
    }
    LocalItemValue::Live(encode_note(row, extra_json))
}

/// Reads one local task value (or `Deleted` for a missing/tombstoned task).
#[must_use]
pub(crate) fn read_local_task(
    item_key: &str,
    extra_json: &str,
    tasks: &HashMap<String, FlashTaskRow>,
) -> LocalItemValue {
    let Some(id) = item_key.strip_prefix("task/") else {
        return LocalItemValue::Deleted;
    };
    let Some(row) = tasks.get(id) else {
        return LocalItemValue::Deleted;
    };
    if row.deleted_at.is_some() {
        return LocalItemValue::Deleted;
    }
    LocalItemValue::Live(encode_task(row, extra_json))
}

/// Applies one remote `note` [`ItemState`] with echo suppression and tombstone support.
pub(crate) fn apply_remote_note(local: &SyncLocal, item: &ItemState) -> ApplyOutcome {
    let Some(notes_svc) = &local.notes else {
        return ApplyOutcome::Skipped;
    };
    let Some(id) = item.key.strip_prefix("note/") else {
        return ApplyOutcome::Held(HeldReason::RejectedValue);
    };
    if item.deleted {
        let deleted_ms = item.changed_at.saturating_mul(1000);
        return match notes_svc.sync_delete_note(id, deleted_ms, |ops| local.commit(ops)) {
            Ok(()) => ApplyOutcome::Applied(tombstone_known(&item.key, item.revision)),
            Err(_) => ApplyOutcome::Held(HeldReason::RejectedValue),
        };
    }
    let Some(raw) = item.value.as_deref() else {
        return ApplyOutcome::Held(HeldReason::RejectedValue);
    };
    let Some(payload) = decode_note(raw) else {
        return ApplyOutcome::Held(HeldReason::RejectedValue);
    };
    let fallback_ms = item.changed_at.saturating_mul(1000);
    let updated_at = if payload.updated_at > 0 {
        payload.updated_at
    } else {
        fallback_ms
    };
    let created_at = if payload.created_at > 0 {
        payload.created_at
    } else {
        updated_at
    };
    let row = FlashNoteRow {
        id: id.to_owned(),
        title: payload.title,
        body: payload.body,
        pinned: payload.pinned,
        created_at,
        updated_at,
        deleted_at: None,
    };
    match notes_svc.sync_apply_note(row, |ops| local.commit(ops)) {
        Ok(()) => ApplyOutcome::Applied(SyncKnownRow {
            item_key: item.key.clone(),
            revision: item.revision,
            digest: value_digest(raw),
            size_bytes: stored_size(&item.key, Some(raw)),
            extra: serialize_extra(&payload.extra, None),
        }),
        Err(Error::InvalidArgument {
            what: "too many notes",
        }) => ApplyOutcome::Held(HeldReason::LocalCap),
        Err(_) => ApplyOutcome::Held(HeldReason::RejectedValue),
    }
}

/// Applies one remote `task` [`ItemState`] with echo suppression and tombstone support.
pub(crate) fn apply_remote_task(local: &SyncLocal, item: &ItemState) -> ApplyOutcome {
    let Some(notes_svc) = &local.notes else {
        return ApplyOutcome::Skipped;
    };
    let Some(id) = item.key.strip_prefix("task/") else {
        return ApplyOutcome::Held(HeldReason::RejectedValue);
    };
    if item.deleted {
        let deleted_ms = item.changed_at.saturating_mul(1000);
        return match notes_svc.sync_delete_task(id, deleted_ms, |ops| local.commit(ops)) {
            Ok(()) => ApplyOutcome::Applied(tombstone_known(&item.key, item.revision)),
            Err(_) => ApplyOutcome::Held(HeldReason::RejectedValue),
        };
    }
    let Some(raw) = item.value.as_deref() else {
        return ApplyOutcome::Held(HeldReason::RejectedValue);
    };
    let Some(payload) = decode_task(raw) else {
        return ApplyOutcome::Held(HeldReason::RejectedValue);
    };
    let fallback_ms = item.changed_at.saturating_mul(1000);
    let updated_at = if payload.updated_at > 0 {
        payload.updated_at
    } else {
        fallback_ms
    };
    let created_at = if payload.created_at > 0 {
        payload.created_at
    } else {
        updated_at
    };
    let row = FlashTaskRow {
        id: id.to_owned(),
        title: payload.title,
        notes: payload.notes,
        priority: payload.priority,
        due_date: payload.due_date,
        completed: payload.completed,
        completed_at: payload.completed_at,
        created_at,
        updated_at,
        deleted_at: None,
    };
    match notes_svc.sync_apply_task(row, |ops| local.commit(ops)) {
        Ok(()) => ApplyOutcome::Applied(SyncKnownRow {
            item_key: item.key.clone(),
            revision: item.revision,
            digest: value_digest(raw),
            size_bytes: stored_size(&item.key, Some(raw)),
            extra: serialize_extra(&payload.extra, None),
        }),
        Err(Error::InvalidArgument {
            what: "too many tasks",
        }) => ApplyOutcome::Held(HeldReason::LocalCap),
        Err(_) => ApplyOutcome::Held(HeldReason::RejectedValue),
    }
}

/// Formats a conflicting note's `(title, preview)` for `SyncConflictEntry`.
#[must_use]
pub(crate) fn format_note_conflict(key: &str, raw: &str) -> (String, String) {
    match decode_note(raw) {
        Some(p) => {
            let first_line = p.body.lines().next().unwrap_or("");
            let preview: String = first_line.chars().take(CONFLICT_PREVIEW_CHARS).collect();
            (p.title, preview)
        }
        None => (key.to_owned(), String::new()),
    }
}

/// Formats a conflicting task's `(title, preview)` for `SyncConflictEntry`.
#[must_use]
pub(crate) fn format_task_conflict(key: &str, raw: &str) -> (String, String) {
    match decode_task(raw) {
        Some(p) => {
            let preview_src = if p.due_date.is_empty() {
                p.notes.lines().next().unwrap_or("")
            } else {
                p.due_date.as_str()
            };
            let preview: String = preview_src.chars().take(CONFLICT_PREVIEW_CHARS).collect();
            (p.title, preview)
        }
        None => (key.to_owned(), String::new()),
    }
}
