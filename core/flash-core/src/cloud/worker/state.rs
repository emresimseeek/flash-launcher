//! Worker-thread state, transport factory, and lock-free snapshot helpers.

use std::collections::VecDeque;
use std::sync::Arc;

use flash_http::{ProxyChoice, ProxySetting};
use flash_types::account::Account;
use tracing::{info, warn};

use crate::clock::CoreClock;
use crate::sync::lock;
use crate::sync_engine::SyncReason;
use crate::sync_engine::worker_glue::SyncWorkerState;

use super::super::api;
use super::super::origin::{CloudOrigins, active_origins};
use super::super::schedule::ScheduleState;
use super::super::session::{SessionMarker, StoredSession, write_marker_atomic};
use super::super::{
    ACCOUNT_FLAG_DELETION_PENDING, ACCOUNT_FLAG_DEVELOPMENT_SERVER, ACCOUNT_FLAG_EMAIL_CHANGE_OPEN,
    ACCOUNT_FLAG_RECOVERY_DUE, ACCOUNT_FLAG_RECOVERY_WAITING, ACCOUNT_FLAG_SERVER,
    ACCOUNT_FLAG_STALE, ACCOUNT_FLAG_TWO_FACTOR, ACCOUNT_NOTICE_RECOVERY_DUE,
    ACCOUNT_NOTICE_RECOVERY_WAITING, AccountChange, AccountReason, AccountSnapshot, AccountState,
    DeviceFlow,
};
use super::{CloudSettingsState, Command, SharedState};

pub(super) struct WorkerState {
    pub(super) origins: Option<CloudOrigins>,
    pub(super) proxy_setting: ProxySetting,
    pub(super) flow: Option<DeviceFlow>,
    pub(super) session: Option<StoredSession>,
    pub(super) marker: Option<SessionMarker>,
    pub(super) last_account: Option<Account>,
    pub(super) last_checked_at: i64,
    pub(super) last_read_attempt_at: Option<i64>,
    pub(super) rate_limited_until: Option<i64>,
    pub(super) next_read_at: i64,
    pub(super) reason: AccountReason,
    pub(super) host_status: i32,
    pub(super) stale: bool,
    pub(super) sync_state: SyncWorkerState,
    pub(super) pending_cmds: VecDeque<Command>,
}

impl WorkerState {
    pub(super) fn new(settings: CloudSettingsState) -> Self {
        let origins = active_origins(settings.developer_mode, &settings.dev_origin);
        Self {
            origins,
            proxy_setting: settings.proxy_setting,
            flow: None,
            session: None,
            marker: None,
            last_account: None,
            last_checked_at: 0,
            last_read_attempt_at: None,
            rate_limited_until: None,
            next_read_at: 0,
            reason: AccountReason::None,
            host_status: 0,
            stale: false,
            sync_state: SyncWorkerState::default(),
            pending_cmds: VecDeque::new(),
        }
    }

    pub(super) fn schedule_state(&self) -> ScheduleState {
        if let Some(flow) = &self.flow {
            return ScheduleState::AwaitingApproval {
                next_poll_at: flow.next_poll_at,
                expires_at: flow.expires_at,
            };
        }
        if self.session.is_some() {
            return ScheduleState::SignedIn {
                next_read_at: self.next_read_at,
                sync_push_at: self.sync_state.push_deadline(),
            };
        }
        ScheduleState::SignedOut
    }

    pub(super) fn build_snapshot(&self, state: AccountState) -> AccountSnapshot {
        let mut snap = base_snapshot(self.origins.as_ref());
        snap.state = state;
        snap.reason = self.reason;
        snap.host_status = self.host_status;
        if let Some(flow) = &self.flow
            && state == AccountState::AwaitingApproval
        {
            snap.user_code.clone_from(&flow.user_code);
            snap.verification_uri.clone_from(&flow.verification_uri);
            snap.verification_uri_complete
                .clone_from(&flow.verification_uri_complete);
            snap.code_expires_at = flow.expires_at;
        }
        if state == AccountState::SignedIn {
            if self.stale {
                snap.flags |= ACCOUNT_FLAG_STALE;
            }
            snap.checked_at = self.last_checked_at;
            if let Some(session) = &self.session {
                snap.email.clone_from(&session.email);
            }
            if let Some(account) = &self.last_account {
                apply_account_fields(&mut snap, account);
            }
        }
        snap
    }
}

