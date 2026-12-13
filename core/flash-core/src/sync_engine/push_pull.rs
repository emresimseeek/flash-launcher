//! Batched sync push, cursor-paged pull, and 409 full resync operations.

use std::collections::{HashMap, HashSet};

use flash_store::{SyncHeldRow, SyncKnownRow, SyncPendingRow, SyncStateRow, WriteOp};
use flash_types::sync::limits::{PUSH_BODY_BYTES, PUSH_ITEMS};
use flash_types::sync::{Change, ChangeResult, ItemState, PushRequest};

use super::api::{SyncApiError, pull_changes, push_changes};
use super::apply::{ApplyOutcome, apply_remote_item, retry_held_items};
use super::{SyncLocal, SyncReason, SyncState};
use crate::cloud::api::CloudTransport;
use crate::cloud::origin::Origin;
use crate::settings::SyncSettings;

use super::cycle::{
    CycleOutcome, apply_order, collect_ready_changes, finish_error, kind_enabled_for_key,
    load_declined_map, load_known_map, load_pending_keys, load_pending_rows, publish_state,
    reset_and_disable,
};

pub(super) fn run_push(
    local: &SyncLocal,
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
    state: &mut SyncStateRow,
    settings_cfg: SyncSettings,
    merge: bool,
) -> CycleOutcome {
    let pending = load_pending_rows(local);
    if pending.is_empty() {
        return CycleOutcome::default();
    }
    let e2ee_key = if local.e2ee_enabled() {
        if let Ok(Some(k)) = local.load_e2ee_key(Some(&api_origin.canonical())) {
            Some(k)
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
        None
    };
    let known = load_known_map(local);
    let (mut ready, noop_clears) =
        collect_ready_changes(local, pending, &known, settings_cfg, e2ee_key.as_ref());
    let _ = local.commit(noop_clears);
    if let Some(key) = e2ee_key.as_ref() {
        let mut encrypted_ready = Vec::with_capacity(ready.len());
        for (mark, mut change, digest, _plain_size, extra) in ready {
            if !change.deleted
                && let Some(plain) = change.value.take()
            {
                let Ok(sealed) =
                    key.encrypt_record_with_base(&change.key, &plain, Some(change.base_revision))
                else {
                    continue;
                };
                let sealed_size = super::values::stored_size(&change.key, Some(&sealed));
                change.value = Some(sealed);
                encrypted_ready.push((mark, change, digest, sealed_size, extra));
            } else {
                encrypted_ready.push((mark, change, digest, 0, extra));
            }
        }
        ready = encrypted_ready;
    }

    let mut idx = 0;
    while idx < ready.len() {
        let mut batch_end = idx;
        let mut body_est = 128_usize;
        while batch_end < ready.len() && (batch_end - idx) < PUSH_ITEMS {
            let item_bytes = ready[batch_end].1.key.len()
                + ready[batch_end].1.value.as_ref().map_or(0, String::len)
                + 96;
            if batch_end > idx && body_est + item_bytes > PUSH_BODY_BYTES {
                break;
            }
            body_est += item_bytes;
            batch_end += 1;
        }
        let slice = &ready[idx..batch_end];
        let outcome = send_push_batch(
            local,
            transport,
            api_origin,
            bearer,
            state,
            settings_cfg,
            merge,
            slice,
            &known,
        );
        if outcome.unauthorized
            || outcome.disabled_sync
            || outcome.retry_not_before.is_some()
            || outcome.failed
        {
            return outcome;
        }
        idx = batch_end;
    }
    CycleOutcome::default()
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal push batch helper threading local state and transport"
)]
fn send_push_batch(
    local: &SyncLocal,
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
    state: &mut SyncStateRow,
    settings_cfg: SyncSettings,
    merge: bool,
    batch: &[(SyncPendingRow, Change, [u8; 32], u64, String)],
    known: &HashMap<String, SyncKnownRow>,
) -> CycleOutcome {
    let req = PushRequest {
        generation: state.generation,
        sent_at: local.now_s(),
        merge,
        changes: batch.iter().map(|(_, c, _, _, _)| c.clone()).collect(),
    };
    let reply = match push_changes(transport, api_origin, bearer, &req) {
        Ok(r) => r,
        Err(SyncApiError::Unauthorized) => {
            return CycleOutcome {
                unauthorized: true,
                ..Default::default()
            };
        }
        Err(SyncApiError::GenerationChanged) => {
            return reset_and_disable(local, SyncReason::GenerationChanged);
        }
        Err(SyncApiError::RateLimited(retry_s)) => {
            let not_before = local
                .now_s()
                .saturating_add(i64::try_from(retry_s).unwrap_or(60));
            publish_state(
                local,
                settings_cfg,
                SyncState::Paused,
                SyncReason::RateLimited,
            );
            return CycleOutcome {
                retry_not_before: Some(not_before),
                failed: true,
                ..Default::default()
            };
        }
        Err(SyncApiError::StorageFull) => {
            // Retry once with only non-growing changes (tombstones or shrinking updates).
            let shrinking: Vec<_> = batch
                .iter()
                .filter(|(_, c, _, size, _)| {
                    c.deleted
                        || known
                            .get(&c.key)
                            .is_some_and(|k| k.size_bytes > 0 && *size <= k.size_bytes)
                })
                .cloned()
                .collect();
            if !shrinking.is_empty() && shrinking.len() < batch.len() {
                let retry_req = PushRequest {
                    generation: state.generation,
                    sent_at: local.now_s(),
                    merge,
                    changes: shrinking.iter().map(|(_, c, _, _, _)| c.clone()).collect(),
                };
                if let Ok(r) = push_changes(transport, api_origin, bearer, &retry_req) {
                    apply_push_results(local, settings_cfg, &shrinking, &r.results);
                }
            }
            publish_state(
                local,
                settings_cfg,
                SyncState::Paused,
                SyncReason::StorageFull,
            );
            return CycleOutcome {
                failed: true,
                ..Default::default()
            };
        }
        Err(err) => return finish_error(local, settings_cfg, &err),
    };

    apply_push_results(local, settings_cfg, batch, &reply.results);
    CycleOutcome::default()
}

