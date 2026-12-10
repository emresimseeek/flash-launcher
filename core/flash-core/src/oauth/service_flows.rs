//! Authorization flow execution (code + PKCE, device flow), grant commit, and idle progress
//! evaluation for [`OAuthService`].

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use flash_http::{ProxyChoice, ProxySetting, ProxySettings, resolve_proxy_choice};
use tracing::{info, warn};

use crate::net::device_poll::{DevicePollAction, DevicePollSchedule};
use crate::sync::lock;

use super::authorize::{
    AUTHORIZE_TIMEOUT_S, build_authorize_url, strip_scheme, validate_verification_uri,
};
use super::callback::{CallbackOutcome, LoopbackListener};
use super::exchange::{
    DevicePollOutcome, OAuthTransport, TokenReply, exchange_code, poll_device_flow,
    resolve_device_url, resolve_revoke_url, resolve_token_url, revoke_token, start_device_flow,
    transport_target,
};
use super::grants::{GrantIndexEntry, client_fingerprint, save_index};
use super::outcome::{
    GrantError, OAUTH_FLAG_DEVELOPMENT_REGISTRATION, OAUTH_FLAG_DEVICE_FLOW,
    OAUTH_FLAG_SCOPES_PARTIAL, OAUTH_FLAG_THROUGH_FLASH_SERVER, OAUTH_FLAG_USER_CLIENT_ID,
    OAuthReason, OAuthState,
};
use super::pkce::{generate_grant_id, generate_pkce};
use super::registry::{ClientIdSource, FlowKind, Registration, registration_by_id};
use super::service::{
    AUTH_WAIT_SLICE_MS, AuthorizationProgress, CachedAccessToken, GrantSpec, OAuthService,
};
use super::store::{TokenValue, delete_token, write_token};

