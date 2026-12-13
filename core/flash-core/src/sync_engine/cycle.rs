//! Sync cycle orchestration: first-sync merge, batched push (with 413 non-growing retry),
//! cursor-paged pull (with 409 full resync), conflicts list/restore/delete, and account erase.

use std::collections::{HashMap, HashSet};

use flash_store::{SyncHeldRow, SyncKnownRow, SyncPendingRow, SyncStateRow, WriteOp};
use flash_types::sync::limits::ITEM_VALUE_BYTES;
use flash_types::sync::{
    Change, ChangeResult, ItemKey, ItemKind, ItemState, PushRequest, SyncSummary,
};
use tracing::{info, warn};

use super::api::{
    SyncApiError, delete_conflict, erase_sync, fetch_conflicts, fetch_summary, pull_changes,
    push_changes,
};
use super::apply::{
    ApplyOutcome, LocalItemValue, apply_remote_item, ensure_record_ids, read_local_item,
    reconcile_local, try_dedup_first_sync_record,
};
use super::notes::LocalRecordCache;
use super::push_pull::{run_full_resync, run_pull, run_push};
use super::values::{format_conflict_entry, stored_size, value_digest};
use super::{
    SYNC_FLAG_CONFLICTS_LOADED, SYNC_FORMAT_VERSION, SyncConflictAction, SyncLocal, SyncReason,
    SyncSnapshot, SyncState, settings_to_flags,
};
use crate::cloud::api::CloudTransport;
use crate::cloud::origin::Origin;
use crate::settings::SyncSettings;

/// Outcome of a sync cycle, returned to the cloud worker so it can update retry-after / pause state.
#[derive(Debug, Default)]
pub(crate) struct CycleOutcome {
    /// If rate limited, do not push again before this Unix-second timestamp.
    pub(crate) retry_not_before: Option<i64>,
    /// True if the server rejected the access token (`401`); worker refreshes and retries once.
    pub(crate) unauthorized: bool,
    /// True if sync was disabled due to account switch, generation change, or erase.
    pub(crate) disabled_sync: bool,
    /// True if the cycle failed or paused and must not commit completion timestamps or overwrite state.
    pub(crate) failed: bool,
}

/// Runs one full sync cycle (summary -> account/generation check -> first sync or push+pull).
pub(crate) fn run_cycle(
    local: &SyncLocal,
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
    trigger: &'static str,
) -> CycleOutcome {
    run_cycle_inner(local, transport, api_origin, bearer, trigger, false)
}

/// Runs one full sync cycle forcing a `since = 0` pull (used when a category is re-enabled).
pub(crate) fn run_cycle_resync(
    local: &SyncLocal,
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
    trigger: &'static str,
) -> CycleOutcome {
    run_cycle_inner(local, transport, api_origin, bearer, trigger, true)
}

