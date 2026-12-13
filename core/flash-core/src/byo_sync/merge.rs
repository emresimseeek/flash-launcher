//! Conflict-safe Last-Write-Wins merging and conflict resolution for BYO-Folder sync.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::{Serialize, de::DeserializeOwned};

use crate::error::Error;
use crate::settings::ByoSyncSettings;

use super::envelope::{
    BYO_SYNC_FORMAT, BYO_SYNC_VERSION, ByoConflictRecord, ByoDataset, ByoItemEnvelope,
    ByoLocalState, ByoManifest, ByoTrackedEntry, payload_hash, read_json_bounded, safe_file_stem,
    validate_sync_folder, write_json_atomic,
};

/// Result summary returned after one BYO-Folder sync pass.
#[derive(Debug, Clone, PartialEq)]
pub struct ByoSyncOutcome {
    /// Post-merge local dataset ready to be applied into Flash storage.
    pub merged: ByoDataset,
    /// Number of items pushed from this device to the folder.
    pub pushed: usize,
    /// Number of items pulled from the folder into this device.
    pub pulled: usize,
    /// Number of new conflict copies written during this pass.
    pub conflicts_created: usize,
    /// Total conflict files currently stored in `<folder>/conflicts/`.
    pub conflicts_total: usize,
    /// Timestamp of this sync pass (Unix ms).
    pub synced_at_ms: i64,
}

/// Runs one full atomic two-way merge between `local` and `settings.folder`.
pub fn sync_folder_once(
    data_dir: &Path,
    settings: &ByoSyncSettings,
    local: &ByoDataset,
    now_ms: i64,
) -> Result<ByoSyncOutcome, Error> {
    let folder = validate_sync_folder(Path::new(settings.folder.trim()), data_dir)?;
    fs::create_dir_all(folder.join("items")).map_err(|source| Error::Io {
        context: "creating byo_sync items directory",
        source,
    })?;
    let mut state = ByoLocalState::load_or_create(data_dir)?;
    let device_id = state.device_id.clone();

    let mut merged = local.clone();
    let mut counts = MergeCounts::default();

    if settings.settings {
        merged.settings =
            merge_settings_file(&folder, &mut state, &local.settings, now_ms, &mut counts)?;
    }
    if settings.snippets {
        merged.snippets = merge_item_dir(
            &folder,
            "snippets",
            &mut state,
            &local.snippets,
            now_ms,
            &mut counts,
        )?;
    }
    if settings.quicklinks {
        merged.quicklinks = merge_item_dir(
            &folder,
            "quicklinks",
            &mut state,
            &local.quicklinks,
            now_ms,
            &mut counts,
        )?;
    }
    if settings.notes {
        merged.notes = merge_item_dir(
            &folder,
            "notes",
            &mut state,
            &local.notes,
            now_ms,
            &mut counts,
        )?;
        merged.tasks = merge_item_dir(
            &folder,
            "tasks",
            &mut state,
            &local.tasks,
            now_ms,
            &mut counts,
        )?;
    }
    if settings.themes {
        merged.themes = merge_item_dir(
            &folder,
            "themes",
            &mut state,
            &local.themes,
            now_ms,
            &mut counts,
        )?;
    }
    if settings.ai_commands {
        merged.ai_commands = merge_item_dir(
            &folder,
            "ai_commands",
            &mut state,
            &local.ai_commands,
            now_ms,
            &mut counts,
        )?;
    }

    // Update manifest.json and flash-sync-v1.json atomically.
    let manifest_path = folder.join("manifest.json");
    let mut manifest: ByoManifest =
        read_json_bounded(&manifest_path)?.unwrap_or_else(|| ByoManifest {
            format: BYO_SYNC_FORMAT.to_owned(),
            version: BYO_SYNC_VERSION,
            updated_ms: now_ms,
            devices: BTreeMap::new(),
        });
    BYO_SYNC_FORMAT.clone_into(&mut manifest.format);
    manifest.version = BYO_SYNC_VERSION;
    manifest.updated_ms = now_ms;
    manifest.devices.insert(device_id.clone(), now_ms);
    write_json_atomic(&manifest_path, &device_id, &manifest)?;
    write_json_atomic(&folder.join("flash-sync-v1.json"), &device_id, &manifest)?;

    state.last_sync_ms = now_ms;
    state.save(data_dir)?;

    let conflicts_total = list_conflicts(&folder)?.len();
    Ok(ByoSyncOutcome {
        merged,
        pushed: counts.pushed,
        pulled: counts.pulled,
        conflicts_created: counts.conflicts_created,
        conflicts_total,
        synced_at_ms: now_ms,
    })
}