impl OAuthService {
    #[expect(
        clippy::too_many_arguments,
        reason = "authorize worker passes attempt sequence, registration, spec, client, and cancel channel"
    )]
    pub(super) fn run_authorize(
        &self,
        attempt_seq: u64,
        reg: &Registration,
        spec: &GrantSpec,
        client_id: &str,
        is_dev: bool,
        base_override: Option<&str>,
        cancel_rx: &Receiver<()>,
    ) {
        let outcome = if reg.flow == FlowKind::Device {
            self.run_device_flow(
                attempt_seq,
                reg,
                spec,
                client_id,
                is_dev,
                base_override,
                cancel_rx,
            )
        } else {
            self.run_code_flow(
                attempt_seq,
                reg,
                spec,
                client_id,
                is_dev,
                base_override,
                cancel_rx,
            )
        };

        let (was_active, is_latest) = {
            let mut st = lock(&self.state);
            let was_active = if st
                .active_auths
                .get(&spec.owner)
                .is_some_and(|a| a.attempt_seq == attempt_seq)
            {
                st.active_auths.remove(&spec.owner);
                true
            } else {
                false
            };
            let is_latest = st.latest_attempt_seq.get(&spec.owner).copied() == Some(attempt_seq);
            (was_active, is_latest)
        };
        if !is_latest {
            return;
        }
        if !was_active {
            self.publish_idle(&spec.owner, spec);
            return;
        }

        match outcome {
            Ok(reply) => {
                if let Err(err) =
                    self.commit_grant(reg, spec, client_id, is_dev, base_override, reply)
                {
                    self.publish_failure(&spec.owner, reg, &err);
                }
            }
            Err(None) => self.publish_idle(&spec.owner, spec),
            Err(Some(err)) => {
                self.publish_failure(&spec.owner, reg, &err);
            }
        }
    }

    fn publish_idle(&self, owner: &str, spec: &GrantSpec) {
        let mut st = lock(&self.state);
        let override_active = st.source_override.is_some();
        let snap = build_idle_progress(
            spec,
            st.index.find_by_owner(owner),
            override_active,
            0,
            (OAuthReason::None, 0),
        );
        st.snapshot_cell(owner).store(Arc::new(snap));
        drop(st);
        self.notify(owner);
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "code flow passes attempt sequence, registration, spec, client, and cancel channel"
    )]
    fn run_code_flow(
        &self,
        attempt_seq: u64,
        reg: &Registration,
        spec: &GrantSpec,
        client_id: &str,
        is_dev: bool,
        base_override: Option<&str>,
        cancel_rx: &Receiver<()>,
    ) -> Result<TokenReply, Option<GrantError>> {
        let pkce = generate_pkce().ok_or(Some(GrantError::Relay))?;
        let mut listener = LoopbackListener::bind(
            reg.redirect,
            reg.id,
            reg.display_name.to_owned(),
            pkce.state.clone(),
        )
        .map_err(Some)?;
        let redirect_uri = reg.redirect_uri_for_port(listener.port());
        let open_url = build_authorize_url(
            reg,
            spec.custom.as_ref(),
            base_override,
            client_id,
            &redirect_uri,
            &spec.scopes,
            &pkce,
        );
        let deadline_s = self.now_unix_s().saturating_add(AUTHORIZE_TIMEOUT_S);

        self.publish_in_browser(
            attempt_seq,
            reg,
            spec,
            client_id,
            is_dev,
            deadline_s,
            open_url,
        );
        let code = self.wait_for_callback(&mut listener, deadline_s, cancel_rx)?;
        listener.close();
        self.publish_finishing(attempt_seq, &spec.owner);

        let token_url = resolve_token_url(
            reg,
            spec.custom.as_ref(),
            spec.api_origin.as_ref(),
            base_override,
        )
        .map_err(Some)?;
        let allow_http = base_override.is_some()
            || (reg.is_relay() && spec.api_origin.as_ref().is_some_and(|o| o.scheme == "http"));
        let transport = self.build_transport(&token_url, allow_http).map_err(Some)?;
        let verifier = (reg.flow == FlowKind::CodePkce).then_some(pkce.code_verifier.as_str());
        exchange_code(
            transport.as_ref(),
            reg,
            &token_url,
            client_id,
            &code,
            &redirect_uri,
            verifier,
        )
        .map_err(Some)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "in-browser snapshot combines attempt guard, registration, spec, and open URL"
    )]
    fn publish_in_browser(
        &self,
        attempt_seq: u64,
        reg: &Registration,
        spec: &GrantSpec,
        client_id: &str,
        is_dev: bool,
        deadline_s: i64,
        open_url: String,
    ) {
        let snap = AuthorizationProgress {
            state: OAuthState::InBrowser,
            reason: OAuthReason::None,
            flags: base_flags(reg, spec, is_dev),
            host_status: 0,
            signed_in_at: 0,
            code_expires_at: deadline_s,
            provider_name: reg.display_name.to_owned(),
            open_url,
            shown_uri: String::new(),
            user_code: String::new(),
            setup_redirect_uri: setup_redirect_for(reg, spec),
            manage_url: reg.manage_url(Some(client_id)),
        };
        let published = {
            let mut st = lock(&self.state);
            if st
                .active_auths
                .get(&spec.owner)
                .is_some_and(|a| a.attempt_seq == attempt_seq)
            {
                st.snapshot_cell(&spec.owner).store(Arc::new(snap));
                true
            } else {
                false
            }
        };
        if published {
            self.notify(&spec.owner);
        }
    }

    fn publish_finishing(&self, attempt_seq: u64, owner: &str) {
        let published = {
            let mut st = lock(&self.state);
            if st
                .active_auths
                .get(owner)
                .is_some_and(|a| a.attempt_seq == attempt_seq)
            {
                let cell = st.snapshot_cell(owner);
                let mut finishing = (**cell.load()).clone();
                finishing.state = OAuthState::Finishing;
                finishing.open_url.clear();
                cell.store(Arc::new(finishing));
                true
            } else {
                false
            }
        };
        if published {
            self.notify(owner);
        }
    }

    fn wait_for_callback(
        &self,
        listener: &mut LoopbackListener,
        deadline_s: i64,
        cancel_rx: &Receiver<()>,
    ) -> Result<String, Option<GrantError>> {
        loop {
            if self.closing.load(Ordering::Acquire) || cancel_rx.try_recv().is_ok() {
                listener.close();
                return Err(None);
            }
            if self.now_unix_s() >= deadline_s {
                listener.close();
                return Err(Some(GrantError::TimedOut));
            }
            match listener
                .receiver()
                .recv_timeout(Duration::from_millis(AUTH_WAIT_SLICE_MS))
            {
                Ok(CallbackOutcome::Code(c)) => return Ok(c),
                Ok(CallbackOutcome::Error(err_code)) => {
                    listener.close();
                    if err_code == "access_denied" {
                        return Err(Some(GrantError::Declined));
                    }
                    return Err(Some(GrantError::Provider(err_code)));
                }
                Ok(CallbackOutcome::TooManyConnections)
                | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    listener.close();
                    return Err(Some(GrantError::Relay));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "device flow passes attempt sequence, registration, spec, client, and cancel channel"
    )]
    fn run_device_flow(
        &self,
        attempt_seq: u64,
        reg: &Registration,
        spec: &GrantSpec,
        client_id: &str,
        is_dev: bool,
        base_override: Option<&str>,
        cancel_rx: &Receiver<()>,
    ) -> Result<TokenReply, Option<GrantError>> {
        let device_url = resolve_device_url(reg, base_override);
        let allow_http = base_override.is_some();
        let transport = self
            .build_transport(&device_url, allow_http)
            .map_err(Some)?;
        let start = start_device_flow(
            transport.as_ref(),
            &device_url,
            client_id,
            &spec.scopes,
            reg.scope_separator,
        )
        .map_err(Some)?;

        if !validate_verification_uri(
            &start.verification_uri,
            reg.device_verification_host,
            allow_http,
        ) {
            return Err(Some(GrantError::Relay));
        }

        let now_s = self.now_unix_s();
        let mut schedule = DevicePollSchedule::start(now_s, start.interval, start.expires_in);
        let published = {
            let mut st = lock(&self.state);
            if st
                .active_auths
                .get(&spec.owner)
                .is_some_and(|a| a.attempt_seq == attempt_seq)
            {
                let snap = AuthorizationProgress {
                    state: OAuthState::CodeShown,
                    reason: OAuthReason::None,
                    flags: base_flags(reg, spec, is_dev),
                    host_status: 0,
                    signed_in_at: 0,
                    code_expires_at: schedule.expires_at,
                    provider_name: reg.display_name.to_owned(),
                    open_url: start.verification_uri.clone(),
                    shown_uri: strip_scheme(&start.verification_uri),
                    user_code: start.user_code.clone(),
                    setup_redirect_uri: String::new(),
                    manage_url: reg.manage_url(Some(client_id)),
                };
                st.snapshot_cell(&spec.owner).store(Arc::new(snap));
                true
            } else {
                false
            }
        };
        if published {
            self.notify(&spec.owner);
        }

        let token_url = resolve_token_url(reg, None, None, base_override).map_err(Some)?;
        loop {
            let poll_at = match schedule.next_action(self.now_unix_s()) {
                DevicePollAction::ExpireCode => return Err(Some(GrantError::CodeExpired)),
                DevicePollAction::PollAt(t) => t,
            };
            while self.now_unix_s() < poll_at {
                if self.closing.load(Ordering::Acquire) {
                    return Err(None);
                }
                match cancel_rx.recv_timeout(Duration::from_millis(AUTH_WAIT_SLICE_MS)) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => return Err(None),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
            }
            if self.closing.load(Ordering::Acquire) || cancel_rx.try_recv().is_ok() {
                return Err(None);
            }

            let poll_transport = self.build_transport(&token_url, allow_http).map_err(Some)?;
            let polled_at = self.now_unix_s();
            match poll_device_flow(
                poll_transport.as_ref(),
                reg,
                &token_url,
                client_id,
                &start.device_code,
            ) {
                DevicePollOutcome::Granted(reply) => return Ok(reply),
                DevicePollOutcome::Pending => schedule.on_pending(polled_at),
                DevicePollOutcome::SlowDown => schedule.on_slow_down(polled_at),
                DevicePollOutcome::RateLimited(retry_after) => {
                    schedule.on_rate_limited(polled_at, retry_after.as_deref());
                }
                DevicePollOutcome::Failed(GrantError::Offline) => {
                    schedule.on_transport_error(polled_at);
                }
                DevicePollOutcome::Failed(err) => return Err(Some(err)),
            }
        }
    }

    fn commit_grant(
        &self,
        reg: &Registration,
        spec: &GrantSpec,
        client_id: &str,
        is_dev: bool,
        base_override: Option<&str>,
        reply: TokenReply,
    ) -> Result<(), GrantError> {
        let host = self.host.as_ref().ok_or(GrantError::SecretStore(0))?;
        let grant_id = generate_grant_id().ok_or(GrantError::Relay)?;
        let stored_val = match &reply.refresh_token {
            Some(rt) => TokenValue::Refresh(flash_plugin_host::SecretString::from_text(rt)),
            None => TokenValue::LongLived(flash_plugin_host::SecretString::from_text(
                &reply.access_token,
            )),
        };

        let chunks = match write_token(host.as_ref(), &grant_id, &stored_val) {
            Ok(n) => n,
            Err(err) => {
                if let Some(revoke_url) = resolve_revoke_url(
                    reg,
                    spec.custom.as_ref(),
                    spec.api_origin.as_ref(),
                    base_override,
                ) && let Ok(t) = self.build_transport(&revoke_url, base_override.is_some())
                {
                    let (tok, is_rt) = match &stored_val {
                        TokenValue::Refresh(r) => (r.as_str(), true),
                        TokenValue::LongLived(l) => (l.as_str(), false),
                    };
                    let _ = revoke_token(t.as_ref(), reg, &revoke_url, tok, is_rt);
                }
                return Err(err);
            }
        };

        let now_s = self.now_unix_s();
        let sep = effective_sep(reg, spec);
        let requested_str = spec.scopes.join(sep);
        let granted_str = reply.scope.clone().unwrap_or_else(|| requested_str.clone());
        let scopes_partial = !scopes_cover(&granted_str, &spec.scopes, sep);
        let entry = GrantIndexEntry {
            id: grant_id.clone(),
            owner: spec.owner.clone(),
            registration: reg.id.to_owned(),
            client: client_fingerprint(client_id),
            scopes: granted_str.clone(),
            requested_scopes: requested_str,
            signed_in_at: now_s,
            removing: false,
            scopes_partial,
            development: is_dev,
        };
        let expires_at = reply
            .expires_in
            .map(|ttl| now_s.saturating_add(i64::try_from(ttl).unwrap_or(i64::MAX)));
        let cached = CachedAccessToken {
            access_token: reply.access_token,
            expires_at,
            scopes: split_scopes(&granted_str, sep),
            last_forced_refresh_at: None,
        };

        let old_ids = self.store_committed_entry(
            host.as_ref(),
            spec,
            &entry,
            cached,
            base_override.is_some(),
        )?;
        for oid in old_ids {
            let _ = delete_token(host.as_ref(), &oid);
        }

        info!(
            op = "exchange",
            registration = reg.id,
            chunks,
            "oauth grant stored"
        );
        self.notify(&spec.owner);
        Ok(())
    }

    fn store_committed_entry(
        &self,
        host: &dyn crate::cloud::HostServices,
        spec: &GrantSpec,
        entry: &GrantIndexEntry,
        cached: CachedAccessToken,
        override_active: bool,
    ) -> Result<Vec<String>, GrantError> {
        let grant_id = entry.id.clone();
        let mut st = lock(&self.state);
        let old: Vec<String> = st
            .index
            .grants
            .iter()
            .filter(|g| g.owner == spec.owner && g.id != grant_id)
            .map(|g| g.id.clone())
            .collect();
        for oid in &old {
            st.index.remove_by_id(oid);
            st.ram_cache.remove(oid);
        }
        if !st.index.upsert(entry.clone()) {
            let _ = delete_token(host, &grant_id);
            return Err(GrantError::SecretStore(0));
        }
        if save_index(&self.data_dir, &st.index).is_err() {
            st.index.remove_by_id(&grant_id);
            let _ = delete_token(host, &grant_id);
            return Err(GrantError::SecretStore(0));
        }
        st.ram_cache.insert(grant_id, cached);
        let snap = build_idle_progress(
            spec,
            Some(entry),
            override_active,
            0,
            (OAuthReason::None, 0),
        );
        st.snapshot_cell(&spec.owner).store(Arc::new(snap));
        Ok(old)
    }

    pub(super) fn publish_failure(&self, owner: &str, reg: &Registration, err: &GrantError) {
        let (reason, host_status) = err.to_reason();
        {
            let mut st = lock(&self.state);
            let cell = st.snapshot_cell(owner);
            let prev = (**cell.load()).clone();
            let snap = signed_out_progress(
                reg.display_name,
                reason,
                host_status,
                prev.flags & !OAUTH_FLAG_SCOPES_PARTIAL,
                prev.setup_redirect_uri,
                prev.manage_url,
            );
            cell.store(Arc::new(snap));
        }
        warn!(
            op = "authorize",
            registration = reg.id,
            reason = reason.as_str(),
            host_status,
            "oauth authorization ended with error"
        );
        self.notify(owner);
    }

    pub(super) fn build_transport(
        &self,
        url: &str,
        allow_loopback_http: bool,
    ) -> Result<Box<dyn OAuthTransport>, GrantError> {
        let (host, port, allow_http) = transport_target(url, allow_loopback_http)?;
        let proxy = self.read_proxy_choice(&host);
        (self.transport_builder)(vec![host], port, allow_http, proxy)
            .map_err(|e| GrantError::from_transport(&e))
    }

    fn read_proxy_choice(&self, host: &str) -> ProxyChoice {
        let Some(host_services) = self.host.as_ref() else {
            return ProxyChoice::Direct { auto_only: false };
        };
        let Ok(raw) = host_services.proxy_read() else {
            return ProxyChoice::Direct { auto_only: false };
        };
        let (settings, _) = ProxySettings::parse(&raw);
        resolve_proxy_choice(&ProxySetting::System, Some(&settings), host)
    }
}