fn run_cycle_inner(
    local: &SyncLocal,
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
    trigger: &'static str,
    force_full_resync: bool,
) -> CycleOutcome {
    let settings_cfg = local.settings.sync_settings();
    if !settings_cfg.enabled {
        return CycleOutcome::default();
    }
    publish_state(local, settings_cfg, SyncState::Syncing, SyncReason::None);

    let summary = match fetch_summary(transport, api_origin, bearer) {
        Ok(s) => s,
        Err(SyncApiError::Unauthorized) => {
            return CycleOutcome {
                unauthorized: true,
                ..Default::default()
            };
        }
        Err(err) => return finish_error(local, settings_cfg, &err),
    };

    let Ok(reader) = local.open_reader() else {
        return finish_error(local, settings_cfg, &SyncApiError::Server);
    };
    let state_row = reader.load_sync_state().ok().flatten();

    // Detect account switch or origin change.
    if let Some(existing) = &state_row {
        if existing.account_ref != summary.account_ref
            || existing.api_origin != api_origin.canonical()
        {
            return reset_and_disable(local, SyncReason::AccountSwitched);
        }
        if existing.generation != summary.generation {
            return reset_and_disable(local, SyncReason::GenerationChanged);
        }
    }

    let is_first = state_row.as_ref().is_none_or(|s| !s.is_merged);
    let outcome = if is_first {
        run_first_sync(local, transport, api_origin, bearer, &summary, settings_cfg)
    } else {
        let mut state = state_row.unwrap_or_else(|| initial_state(api_origin, &summary));
        run_steady_cycle(
            local,
            transport,
            api_origin,
            bearer,
            &mut state,
            settings_cfg,
            force_full_resync,
        )
    };

    if outcome.unauthorized || outcome.disabled_sync || outcome.failed {
        return outcome;
    }

    // Refresh summary counts if the cycle succeeded without error/pause.
    if let Ok(fresh_summary) = fetch_summary(transport, api_origin, bearer) {
        finalize_snapshot(
            local,
            settings_cfg,
            &fresh_summary,
            outcome.retry_not_before,
        );
    } else {
        finalize_snapshot(local, settings_cfg, &summary, outcome.retry_not_before);
    }
    info!(target: "flash::sync", trigger, "sync cycle finished");
    outcome
}

/// Fetches `GET /v1/sync/conflicts?os=<os>` into RAM and updates snapshot counts.
pub(crate) fn run_conflicts_fetch(
    local: &SyncLocal,
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
) -> CycleOutcome {
    let settings_cfg = local.settings.sync_settings();
    let conflicts = match fetch_conflicts(transport, api_origin, bearer) {
        Ok(list) => list,
        Err(SyncApiError::Unauthorized) => {
            return CycleOutcome {
                unauthorized: true,
                ..Default::default()
            };
        }
        Err(err) => return finish_error(local, settings_cfg, &err),
    };
    let known: HashMap<String, SyncKnownRow> = local
        .open_reader()
        .and_then(|r| r.load_sync_known().map_err(crate::error::Error::from))
        .unwrap_or_default()
        .into_iter()
        .map(|k| (k.item_key.clone(), k))
        .collect();
    let e2ee_key = local
        .load_e2ee_key(Some(&api_origin.canonical()))
        .ok()
        .flatten();
    let e2ee_on = local.e2ee_enabled();
    let entries: Vec<_> = conflicts
        .iter()
        .filter_map(|c| {
            let current_deleted = known.get(&c.key).is_none_or(|k| k.size_bytes == 0);
            if super::e2ee::is_e2ee_envelope(&c.value) {
                let key = e2ee_key.as_ref()?;
                let plain = key.decrypt_record(&c.key, &c.value).ok()?;
                let mut dec = c.clone();
                dec.value = plain;
                return Some(format_conflict_entry(&dec, current_deleted));
            }
            if e2ee_on {
                return None;
            }
            Some(format_conflict_entry(c, current_deleted))
        })
        .collect();
    let count = u32::try_from(entries.len()).unwrap_or(u32::MAX);
    local.shared.store_conflicts(entries);

    let mut snap = (*local.shared.snapshot()).clone();
    snap.conflicts_count = count;
    snap.flags |= SYNC_FLAG_CONFLICTS_LOADED;
    local.shared.store_snapshot(snap);
    CycleOutcome::default()
}

