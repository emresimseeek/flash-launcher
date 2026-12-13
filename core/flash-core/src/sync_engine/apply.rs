//! Local-state reading, reconcile diffing, and applying pulled sync items to settings, snippets,
//! and quicklinks with echo suppression and held-item tracking.

use std::collections::{BTreeMap, HashMap, HashSet};

use flash_store::{SyncHeldRow, SyncKnownRow, WriteOp};
use flash_types::sync::{ItemKey, ItemKind, ItemState};

use super::ids::{
    RecordIdMap, next_record_id, os_scope_str, quicklink_item_key, seed_quicklink_id,
    setting_item_key, snippet_item_key, translate_value_incoming, translate_value_outgoing,
};
use super::notes::{
    LocalRecordCache, apply_remote_note, apply_remote_task, read_local_note, read_local_task,
    reconcile_notes_and_tasks,
};
use super::values::{
    decode_quicklink, decode_setting, decode_snippet, encode_quicklink, encode_setting,
    encode_snippet, join_tags, serialize_extra, stored_size, value_digest,
};
use super::{HeldReason, SyncLocal};
use crate::error::Error;
use crate::settings::{ItemRefs, SyncRule, SyncSettings, Value, fragment, is_default_value};

/// Local value of one portable item key ready for push comparison.
pub(crate) enum LocalItemValue {
    /// Item is live with its canonical JSON value text.
    Live(String),
    /// Item is absent or back at its default (tombstone).
    Deleted,
}

/// Outcome of attempting to apply one remote [`ItemState`] to local storage.
pub(crate) enum ApplyOutcome {
    /// Applied cleanly; caller records the new `SyncKnownRow` (or deletes it for a tombstone).
    Applied(SyncKnownRow),
    /// Could not be applied yet; caller stores this in `sync_held`.
    Held(HeldReason),
    /// Ignored (unknown kind, disabled kind, or offer already declined / deferred).
    Skipped,
}

/// Assigns 128-bit `sync_id`s to every snippet and quicklink currently missing one.
pub(crate) fn ensure_record_ids(local: &SyncLocal) -> Result<(), Error> {
    if let Some(snippets) = &local.snippets {
        let random = &local.random;
        snippets.assign_missing_sync_ids(|| next_record_id(random), |ops| local.commit(ops))?;
    }
    if let Some(quicklinks) = &local.quicklinks {
        let random = &local.random;
        let mut used_ids: HashSet<String> = quicklinks
            .sync_rows()
            .into_iter()
            .filter_map(|r| r.sync_id)
            .collect();
        quicklinks.assign_missing_sync_ids(
            |name| {
                if name == "Google" || name == "DuckDuckGo" {
                    let seeded = seed_quicklink_id(name);
                    if used_ids.insert(seeded.clone()) {
                        return seeded;
                    }
                }
                let id = next_record_id(random);
                used_ids.insert(id.clone());
                id
            },
            |ops| local.commit(ops),
        )?;
    }
    Ok(())
}