pub(super) fn signed_out_progress(
    provider_name: &str,
    reason: OAuthReason,
    host_status: i32,
    flags: u32,
    setup_redirect_uri: String,
    manage_url: String,
) -> AuthorizationProgress {
    AuthorizationProgress {
        state: OAuthState::SignedOut,
        reason,
        flags,
        host_status,
        signed_in_at: 0,
        code_expires_at: 0,
        provider_name: provider_name.to_owned(),
        open_url: String::new(),
        shown_uri: String::new(),
        user_code: String::new(),
        setup_redirect_uri,
        manage_url,
    }
}

pub(super) fn build_idle_progress(
    spec: &GrantSpec,
    entry: Option<&GrantIndexEntry>,
    override_active: bool,
    extra_flags: u32,
    prev_reason: (OAuthReason, i32),
) -> AuthorizationProgress {
    let Some(reg) = registration_by_id(&spec.registration_id) else {
        return AuthorizationProgress {
            state: OAuthState::SignedOut,
            reason: OAuthReason::Unavailable,
            ..AuthorizationProgress::default()
        };
    };

    let (is_dev, client_id_opt, client_err) = match resolve_client_id(reg, spec, override_active) {
        Ok((cid, dev)) => (dev, Some(cid), None),
        Err(err) => (false, None, Some(err)),
    };

    let mut flags = base_flags(reg, spec, is_dev) | extra_flags;
    let setup_redirect_uri = setup_redirect_for(reg, spec);
    let manage_url = reg.manage_url(client_id_opt.as_deref());

    if let Some(grant) = entry {
        if grant.development {
            flags |= OAUTH_FLAG_DEVELOPMENT_REGISTRATION;
        }
        if grant.scopes_partial {
            flags |= OAUTH_FLAG_SCOPES_PARTIAL;
        }
        if let Some(err) = client_err {
            let (reason, host_status) = err.to_reason();
            return signed_out_progress(
                reg.display_name,
                reason,
                host_status,
                flags,
                setup_redirect_uri,
                manage_url,
            );
        }
        if let Some(ref cid) = client_id_opt
            && grant.client != client_fingerprint(cid)
        {
            return signed_out_progress(
                reg.display_name,
                OAuthReason::ClientIdChanged,
                0,
                flags,
                setup_redirect_uri,
                manage_url,
            );
        }
        if !scopes_cover(
            grant.effective_requested_scopes(),
            &spec.scopes,
            effective_sep(reg, spec),
        ) {
            return signed_out_progress(
                reg.display_name,
                OAuthReason::ScopesChanged,
                0,
                flags,
                setup_redirect_uri,
                manage_url,
            );
        }
        return AuthorizationProgress {
            state: OAuthState::SignedIn,
            reason: OAuthReason::None,
            flags,
            host_status: 0,
            signed_in_at: grant.signed_in_at,
            code_expires_at: 0,
            provider_name: reg.display_name.to_owned(),
            open_url: String::new(),
            shown_uri: String::new(),
            user_code: String::new(),
            setup_redirect_uri,
            manage_url,
        };
    }

    let (reason, host_status) = match client_err {
        Some(GrantError::Unavailable) => (OAuthReason::Unavailable, 0),
        Some(GrantError::ClientIdMissing) => (OAuthReason::ClientIdMissing, 0),
        _ => prev_reason,
    };
    signed_out_progress(
        reg.display_name,
        reason,
        host_status,
        flags,
        setup_redirect_uri,
        manage_url,
    )
}