/// Restores or deletes one conflict copy, then re-fetches the conflict list.
#[expect(
    clippy::too_many_lines,
    reason = "handles E2EE sealing, push, local apply, and conflict deletion in one flow"
)]
pub(crate) fn run_conflict_resolve(
    local: &SyncLocal,
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
    conflict_id: i64,
    action: SyncConflictAction,
) -> CycleOutcome {
    let settings_cfg = local.settings.sync_settings();
    if matches!(action, SyncConflictAction::Restore) {
        let entry = local
            .shared
            .conflicts()
            .iter()
            .find(|c| c.id == conflict_id)
            .cloned();
        let Some(entry) = entry else {
            return run_conflicts_fetch(local, transport, api_origin, bearer);
        };
        if !kind_enabled_for_key(&entry.item_key, settings_cfg) {
            return run_conflicts_fetch(local, transport, api_origin, bearer);
        }
        let Ok(reader) = local.open_reader() else {
            return finish_error(local, settings_cfg, &SyncApiError::Server);
        };
        let Some(state) = reader.load_sync_state().ok().flatten() else {
            return CycleOutcome::default();
        };
        let known_rev = reader
            .load_sync_known()
            .unwrap_or_default()
            .into_iter()
            .find(|k| k.item_key == entry.item_key)
            .map_or(0, |k| k.revision);
        let now_s = local.now_s();
        let push_value = if local.e2ee_enabled() && !super::e2ee::is_e2ee_envelope(&entry.raw_value)
        {
            if let Ok(Some(key)) = local.load_e2ee_key(Some(&api_origin.canonical())) {
                match key.encrypt_record(&entry.item_key, &entry.raw_value) {
                    Ok(sealed) => sealed,
                    Err(_) => return finish_error(local, settings_cfg, &SyncApiError::Server),
                }
            } else {
                publish_state(
                    local,
                    settings_cfg,
                    SyncState::Paused,
                    SyncReason::E2eeKeyMissing,
                );
                return CycleOutcome {
                    failed: true,
                    ..Default::default()
                };
            }
        } else {
            entry.raw_value.clone()
        };
        let req = PushRequest {
            generation: state.generation,
            sent_at: now_s,
            merge: false,
            changes: vec![Change {
                key: entry.item_key.clone(),
                base_revision: known_rev,
                changed_at: now_s,
                deleted: false,
                value: Some(push_value),
            }],
        };
        let mut restored = false;
        match push_changes(transport, api_origin, bearer, &req) {
            Ok(reply) => {
                if let Some(ChangeResult::Applied { revision } | ChangeResult::Same { revision }) =
                    reply.results.first()
                {
                    let mut id_map = local.record_id_map();
                    let declined = load_declined_map(local);
                    let item = ItemState::new(
                        entry.item_key.clone(),
                        *revision,
                        now_s,
                        false,
                        Some(entry.raw_value.clone()),
                    );
                    if let ApplyOutcome::Applied(known) =
                        apply_remote_item(local, &item, settings_cfg, &mut id_map, &declined)
                    {
                        let _ = local.commit(vec![WriteOp::SyncKnownPut(known)]);
                        restored = true;
                    }
                }
            }
            Err(SyncApiError::Unauthorized) => {
                return CycleOutcome {
                    unauthorized: true,
                    ..Default::default()
                };
            }
            Err(SyncApiError::GenerationChanged) => {
                return reset_and_disable(local, SyncReason::GenerationChanged);
            }
            Err(err) => return finish_error(local, settings_cfg, &err),
        }
        if !restored {
            return run_conflicts_fetch(local, transport, api_origin, bearer);
        }
    }

    match delete_conflict(transport, api_origin, bearer, conflict_id) {
        Ok(()) | Err(SyncApiError::NotFound) => {
            run_conflicts_fetch(local, transport, api_origin, bearer)
        }
        Err(SyncApiError::Unauthorized) => CycleOutcome {
            unauthorized: true,
            ..Default::default()
        },
        Err(err) => finish_error(local, settings_cfg, &err),
    }
}

/// Calls `DELETE /v1/sync`, resets local sync tables, and turns `[sync] enabled` off while keeping
/// all local user data untouched.
pub(crate) fn run_erase(
    local: &SyncLocal,
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
) -> CycleOutcome {
    let settings_cfg = local.settings.sync_settings();
    match erase_sync(transport, api_origin, bearer) {
        Ok(_) => reset_and_disable(local, SyncReason::Erased),
        Err(SyncApiError::Unauthorized) => CycleOutcome {
            unauthorized: true,
            ..Default::default()
        },
        Err(err) => finish_error(local, settings_cfg, &err),
    }
}

