//! Cloud OAuth and `/v1/account` protocol calls, token validation, and refresh rotation.

use std::time::Instant;

use flash_http::{
    FirstPartyClient, FirstPartyConfig, FirstPartyError, FirstPartyResponse, HttpTimeouts,
    ProxyChoice,
};
use flash_types::account::Account;
use flash_types::oauth::{
    CLIENT_ID_LINUX, CLIENT_ID_MAC, CLIENT_ID_WINDOWS, DEVICE_CODE_GRANT,
    DeviceAuthorizationResponse, FIELD_CLIENT_ID, FIELD_DEVICE_CODE, FIELD_GRANT_TYPE,
    FIELD_REFRESH_TOKEN, FIELD_TOKEN, FIELD_TOKEN_TYPE_HINT, HINT_REFRESH_TOKEN, OAuthError,
    OAuthErrorCode, REFRESH_TOKEN_GRANT, TOKEN_TYPE_BEARER, TokenResponse,
};
use flash_types::{ErrorBody, ErrorCode};
use tracing::{info, warn};

use super::origin::{CloudOrigins, Origin};
use super::schedule::{
    ACCESS_TOKEN_DEFAULT_S, clamp_device_expires, clamp_poll_interval, needs_proactive_refresh,
    parse_retry_after,
};
use super::session::{StoredSession, is_valid_token_text, is_valid_user_code};
use super::{AccountReason, HostStatus};

/// Maximum response body size read from any cloud API endpoint (64 KiB).
pub const CLOUD_REPLY_BODY_BYTES: usize = 64 * 1024;

/// Returns this OS's OAuth `client_id`, or `None` on unsupported targets.
#[must_use]
pub const fn platform_client_id() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some(CLIENT_ID_MAC)
    } else if cfg!(target_os = "windows") {
        Some(CLIENT_ID_WINDOWS)
    } else if cfg!(target_os = "linux") {
        Some(CLIENT_ID_LINUX)
    } else {
        None
    }
}