/// Lists all saved conflict copies in `<folder>/conflicts/`, newest first.
pub fn list_conflicts(folder: &Path) -> Result<Vec<ByoConflictRecord>, Error> {
    let dir = folder.join("conflicts");
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let read = fs::read_dir(&dir).map_err(|source| Error::Io {
        context: "listing byo_sync conflicts",
        source,
    })?;
    let mut out = Vec::new();
    for entry in read.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(Some(rec)) = read_json_bounded::<ByoConflictRecord>(&path) {
            out.push(rec);
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.detected_ms));
    Ok(out)
}

/// Resolves (or dismisses) a saved conflict copy by `conflict_id`.
///
/// Returns the conflict record when `action == "restore"` so the caller can re-apply the losing
/// payload locally, then removes the conflict file from `<folder>/conflicts/`.
pub fn resolve_conflict(
    folder: &Path,
    conflict_id: &str,
    action: &str,
) -> Result<Option<ByoConflictRecord>, Error> {
    if conflict_id.is_empty()
        || conflict_id.contains('/')
        || conflict_id.contains('\\')
        || conflict_id.contains("..")
    {
        return Err(Error::InvalidArgument {
            what: "invalid conflict_id",
        });
    }
    let path = folder.join("conflicts").join(format!("{conflict_id}.json"));
    if !path.exists() {
        return Err(Error::NotFound { what: "conflict" });
    }
    let record: Option<ByoConflictRecord> = read_json_bounded(&path)?;
    match action {
        "dismiss" | "delete" | "keep_current" => {
            fs::remove_file(&path).map_err(|source| Error::Io {
                context: "removing resolved conflict",
                source,
            })?;
            Ok(None)
        }
        "restore" | "keep_conflict" => {
            fs::remove_file(&path).map_err(|source| Error::Io {
                context: "removing restored conflict",
                source,
            })?;
            Ok(record)
        }
        _ => Err(Error::InvalidArgument {
            what: "conflict action must be \"dismiss\" or \"restore\"",
        }),
    }
}

#[derive(Default)]
struct MergeCounts {
    pushed: usize,
    pulled: usize,
    conflicts_created: usize,
}

fn merge_settings_file(
    folder: &Path,
    state: &mut ByoLocalState,
    local: &BTreeMap<String, String>,
    now_ms: i64,
    counts: &mut MergeCounts,
) -> Result<BTreeMap<String, String>, Error> {
    let path = folder.join("items").join("settings.json");
    let mut remote_map: BTreeMap<String, ByoItemEnvelope<String>> =
        read_json_bounded(&path)?.unwrap_or_default();

    let mut all_keys: BTreeSet<String> = BTreeSet::new();
    all_keys.extend(local.keys().cloned());
    all_keys.extend(remote_map.keys().cloned());
    for known_key in state.known.keys() {
        if let Some(k) = known_key.strip_prefix("settings/") {
            all_keys.insert(k.to_owned());
        }
    }

    let mut out = BTreeMap::new();
    let mut remote_dirty = false;
    for key in all_keys {
        let track_key = format!("settings/{key}");
        let decision = merge_one_item(
            "settings",
            &key,
            local.get(&key),
            remote_map.get(&key),
            state.known.get(&track_key),
            &state.device_id,
            now_ms,
            folder,
            counts,
        )?;
        if let Some(val) = decision.winner {
            out.insert(key.clone(), val);
        }
        if let Some(env) = decision.write_remote {
            remote_map.insert(key.clone(), env);
            remote_dirty = true;
        }
        if let Some(tracked) = decision.next_tracked {
            state.known.insert(track_key, tracked);
        }
    }
    if remote_dirty {
        write_json_atomic(&path, &state.device_id, &remote_map)?;
    }
    Ok(out)
}

