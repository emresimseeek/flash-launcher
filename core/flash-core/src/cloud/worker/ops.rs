//! Networked cloud account operations: device sign-in, sign-out, account refresh, and sync bridge.

#[cfg(test)]
use std::sync::atomic::Ordering;
use std::sync::mpsc;

use flash_types::oauth::SLOW_DOWN_STEP_S;
use tracing::warn;

use crate::sync::lock;
use crate::sync_engine::SyncReason;
use crate::sync_engine::worker_glue::{SyncWorkerOp, sync_total_timeout};

use super::super::api::{
    self, AuthorizedError, PollOutcome, device_authorization, fetch_account, platform_client_id,
    poll_device_token, revoke_token,
};
use super::super::origin::CloudOrigins;
use super::super::schedule::{ACCOUNT_READ_PERIOD_S, backoff_poll_interval};
use super::super::session::{
    SessionMarker, StoredSession, delete_marker, secret_key, write_marker_atomic,
};
use super::super::{AccountReason, AccountState, DeviceFlow, HostStatus, SecretReadResult};
use super::state::{
    WorkerState, build_transport, clear_signed_in, compute_and_persist_notices, now_unix_s, publish,
};
use super::{Command, SharedState};

/// Returns `false` if a queued `Close` arrived while `device_authorization` was in flight.
pub(super) fn handle_sign_in(
    shared: &SharedState,
    state: &mut WorkerState,
    rx: &mpsc::Receiver<Command>,
) -> bool {
    if state.flow.is_some() || state.session.is_some() {
        return true;
    }
    let Some(origins) = state.origins.clone() else {
        return true;
    };
    let Some(client_id) = platform_client_id() else {
        return true;
    };
    state.reason = AccountReason::None;
    state.host_status = 0;
    publish(shared, state, AccountState::Starting, 0);

    let Some(transport) = build_transport(shared, &state.proxy_setting, &origins) else {
        state.reason = AccountReason::Server;
        publish(shared, state, AccountState::SignedOut, 0);
        return true;
    };
    let result = device_authorization(transport.as_ref(), &origins, client_id);
    drop(transport);
    if shared.gate.is_closing() {
        return false;
    }
    // Check whether SignOut or Close arrived while `device_authorization` was in flight so we
    // never flash `AwaitingApproval` (or auto-open the browser) after a cancel.
    while let Ok(queued) = rx.try_recv() {
        match queued {
            Command::Close => return false,
            Command::SignOut => {
                state.reason = AccountReason::None;
                state.host_status = 0;
                publish(shared, state, AccountState::SignedOut, 0);
                return true;
            }
            other => state.pending_cmds.push_back(other),
        }
    }
    match result {
        Ok(auth) => {
            let now_s = now_unix_s(&shared.clock);
            let expires_at = now_s.saturating_add(i64::try_from(auth.expires_in_s).unwrap_or(600));
            let next_poll_at = now_s.saturating_add(i64::try_from(auth.interval_s).unwrap_or(5));
            state.flow = Some(DeviceFlow {
                device_code: auth.device_code,
                user_code: auth.user_code,
                verification_uri: auth.verification_uri,
                verification_uri_complete: auth.verification_uri_complete.unwrap_or_default(),
                expires_at,
                interval_s: auth.interval_s,
                next_poll_at,
                api_origin: origins.api.canonical(),
            });
            state.reason = AccountReason::None;
            publish(shared, state, AccountState::AwaitingApproval, 0);
        }
        Err(reason) => {
            state.reason = reason;
            publish(shared, state, AccountState::SignedOut, 0);
        }
    }
    true
}

