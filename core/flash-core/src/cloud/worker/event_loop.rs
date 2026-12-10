//! Lazy `flash.cloud` event loop, startup marker restore, and command/timer dispatch.

use std::sync::{Arc, mpsc};
use std::time::Duration;

use flash_http::ProxySetting;
use tracing::warn;

use crate::sync::lock;
use crate::sync_engine::SyncReason;
use crate::sync_engine::worker_glue::SyncWorkerOp;

use super::super::origin::active_origins;
use super::super::schedule::{
    ACCOUNT_START_DELAY_S, ScheduledAction, next_action, refresh_allowed,
};
use super::super::session::{
    MarkerRead, SessionMarker, StoredSession, delete_marker, read_marker, secret_key,
};
use super::super::{AccountReason, AccountState, SecretReadResult};
use super::ops::{handle_sign_in, handle_sign_out, run_account_read, run_device_poll, run_sync_op};
use super::state::{WorkerState, clear_signed_in, now_unix_s, publish};
use super::{Command, SharedState};

pub(super) fn run_worker(
    shared: &Arc<SharedState>,
    rx: &mpsc::Receiver<Command>,
    startup_marker: Option<SessionMarker>,
) {
    let settings = lock(&shared.settings).clone();
    let mut state = WorkerState::new(settings);

    if let Some(marker) = startup_marker {
        handle_startup_marker(shared, &mut state, marker);
    }

    loop {
        if shared.gate.is_closing() {
            break;
        }
        if let Some(cmd) = state.pending_cmds.pop_front() {
            if !handle_command(shared, &mut state, rx, cmd) {
                break;
            }
            continue;
        }
        let now_s = now_unix_s(&shared.clock);
        let (action, deadline) = next_action(state.schedule_state(), now_s);
        if action == ScheduledAction::Idle {
            match rx.try_recv() {
                Ok(cmd) => {
                    if !handle_command(shared, &mut state, rx, cmd) {
                        break;
                    }
                    continue;
                }
                Err(mpsc::TryRecvError::Empty | mpsc::TryRecvError::Disconnected) => {
                    // Exit when SIGNED_OUT and queue is empty: a signed-out Flash keeps zero
                    // cloud threads.
                    let mut slot = lock(&shared.tx);
                    if let Ok(cmd) = rx.try_recv() {
                        drop(slot);
                        if !handle_command(shared, &mut state, rx, cmd) {
                            break;
                        }
                        continue;
                    }
                    *slot = None;
                    return;
                }
            }
        }

        let wait_s = deadline.map_or(0, |dl| dl.saturating_sub(now_s));
        if wait_s <= 0 {
            run_scheduled_action(shared, &mut state, action);
            continue;
        }

        match rx.recv_timeout(Duration::from_secs(u64::try_from(wait_s).unwrap_or(1))) {
            Ok(cmd) => {
                if !handle_command(shared, &mut state, rx, cmd) {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let mut slot = lock(&shared.tx);
    *slot = None;
}

pub(super) fn handle_startup_marker(
    shared: &SharedState,
    state: &mut WorkerState,
    marker: SessionMarker,
) {
    let key = secret_key(&marker.api_origin);
    let Some(read) = shared.gate.secret_read(&key) else {
        return;
    };
    match read {
        SecretReadResult::Found(raw_bytes) => {
            let bytes = flash_plugin_host::SecretBytes::from_vec(raw_bytes);
            if let Ok(session) = StoredSession::decode(&bytes) {
                let now_s = now_unix_s(&shared.clock);
                state.session = Some(session);
                state.marker = Some(marker);
                state.stale = true;
                state.reason = AccountReason::None;
                state.host_status = 0;
                state.next_read_at = now_s.saturating_add(ACCOUNT_START_DELAY_S);
                publish(shared, state, AccountState::SignedIn, 0);
            } else {
                warn!(target: "flash::cloud", "unparseable stored session deleted");
                let _ = shared.gate.secret_delete(&key);
                delete_marker(&shared.data_dir);
                state.reason = AccountReason::SecretStore;
                state.host_status = 0;
                publish(shared, state, AccountState::SignedOut, 0);
            }
        }
        SecretReadResult::NotFound => {
            delete_marker(&shared.data_dir);
            state.reason = AccountReason::None;
            state.host_status = 0;
            publish(shared, state, AccountState::SignedOut, 0);
        }
        SecretReadResult::Denied(os)
        | SecretReadResult::Failed(os)
        | SecretReadResult::TooLarge(os) => {
            // Keep the marker on disk so a locked keychain at login retries on the next start.
            state.reason = AccountReason::SecretStore;
            state.host_status = os;
            publish(shared, state, AccountState::SignedOut, 0);
        }
    }
}

/// Returns `false` when the worker should exit (`Close`).
pub(super) fn handle_command(
    shared: &SharedState,
    state: &mut WorkerState,
    rx: &mpsc::Receiver<Command>,
    cmd: Command,
) -> bool {
    match cmd {
        Command::Close => false,
        #[cfg(test)]
        Command::Wake => true,
        Command::SignIn => handle_sign_in(shared, state, rx),
        Command::SignOut => {
            handle_sign_out(shared, state);
            true
        }
        Command::Refresh => {
            handle_refresh(shared, state);
            true
        }
        Command::SettingsChanged {
            developer_mode,
            dev_origin,
            proxy_setting,
        } => {
            handle_settings_changed(shared, state, developer_mode, &dev_origin, proxy_setting);
            true
        }
        Command::SyncMarked => {
            if state.session.is_some() {
                state.sync_state.note_marked(now_unix_s(&shared.clock));
            }
            true
        }
        Command::SyncRequest(req) => {
            run_sync_op(shared, state, SyncWorkerOp::Request(req));
            true
        }
        Command::SyncResolveConflict { id, action } => {
            run_sync_op(shared, state, SyncWorkerOp::ResolveConflict { id, action });
            true
        }
        Command::SyncSettingsChanged => {
            if let Some(local) = lock(&shared.sync_local).clone()
                && let Some(op) = state.sync_state.on_settings_changed(&local)
                && state.session.is_some()
            {
                run_sync_op(shared, state, op);
            }
            true
        }
    }
}

pub(super) fn handle_refresh(shared: &SharedState, state: &mut WorkerState) {
    if state.session.is_none() {
        return;
    }
    let now_s = now_unix_s(&shared.clock);
    if !refresh_allowed(state.last_read_attempt_at, now_s)
        || state.rate_limited_until.is_some_and(|until| now_s < until)
    {
        publish(shared, state, AccountState::SignedIn, 0);
        return;
    }
    run_account_read(shared, state);
}

pub(super) fn handle_settings_changed(
    shared: &SharedState,
    state: &mut WorkerState,
    developer_mode: bool,
    dev_origin: &str,
    proxy_setting: ProxySetting,
) {
    state.proxy_setting = proxy_setting;
    let new_origins = active_origins(developer_mode, dev_origin);
    let new_api = new_origins.as_ref().map(|o| o.api.canonical());
    let old_api = state.origins.as_ref().map(|o| o.api.canonical());
    state.origins = new_origins;

    if new_api == old_api {
        return;
    }

    // Origin changed: cancel any pending sign-in and sign out in RAM without deleting the other
    // origin's secret or marker so switching back restores it.
    state.flow = None;
    clear_signed_in(shared, state, SyncReason::None, 0);
    state.reason = AccountReason::None;
    state.host_status = 0;

    if let Some(active) = &state.origins
        && let MarkerRead::Present(marker) = read_marker(&shared.data_dir)
        && marker.api_origin == active.api.canonical()
    {
        handle_startup_marker(shared, state, marker);
        return;
    }
    publish(shared, state, AccountState::SignedOut, 0);
}

pub(super) fn run_scheduled_action(
    shared: &SharedState,
    state: &mut WorkerState,
    action: ScheduledAction,
) {
    match action {
        ScheduledAction::Idle => {}
        ScheduledAction::ExpireCode => {
            state.flow = None;
            state.reason = AccountReason::CodeExpired;
            state.host_status = 0;
            publish(shared, state, AccountState::SignedOut, 0);
        }
        ScheduledAction::PollDevice => run_device_poll(shared, state),
        ScheduledAction::ReadAccount => run_account_read(shared, state),
        ScheduledAction::SyncPush => run_sync_op(shared, state, SyncWorkerOp::Cycle("push")),
    }
}