/// Transport seam for cloud API requests (real [`FirstPartyClient`] in production; scripted double
/// in unit tests).
pub trait CloudTransport: Send {
    /// Sends `GET` to `url` with optional Bearer token.
    fn get(
        &self,
        url: &str,
        bearer: Option<&str>,
        max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError>;

    /// Sends `POST` with `application/x-www-form-urlencoded` body.
    fn post_form(
        &self,
        url: &str,
        fields: &[(&str, &str)],
        bearer: Option<&str>,
        max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError>;

    /// Sends `POST` with an `application/json` body.
    fn post_json(
        &self,
        _url: &str,
        _body: &[u8],
        _bearer: Option<&str>,
        _max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        Err(FirstPartyError::Server("post_json unsupported"))
    }

    /// Sends `DELETE` with optional Bearer token.
    fn delete(
        &self,
        _url: &str,
        _bearer: Option<&str>,
        _max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        Err(FirstPartyError::Server("delete unsupported"))
    }
}

/// Builds a fresh [`CloudTransport`] for one network operation; dropped when the operation ends.
pub trait CloudTransportFactory: Send + Sync {
    /// Constructs a transport bound to `api_origin` and `proxy`.
    fn build(
        &self,
        api_origin: &Origin,
        proxy: ProxyChoice,
    ) -> Result<Box<dyn CloudTransport>, FirstPartyError>;

    /// Constructs a transport with a custom total-request timeout (used by sync operations).
    fn build_with_total_timeout(
        &self,
        api_origin: &Origin,
        proxy: ProxyChoice,
        _total_timeout: std::time::Duration,
    ) -> Result<Box<dyn CloudTransport>, FirstPartyError> {
        self.build(api_origin, proxy)
    }
}

/// Production [`CloudTransport`] backed by `flash-http`'s [`FirstPartyClient`].
pub struct RealCloudTransport {
    client: FirstPartyClient,
}

impl CloudTransport for RealCloudTransport {
    fn get(
        &self,
        url: &str,
        bearer: Option<&str>,
        max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        self.client.get(url, bearer, max_body_bytes)
    }

    fn post_form(
        &self,
        url: &str,
        fields: &[(&str, &str)],
        bearer: Option<&str>,
        max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        self.client.post_form(url, fields, bearer, max_body_bytes)
    }

    fn post_json(
        &self,
        url: &str,
        body: &[u8],
        bearer: Option<&str>,
        max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        self.client.post_json(url, body, bearer, max_body_bytes)
    }

    fn delete(
        &self,
        url: &str,
        bearer: Option<&str>,
        max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        self.client.delete(url, bearer, max_body_bytes)
    }
}

/// Production factory building a fresh [`FirstPartyClient`] per operation.
pub struct RealCloudTransportFactory {
    user_agent: String,
    timeouts: HttpTimeouts,
}

impl RealCloudTransportFactory {
    /// Creates a factory with `User-Agent: Flash/<version>` and default timeouts.
    #[must_use]
    pub fn new(flash_version: &str) -> Self {
        Self {
            user_agent: format!("Flash/{flash_version}"),
            timeouts: HttpTimeouts::default(),
        }
    }
}

impl CloudTransportFactory for RealCloudTransportFactory {
    fn build(
        &self,
        api_origin: &Origin,
        proxy: ProxyChoice,
    ) -> Result<Box<dyn CloudTransport>, FirstPartyError> {
        self.build_with_total_timeout(api_origin, proxy, self.timeouts.total)
    }

    fn build_with_total_timeout(
        &self,
        api_origin: &Origin,
        proxy: ProxyChoice,
        total_timeout: std::time::Duration,
    ) -> Result<Box<dyn CloudTransport>, FirstPartyError> {
        let mut timeouts = self.timeouts;
        timeouts.total = total_timeout;
        let client = FirstPartyClient::new(FirstPartyConfig {
            hosts: vec![api_origin.host.clone()],
            allowed_port: Some(api_origin.port),
            allow_loopback_http: api_origin.scheme == "http",
            proxy,
            user_agent: self.user_agent.clone(),
            timeouts,
        })?;
        Ok(Box::new(RealCloudTransport { client }))
    }
}

/// Validated device-authorization start response.
#[derive(Clone, PartialEq, Eq)]
pub struct ValidatedDeviceAuth {
    /// Opaque device code (RAM only, never shown or logged).
    pub device_code: String,
    /// User-visible code for browser confirmation.
    pub user_code: String,
    /// Validated verification page URL on the active site origin.
    pub verification_uri: String,
    /// Optional validated verification URL with pre-filled code on the active site origin.
    pub verification_uri_complete: Option<String>,
    /// Clamped expiry duration in seconds.
    pub expires_in_s: u64,
    /// Clamped initial poll interval in seconds.
    pub interval_s: u64,
}

impl std::fmt::Debug for ValidatedDeviceAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ValidatedDeviceAuth")
            .field("device_code", &"***")
            .field("user_code", &"***")
            .field("expires_in_s", &self.expires_in_s)
            .field("interval_s", &self.interval_s)
            .finish_non_exhaustive()
    }
}

/// Validated bearer token pair from `/oauth/token`.
#[derive(Clone, PartialEq, Eq)]
pub struct ValidatedTokens {
    /// Validated OAuth access token.
    pub access_token: String,
    /// Optional rotated OAuth refresh token.
    pub refresh_token: Option<String>,
    /// Access token lifetime in seconds.
    pub expires_in_s: u64,
}

impl std::fmt::Debug for ValidatedTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ValidatedTokens")
            .field("access_token", &"***")
            .field("refresh_token", &"***")
            .field("expires_in_s", &self.expires_in_s)
            .finish()
    }
}