fn merge_item_dir<T>(
    folder: &Path,
    kind: &str,
    state: &mut ByoLocalState,
    local: &BTreeMap<String, T>,
    now_ms: i64,
    counts: &mut MergeCounts,
) -> Result<BTreeMap<String, T>, Error>
where
    T: Clone + PartialEq + Serialize + DeserializeOwned,
{
    let dir = folder.join("items").join(kind);
    let mut remote_map: BTreeMap<String, ByoItemEnvelope<T>> = BTreeMap::new();
    if dir.exists() {
        let read = fs::read_dir(&dir).map_err(|source| Error::Io {
            context: "listing byo_sync item directory",
            source,
        })?;
        for entry in read.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(Some(env)) = read_json_bounded::<ByoItemEnvelope<T>>(&path) {
                remote_map.insert(env.id.clone(), env);
            }
        }
    }

    let prefix = format!("{kind}/");
    let mut all_ids: BTreeSet<String> = BTreeSet::new();
    all_ids.extend(local.keys().cloned());
    all_ids.extend(remote_map.keys().cloned());
    for known_key in state.known.keys() {
        if let Some(id) = known_key.strip_prefix(&prefix) {
            all_ids.insert(id.to_owned());
        }
    }

    let mut out = BTreeMap::new();
    for id in all_ids {
        let track_key = format!("{kind}/{id}");
        let decision = merge_one_item(
            kind,
            &id,
            local.get(&id),
            remote_map.get(&id),
            state.known.get(&track_key),
            &state.device_id,
            now_ms,
            folder,
            counts,
        )?;
        if let Some(val) = decision.winner {
            out.insert(id.clone(), val);
        }
        if let Some(env) = decision.write_remote {
            let stem = safe_file_stem(&id);
            let item_path = dir.join(format!("{stem}.json"));
            write_json_atomic(&item_path, &state.device_id, &env)?;
        }
        if let Some(tracked) = decision.next_tracked {
            state.known.insert(track_key, tracked);
        }
    }
    Ok(out)
}

