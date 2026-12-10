//! Worker-side sync scheduling and command execution hosted on the `flash.cloud` thread.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use flash_types::account::Account;

use super::api::SYNC_TOTAL_MS;
use super::apply::{ensure_record_ids, reconcile_local};
use super::cycle::{
    CycleOutcome, run_conflict_resolve, run_conflicts_fetch, run_cycle, run_cycle_resync, run_erase,
};
use super::{
    SYNC_NOW_MIN_GAP_S, SyncConflictAction, SyncLocal, SyncReason, SyncRequestKind, SyncState,
    push_deadline, settings_to_flags,
};
use crate::cloud::HostStatus;
use crate::cloud::api::{
    AuthorizedContext, AuthorizedError, CloudTransport, with_authorized_bearer,
};
use crate::cloud::origin::CloudOrigins;
use crate::cloud::session::StoredSession;
use crate::settings::SyncSettings;

/// Mutable sync scheduling state kept exclusively on the `flash.cloud` worker thread.
#[derive(Debug, Default)]
pub(crate) struct SyncWorkerState {
    first_mark_at: Option<i64>,
    last_mark_at: Option<i64>,
    retry_not_before: Option<i64>,
    last_now_at: Option<i64>,
    last_conflicts_at: Option<i64>,
    reconciled_after_start: bool,
    last_settings: Option<SyncSettings>,
}

impl SyncWorkerState {
    /// Current push deadline, or `None` when nothing is pending.
    #[must_use]
    pub(crate) fn push_deadline(&self) -> Option<i64> {
        push_deadline(self.first_mark_at, self.last_mark_at, self.retry_not_before)
    }

    /// Records that a local edit wrote a pending mark at `now_s`.
    pub(crate) fn note_marked(&mut self, now_s: i64) {
        if self.first_mark_at.is_none() {
            self.first_mark_at = Some(now_s);
        }
        self.last_mark_at = Some(now_s);
    }

    /// Clears pending mark timers after a cycle completes.
    pub(crate) fn clear_marks(&mut self) {
        self.first_mark_at = None;
        self.last_mark_at = None;
    }

    /// Clears all in-memory worker timers and RAM conflict list on sign-out.
    pub(crate) fn on_signed_out(
        &mut self,
        local: &SyncLocal,
        reason: SyncReason,
        host_status: i32,
    ) {
        self.clear_marks();
        self.retry_not_before = None;
        self.reconciled_after_start = false;
        self.last_settings = None;
        local.shared.clear_conflicts();
        let cfg = local.settings.sync_settings();
        let mut snap = (*local.shared.snapshot()).clone();
        snap.state = SyncState::Off;
        snap.reason = reason;
        snap.host_status = host_status;
        snap.flags = settings_to_flags(cfg);
        local.shared.store_snapshot(snap);
    }

