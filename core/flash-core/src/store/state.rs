//! Persisted store state (`<data>/store/state.json`), anti-rollback trust state, notices,
//! revoked plugin set, rollout bucket, and submission records.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use flash_types::signed_index::TrustState;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::abi::StoreNoticeKind;

/// Maximum number of recent author submissions persisted in `state.json`.
pub const STORE_SUBMISSIONS_KEPT: usize = 20;

/// Maximum number of notice rows shown in Home and at the top of Store.
pub const STORE_NOTICE_ROWS: usize = 3;

/// One persisted store notice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedNotice {
    /// Monotonically increasing identifier (never reused).
    pub id: u64,
    /// Kind discriminant matching `StoreNoticeKind` (`1` = `Revoked`, `2` = `CheckStale`, `3` = `UpdateRights`).
    pub kind: u32,
    /// Plugin id associated with this notice, if any.
    pub plugin_id: Option<String>,
    /// Display name of the plugin at the time the notice was created.
    pub plugin_name: Option<String>,
    /// Whether a local OS notification was already posted for this notice.
    pub notified: bool,
    /// Whether the user dismissed this notice.
    pub dismissed: bool,
}

impl PersistedNotice {
    /// Converts the numeric kind to [`StoreNoticeKind`], if known.
    #[must_use]
    pub const fn notice_kind(&self) -> Option<StoreNoticeKind> {
        match self.kind {
            1 => Some(StoreNoticeKind::Revoked),
            2 => Some(StoreNoticeKind::CheckStale),
            3 => Some(StoreNoticeKind::UpdateRights),
            _ => None,
        }
    }
}

/// One persisted author submission tracked locally (since the server has no list route).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedSubmission {
    /// Server-assigned submission id.
    pub id: i64,
    /// Plugin id (`author/name`).
    pub plugin_id: String,
    /// Submitted version string.
    pub version: String,
    /// Last known state word (`queued`, `claimed`, `approved`, `rejected`, `failed`, ...).
    pub state: String,
    /// Last known processing stage (`checking`, `building`, `auditing`, `packaging`), if any.
    pub stage: Option<String>,
    /// Unix seconds when the plugin will be or was listed, if approved.
    pub listed_from: Option<i64>,
    /// Formatted refusal findings, if rejected.
    pub findings: Vec<String>,
}

/// Complete persisted store state stored in `<data>/store/state.json`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StoreState {
    /// Anti-rollback and conflict-detection state for signed store index verification.
    #[serde(default)]
    pub trust: TrustState,
    /// Verbatim HTTP `ETag` from the last successful index fetch.
    #[serde(default)]
    pub etag: Option<String>,
    /// Unix seconds of the last successful index check (200 or 304).
    #[serde(default)]
    pub checked_at_s: i64,
    /// Unix seconds of the last check attempt (success or failure), used as the backoff anchor.
    #[serde(default)]
    pub last_attempt_at_s: i64,
    /// Consecutive failed check count used for exponential backoff.
    #[serde(default)]
    pub fetch_failures: u32,
    /// Local random rollout bucket in `0..100`; never leaves the machine or logs.
    #[serde(default)]
    pub rollout_bucket: Option<u8>,
    /// Installed store plugin ids that were revoked by a verified kill list.
    #[serde(default)]
    pub revoked_ids: BTreeSet<String>,
    /// Active and dismissed notices.
    #[serde(default)]
    pub notices: Vec<PersistedNotice>,
    /// Next notice id to allocate (starts at 1).
    #[serde(default)]
    pub next_notice_id: u64,
    /// Author submissions sent from this machine, newest first.
    #[serde(default)]
    pub submissions: Vec<PersistedSubmission>,
}

impl StoreState {
    /// Ensures `rollout_bucket` is initialized using `ring::rand::SystemRandom` (0..100).
    pub fn ensure_rollout_bucket(&mut self) -> u8 {
        if let Some(bucket) = self.rollout_bucket
            && bucket < 100
        {
            return bucket;
        }
        let bucket = draw_rollout_bucket();
        self.rollout_bucket = Some(bucket);
        bucket
    }

    /// Allocates the next unique notice id.
    pub fn alloc_notice_id(&mut self) -> u64 {
        let id = self.next_notice_id.max(1);
        self.next_notice_id = id.saturating_add(1);
        id
    }