fn run_first_sync(
    local: &SyncLocal,
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
    summary: &SyncSummary,
    settings_cfg: SyncSettings,
) -> CycleOutcome {
    if ensure_record_ids(local).is_err() {
        return finish_error(local, settings_cfg, &SyncApiError::Server);
    }
    let known = load_known_map(local);
    let pending_keys = load_pending_keys(local);
    if reconcile_local(local, settings_cfg, true, &known, &pending_keys).is_err() {
        return finish_error(local, settings_cfg, &SyncApiError::Server);
    }

    // Pull since = 0; apply records immediately (deduplicating identical local records), defer
    // settings until after the merge push so differing local settings become conflict copies.
    let mut state = initial_state(api_origin, summary);
    let mut deferred_settings = Vec::new();
    let mut since = 0_i64;
    let mut id_map = local.record_id_map();
    let declined = load_declined_map(local);

    loop {
        let page = match pull_changes(transport, api_origin, bearer, since, state.generation) {
            Ok(p) => p,
            Err(SyncApiError::Unauthorized) => {
                return CycleOutcome {
                    unauthorized: true,
                    ..Default::default()
                };
            }
            Err(SyncApiError::GenerationChanged) => {
                return reset_and_disable(local, SyncReason::GenerationChanged);
            }
            Err(err) => return finish_error(local, settings_cfg, &err),
        };
        let mut ops = Vec::new();
        let mut page_max = since;
        for item in page.items {
            page_max = page_max.max(item.revision);
            let Ok(parsed) = ItemKey::parse_lenient(&item.key) else {
                continue;
            };
            match parsed.kind() {
                ItemKind::Snippet | ItemKind::Quicklink | ItemKind::Note | ItemKind::Task => {
                    if let Ok(Some(old_key)) = try_dedup_first_sync_record(local, &item) {
                        ops.push(WriteOp::SyncPendingClear {
                            item_key: old_key,
                            expected_changed_at: None,
                        });
                    }
                    if let ApplyOutcome::Applied(k) =
                        apply_remote_item(local, &item, settings_cfg, &mut id_map, &declined)
                    {
                        ops.push(WriteOp::SyncKnownPut(k));
                        ops.push(WriteOp::SyncPendingClear {
                            item_key: item.key.clone(),
                            expected_changed_at: None,
                        });
                    }
                }
                ItemKind::Setting | ItemKind::PluginSettings => {
                    deferred_settings.push(item);
                }
                _ => {}
            }
        }
        let _ = local.commit(ops);
        if page.has_more {
            since = page_max;
            state.cursor = state.cursor.max(page_max);
        } else {
            since = page_max.max(page.revision);
            state.cursor = state.cursor.max(since);
            break;
        }
    }

    // Push remaining local items with `merge = true` so account heads win and differing local
    // settings become conflict copies.
    let push_out = run_push(
        local,
        transport,
        api_origin,
        bearer,
        &mut state,
        settings_cfg,
        true,
    );
    if push_out.unauthorized
        || push_out.disabled_sync
        || push_out.retry_not_before.is_some()
        || push_out.failed
    {
        return push_out;
    }

    // Apply deferred account settings now that merge push has uploaded any losing copies.
    let mut ops = apply_deferred_settings(local, deferred_settings, settings_cfg, &declined);
    let now_s = local.now_s();
    state.is_merged = true;
    state.last_pull_at = now_s;
    state.last_synced_at = now_s;
    ops.push(WriteOp::SyncStatePut(state));
    let _ = local.commit(ops);
    local.shared.set_last_pull_at(now_s);
    CycleOutcome::default()
}