pub(super) fn handle_sign_out(shared: &SharedState, state: &mut WorkerState) {
    if state.flow.take().is_some() {
        state.reason = AccountReason::None;
        state.host_status = 0;
        publish(shared, state, AccountState::SignedOut, 0);
        return;
    }
    let Some(origins) = state.origins.clone() else {
        clear_signed_in(shared, state, SyncReason::None, 0);
        publish(shared, state, AccountState::SignedOut, 0);
        return;
    };
    if state.session.is_none() {
        return;
    }
    state.reason = AccountReason::None;
    state.host_status = 0;
    publish(shared, state, AccountState::SigningOut, 0);

    let key = secret_key(&origins.api.canonical());
    let stored_refresh = match shared.gate.secret_read(&key) {
        Some(SecretReadResult::Found(raw_bytes)) => {
            let bytes = flash_plugin_host::SecretBytes::from_vec(raw_bytes);
            StoredSession::decode(&bytes).ok().map(|s| s.refresh_token)
        }
        None => return,
        _ => None,
    };
    delete_marker(&shared.data_dir);

    let revoked = if let (Some(rt), Some(client_id)) = (stored_refresh, platform_client_id())
        && let Some(transport) = build_transport(shared, &state.proxy_setting, &origins)
    {
        let ok = revoke_token(transport.as_ref(), &origins, &rt, client_id);
        drop(transport);
        ok
    } else {
        false
    };
    let _ = shared.gate.secret_delete(&key);
    clear_signed_in(shared, state, SyncReason::None, 0);
    state.reason = if revoked {
        AccountReason::None
    } else {
        AccountReason::SignOutUnreached
    };
    publish(shared, state, AccountState::SignedOut, 0);
}

pub(super) fn run_sync_op(shared: &SharedState, state: &mut WorkerState, op: SyncWorkerOp) {
    let Some(local) = lock(&shared.sync_local).clone() else {
        return;
    };
    let Some(origins) = state.origins.clone() else {
        return;
    };
    let Some(client_id) = platform_client_id() else {
        return;
    };
    let Some(mut session) = state.session.clone() else {
        return;
    };
    let Some(proxy) = shared
        .gate
        .read_proxy(&state.proxy_setting, &origins.api.host)
    else {
        return;
    };
    let Ok(transport) =
        shared
            .transport
            .build_with_total_timeout(&origins.api, proxy, sync_total_timeout())
    else {
        return;
    };
    let now_s = now_unix_s(&shared.clock);
    let key = secret_key(&origins.api.canonical());
    let res = state.sync_state.execute(
        &local,
        transport.as_ref(),
        &origins,
        client_id,
        now_s,
        &mut session,
        |updated| {
            let encoded = updated.encode().map_err(|_| (HostStatus::TooLarge, 0))?;
            shared
                .gate
                .secret_write(&key, &encoded)
                .unwrap_or(Err((HostStatus::Failed, 0)))
        },
        op,
    );
    drop(transport);
    if shared.gate.is_closing() {
        return;
    }
    match res {
        Ok(ran) => {
            state.session = Some(session);
            if ran {
                shared.gate.emit_sync_changed();
            }
        }
        Err(AuthorizedError::SessionEnded) => {
            let _ = shared.gate.secret_delete(&key);
            delete_marker(&shared.data_dir);
            clear_signed_in(shared, state, SyncReason::SessionEnded, 0);
            state.reason = AccountReason::SessionEnded;
            state.host_status = 0;
            publish(shared, state, AccountState::SignedOut, 0);
        }
        Err(AuthorizedError::SecretStore(os_status)) => {
            delete_marker(&shared.data_dir);
            clear_signed_in(shared, state, SyncReason::SecretStore, os_status);
            state.reason = AccountReason::SecretStore;
            state.host_status = os_status;
            publish(shared, state, AccountState::SignedOut, 0);
        }
        Err(AuthorizedError::RateLimited(_) | AuthorizedError::Reason(_)) => {
            state.session = Some(session);
            shared.gate.emit_sync_changed();
        }
    }
}