struct ItemDecision<T> {
    winner: Option<T>,
    write_remote: Option<ByoItemEnvelope<T>>,
    next_tracked: Option<ByoTrackedEntry>,
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "pure per-item three-way LWW merge helper"
)]
fn merge_one_item<T>(
    kind: &str,
    id: &str,
    local: Option<&T>,
    remote: Option<&ByoItemEnvelope<T>>,
    base: Option<&ByoTrackedEntry>,
    device_id: &str,
    now_ms: i64,
    folder: &Path,
    counts: &mut MergeCounts,
) -> Result<ItemDecision<T>, Error>
where
    T: Clone + PartialEq + Serialize,
{
    let local_hash = match local {
        Some(v) => payload_hash(v)?,
        None => String::new(),
    };
    let local_deleted = local.is_none();
    let local_changed = match base {
        Some(b) => b.deleted != local_deleted || b.hash != local_hash,
        None => !local_deleted,
    };

    let (remote_payload, remote_hash, remote_deleted, remote_updated_ms, remote_device) =
        match remote {
            Some(env) => {
                let p = if env.deleted {
                    None
                } else {
                    env.payload.as_ref()
                };
                let h = match p {
                    Some(v) => payload_hash(v)?,
                    None => String::new(),
                };
                (p, h, p.is_none(), env.updated_ms, env.device_id.as_str())
            }
            None => (None, String::new(), true, 0, ""),
        };
    let remote_changed = match (remote, base) {
        (Some(_), Some(b)) => b.deleted != remote_deleted || b.hash != remote_hash,
        (Some(_), None) => true,
        (None, _) => false,
    };

    // Case 1: identical live or deleted content on both sides.
    if local_deleted == remote_deleted && local_hash == remote_hash {
        let tracked = ByoTrackedEntry {
            hash: local_hash,
            updated_ms: remote_updated_ms.max(base.map_or(0, |b| b.updated_ms)),
            deleted: local_deleted,
        };
        return Ok(ItemDecision {
            winner: local.cloned(),
            write_remote: None,
            next_tracked: Some(tracked),
        });
    }

    // Case 2: only local changed -> push local to folder.
    if local_changed && !remote_changed {
        let stamp = now_ms.max(remote_updated_ms.saturating_add(1));
        counts.pushed += 1;
        let env = ByoItemEnvelope {
            id: id.to_owned(),
            updated_ms: stamp,
            device_id: device_id.to_owned(),
            deleted: local_deleted,
            payload: local.cloned(),
        };
        let tracked = ByoTrackedEntry {
            hash: local_hash,
            updated_ms: stamp,
            deleted: local_deleted,
        };
        return Ok(ItemDecision {
            winner: local.cloned(),
            write_remote: Some(env),
            next_tracked: Some(tracked),
        });
    }

    // Case 3: only remote changed -> pull remote into local.
    if !local_changed && remote_changed {
        counts.pulled += 1;
        let tracked = ByoTrackedEntry {
            hash: remote_hash,
            updated_ms: remote_updated_ms,
            deleted: remote_deleted,
        };
        return Ok(ItemDecision {
            winner: remote_payload.cloned(),
            write_remote: None,
            next_tracked: Some(tracked),
        });
    }

    // Case 4: BOTH local and remote changed since last sync -> deterministic LWW + conflict copy!
    let local_ts = now_ms;
    let local_wins = (local_ts, device_id) >= (remote_updated_ms, remote_device);
    if local_wins {
        if let Some(loser) = remote_payload {
            write_conflict_copy(
                folder,
                kind,
                id,
                now_ms,
                remote_device,
                remote_updated_ms,
                device_id,
                loser,
            )?;
            counts.conflicts_created += 1;
        }
        counts.pushed += 1;
        let env = ByoItemEnvelope {
            id: id.to_owned(),
            updated_ms: local_ts,
            device_id: device_id.to_owned(),
            deleted: local_deleted,
            payload: local.cloned(),
        };
        let tracked = ByoTrackedEntry {
            hash: local_hash,
            updated_ms: local_ts,
            deleted: local_deleted,
        };
        Ok(ItemDecision {
            winner: local.cloned(),
            write_remote: Some(env),
            next_tracked: Some(tracked),
        })
    } else {
        if let Some(loser) = local {
            write_conflict_copy(
                folder,
                kind,
                id,
                now_ms,
                device_id,
                local_ts,
                remote_device,
                loser,
            )?;
            counts.conflicts_created += 1;
        }
        counts.pulled += 1;
        let tracked = ByoTrackedEntry {
            hash: remote_hash,
            updated_ms: remote_updated_ms,
            deleted: remote_deleted,
        };
        Ok(ItemDecision {
            winner: remote_payload.cloned(),
            write_remote: None,
            next_tracked: Some(tracked),
        })
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "writes one conflict preservation file with full provenance"
)]
fn write_conflict_copy<T: Serialize>(
    folder: &Path,
    kind: &str,
    item_id: &str,
    detected_ms: i64,
    losing_device_id: &str,
    losing_updated_ms: i64,
    winning_device_id: &str,
    losing_item: &T,
) -> Result<(), Error> {
    let payload = serde_json::to_value(losing_item).map_err(|e| Error::Internal {
        message: format!("serializing conflict payload: {e}"),
    })?;
    let stem = safe_file_stem(item_id);
    let dev = safe_file_stem(if losing_device_id.is_empty() {
        "remote"
    } else {
        losing_device_id
    });
    let conflict_id = format!("{kind}-{stem}-{detected_ms}-{dev}");
    let record = ByoConflictRecord {
        conflict_id: conflict_id.clone(),
        kind: kind.to_owned(),
        item_id: item_id.to_owned(),
        detected_ms,
        losing_device_id: losing_device_id.to_owned(),
        losing_updated_ms,
        winning_device_id: winning_device_id.to_owned(),
        losing_payload: payload,
    };
    let path = folder.join("conflicts").join(format!("{conflict_id}.json"));
    write_json_atomic(&path, &dev, &record)
}