/// Compares local settings (and optionally records) against `known` and writes pending marks for
/// any item whose local state differs and does not already have a mark.
pub(crate) fn reconcile_local(
    local: &SyncLocal,
    settings_cfg: SyncSettings,
    include_records: bool,
    known: &HashMap<String, SyncKnownRow>,
    existing_pending: &HashSet<String>,
) -> Result<usize, Error> {
    let now_s = local.now_s();
    let id_map = local.record_id_map();
    let snapshot = local.settings.snapshot();
    let mut ops = Vec::new();

    if settings_cfg.settings {
        for schema in local.settings.schemas() {
            let Some(table) = snapshot.section(schema.section) else {
                continue;
            };
            for desc in schema.settings {
                let Some(refs) = syncable_refs(desc.sync) else {
                    continue;
                };
                let item_key = setting_item_key(schema.section, desc.key);
                if existing_pending.contains(&item_key) {
                    continue;
                }
                let val = table.get(desc.key);
                let live = val.filter(|v| !is_default_value(desc, v)).map(|v| {
                    let portable = translate_value_outgoing(v, refs, &id_map);
                    let extra = known.get(&item_key).map_or("{}", |k| k.extra.as_str());
                    encode_setting(&fragment(&portable), extra)
                });
                // An unaccepted `Offer` setting stays at its local `false` default; never push a
                // tombstone for it during reconciliation so other devices are not turned off.
                if matches!(desc.sync, SyncRule::Offer) && live.is_none() {
                    continue;
                }
                if differs_from_known(live.as_deref(), known.get(&item_key)) {
                    ops.push(WriteOp::SyncPendingMark {
                        item_key,
                        changed_at: now_s,
                    });
                }
            }
        }
    }

    if include_records
        && settings_cfg.snippets
        && let Some(snippets) = &local.snippets
    {
        for row in snippets.sync_rows() {
            let Some(sid) = row.sync_id else { continue };
            let item_key = snippet_item_key(&sid);
            if existing_pending.contains(&item_key) {
                continue;
            }
            let extra = known.get(&item_key).map_or("{}", |k| k.extra.as_str());
            let encoded = encode_snippet(&row.name, &row.keyword, &row.text, &row.tags, extra);
            if differs_from_known(Some(&encoded), known.get(&item_key)) {
                ops.push(WriteOp::SyncPendingMark {
                    item_key,
                    changed_at: now_s,
                });
            }
        }
    }

    if include_records
        && settings_cfg.quicklinks
        && let Some(quicklinks) = &local.quicklinks
    {
        let seed_google = seed_quicklink_id("Google");
        let seed_ddg = seed_quicklink_id("DuckDuckGo");
        for row in quicklinks.sync_rows() {
            let Some(sid) = row.sync_id else { continue };
            let item_key = quicklink_item_key(&sid);
            if existing_pending.contains(&item_key) {
                continue;
            }
            let extra = known.get(&item_key).map_or("{}", |k| k.extra.as_str());
            let encoded = encode_quicklink(
                &row.name,
                &row.url_template,
                &row.tags,
                &row.open_with,
                extra,
            );
            if differs_from_known(Some(&encoded), known.get(&item_key)) {
                let is_default_seed =
                    (sid == seed_google || sid == seed_ddg) && known.get(&item_key).is_none();
                ops.push(WriteOp::SyncPendingMark {
                    item_key,
                    changed_at: if is_default_seed { 0 } else { now_s },
                });
            }
        }
    }

    if include_records {
        reconcile_notes_and_tasks(local, now_s, known, existing_pending, &mut ops);
    }

    let added = ops.len();
    local.commit(ops)?;
    Ok(added)
}

/// Builds the current canonical value (or `Deleted`) for one portable `item_key`.
#[must_use]
pub(crate) fn read_local_item(
    local: &SyncLocal,
    item_key: &str,
    extra_json: &str,
    id_map: &RecordIdMap,
    records: &LocalRecordCache,
) -> LocalItemValue {
    let Ok(parsed) = ItemKey::parse_lenient(item_key) else {
        return LocalItemValue::Deleted;
    };
    match parsed.kind() {
        ItemKind::Setting => {
            let Some(key_path) = item_key.splitn(3, '/').nth(2) else {
                return LocalItemValue::Deleted;
            };
            let Some((section, key)) = key_path.split_once('.') else {
                return LocalItemValue::Deleted;
            };
            let Some(desc) = find_descriptor(local, section, key) else {
                return LocalItemValue::Deleted;
            };
            let Some(refs) = syncable_refs(desc.sync) else {
                return LocalItemValue::Deleted;
            };
            let snapshot = local.settings.snapshot();
            let Some(val) = snapshot.section(section).and_then(|t| t.get(key)) else {
                return LocalItemValue::Deleted;
            };
            if is_default_value(desc, val) {
                return LocalItemValue::Deleted;
            }
            let portable = translate_value_outgoing(val, refs, id_map);
            LocalItemValue::Live(encode_setting(&fragment(&portable), extra_json))
        }
        ItemKind::Snippet => {
            let Some(sid) = item_key.strip_prefix("snippet/") else {
                return LocalItemValue::Deleted;
            };
            let Some(row) = records.snippets.get(sid) else {
                return LocalItemValue::Deleted;
            };
            LocalItemValue::Live(encode_snippet(
                &row.name,
                &row.keyword,
                &row.text,
                &row.tags,
                extra_json,
            ))
        }
        ItemKind::Quicklink => {
            let Some(sid) = item_key.strip_prefix("quicklink/") else {
                return LocalItemValue::Deleted;
            };
            let Some(row) = records.quicklinks.get(sid) else {
                return LocalItemValue::Deleted;
            };
            LocalItemValue::Live(encode_quicklink(
                &row.name,
                &row.url_template,
                &row.tags,
                &row.open_with,
                extra_json,
            ))
        }
        ItemKind::Note => read_local_note(item_key, extra_json, &records.notes),
        ItemKind::Task => read_local_task(item_key, extra_json, &records.tasks),
        _ => LocalItemValue::Deleted,
    }
}