pub(super) fn resolve_client_id(
    reg: &Registration,
    spec: &GrantSpec,
    override_active: bool,
) -> Result<(String, bool), GrantError> {
    match reg.client_id_source {
        ClientIdSource::Flash(_) => reg
            .resolve_flash_client_id(
                spec.developer_mode,
                spec.api_origin.is_some(),
                override_active,
            )
            .map(|(id, is_dev)| (id.to_owned(), is_dev))
            .ok_or(GrantError::Unavailable),
        ClientIdSource::UserSetting => {
            let cid = spec
                .user_client_id
                .as_deref()
                .map(str::trim)
                .filter(|s| is_valid_client_id(s))
                .ok_or(GrantError::ClientIdMissing)?;
            Ok((cid.to_owned(), false))
        }
        ClientIdSource::Custom => {
            if let Some(cid) = spec
                .user_client_id
                .as_deref()
                .map(str::trim)
                .filter(|s| is_valid_client_id(s))
            {
                return Ok((cid.to_owned(), false));
            }
            if let Some(cid) = spec
                .custom
                .as_ref()
                .and_then(|c| c.client_id.as_deref())
                .map(str::trim)
                .filter(|s| is_valid_client_id(s))
            {
                return Ok((cid.to_owned(), false));
            }
            Err(GrantError::ClientIdMissing)
        }
    }
}