pub(super) fn apply_deferred_settings(
    local: &SyncLocal,
    deferred_settings: Vec<ItemState>,
    settings_cfg: SyncSettings,
    declined: &HashMap<String, i64>,
) -> Vec<WriteOp> {
    let mut id_map = local.record_id_map();
    let mut ops = Vec::new();
    for item in deferred_settings {
        match apply_remote_item(local, &item, settings_cfg, &mut id_map, declined) {
            ApplyOutcome::Applied(k) => ops.push(WriteOp::SyncKnownPut(k)),
            ApplyOutcome::Held(reason) => ops.push(WriteOp::SyncHeldPut(SyncHeldRow {
                item_key: item.key,
                revision: item.revision,
                changed_at: item.changed_at,
                deleted: item.deleted,
                value: item.value.unwrap_or_default(),
                reason: reason as u32,
            })),
            ApplyOutcome::Skipped => {}
        }
    }
    ops
}

fn run_steady_cycle(
    local: &SyncLocal,
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
    state: &mut SyncStateRow,
    settings_cfg: SyncSettings,
    force_full_resync: bool,
) -> CycleOutcome {
    let push_out = run_push(
        local,
        transport,
        api_origin,
        bearer,
        state,
        settings_cfg,
        false,
    );
    if push_out.unauthorized || push_out.disabled_sync || push_out.failed {
        return push_out;
    }

    let pull_out = if force_full_resync || state.format < SYNC_FORMAT_VERSION {
        state.format = SYNC_FORMAT_VERSION;
        run_full_resync(local, transport, api_origin, bearer, state, settings_cfg)
    } else {
        run_pull(local, transport, api_origin, bearer, state, settings_cfg)
    };
    if pull_out.unauthorized || pull_out.disabled_sync || pull_out.failed {
        return pull_out;
    }

    let now_s = local.now_s();
    state.last_pull_at = now_s;
    state.last_synced_at = now_s;
    let _ = local.commit(vec![WriteOp::SyncStatePut(state.clone())]);
    local.shared.set_last_pull_at(now_s);
    CycleOutcome {
        retry_not_before: push_out.retry_not_before.or(pull_out.retry_not_before),
        ..Default::default()
    }
}

type PreparedPush = (SyncPendingRow, Change, [u8; 32], u64, String);
pub(super) fn collect_ready_changes(
    local: &SyncLocal,
    pending: Vec<SyncPendingRow>,
    known: &HashMap<String, SyncKnownRow>,
    settings_cfg: SyncSettings,
    e2ee_key: Option<&super::e2ee::E2eeMasterKey>,
) -> (Vec<PreparedPush>, Vec<WriteOp>) {
    let id_map = local.record_id_map();
    let records = LocalRecordCache::load(local);
    let mut ready = Vec::new();
    let mut noop_clears = Vec::new();

    for mark in pending {
        if !kind_enabled_for_key(&mark.item_key, settings_cfg) {
            continue;
        }
        let known_row = known.get(&mark.item_key);
        let extra = known_row.map_or("{}", |k| k.extra.as_str()).to_owned();
        let base_revision = known_row.map_or(0, |k| k.revision);

        match read_local_item(local, &mark.item_key, &extra, &id_map, &records) {
            LocalItemValue::Live(val) => {
                if val.len() > ITEM_VALUE_BYTES {
                    continue;
                }
                let digest = match e2ee_key {
                    Some(k) => super::e2ee::e2ee_known_digest(k.kid(), &val),
                    None => value_digest(&val),
                };
                if known_row.is_some_and(|k| k.size_bytes > 0 && k.digest == digest) {
                    noop_clears.push(WriteOp::SyncPendingClear {
                        item_key: mark.item_key,
                        expected_changed_at: Some(mark.changed_at),
                    });
                    continue;
                }
                let size = stored_size(&mark.item_key, Some(&val));
                ready.push((
                    mark.clone(),
                    Change {
                        key: mark.item_key,
                        base_revision,
                        changed_at: mark.changed_at,
                        deleted: false,
                        value: Some(val),
                    },
                    digest,
                    size,
                    extra,
                ));
            }
            LocalItemValue::Deleted => {
                if known_row.is_none_or(|k| k.size_bytes == 0) {
                    noop_clears.push(WriteOp::SyncPendingClear {
                        item_key: mark.item_key,
                        expected_changed_at: Some(mark.changed_at),
                    });
                    continue;
                }
                ready.push((
                    mark.clone(),
                    Change {
                        key: mark.item_key,
                        base_revision,
                        changed_at: mark.changed_at,
                        deleted: true,
                        value: None,
                    },
                    [0u8; 32],
                    0,
                    "{}".into(),
                ));
            }
        }
    }
    (ready, noop_clears)
}