pub(super) fn compute_and_persist_notices(
    shared: &SharedState,
    state: &mut WorkerState,
    account: &Account,
) -> u32 {
    let Some(recovery) = account.two_factor_recovery else {
        return 0;
    };
    let Some(marker) = state.marker.as_mut() else {
        return 0;
    };
    let mut notices = 0u32;
    if marker.notified_recovery_at != recovery.requested_at {
        marker.notified_recovery_at = recovery.requested_at;
        notices |= ACCOUNT_NOTICE_RECOVERY_WAITING;
    }
    if recovery.ready && marker.notified_recovery_due_at != recovery.requested_at {
        marker.notified_recovery_due_at = recovery.requested_at;
        notices |= ACCOUNT_NOTICE_RECOVERY_DUE;
    }
    if notices != 0 && write_marker_atomic(&shared.data_dir, marker).is_err() {
        warn!(target: "flash::cloud", "failed to persist recovery notice marker");
    }
    notices
}

pub(super) fn build_transport(
    shared: &SharedState,
    setting: &ProxySetting,
    origins: &CloudOrigins,
) -> Option<Box<dyn api::CloudTransport>> {
    let proxy = shared.gate.read_proxy(setting, &origins.api.host)?;
    let proxy_label = match setting {
        ProxySetting::System => "system",
        ProxySetting::Off => "off",
        ProxySetting::Manual(_) => "manual",
    };
    let choice_label = match proxy {
        ProxyChoice::Direct { .. } => "direct",
        ProxyChoice::Proxy(_) => "proxy",
    };
    let origin_label = if origins.is_development {
        "development"
    } else {
        "production"
    };
    info!(
        target: "flash::cloud",
        proxy = proxy_label,
        proxy_choice = choice_label,
        origin = origin_label,
        "starting cloud operation"
    );
    shared.transport.build(&origins.api, proxy).ok()
}

pub(super) fn clear_signed_in(
    shared: &SharedState,
    state: &mut WorkerState,
    sync_reason: SyncReason,
    host_status: i32,
) {
    state.session = None;
    state.marker = None;
    state.last_account = None;
    state.last_checked_at = 0;
    state.rate_limited_until = None;
    state.stale = false;
    if let Some(local) = lock(&shared.sync_local).clone() {
        state
            .sync_state
            .on_signed_out(&local, sync_reason, host_status);
        shared.gate.emit_sync_changed();
    }
}

pub(super) fn publish(
    shared: &SharedState,
    state: &WorkerState,
    account_state: AccountState,
    notices: u32,
) {
    let snap = state.build_snapshot(account_state);
    shared.snapshot.store(Arc::new(snap));
    shared.gate.emit(AccountChange { notices });
}

pub(super) fn base_snapshot(origins: Option<&CloudOrigins>) -> AccountSnapshot {
    let mut snap = AccountSnapshot::default();
    if let Some(o) = origins {
        snap.flags |= ACCOUNT_FLAG_SERVER;
        snap.manage_url = format!("{}/account", o.site.canonical());
        if o.is_development {
            snap.flags |= ACCOUNT_FLAG_DEVELOPMENT_SERVER;
            snap.server_origin = o.api.canonical();
        }
    }
    snap
}

pub(super) fn apply_account_fields(snap: &mut AccountSnapshot, account: &Account) {
    snap.email.clone_from(&account.email);
    snap.backup_codes_left = account.backup_codes_left;
    if account.two_factor {
        snap.flags |= ACCOUNT_FLAG_TWO_FACTOR;
    }
    if let Some(del) = account.deletion {
        snap.flags |= ACCOUNT_FLAG_DELETION_PENDING;
        snap.deletion_purge_at = del.purge_at;
    }
    if let Some(rec) = account.two_factor_recovery {
        snap.flags |= if rec.ready {
            ACCOUNT_FLAG_RECOVERY_DUE
        } else {
            ACCOUNT_FLAG_RECOVERY_WAITING
        };
        snap.recovery_requested_at = rec.requested_at;
        snap.recovery_completes_at = rec.completes_at;
    }
    if let Some(ec) = account.email_change {
        snap.flags |= ACCOUNT_FLAG_EMAIL_CHANGE_OPEN;
        snap.email_changed_at = ec.changed_at;
        snap.email_revert_until = ec.revert_until;
    }
}

pub(super) fn now_unix_s(clock: &CoreClock) -> i64 {
    clock.now_ms() / 1000
}