fn is_valid_client_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| (0x21..=0x7E).contains(&b))
}

pub(super) fn base_flags(reg: &Registration, spec: &GrantSpec, is_dev: bool) -> u32 {
    let mut flags = 0u32;
    if is_dev {
        flags |= OAUTH_FLAG_DEVELOPMENT_REGISTRATION;
    }
    if reg.is_relay() {
        flags |= OAUTH_FLAG_THROUGH_FLASH_SERVER;
    }
    let uses_user_client_id = reg.client_id_source == ClientIdSource::UserSetting
        || (reg.client_id_source == ClientIdSource::Custom
            && spec
                .custom
                .as_ref()
                .is_none_or(|c| c.client_id.as_deref().unwrap_or("").is_empty()));
    if uses_user_client_id {
        flags |= OAUTH_FLAG_USER_CLIENT_ID;
    }
    if reg.flow == FlowKind::Device {
        flags |= OAUTH_FLAG_DEVICE_FLOW;
    }
    flags
}

pub(super) fn setup_redirect_for(reg: &Registration, spec: &GrantSpec) -> String {
    if base_flags(reg, spec, false) & OAUTH_FLAG_USER_CLIENT_ID != 0 {
        reg.setup_redirect_uri()
    } else {
        String::new()
    }
}

pub(super) fn effective_sep<'a>(reg: &'a Registration, spec: &'a GrantSpec) -> &'a str {
    spec.custom
        .as_ref()
        .map_or(reg.scope_separator, |c| c.scope_separator.as_str())
}

pub(super) fn split_scopes(raw: &str, sep: &str) -> Vec<String> {
    if raw.is_empty() {
        return Vec::new();
    }
    raw.split(sep)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(super) fn scopes_cover(granted_raw: &str, requested: &[String], sep: &str) -> bool {
    if requested.is_empty() {
        return true;
    }
    let granted = split_scopes(granted_raw, sep);
    requested.iter().all(|req| granted.iter().any(|g| g == req))
}