/// Applies one remote [`ItemState`] to local storage with `Origin::Sync`.
pub(crate) fn apply_remote_item(
    local: &SyncLocal,
    item: &ItemState,
    settings_cfg: SyncSettings,
    id_map: &mut RecordIdMap,
    declined: &HashMap<String, i64>,
) -> ApplyOutcome {
    let e2ee_on = local.e2ee_enabled();
    let known_rev = local
        .open_reader()
        .ok()
        .and_then(|r| r.load_sync_known().ok())
        .and_then(|rows| rows.into_iter().find(|k| k.item_key == item.key))
        .map(|k| k.revision);
    if let Some(prev_rev) = known_rev
        && item.revision < prev_rev
    {
        return ApplyOutcome::Held(HeldReason::E2eeKeyMissing);
    }
    let decrypted_item;
    let item = if item.deleted {
        item
    } else {
        let Some(raw) = item.value.as_deref() else {
            return if e2ee_on {
                ApplyOutcome::Held(HeldReason::E2eeKeyMissing)
            } else {
                ApplyOutcome::Skipped
            };
        };
        if super::e2ee::is_e2ee_envelope(raw) {
            let origin = local
                .open_reader()
                .ok()
                .and_then(|r| r.load_sync_state().ok().flatten())
                .map(|s| s.api_origin);
            let Ok(Some(key)) = local.load_e2ee_key(origin.as_deref()) else {
                return ApplyOutcome::Held(HeldReason::E2eeKeyMissing);
            };
            let Ok((plain, base_rev)) = key.decrypt_record_with_meta(&item.key, raw) else {
                return ApplyOutcome::Held(HeldReason::E2eeKeyMissing);
            };
            if let (Some(prev_rev), Some(env_base)) = (known_rev, base_rev)
                && prev_rev > 0
                && env_base < prev_rev
            {
                return ApplyOutcome::Held(HeldReason::E2eeKeyMissing);
            }
            decrypted_item = ItemState::new(
                item.key.clone(),
                item.revision,
                item.changed_at,
                false,
                Some(plain),
            );
            &decrypted_item
        } else if e2ee_on {
            // While E2EE is enabled, refuse unencrypted server-supplied records.
            return ApplyOutcome::Held(HeldReason::E2eeKeyMissing);
        } else {
            item
        }
    };
    let Ok(parsed) = ItemKey::parse_lenient(&item.key) else {
        return ApplyOutcome::Skipped;
    };
    match parsed.kind() {
        ItemKind::Setting => {
            if !settings_cfg.settings {
                return ApplyOutcome::Skipped;
            }
            apply_remote_setting(local, item, id_map, declined)
        }
        ItemKind::Snippet => {
            if !settings_cfg.snippets {
                return ApplyOutcome::Skipped;
            }
            apply_remote_snippet(local, item, id_map)
        }
        ItemKind::Quicklink => {
            if !settings_cfg.quicklinks {
                return ApplyOutcome::Skipped;
            }
            apply_remote_quicklink(local, item, id_map)
        }
        ItemKind::Note => apply_remote_note(local, item),
        ItemKind::Task => apply_remote_task(local, item),
        _ => ApplyOutcome::Skipped,
    }
}

/// Retries all rows currently in `sync_held`, clearing any that now apply cleanly.
pub(crate) fn retry_held_items(
    local: &SyncLocal,
    settings_cfg: SyncSettings,
    held: &[SyncHeldRow],
    declined: &HashMap<String, i64>,
) -> (Vec<WriteOp>, u32) {
    if held.is_empty() {
        return (Vec::new(), 0);
    }
    let mut id_map = local.record_id_map();
    let mut ops = Vec::new();
    let mut remaining = 0u32;
    for row in held {
        let state = ItemState::new(
            row.item_key.clone(),
            row.revision,
            row.changed_at,
            row.deleted,
            (!row.deleted).then(|| row.value.clone()),
        );
        match apply_remote_item(local, &state, settings_cfg, &mut id_map, declined) {
            ApplyOutcome::Applied(known) => {
                ops.push(WriteOp::SyncKnownPut(known));
                ops.push(WriteOp::SyncHeldDelete {
                    item_key: row.item_key.clone(),
                });
            }
            ApplyOutcome::Skipped => {
                ops.push(WriteOp::SyncHeldDelete {
                    item_key: row.item_key.clone(),
                });
            }
            ApplyOutcome::Held(_) => {
                remaining = remaining.saturating_add(1);
            }
        }
    }
    (ops, remaining)
}