pub(super) fn reset_and_disable(local: &SyncLocal, reason: SyncReason) -> CycleOutcome {
    let _ = local.commit(vec![WriteOp::SyncResetAll]);
    let _ = local.settings.set_from_sync("sync.enabled", "false");
    local.shared.clear_conflicts();
    let cfg = local.settings.sync_settings();
    local.shared.update_settings(cfg);
    publish_state(local, cfg, SyncState::Off, reason);
    warn!(target: "flash::sync", reason = ?reason, "sync disabled and local sync state cleared");
    CycleOutcome {
        disabled_sync: true,
        ..Default::default()
    }
}

pub(super) fn finish_error(
    local: &SyncLocal,
    settings_cfg: SyncSettings,
    err: &SyncApiError,
) -> CycleOutcome {
    let reason = err.to_reason();
    let state = match err {
        SyncApiError::RateLimited(_) | SyncApiError::StorageFull => SyncState::Paused,
        _ => SyncState::Error,
    };
    publish_state(local, settings_cfg, state, reason);
    CycleOutcome {
        retry_not_before: match err {
            SyncApiError::RateLimited(s) => Some(
                local
                    .now_s()
                    .saturating_add(i64::try_from(*s).unwrap_or(60)),
            ),
            _ => None,
        },
        failed: true,
        ..Default::default()
    }
}

pub(super) fn publish_state(
    local: &SyncLocal,
    cfg: SyncSettings,
    state: SyncState,
    reason: SyncReason,
) {
    let mut snap = (*local.shared.snapshot()).clone();
    snap.state = state;
    snap.reason = reason;
    let e2ee_bit = if local.e2ee_enabled() {
        super::SYNC_FLAG_E2EE
    } else {
        0
    };
    snap.flags = (snap.flags & SYNC_FLAG_CONFLICTS_LOADED) | settings_to_flags(cfg) | e2ee_bit;
    local.shared.store_snapshot(snap);
}

fn finalize_snapshot(
    local: &SyncLocal,
    cfg: SyncSettings,
    summary: &SyncSummary,
    retry_not_before: Option<i64>,
) {
    let prev = local.shared.snapshot();
    let pending_rows = load_pending_rows(local);
    let pending_count = u32::try_from(pending_rows.len()).unwrap_or(u32::MAX);
    let too_large_count = count_too_large(local, &pending_rows, cfg);
    let held_rows = local
        .open_reader()
        .and_then(|r| r.load_sync_held().map_err(crate::error::Error::from))
        .unwrap_or_default();
    let held_count = u32::try_from(held_rows.len()).unwrap_or(u32::MAX);
    let has_e2ee_held = held_rows
        .iter()
        .any(|h| h.reason == super::HeldReason::E2eeKeyMissing as u32);
    let keep_paused = prev.state == SyncState::Paused && retry_not_before.is_some()
        || prev.reason == SyncReason::StorageFull
        || has_e2ee_held;
    let state = if !cfg.enabled {
        SyncState::Off
    } else if keep_paused {
        SyncState::Paused
    } else {
        SyncState::Idle
    };
    let reason = if has_e2ee_held {
        SyncReason::E2eeKeyMissing
    } else if keep_paused {
        prev.reason
    } else {
        SyncReason::None
    };
    let e2ee_bit = if local.e2ee_enabled() {
        super::SYNC_FLAG_E2EE
    } else {
        0
    };
    let snap = SyncSnapshot {
        state,
        reason,
        flags: (prev.flags & SYNC_FLAG_CONFLICTS_LOADED) | settings_to_flags(cfg) | e2ee_bit,
        last_synced_at: local.now_s(),
        items_used: summary.items_used,
        items_limit: summary.items_limit,
        bytes_used: summary.bytes_used,
        bytes_limit: summary.bytes_limit,
        conflicts_count: summary.conflicts,
        too_large_count,
        held_count,
        offered_count: 0,
        pending_count,
        host_status: 0,
    };
    local.shared.store_snapshot(snap);
}