/// Outcome of one device-code poll against `POST /oauth/token`.
#[derive(Debug, PartialEq, Eq)]
pub enum PollOutcome {
    /// Approved: token pair received and validated.
    Approved(ValidatedTokens),
    /// User has not approved yet.
    Pending,
    /// Server requested increasing the poll interval by 5 s.
    SlowDown,
    /// Server asked to wait at least `retry_after_s` (429 or 503 with `retry-after`).
    RetryAfter(u64),
    /// Transient transport/5xx failure: keep polling with doubled interval and show `reason`.
    Transient(AccountReason),
    /// Terminal failure: stop polling and return to signed out with `reason`.
    Terminal(AccountReason),
}

/// Maps a transport error to an [`AccountReason`].
#[must_use]
pub fn map_transport_error(err: &FirstPartyError) -> AccountReason {
    match err {
        FirstPartyError::Offline => AccountReason::Offline,
        FirstPartyError::Proxy => AccountReason::Proxy,
        FirstPartyError::ProxyAutoUnsupported => AccountReason::ProxyAutoUnsupported,
        FirstPartyError::Tls => AccountReason::Tls,
        FirstPartyError::Server(_) => AccountReason::Server,
    }
}

/// Starts a device authorization flow (`POST <api>/oauth/device_authorization`).
pub fn device_authorization(
    transport: &dyn CloudTransport,
    origins: &CloudOrigins,
    client_id: &str,
) -> Result<ValidatedDeviceAuth, AccountReason> {
    let url = format!("{}/oauth/device_authorization", origins.api.canonical());
    let started = Instant::now();
    let resp = match transport.post_form(
        &url,
        &[(FIELD_CLIENT_ID, client_id)],
        None,
        CLOUD_REPLY_BODY_BYTES,
    ) {
        Ok(r) => r,
        Err(err) => {
            let reason = map_transport_error(&err);
            warn!(target: "flash::cloud", op = "device_start", reason = ?reason, elapsed_ms = started.elapsed().as_millis(), "cloud request failed");
            return Err(reason);
        }
    };
    info!(target: "flash::cloud", op = "device_start", status = resp.status, elapsed_ms = started.elapsed().as_millis(), "cloud response");
    if resp.status == 429 {
        return Err(AccountReason::RateLimited);
    }
    if resp.status == 400 {
        log_oauth_error("device_start", &resp.body);
        return Err(AccountReason::Server);
    }
    if resp.status != 200 {
        return Err(AccountReason::Server);
    }
    let decoded: DeviceAuthorizationResponse =
        serde_json::from_slice(&resp.body).map_err(|_| AccountReason::Server)?;
    validate_device_auth(decoded, &origins.site)
}

fn validate_device_auth(
    raw: DeviceAuthorizationResponse,
    site_origin: &Origin,
) -> Result<ValidatedDeviceAuth, AccountReason> {
    if !is_valid_token_text(&raw.device_code) || !is_valid_user_code(&raw.user_code) {
        return Err(AccountReason::Server);
    }
    if !site_origin.matches_url(&raw.verification_uri) {
        warn!(target: "flash::cloud", op = "device_start", "verification_uri origin mismatch");
        return Err(AccountReason::Server);
    }
    if let Some(complete) = &raw.verification_uri_complete
        && !site_origin.matches_url(complete)
    {
        warn!(target: "flash::cloud", op = "device_start", "verification_uri_complete origin mismatch");
        return Err(AccountReason::Server);
    }
    Ok(ValidatedDeviceAuth {
        device_code: raw.device_code,
        user_code: raw.user_code,
        verification_uri: raw.verification_uri,
        verification_uri_complete: raw.verification_uri_complete,
        expires_in_s: clamp_device_expires(raw.expires_in),
        interval_s: clamp_poll_interval(raw.interval),
    })
}