/// Deduplicates a pulled record against local records during first-sync merge.
/// If a local record has the exact same content, reassigns its `sync_id` to the account's `sync_id`
/// and returns `true` (so the caller clears the old local pending mark).
pub(crate) fn try_dedup_first_sync_record(
    local: &SyncLocal,
    item: &ItemState,
) -> Result<Option<String>, Error> {
    if item.deleted {
        return Ok(None);
    }
    let Some(raw_val) = item.value.as_deref() else {
        return Ok(None);
    };
    let decrypted_owned;
    let raw = if super::e2ee::is_e2ee_envelope(raw_val) {
        let origin = local
            .open_reader()
            .ok()
            .and_then(|r| r.load_sync_state().ok().flatten())
            .map(|s| s.api_origin);
        let Ok(Some(key)) = local.load_e2ee_key(origin.as_deref()) else {
            return Ok(None);
        };
        let Ok(plain) = key.decrypt_record(&item.key, raw_val) else {
            return Ok(None);
        };
        decrypted_owned = plain;
        decrypted_owned.as_str()
    } else if local.e2ee_enabled() {
        return Ok(None);
    } else {
        raw_val
    };
    let Ok(parsed) = ItemKey::parse_lenient(&item.key) else {
        return Ok(None);
    };
    match parsed.kind() {
        ItemKind::Snippet => {
            let Some(remote_sid) = item.key.strip_prefix("snippet/") else {
                return Ok(None);
            };
            let Some(payload) = decode_snippet(raw) else {
                return Ok(None);
            };
            let Some(snippets) = &local.snippets else {
                return Ok(None);
            };
            let rows = snippets.sync_rows();
            if rows
                .iter()
                .any(|r| r.sync_id.as_deref() == Some(remote_sid))
            {
                return Ok(None);
            }
            if let Some(dup) = rows.iter().find(|r| {
                r.name == payload.name && r.keyword == payload.keyword && r.text == payload.text
            }) {
                let old_key = dup.sync_id.as_deref().map(snippet_item_key);
                snippets.set_sync_id(dup.id, remote_sid.to_owned(), |ops| local.commit(ops))?;
                return Ok(old_key);
            }
            Ok(None)
        }
        ItemKind::Quicklink => {
            let Some(remote_sid) = item.key.strip_prefix("quicklink/") else {
                return Ok(None);
            };
            let Some(payload) = decode_quicklink(raw) else {
                return Ok(None);
            };
            let Some(quicklinks) = &local.quicklinks else {
                return Ok(None);
            };
            let rows = quicklinks.sync_rows();
            if rows
                .iter()
                .any(|r| r.sync_id.as_deref() == Some(remote_sid))
            {
                return Ok(None);
            }
            if let Some(dup) = rows
                .iter()
                .find(|r| r.name == payload.name && r.url_template == payload.link)
            {
                let old_key = dup.sync_id.as_deref().map(quicklink_item_key);
                quicklinks.set_sync_id(dup.id, remote_sid.to_owned(), |ops| local.commit(ops))?;
                return Ok(old_key);
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn apply_remote_setting(
    local: &SyncLocal,
    item: &ItemState,
    id_map: &RecordIdMap,
    declined: &HashMap<String, i64>,
) -> ApplyOutcome {
    let Some(key_path) = item.key.splitn(3, '/').nth(2) else {
        return ApplyOutcome::Held(HeldReason::UnknownSetting);
    };
    let Some((section, key)) = key_path.split_once('.') else {
        return ApplyOutcome::Held(HeldReason::UnknownSetting);
    };
    let Some(desc) = find_descriptor(local, section, key) else {
        return ApplyOutcome::Held(HeldReason::UnknownSetting);
    };
    if matches!(desc.sync, SyncRule::Never) {
        return ApplyOutcome::Skipped;
    }
    if item.deleted {
        return match local.settings.reset_from_sync(key_path) {
            Ok(()) => ApplyOutcome::Applied(SyncKnownRow {
                item_key: item.key.clone(),
                revision: item.revision,
                digest: [0u8; 32],
                size_bytes: 0,
                extra: "{}".into(),
            }),
            Err(_) => ApplyOutcome::Held(HeldReason::RejectedValue),
        };
    }
    let Some(raw) = item.value.as_deref() else {
        return ApplyOutcome::Held(HeldReason::RejectedValue);
    };
    let Some(payload) = decode_setting(raw) else {
        return ApplyOutcome::Held(HeldReason::RejectedValue);
    };
    let Ok(edit_val) = payload.value.parse::<toml_edit::Value>() else {
        return ApplyOutcome::Held(HeldReason::RejectedValue);
    };
    let parsed_val = Value::from_edit(&edit_val);

    // Native feature enable switches (`SyncRule::Offer`): an arriving `true` is offered rather than
    // silently enabled; an arriving `false` turns it off directly.
    if matches!(desc.sync, SyncRule::Offer) && parsed_val == Value::Boolean(true) {
        let already_on = local
            .settings
            .snapshot()
            .section(section)
            .and_then(|t| t.get(key))
            .is_some_and(|v| *v == Value::Boolean(true));
        if !already_on && declined.get(&item.key).copied() != Some(item.revision) {
            // Keep known state so the offer is tracked without enabling the feature silently.
            return ApplyOutcome::Applied(SyncKnownRow {
                item_key: item.key.clone(),
                revision: item.revision,
                digest: value_digest(raw),
                size_bytes: stored_size(&item.key, Some(raw)),
                extra: serialize_extra(&payload.extra, None),
            });
        }
        return ApplyOutcome::Applied(SyncKnownRow {
            item_key: item.key.clone(),
            revision: item.revision,
            digest: value_digest(raw),
            size_bytes: stored_size(&item.key, Some(raw)),
            extra: serialize_extra(&payload.extra, None),
        });
    }

    let refs = match desc.sync {
        SyncRule::Sync { refs } => refs,
        SyncRule::Offer | SyncRule::Never => ItemRefs::None,
    };
    let Some(local_val) = translate_value_incoming(&parsed_val, refs, id_map) else {
        return ApplyOutcome::Held(HeldReason::MissingRef);
    };
    let local_frag = fragment(&local_val);
    match local.settings.set_from_sync(key_path, &local_frag) {
        Ok(()) => ApplyOutcome::Applied(SyncKnownRow {
            item_key: item.key.clone(),
            revision: item.revision,
            digest: value_digest(raw),
            size_bytes: stored_size(&item.key, Some(raw)),
            extra: serialize_extra(&payload.extra, None),
        }),
        Err(_) => ApplyOutcome::Held(HeldReason::RejectedValue),
    }
}

fn apply_remote_snippet(
    local: &SyncLocal,
    item: &ItemState,
    id_map: &mut RecordIdMap,
) -> ApplyOutcome {
    let Some(snippets) = &local.snippets else {
        return ApplyOutcome::Skipped;
    };
    let Some(sid) = item.key.strip_prefix("snippet/") else {
        return ApplyOutcome::Held(HeldReason::RejectedValue);
    };
    if item.deleted {
        return match snippets.sync_remove(sid, |ops| local.commit(ops)) {
            Ok(Some(local_id)) => {
                local.search.mark_stale();
                let _ = local
                    .settings
                    .remove_item_shortcuts(&format!("snippets:{local_id}"));
                local.dangling.recount();
                ApplyOutcome::Applied(tombstone_known(&item.key, item.revision))
            }
            Ok(None) => ApplyOutcome::Applied(tombstone_known(&item.key, item.revision)),
            Err(_) => ApplyOutcome::Held(HeldReason::RejectedValue),
        };
    }
    let Some(raw) = item.value.as_deref() else {
        return ApplyOutcome::Held(HeldReason::RejectedValue);
    };
    let Some(payload) = decode_snippet(raw) else {
        return ApplyOutcome::Held(HeldReason::RejectedValue);
    };
    let named = local.named_item_keys();
    let tags_lf = join_tags(&payload.tags);
    match snippets.sync_upsert(
        sid,
        crate::plugins::snippets::SnippetInput {
            id: 0,
            name: &payload.name,
            keyword: &payload.keyword,
            text: &payload.text,
            tags: &tags_lf,
        },
        named.iter().map(String::as_str),
        |ops| local.commit(ops),
    ) {
        Ok(local_id) => {
            id_map.insert_snippet(local_id, sid.to_owned());
            local.search.mark_stale();
            local.dangling.recount();
            ApplyOutcome::Applied(SyncKnownRow {
                item_key: item.key.clone(),
                revision: item.revision,
                digest: value_digest(raw),
                size_bytes: stored_size(&item.key, Some(raw)),
                extra: serialize_extra(&payload.extra, None),
            })
        }
        Err(Error::InvalidArgument {
            what: "too many snippets",
        }) => ApplyOutcome::Held(HeldReason::LocalCap),
        Err(_) => ApplyOutcome::Held(HeldReason::RejectedValue),
    }
}

fn apply_remote_quicklink(
    local: &SyncLocal,
    item: &ItemState,
    id_map: &mut RecordIdMap,
) -> ApplyOutcome {
    let Some(quicklinks) = &local.quicklinks else {
        return ApplyOutcome::Skipped;
    };
    let Some(sid) = item.key.strip_prefix("quicklink/") else {
        return ApplyOutcome::Held(HeldReason::RejectedValue);
    };
    if item.deleted {
        return match quicklinks.sync_remove(sid, |ops| local.commit(ops)) {
            Ok(Some(local_id)) => {
                local.search.mark_stale();
                let _ = local
                    .settings
                    .remove_item_shortcuts(&format!("quicklinks:{local_id}"));
                local.dangling.recount();
                ApplyOutcome::Applied(tombstone_known(&item.key, item.revision))
            }
            Ok(None) => ApplyOutcome::Applied(tombstone_known(&item.key, item.revision)),
            Err(_) => ApplyOutcome::Held(HeldReason::RejectedValue),
        };
    }
    let Some(raw) = item.value.as_deref() else {
        return ApplyOutcome::Held(HeldReason::RejectedValue);
    };
    let Some(payload) = decode_quicklink(raw) else {
        return ApplyOutcome::Held(HeldReason::RejectedValue);
    };
    let os = os_scope_str();
    let local_open_with = payload.open_with.get(os).map_or("", String::as_str);
    let other_open_with: BTreeMap<String, String> = payload
        .open_with
        .iter()
        .filter(|(k, _)| k.as_str() != os)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let named = local.named_item_keys();
    let tags_lf = join_tags(&payload.tags);
    match quicklinks.sync_upsert(
        sid,
        crate::plugins::quicklinks::QuicklinkInput {
            id: 0,
            name: &payload.name,
            link: &payload.link,
            open_with: local_open_with,
            tags: &tags_lf,
            opens_in: 0,
            prefer_existing_tab: false,
        },
        named.iter().map(String::as_str),
        |ops| local.commit(ops),
    ) {
        Ok(local_id) => {
            id_map.insert_quicklink(local_id, sid.to_owned());
            local.search.mark_stale();
            local.dangling.recount();
            ApplyOutcome::Applied(SyncKnownRow {
                item_key: item.key.clone(),
                revision: item.revision,
                digest: value_digest(raw),
                size_bytes: stored_size(&item.key, Some(raw)),
                extra: serialize_extra(&payload.extra, Some(&other_open_with)),
            })
        }
        Err(Error::InvalidArgument {
            what: "too many quicklinks",
        }) => ApplyOutcome::Held(HeldReason::LocalCap),
        Err(_) => ApplyOutcome::Held(HeldReason::RejectedValue),
    }
}

pub(super) fn tombstone_known(item_key: &str, revision: i64) -> SyncKnownRow {
    SyncKnownRow {
        item_key: item_key.to_owned(),
        revision,
        digest: [0u8; 32],
        size_bytes: 0,
        extra: "{}".into(),
    }
}

fn find_descriptor(
    local: &SyncLocal,
    section: &str,
    key: &str,
) -> Option<&'static crate::settings::SettingDescriptor> {
    local
        .settings
        .schemas()
        .iter()
        .find(|s| s.section == section)?
        .settings
        .iter()
        .find(|d| d.key == key)
}

fn syncable_refs(rule: SyncRule) -> Option<ItemRefs> {
    match rule {
        SyncRule::Sync { refs } => Some(refs),
        SyncRule::Offer => Some(ItemRefs::None),
        SyncRule::Never => None,
    }
}

pub(super) fn differs_from_known(live: Option<&str>, known: Option<&SyncKnownRow>) -> bool {
    match (live, known) {
        (None, None) => false,
        (None, Some(k)) => k.size_bytes != 0,
        (Some(_), None) => true,
        (Some(val), Some(k)) => k.size_bytes == 0 || k.digest != value_digest(val),
    }
}