    /// Reconciles local items when `[sync]` settings change and decides whether a regular cycle or
    /// full `since = 0` resync (for a newly re-enabled category) should run.
    pub(crate) fn on_settings_changed(&mut self, local: &SyncLocal) -> Option<SyncWorkerOp> {
        let cfg = local.settings.sync_settings();
        let category_reenabled = self.last_settings.is_some_and(|prev| {
            (!prev.settings && cfg.settings)
                || (!prev.snippets && cfg.snippets)
                || (!prev.quicklinks && cfg.quicklinks)
                || (!prev.plugins && cfg.plugins)
        });
        self.last_settings = Some(cfg);
        if !cfg.enabled {
            return None;
        }
        let _ = ensure_record_ids(local);
        let known: HashMap<_, _> = local
            .open_reader()
            .and_then(|r| r.load_sync_known().map_err(crate::error::Error::from))
            .unwrap_or_default()
            .into_iter()
            .map(|k| (k.item_key.clone(), k))
            .collect();
        let pending: HashSet<_> = local
            .open_reader()
            .and_then(|r| r.load_sync_pending().map_err(crate::error::Error::from))
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.item_key)
            .collect();
        let _ = reconcile_local(local, cfg, true, &known, &pending);
        if category_reenabled {
            Some(SyncWorkerOp::CycleResync("category_reenabled"))
        } else {
            Some(SyncWorkerOp::Cycle("settings"))
        }
    }

    /// Reconciles settings on start (once per sign-in) and decides if an account read's sync
    /// marker requires a cycle now.
    pub(crate) fn should_cycle_after_account_read(
        &mut self,
        local: &SyncLocal,
        account: &Account,
    ) -> bool {
        let cfg = local.settings.sync_settings();
        if !cfg.enabled {
            return false;
        }
        if !self.reconciled_after_start {
            self.reconciled_after_start = true;
            let known: HashMap<_, _> = local
                .open_reader()
                .and_then(|r| r.load_sync_known().map_err(crate::error::Error::from))
                .unwrap_or_default()
                .into_iter()
                .map(|k| (k.item_key.clone(), k))
                .collect();
            let pending: HashSet<_> = local
                .open_reader()
                .and_then(|r| r.load_sync_pending().map_err(crate::error::Error::from))
                .unwrap_or_default()
                .into_iter()
                .map(|p| p.item_key)
                .collect();
            let _ = reconcile_local(local, cfg, false, &known, &pending);
        }

        let has_pending = local
            .open_reader()
            .ok()
            .and_then(|r| r.load_sync_pending().ok())
            .is_some_and(|p| !p.is_empty());
        if has_pending {
            return true;
        }

        let state_row = local
            .open_reader()
            .ok()
            .and_then(|r| r.load_sync_state().ok())
            .flatten();
        let Some(state) = state_row else {
            return true;
        };
        if !state.is_merged {
            return true;
        }
        if let Some(marker) = account.sync {
            return marker.generation != state.generation || marker.revision > state.cursor;
        }
        false
    }

    /// Runs an authorized sync cycle, conflict fetch/resolve, or erase through `authorized`.
    #[expect(
        clippy::too_many_arguments,
        reason = "glues cloud worker session/transport context to sync cycle"
    )]
    pub(crate) fn execute<W>(
        &mut self,
        local: &SyncLocal,
        transport: &dyn CloudTransport,
        origins: &CloudOrigins,
        client_id: &str,
        now_s: i64,
        session: &mut StoredSession,
        write_secret: W,
        op: SyncWorkerOp,
    ) -> Result<bool, AuthorizedError>
    where
        W: FnMut(&StoredSession) -> Result<(), (HostStatus, i32)>,
    {
        match op {
            SyncWorkerOp::Request(SyncRequestKind::Now) => {
                if let Some(prev) = self.last_now_at
                    && now_s.saturating_sub(prev) < SYNC_NOW_MIN_GAP_S
                {
                    return Ok(false);
                }
                self.last_now_at = Some(now_s);
            }
            SyncWorkerOp::Request(SyncRequestKind::Conflicts) => {
                if let Some(prev) = self.last_conflicts_at
                    && now_s.saturating_sub(prev) < SYNC_NOW_MIN_GAP_S
                {
                    return Ok(false);
                }
                self.last_conflicts_at = Some(now_s);
            }
            SyncWorkerOp::Request(SyncRequestKind::Shown) => {
                if !local.shared.shown_pull_due(now_s) {
                    return Ok(false);
                }
            }
            SyncWorkerOp::Cycle(_)
            | SyncWorkerOp::CycleResync(_)
            | SyncWorkerOp::Request(SyncRequestKind::Erase)
            | SyncWorkerOp::ResolveConflict { .. } => {}
        }
        self.last_settings = Some(local.settings.sync_settings());

        let ctx = AuthorizedContext {
            transport,
            origins,
            client_id,
            now_s,
        };
        let outcome = with_authorized_bearer(
            &ctx,
            session,
            write_secret,
            |out: &CycleOutcome| out.unauthorized,
            |tr, bearer| match op {
                SyncWorkerOp::Cycle(trigger) => run_cycle(local, tr, &origins.api, bearer, trigger),
                SyncWorkerOp::CycleResync(trigger) => {
                    run_cycle_resync(local, tr, &origins.api, bearer, trigger)
                }
                SyncWorkerOp::Request(SyncRequestKind::Shown) => {
                    run_cycle(local, tr, &origins.api, bearer, "shown")
                }
                SyncWorkerOp::Request(SyncRequestKind::Now) => {
                    run_cycle(local, tr, &origins.api, bearer, "now")
                }
                SyncWorkerOp::Request(SyncRequestKind::Conflicts) => {
                    run_conflicts_fetch(local, tr, &origins.api, bearer)
                }
                SyncWorkerOp::Request(SyncRequestKind::Erase) => {
                    run_erase(local, tr, &origins.api, bearer)
                }
                SyncWorkerOp::ResolveConflict { id, action } => {
                    run_conflict_resolve(local, tr, &origins.api, bearer, id, action)
                }
            },
        )?;

        self.retry_not_before = outcome.retry_not_before;
        if !outcome.failed && outcome.retry_not_before.is_none() {
            self.clear_marks();
        }
        Ok(true)
    }
}

/// Sync operation dispatched on the cloud worker.
#[derive(Debug, Clone, Copy)]
pub(crate) enum SyncWorkerOp {
    Cycle(&'static str),
    CycleResync(&'static str),
    Request(SyncRequestKind),
    ResolveConflict { id: i64, action: SyncConflictAction },
}

/// Total request timeout used when building the sync transport.
#[must_use]
pub(crate) const fn sync_total_timeout() -> Duration {
    Duration::from_millis(SYNC_TOTAL_MS)
}