/// Polls `POST <api>/oauth/token` for an active device code.
pub fn poll_device_token(
    transport: &dyn CloudTransport,
    origins: &CloudOrigins,
    device_code: &str,
    client_id: &str,
) -> PollOutcome {
    let url = format!("{}/oauth/token", origins.api.canonical());
    let fields = [
        (FIELD_GRANT_TYPE, DEVICE_CODE_GRANT),
        (FIELD_DEVICE_CODE, device_code),
        (FIELD_CLIENT_ID, client_id),
    ];
    let started = Instant::now();
    let resp = match transport.post_form(&url, &fields, None, CLOUD_REPLY_BODY_BYTES) {
        Ok(r) => r,
        Err(err) => {
            let reason = map_transport_error(&err);
            warn!(target: "flash::cloud", op = "poll", reason = ?reason, elapsed_ms = started.elapsed().as_millis(), "cloud poll transport error");
            return PollOutcome::Transient(reason);
        }
    };
    info!(target: "flash::cloud", op = "poll", status = resp.status, elapsed_ms = started.elapsed().as_millis(), "cloud poll response");
    match resp.status {
        200 => match parse_token_response(&resp.body, true) {
            Ok(tokens) => PollOutcome::Approved(tokens),
            Err(reason) => PollOutcome::Terminal(reason),
        },
        400 => classify_device_poll_oauth_error(&resp.body),
        429 | 503 => {
            if let Some(secs) = resp.header("retry-after").and_then(parse_retry_after) {
                PollOutcome::RetryAfter(secs)
            } else {
                PollOutcome::Transient(AccountReason::Server)
            }
        }
        500..=599 => PollOutcome::Transient(AccountReason::Server),
        _ => PollOutcome::Terminal(AccountReason::Server),
    }
}

fn classify_device_poll_oauth_error(body: &[u8]) -> PollOutcome {
    let Ok(err) = serde_json::from_slice::<OAuthError>(body) else {
        return PollOutcome::Terminal(AccountReason::Server);
    };
    match err.error {
        OAuthErrorCode::AuthorizationPending => PollOutcome::Pending,
        OAuthErrorCode::SlowDown => PollOutcome::SlowDown,
        OAuthErrorCode::AccessDenied => PollOutcome::Terminal(AccountReason::Declined),
        OAuthErrorCode::ExpiredToken => PollOutcome::Terminal(AccountReason::CodeExpired),
        other => {
            warn!(target: "flash::cloud", op = "poll", oauth_error = other.as_str(), "terminal oauth poll error");
            PollOutcome::Terminal(AccountReason::Server)
        }
    }
}

/// Outcome of a refresh-token exchange.
#[derive(Debug, PartialEq, Eq)]
pub enum RefreshOutcome {
    /// New token pair received.
    Ok(ValidatedTokens),
    /// Server rejected the refresh token (`invalid_grant`): session has ended.
    SessionEnded,
    /// Temporary or server error; stay signed in and retry later.
    Failed(AccountReason),
}

/// Exchanges `refresh_token` at `POST <api>/oauth/token`, retrying once immediately on transport
/// failure or 5xx to stay within the server's 30 s rotation grace window.
pub fn refresh_tokens(
    transport: &dyn CloudTransport,
    origins: &CloudOrigins,
    refresh_token: &str,
    client_id: &str,
) -> RefreshOutcome {
    for attempt in 0..2 {
        match refresh_once(transport, origins, refresh_token, client_id) {
            RefreshAttempt::Done(outcome) => return outcome,
            RefreshAttempt::Retryable(reason) => {
                if attempt == 1 {
                    return RefreshOutcome::Failed(reason);
                }
                info!(target: "flash::cloud", op = "refresh", reason = ?reason, "retrying refresh once immediately");
            }
        }
    }
    RefreshOutcome::Failed(AccountReason::Server)
}

enum RefreshAttempt {
    Done(RefreshOutcome),
    Retryable(AccountReason),
}