pub(super) fn run_device_poll(shared: &SharedState, state: &mut WorkerState) {
    let Some(origins) = state.origins.clone() else {
        state.flow = None;
        publish(shared, state, AccountState::SignedOut, 0);
        return;
    };
    let Some(client_id) = platform_client_id() else {
        return;
    };
    let Some(device_code) = state.flow.as_ref().map(|f| f.device_code.clone()) else {
        return;
    };
    let Some(transport) = build_transport(shared, &state.proxy_setting, &origins) else {
        return;
    };
    let outcome = poll_device_token(transport.as_ref(), &origins, &device_code, client_id);
    if shared.gate.is_closing() {
        return;
    }
    match outcome {
        PollOutcome::Approved(tokens) => {
            handle_approved_tokens(shared, state, &origins, transport, tokens);
        }
        PollOutcome::Pending => {
            let now_s = now_unix_s(&shared.clock);
            if let Some(flow) = state.flow.as_mut() {
                flow.next_poll_at =
                    now_s.saturating_add(i64::try_from(flow.interval_s).unwrap_or(5));
            }
            if state.reason != AccountReason::None {
                state.reason = AccountReason::None;
                publish(shared, state, AccountState::AwaitingApproval, 0);
            }
        }
        PollOutcome::SlowDown => {
            let now_s = now_unix_s(&shared.clock);
            if let Some(flow) = state.flow.as_mut() {
                flow.interval_s = flow.interval_s.saturating_add(SLOW_DOWN_STEP_S);
                flow.next_poll_at =
                    now_s.saturating_add(i64::try_from(flow.interval_s).unwrap_or(10));
            }
        }
        PollOutcome::RetryAfter(secs) => {
            let now_s = now_unix_s(&shared.clock);
            if let Some(flow) = state.flow.as_mut() {
                let wait = flow.interval_s.max(secs);
                flow.next_poll_at = now_s.saturating_add(i64::try_from(wait).unwrap_or(60));
            }
        }
        PollOutcome::Transient(reason) => {
            let now_s = now_unix_s(&shared.clock);
            if let Some(flow) = state.flow.as_mut() {
                flow.interval_s = backoff_poll_interval(flow.interval_s);
                flow.next_poll_at =
                    now_s.saturating_add(i64::try_from(flow.interval_s).unwrap_or(60));
            }
            state.reason = reason;
            publish(shared, state, AccountState::AwaitingApproval, 0);
        }
        PollOutcome::Terminal(reason) => {
            state.flow = None;
            state.reason = reason;
            state.host_status = 0;
            publish(shared, state, AccountState::SignedOut, 0);
        }
    }
    #[cfg(test)]
    shared.completed_polls.fetch_add(1, Ordering::AcqRel);
}

pub(super) fn handle_approved_tokens(
    shared: &SharedState,
    state: &mut WorkerState,
    origins: &CloudOrigins,
    transport: Box<dyn api::CloudTransport>,
    tokens: api::ValidatedTokens,
) {
    let Some(client_id) = platform_client_id() else {
        return;
    };
    let now_s = now_unix_s(&shared.clock);
    let Some(refresh_token) = tokens.refresh_token else {
        state.flow = None;
        state.reason = AccountReason::Server;
        publish(shared, state, AccountState::SignedOut, 0);
        return;
    };
    let expires_at = now_s.saturating_add(i64::try_from(tokens.expires_in_s).unwrap_or(3600));
    let session = StoredSession::new(
        refresh_token.clone().into(),
        tokens.access_token.into(),
        expires_at,
        String::new(),
    );
    let key = secret_key(&origins.api.canonical());
    let Ok(encoded) = session.encode() else {
        let _ = revoke_token(transport.as_ref(), origins, &refresh_token, client_id);
        state.flow = None;
        state.reason = AccountReason::SecretStore;
        publish(shared, state, AccountState::SignedOut, 0);
        return;
    };
    let Some(write_res) = shared.gate.secret_write(&key, &encoded) else {
        return;
    };
    if let Err((_, os_status)) = write_res {
        let _ = revoke_token(transport.as_ref(), origins, &refresh_token, client_id);
        state.flow = None;
        state.reason = AccountReason::SecretStore;
        state.host_status = os_status;
        publish(shared, state, AccountState::SignedOut, 0);
        return;
    }
    drop(transport);
    let marker = SessionMarker::new(origins.api.canonical());
    if write_marker_atomic(&shared.data_dir, &marker).is_err() {
        warn!(target: "flash::cloud", "failed to write cloud marker after sign-in");
    }
    state.flow = None;
    state.session = Some(session);
    state.marker = Some(marker);
    state.stale = true;
    state.reason = AccountReason::None;
    state.host_status = 0;
    state.next_read_at = now_s.saturating_add(ACCOUNT_READ_PERIOD_S);
    publish(shared, state, AccountState::SignedIn, 0);
    run_account_read(shared, state);
}