fn apply_push_results(
    local: &SyncLocal,
    settings_cfg: SyncSettings,
    batch: &[(SyncPendingRow, Change, [u8; 32], u64, String)],
    results: &[ChangeResult],
) {
    let mut ops = Vec::new();
    let mut id_map = local.record_id_map();
    let declined = load_declined_map(local);

    for ((mark, change, digest, size, extra), result) in batch.iter().zip(results.iter()) {
        match result {
            ChangeResult::Applied { revision } | ChangeResult::Same { revision } => {
                if *revision > 0 {
                    ops.push(WriteOp::SyncKnownPut(SyncKnownRow {
                        item_key: change.key.clone(),
                        revision: *revision,
                        digest: *digest,
                        size_bytes: *size,
                        extra: extra.clone(),
                    }));
                }
                ops.push(WriteOp::SyncPendingClear {
                    item_key: mark.item_key.clone(),
                    expected_changed_at: Some(mark.changed_at),
                });
            }
            ChangeResult::Kept {
                revision,
                changed_at,
                deleted,
                value,
            } => {
                let item = ItemState::new(
                    change.key.clone(),
                    *revision,
                    *changed_at,
                    *deleted,
                    value.clone(),
                );
                match apply_remote_item(local, &item, settings_cfg, &mut id_map, &declined) {
                    ApplyOutcome::Applied(known) => ops.push(WriteOp::SyncKnownPut(known)),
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
                ops.push(WriteOp::SyncPendingClear {
                    item_key: mark.item_key.clone(),
                    expected_changed_at: Some(mark.changed_at),
                });
            }
            _ => {}
        }
    }
    let _ = local.commit(ops);
}

pub(super) fn run_pull(
    local: &SyncLocal,
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
    state: &mut SyncStateRow,
    settings_cfg: SyncSettings,
) -> CycleOutcome {
    let pending_keys = load_pending_keys(local);
    let known = load_known_map(local);
    let declined = load_declined_map(local);
    let mut id_map = local.record_id_map();
    let mut since = state.cursor;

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
            Err(SyncApiError::CursorExpired) => {
                return run_full_resync(local, transport, api_origin, bearer, state, settings_cfg);
            }
            Err(err) => return finish_error(local, settings_cfg, &err),
        };

        let mut items = page.items;
        // Order: plugins, then snippets/quicklinks, then settings so intra-page refs resolve.
        items.sort_by_key(|item| apply_order(&item.key));

        let mut page_max = since;
        let mut ops = Vec::new();
        for item in &items {
            page_max = page_max.max(item.revision);
            if pending_keys.contains(&item.key) {
                continue;
            }
            if known
                .get(&item.key)
                .is_some_and(|k| k.revision >= item.revision)
            {
                continue;
            }
            match apply_remote_item(local, item, settings_cfg, &mut id_map, &declined) {
                ApplyOutcome::Applied(k) => {
                    ops.push(WriteOp::SyncKnownPut(k));
                    ops.push(WriteOp::SyncHeldDelete {
                        item_key: item.key.clone(),
                    });
                }
                ApplyOutcome::Held(reason) => {
                    ops.push(WriteOp::SyncHeldPut(SyncHeldRow {
                        item_key: item.key.clone(),
                        revision: item.revision,
                        changed_at: item.changed_at,
                        deleted: item.deleted,
                        value: item.value.clone().unwrap_or_default(),
                        reason: reason as u32,
                    }));
                }
                ApplyOutcome::Skipped => {}
            }
        }
        if page.has_more {
            since = page_max;
            state.cursor = state.cursor.max(page_max);
        } else {
            since = page_max.max(page.revision);
            state.cursor = state.cursor.max(since);
        }
        ops.push(WriteOp::SyncStatePut(state.clone()));
        let _ = local.commit(ops);
        if !page.has_more {
            break;
        }
    }

    if let Ok(reader) = local.open_reader()
        && let Ok(held) = reader.load_sync_held()
    {
        let (ops, _) = retry_held_items(local, settings_cfg, &held, &declined);
        let _ = local.commit(ops);
    }
    CycleOutcome::default()
}