fn refresh_once(
    transport: &dyn CloudTransport,
    origins: &CloudOrigins,
    refresh_token: &str,
    client_id: &str,
) -> RefreshAttempt {
    let url = format!("{}/oauth/token", origins.api.canonical());
    let fields = [
        (FIELD_GRANT_TYPE, REFRESH_TOKEN_GRANT),
        (FIELD_REFRESH_TOKEN, refresh_token),
        (FIELD_CLIENT_ID, client_id),
    ];
    let started = Instant::now();
    let resp = match transport.post_form(&url, &fields, None, CLOUD_REPLY_BODY_BYTES) {
        Ok(r) => r,
        Err(err) => {
            let reason = map_transport_error(&err);
            warn!(target: "flash::cloud", op = "refresh", reason = ?reason, elapsed_ms = started.elapsed().as_millis(), "cloud refresh transport error");
            return RefreshAttempt::Retryable(reason);
        }
    };
    info!(target: "flash::cloud", op = "refresh", status = resp.status, elapsed_ms = started.elapsed().as_millis(), "cloud refresh response");
    match resp.status {
        200 => match parse_token_response(&resp.body, false) {
            Ok(tokens) => RefreshAttempt::Done(RefreshOutcome::Ok(tokens)),
            Err(reason) => RefreshAttempt::Done(RefreshOutcome::Failed(reason)),
        },
        400 => {
            let Ok(err) = serde_json::from_slice::<OAuthError>(&resp.body) else {
                return RefreshAttempt::Done(RefreshOutcome::Failed(AccountReason::Server));
            };
            if err.error == OAuthErrorCode::InvalidGrant {
                info!(target: "flash::cloud", op = "refresh", oauth_error = "invalid_grant", "session ended on server");
                return RefreshAttempt::Done(RefreshOutcome::SessionEnded);
            }
            warn!(target: "flash::cloud", op = "refresh", oauth_error = err.error.as_str(), "oauth refresh error");
            RefreshAttempt::Done(RefreshOutcome::Failed(AccountReason::Server))
        }
        429 => RefreshAttempt::Done(RefreshOutcome::Failed(AccountReason::RateLimited)),
        500..=599 => RefreshAttempt::Retryable(AccountReason::Server),
        _ => RefreshAttempt::Done(RefreshOutcome::Failed(AccountReason::Server)),
    }
}

/// Best-effort `POST <api>/oauth/revoke`. Returns `true` iff the server answered 200.
pub fn revoke_token(
    transport: &dyn CloudTransport,
    origins: &CloudOrigins,
    refresh_token: &str,
    client_id: &str,
) -> bool {
    let url = format!("{}/oauth/revoke", origins.api.canonical());
    let fields = [
        (FIELD_TOKEN, refresh_token),
        (FIELD_TOKEN_TYPE_HINT, HINT_REFRESH_TOKEN),
        (FIELD_CLIENT_ID, client_id),
    ];
    let started = Instant::now();
    match transport.post_form(&url, &fields, None, CLOUD_REPLY_BODY_BYTES) {
        Ok(resp) => {
            info!(target: "flash::cloud", op = "revoke", status = resp.status, elapsed_ms = started.elapsed().as_millis(), "cloud revoke response");
            resp.status == 200
        }
        Err(err) => {
            let reason = map_transport_error(&err);
            warn!(target: "flash::cloud", op = "revoke", reason = ?reason, elapsed_ms = started.elapsed().as_millis(), "cloud revoke failed");
            false
        }
    }
}

/// Outcome of an authorized `/v1` call.
#[derive(Debug)]
pub enum AuthorizedError {
    /// Session ended (`invalid_grant` or second 401); caller deletes secret then marker.
    SessionEnded,
    /// Keychain write failed after token rotation; worker revoked the new token and deleted marker.
    SecretStore(i32),
    /// Rate limited with optional `retry-after` seconds.
    RateLimited(Option<u64>),
    /// Other failure (`Offline`, `Proxy`, `ProxyAutoUnsupported`, `Tls`, `Server`).
    Reason(AccountReason),
}