    /// Adds a revoked-plugin notice if one does not already exist for `plugin_id`.
    /// Returns the notice id when a new notice was inserted.
    pub fn add_revoked_notice(&mut self, plugin_id: &str, plugin_name: &str) -> Option<u64> {
        let exists = self.notices.iter().any(|n| {
            n.kind == StoreNoticeKind::Revoked as u32
                && n.plugin_id.as_deref() == Some(plugin_id)
                && !n.dismissed
        });
        if exists {
            return None;
        }
        let id = self.alloc_notice_id();
        self.notices.push(PersistedNotice {
            id,
            kind: StoreNoticeKind::Revoked as u32,
            plugin_id: Some(plugin_id.to_owned()),
            plugin_name: Some(plugin_name.to_owned()),
            notified: false,
            dismissed: false,
        });
        Some(id)
    }

    /// Ensures a `CHECK_STALE` notice exists (or removes it when `stale == false`).
    pub fn set_check_stale(&mut self, stale: bool) {
        if !stale {
            self.notices
                .retain(|n| n.kind != StoreNoticeKind::CheckStale as u32);
            return;
        }
        let exists = self
            .notices
            .iter()
            .any(|n| n.kind == StoreNoticeKind::CheckStale as u32 && !n.dismissed);
        if !exists {
            let id = self.alloc_notice_id();
            self.notices.push(PersistedNotice {
                id,
                kind: StoreNoticeKind::CheckStale as u32,
                plugin_id: None,
                plugin_name: None,
                notified: true,
                dismissed: false,
            });
        }
    }

    /// Returns undismissed home-eligible notices (`REVOKED` and `CHECK_STALE`), capped at 3.
    #[must_use]
    pub fn home_notices(&self) -> Vec<&PersistedNotice> {
        self.notices
            .iter()
            .filter(|n| {
                !n.dismissed
                    && matches!(
                        n.notice_kind(),
                        Some(StoreNoticeKind::Revoked | StoreNoticeKind::CheckStale)
                    )
            })
            .take(STORE_NOTICE_ROWS)
            .collect()
    }

    /// Records a newly submitted plugin, keeping at most `STORE_SUBMISSIONS_KEPT` newest entries.
    pub fn record_submission(&mut self, sub: PersistedSubmission) {
        self.submissions.retain(|existing| existing.id != sub.id);
        self.submissions.insert(0, sub);
        self.submissions.truncate(STORE_SUBMISSIONS_KEPT);
    }
}

/// Draws a uniform random bucket in `0..100` using `ring::rand::SystemRandom`.
#[must_use]
pub fn draw_rollout_bucket() -> u8 {
    let rng = SystemRandom::new();
    let mut buf = [0u8; 2];
    // Rejection-free range reduction over 65536 values has <0.001% bias, acceptable for 5%/25% buckets.
    if rng.fill(&mut buf).is_ok() {
        let value = u16::from_le_bytes(buf);
        u8::try_from(value % 100).unwrap_or(0)
    } else {
        0
    }
}

/// Returns `<data>/store/`.
#[must_use]
pub fn store_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("store")
}

/// Returns `<data>/store/state.json`.
#[must_use]
pub fn state_path(data_dir: &Path) -> PathBuf {
    store_dir(data_dir).join("state.json")
}

/// Returns `<data>/store/index`.
#[must_use]
pub fn index_path(data_dir: &Path) -> PathBuf {
    store_dir(data_dir).join("index")
}

/// Returns `<data>/store/icons/`.
#[must_use]
pub fn icons_dir(data_dir: &Path) -> PathBuf {
    store_dir(data_dir).join("icons")
}

/// Returns `<data>/store/blobs/`.
#[must_use]
pub fn blobs_dir(data_dir: &Path) -> PathBuf {
    store_dir(data_dir).join("blobs")
}

/// Loads `<data>/store/state.json`. If missing, returns default without creating the folder.
/// If corrupt, renames it aside once and returns default.
#[must_use]
pub fn load_state(data_dir: &Path) -> StoreState {
    let path = state_path(data_dir);
    let Ok(bytes) = fs::read(&path) else {
        return StoreState::default();
    };
    if let Ok(state) = serde_json::from_slice::<StoreState>(&bytes) {
        state
    } else {
        let aside = store_dir(data_dir).join("state.json.corrupt");
        let _ = fs::rename(&path, aside);
        warn!(target: "flash::store", "store state_corrupt=1");
        StoreState::default()
    }
}

/// Atomically writes `state` to `<data>/store/state.json` via tmp + rename.
pub fn save_state(data_dir: &Path, state: &StoreState) -> Result<(), std::io::Error> {
    let dir = store_dir(data_dir);
    fs::create_dir_all(&dir)?;
    let target = dir.join("state.json");
    let tmp = dir.join("state.json.tmp");
    let bytes = serde_json::to_vec_pretty(state)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, &target)?;
    Ok(())
}