pub(super) fn run_account_read(shared: &SharedState, state: &mut WorkerState) {
    let Some(origins) = state.origins.clone() else {
        return;
    };
    let Some(client_id) = platform_client_id() else {
        return;
    };
    let Some(mut session) = state.session.clone() else {
        return;
    };
    let now_s = now_unix_s(&shared.clock);
    state.last_read_attempt_at = Some(now_s);

    let Some(transport) = build_transport(shared, &state.proxy_setting, &origins) else {
        state.stale = true;
        state.reason = AccountReason::Server;
        state.next_read_at = now_s.saturating_add(ACCOUNT_READ_PERIOD_S);
        publish(shared, state, AccountState::SignedIn, 0);
        return;
    };

    let key = secret_key(&origins.api.canonical());
    let prev_email = session.email.clone();
    let ctx = api::AuthorizedContext {
        transport: transport.as_ref(),
        origins: &origins,
        client_id,
        now_s,
    };
    let result = fetch_account(&ctx, &mut session, |updated| {
        let encoded = updated.encode().map_err(|_| (HostStatus::TooLarge, 0))?;
        shared
            .gate
            .secret_write(&key, &encoded)
            .unwrap_or(Err((HostStatus::Failed, 0)))
    });
    drop(transport);
    if shared.gate.is_closing() {
        return;
    }

    match result {
        Ok(account) => {
            if account.email != prev_email {
                session.email.clone_from(&account.email);
                if let Ok(encoded) = session.encode() {
                    let _ = shared.gate.secret_write(&key, &encoded);
                }
            }
            state.session = Some(session);
            let notices = compute_and_persist_notices(shared, state, &account);
            state.last_account = Some(account);
            state.last_checked_at = now_s;
            state.rate_limited_until = None;
            state.stale = false;
            state.reason = AccountReason::None;
            state.host_status = 0;
            state.next_read_at = now_s.saturating_add(ACCOUNT_READ_PERIOD_S);
            publish(shared, state, AccountState::SignedIn, notices);
            if let Some(local) = lock(&shared.sync_local).clone()
                && let Some(acct) = state.last_account.as_ref()
                && state
                    .sync_state
                    .should_cycle_after_account_read(&local, acct)
            {
                run_sync_op(shared, state, SyncWorkerOp::Cycle("account_read"));
            }
        }
        Err(AuthorizedError::SessionEnded) => {
            let _ = shared.gate.secret_delete(&key);
            delete_marker(&shared.data_dir);
            clear_signed_in(shared, state, SyncReason::SessionEnded, 0);
            state.reason = AccountReason::SessionEnded;
            state.host_status = 0;
            publish(shared, state, AccountState::SignedOut, 0);
        }
        Err(AuthorizedError::SecretStore(os_status)) => {
            delete_marker(&shared.data_dir);
            clear_signed_in(shared, state, SyncReason::SecretStore, os_status);
            state.reason = AccountReason::SecretStore;
            state.host_status = os_status;
            publish(shared, state, AccountState::SignedOut, 0);
        }
        Err(AuthorizedError::RateLimited(retry_after_s)) => {
            state.session = Some(session);
            state.stale = true;
            state.reason = AccountReason::RateLimited;
            state.rate_limited_until = retry_after_s
                .and_then(|s| i64::try_from(s).ok())
                .map(|s| now_s.saturating_add(s));
            let wait = retry_after_s
                .and_then(|s| i64::try_from(s).ok())
                .map_or(ACCOUNT_READ_PERIOD_S, |s| s.max(ACCOUNT_READ_PERIOD_S));
            state.next_read_at = now_s.saturating_add(wait);
            publish(shared, state, AccountState::SignedIn, 0);
        }
        Err(AuthorizedError::Reason(reason)) => {
            state.session = Some(session);
            state.stale = true;
            state.reason = reason;
            state.next_read_at = now_s.saturating_add(ACCOUNT_READ_PERIOD_S);
            publish(shared, state, AccountState::SignedIn, 0);
        }
    }
}