/// Per-call context for [`authorized`] and [`fetch_account`].
pub struct AuthorizedContext<'a> {
    /// Transport for this network operation.
    pub transport: &'a dyn CloudTransport,
    /// Active API and website origins.
    pub origins: &'a CloudOrigins,
    /// Platform OAuth `client_id`.
    pub client_id: &'a str,
    /// Current Unix time in seconds.
    pub now_s: i64,
}

/// Runs an authorized `/v1` call with proactive refresh, single 401 refresh-and-retry, and strict
/// "store rotated refresh token before using new access token" ordering.
pub fn authorized<T, F, W>(
    ctx: &AuthorizedContext<'_>,
    session: &mut StoredSession,
    mut write_secret: W,
    mut op: F,
) -> Result<T, AuthorizedError>
where
    W: FnMut(&StoredSession) -> Result<(), (HostStatus, i32)>,
    F: FnMut(&dyn CloudTransport, &str) -> Result<FirstPartyResponse, FirstPartyError>,
    T: serde::de::DeserializeOwned,
{
    if needs_proactive_refresh(session.access_expires_at, ctx.now_s) {
        rotate_and_store(ctx, session, &mut write_secret)?;
    }

    let first_resp = match op(ctx.transport, &session.access_token) {
        Ok(r) => r,
        Err(err) => return Err(AuthorizedError::Reason(map_transport_error(&err))),
    };

    let resp = if first_resp.status == 401 {
        rotate_and_store(ctx, session, &mut write_secret)?;
        let retry_resp = match op(ctx.transport, &session.access_token) {
            Ok(r) => r,
            Err(err) => return Err(AuthorizedError::Reason(map_transport_error(&err))),
        };
        if retry_resp.status == 401 {
            return Err(AuthorizedError::SessionEnded);
        }
        retry_resp
    } else {
        first_resp
    };

    decode_v1_response(&resp)
}

/// Runs an authorized sync operation with proactive refresh and a single 401 refresh-and-retry,
/// preserving the strict "store rotated refresh token before using new access token" invariant.
pub fn with_authorized_bearer<T, F, W>(
    ctx: &AuthorizedContext<'_>,
    session: &mut StoredSession,
    mut write_secret: W,
    is_unauthorized: impl Fn(&T) -> bool,
    mut op: F,
) -> Result<T, AuthorizedError>
where
    W: FnMut(&StoredSession) -> Result<(), (HostStatus, i32)>,
    F: FnMut(&dyn CloudTransport, &str) -> T,
{
    if needs_proactive_refresh(session.access_expires_at, ctx.now_s) {
        rotate_and_store(ctx, session, &mut write_secret)?;
    }

    let first = op(ctx.transport, &session.access_token);
    if !is_unauthorized(&first) {
        return Ok(first);
    }

    rotate_and_store(ctx, session, &mut write_secret)?;
    let retry = op(ctx.transport, &session.access_token);
    if is_unauthorized(&retry) {
        return Err(AuthorizedError::SessionEnded);
    }
    Ok(retry)
}

fn rotate_and_store<W>(
    ctx: &AuthorizedContext<'_>,
    session: &mut StoredSession,
    write_secret: &mut W,
) -> Result<(), AuthorizedError>
where
    W: FnMut(&StoredSession) -> Result<(), (HostStatus, i32)>,
{
    let tokens = match refresh_tokens(
        ctx.transport,
        ctx.origins,
        &session.refresh_token,
        ctx.client_id,
    ) {
        RefreshOutcome::Ok(t) => t,
        RefreshOutcome::SessionEnded => return Err(AuthorizedError::SessionEnded),
        RefreshOutcome::Failed(AccountReason::RateLimited) => {
            return Err(AuthorizedError::RateLimited(None));
        }
        RefreshOutcome::Failed(reason) => return Err(AuthorizedError::Reason(reason)),
    };
    let next_refresh = tokens.refresh_token.map_or_else(
        || session.refresh_token.clone(),
        flash_plugin_host::SecretString::from_string,
    );
    let next_expires = ctx
        .now_s
        .saturating_add(i64::try_from(tokens.expires_in_s).unwrap_or(i64::MAX));
    let candidate = StoredSession::new(
        next_refresh.clone(),
        tokens.access_token.into(),
        next_expires,
        session.email.clone(),
    );
    if let Err((_, os_status)) = write_secret(&candidate) {
        // Never use an access token whose rotated refresh token could not be stored; revoke it
        // immediately so no orphaned session survives on the server.
        let _ = revoke_token(ctx.transport, ctx.origins, &next_refresh, ctx.client_id);
        return Err(AuthorizedError::SecretStore(os_status));
    }
    *session = candidate;
    Ok(())
}