fn count_too_large(local: &SyncLocal, pending: &[SyncPendingRow], cfg: SyncSettings) -> u32 {
    if pending.is_empty() {
        return 0;
    }
    let id_map = local.record_id_map();
    let records = LocalRecordCache::load(local);
    let mut count = 0_u32;
    for mark in pending {
        if !kind_enabled_for_key(&mark.item_key, cfg) {
            continue;
        }
        if let LocalItemValue::Live(val) =
            read_local_item(local, &mark.item_key, "{}", &id_map, &records)
            && val.len() > ITEM_VALUE_BYTES
        {
            count = count.saturating_add(1);
        }
    }
    count
}

fn initial_state(api_origin: &Origin, summary: &SyncSummary) -> SyncStateRow {
    SyncStateRow {
        api_origin: api_origin.canonical(),
        account_ref: summary.account_ref.clone(),
        generation: summary.generation,
        cursor: 0,
        format: SYNC_FORMAT_VERSION,
        is_merged: false,
        last_pull_at: 0,
        last_synced_at: 0,
    }
}

pub(super) fn apply_order(key: &str) -> u8 {
    match ItemKey::parse_lenient(key).map(|k| k.kind()) {
        Ok(ItemKind::Plugin) => 0,
        Ok(ItemKind::Snippet | ItemKind::Quicklink | ItemKind::Note | ItemKind::Task) => 1,
        Ok(ItemKind::Setting | ItemKind::PluginSettings) => 2,
        _ => 3,
    }
}

pub(super) fn kind_enabled_for_key(key: &str, cfg: SyncSettings) -> bool {
    match ItemKey::parse_lenient(key).map(|k| k.kind()) {
        Ok(ItemKind::Setting | ItemKind::PluginSettings) => cfg.settings,
        Ok(ItemKind::Snippet) => cfg.snippets,
        Ok(ItemKind::Quicklink) => cfg.quicklinks,
        Ok(ItemKind::Plugin) => cfg.plugins,
        Ok(ItemKind::Note | ItemKind::Task) => cfg.enabled,
        _ => false,
    }
}

pub(super) fn load_known_map(local: &SyncLocal) -> HashMap<String, SyncKnownRow> {
    local
        .open_reader()
        .and_then(|r| r.load_sync_known().map_err(crate::error::Error::from))
        .unwrap_or_default()
        .into_iter()
        .map(|k| (k.item_key.clone(), k))
        .collect()
}

pub(super) fn load_pending_rows(local: &SyncLocal) -> Vec<SyncPendingRow> {
    local
        .open_reader()
        .and_then(|r| r.load_sync_pending().map_err(crate::error::Error::from))
        .unwrap_or_default()
}

pub(super) fn load_pending_keys(local: &SyncLocal) -> HashSet<String> {
    load_pending_rows(local)
        .into_iter()
        .map(|p| p.item_key)
        .collect()
}

pub(super) fn load_declined_map(local: &SyncLocal) -> HashMap<String, i64> {
    local
        .open_reader()
        .and_then(|r| r.load_sync_declined().map_err(crate::error::Error::from))
        .unwrap_or_default()
        .into_iter()
        .map(|d| (d.item_key, d.revision))
        .collect()
}