pub(super) fn run_full_resync(
    local: &SyncLocal,
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
    state: &mut SyncStateRow,
    settings_cfg: SyncSettings,
) -> CycleOutcome {
    let pending_keys = load_pending_keys(local);
    let known = load_known_map(local);
    let declined = load_declined_map(local);
    let mut id_map = local.record_id_map();
    let mut seen_keys = HashSet::new();
    let mut since = 0_i64;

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
        let mut items = page.items;
        items.sort_by_key(|item| apply_order(&item.key));
        let mut ops = Vec::new();
        let mut page_max = since;
        for item in &items {
            page_max = page_max.max(item.revision);
            seen_keys.insert(item.key.clone());
            if pending_keys.contains(&item.key) {
                continue;
            }
            if let ApplyOutcome::Applied(k) =
                apply_remote_item(local, item, settings_cfg, &mut id_map, &declined)
            {
                ops.push(WriteOp::SyncKnownPut(k));
            }
        }
        if page.has_more {
            since = page_max;
            state.cursor = state.cursor.max(page_max);
        } else {
            since = page_max.max(page.revision);
            state.cursor = state.cursor.max(since);
        }
        let _ = local.commit(ops);
        if !page.has_more {
            break;
        }
    }

    // Any known live item absent from the full listing without a local pending mark was pruned.
    let mut prune_ops = Vec::new();
    for (key, row) in &known {
        if row.size_bytes > 0
            && !seen_keys.contains(key)
            && !pending_keys.contains(key)
            && kind_enabled_for_key(key, settings_cfg)
        {
            let tombstone = ItemState::new(key.clone(), state.cursor, 0, true, None);
            if let ApplyOutcome::Applied(k) =
                apply_remote_item(local, &tombstone, settings_cfg, &mut id_map, &declined)
            {
                prune_ops.push(WriteOp::SyncKnownPut(k));
            }
        }
    }
    prune_ops.push(WriteOp::SyncStatePut(state.clone()));
    let _ = local.commit(prune_ops);
    CycleOutcome::default()
}