/// Fetches `GET <api>/v1/account` through [`authorized`].
pub fn fetch_account<W>(
    ctx: &AuthorizedContext<'_>,
    session: &mut StoredSession,
    write_secret: W,
) -> Result<Account, AuthorizedError>
where
    W: FnMut(&StoredSession) -> Result<(), (HostStatus, i32)>,
{
    let url = format!("{}/v1/account", ctx.origins.api.canonical());
    let started = Instant::now();
    let result = authorized(ctx, session, write_secret, |tr, bearer| {
        tr.get(&url, Some(bearer), CLOUD_REPLY_BODY_BYTES)
    });
    info!(target: "flash::cloud", op = "account", ok = result.is_ok(), elapsed_ms = started.elapsed().as_millis(), "cloud account read");
    result
}

fn decode_v1_response<T: serde::de::DeserializeOwned>(
    resp: &FirstPartyResponse,
) -> Result<T, AuthorizedError> {
    match resp.status {
        200 => serde_json::from_slice::<T>(&resp.body)
            .map_err(|_| AuthorizedError::Reason(AccountReason::Server)),
        429 => {
            let wait = resp.header("retry-after").and_then(parse_retry_after);
            Err(AuthorizedError::RateLimited(wait))
        }
        500..=599 => Err(AuthorizedError::Reason(AccountReason::Server)),
        status => {
            log_problem_error(status, &resp.body);
            Err(AuthorizedError::Reason(AccountReason::Server))
        }
    }
}

fn parse_token_response(
    body: &[u8],
    require_refresh_token: bool,
) -> Result<ValidatedTokens, AccountReason> {
    let raw: TokenResponse = serde_json::from_slice(body).map_err(|_| AccountReason::Server)?;
    if !raw.token_type.eq_ignore_ascii_case(TOKEN_TYPE_BEARER) {
        return Err(AccountReason::Server);
    }
    if !is_valid_token_text(&raw.access_token) {
        return Err(AccountReason::Server);
    }
    let refresh_token = match raw.refresh_token {
        Some(rt) => {
            if !is_valid_token_text(&rt) {
                return Err(AccountReason::Server);
            }
            Some(rt)
        }
        None if require_refresh_token => return Err(AccountReason::Server),
        None => None,
    };
    let expires_in_s = raw.expires_in.unwrap_or(ACCESS_TOKEN_DEFAULT_S);
    Ok(ValidatedTokens {
        access_token: raw.access_token,
        refresh_token,
        expires_in_s,
    })
}

fn log_oauth_error(op: &str, body: &[u8]) {
    if let Ok(err) = serde_json::from_slice::<OAuthError>(body) {
        warn!(target: "flash::cloud", op, oauth_error = err.error.as_str(), "oauth error response");
    } else {
        warn!(target: "flash::cloud", op, "unparseable oauth error response");
    }
}

fn log_problem_error(status: u16, body: &[u8]) {
    if let Ok(problem) = serde_json::from_slice::<ErrorBody>(body) {
        let code = problem.error_code().map_or("unknown", ErrorCode::as_str);
        warn!(target: "flash::cloud", status, problem_code = code, "cloud api error response");
    } else {
        warn!(target: "flash::cloud", status, "cloud api non-problem error response");
    }
}
