//! OAuth token exchange, refresh, revocation, device-flow HTTP calls, and reply mappers.
//!
//! Supports `Rfc6749` (Google, Microsoft, Linear, Spotify, Notion, GitHub, custom) and `SlackV2`
//! reply shapes, plus the Flash API relay path for Notion.

use std::fmt;

use flash_http::{
    FirstPartyClient, FirstPartyConfig, FirstPartyError, FirstPartyResponse, HttpTimeouts,
    ProxyChoice,
};
use serde::Deserialize;

use crate::cloud::Origin;
use crate::cloud::api::CLOUD_REPLY_BODY_BYTES;
use crate::net::device_poll::ACCESS_TOKEN_DEFAULT_S;

use super::outcome::GrantError;
use super::registry::{ClientAuth, CustomRegistration, Registration, ReplyShape, url_host};
use super::store::STORED_TOKEN_BYTES;

/// Maximum accepted access token length in bytes (RAM only; 16 KiB).
pub const ACCESS_TOKEN_BYTES: usize = 16_384;
/// Maximum token endpoint reply body size (64 KiB, shared with cloud).
pub const TOKEN_REPLY_BODY_BYTES: usize = CLOUD_REPLY_BODY_BYTES;

/// Parsed successful token exchange or refresh reply (secrets redacted in `Debug`).
#[derive(Clone, PartialEq, Eq)]
pub struct TokenReply {
    /// Short-lived (or long-lived) access token.
    pub access_token: String,
    /// Optional refresh token (absent for GitHub OAuth apps or non-rotating refreshes).
    pub refresh_token: Option<String>,
    /// Lifetime in seconds; `None` without `refresh_token` means a long-lived token.
    pub expires_in: Option<u64>,
    /// Granted scope string as returned by the provider, if present.
    pub scope: Option<String>,
}

impl fmt::Debug for TokenReply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenReply")
            .field("access_token", &"***")
            .field("refresh_token", &self.refresh_token.as_ref().map(|_| "***"))
            .field("expires_in", &self.expires_in)
            .field("scope", &self.scope.as_ref().map(|_| "***"))
            .finish()
    }
}

/// Parsed device-flow start reply (codes redacted in `Debug`).
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceStartReply {
    /// Opaque device code polled against the token endpoint.
    pub device_code: String,
    /// Short user-facing code shown in Settings.
    pub user_code: String,
    /// Verification URL to open in the browser.
    pub verification_uri: String,
    /// Device code lifetime in seconds.
    pub expires_in: u64,
    /// Optional minimum poll interval in seconds.
    pub interval: Option<u64>,
}

impl fmt::Debug for DeviceStartReply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceStartReply")
            .field("device_code", &"***")
            .field("user_code", &"***")
            .field("verification_uri", &"***")
            .field("expires_in", &self.expires_in)
            .field("interval", &self.interval)
            .finish()
    }
}

/// Outcome of one RFC 8628 device-flow poll request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DevicePollOutcome {
    /// Authorization granted; tokens ready.
    Granted(TokenReply),
    /// User has not yet approved (`authorization_pending`).
    Pending,
    /// Server asked to slow down (`slow_down`, +5 s).
    SlowDown,
    /// HTTP 429 rate limited, with optional `retry-after` header.
    RateLimited(Option<String>),
    /// Terminal error.
    Failed(GrantError),
}

/// Transport seam for OAuth HTTP requests (real [`FirstPartyClient`] in production; scripted or
/// loopback TLS client in tests).
pub trait OAuthTransport: Send + Sync {
    /// Sends `POST` with `application/x-www-form-urlencoded` body.
    fn post_form(
        &self,
        url: &str,
        fields: &[(&str, &str)],
        max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError>;
}

/// Production [`OAuthTransport`] backed by `flash-http`'s [`FirstPartyClient`].
pub struct FirstPartyOAuthTransport {
    client: FirstPartyClient,
}

impl FirstPartyOAuthTransport {
    /// Builds a fresh client restricted to `hosts` and `allowed_port`.
    pub fn new(
        hosts: Vec<String>,
        allowed_port: Option<u16>,
        allow_loopback_http: bool,
        proxy: ProxyChoice,
    ) -> Result<Self, FirstPartyError> {
        let cfg = FirstPartyConfig {
            hosts,
            allowed_port,
            allow_loopback_http,
            proxy,
            user_agent: format!("Flash/{}", env!("CARGO_PKG_VERSION")),
            timeouts: HttpTimeouts::default(),
        };
        Ok(Self {
            client: FirstPartyClient::new(cfg)?,
        })
    }
}

impl OAuthTransport for FirstPartyOAuthTransport {
    fn post_form(
        &self,
        url: &str,
        fields: &[(&str, &str)],
        max_body_bytes: usize,
    ) -> Result<FirstPartyResponse, FirstPartyError> {
        self.client.post_form(url, fields, None, max_body_bytes)
    }
}

/// Resolves the concrete token endpoint URL for a registration.
pub fn resolve_token_url(
    reg: &Registration,
    custom: Option<&CustomRegistration>,
    api_origin: Option<&Origin>,
    base_override: Option<&str>,
) -> Result<String, GrantError> {
    if let Some(base) = base_override {
        return Ok(format!("{}/{}/token", base.trim_end_matches('/'), reg.id));
    }
    match reg.client_auth {
        ClientAuth::Relay(provider) => {
            let origin = api_origin.ok_or(GrantError::Unavailable)?;
            let path = provider.token_path().ok_or(GrantError::Unavailable)?;
            Ok(format!("{}{path}", origin.canonical()))
        }
        ClientAuth::None => {
            if let Some(c) = custom {
                Ok(c.token_url.clone())
            } else {
                Ok(reg.token_url.to_owned())
            }
        }
    }
}

/// Resolves the concrete revoke endpoint URL for a registration, if it has one.
#[must_use]
pub fn resolve_revoke_url(
    reg: &Registration,
    custom: Option<&CustomRegistration>,
    api_origin: Option<&Origin>,
    base_override: Option<&str>,
) -> Option<String> {
    let has_revoke = custom.map_or(reg.revoke_url.is_some(), |c| c.revoke_url.is_some());
    if !has_revoke {
        return None;
    }
    if let Some(base) = base_override {
        return Some(format!("{}/{}/revoke", base.trim_end_matches('/'), reg.id));
    }
    match reg.client_auth {
        ClientAuth::Relay(provider) => {
            let origin = api_origin?;
            let path = provider.revoke_path()?;
            Some(format!("{}{path}", origin.canonical()))
        }
        ClientAuth::None => custom
            .and_then(|c| c.revoke_url.clone())
            .or_else(|| reg.revoke_url.map(str::to_owned)),
    }
}

/// Resolves the concrete device-code start URL for a device-flow registration.
#[must_use]
pub fn resolve_device_url(reg: &Registration, base_override: Option<&str>) -> String {
    if let Some(base) = base_override {
        format!("{}/{}/device", base.trim_end_matches('/'), reg.id)
    } else {
        reg.authorize_url.to_owned()
    }
}

/// Extracts `(host, explicit_port, allow_loopback_http)` for building a [`FirstPartyClient`].
pub fn transport_target(
    url: &str,
    allow_loopback_http: bool,
) -> Result<(String, Option<u16>, bool), GrantError> {
    let is_http = url.starts_with("http://");
    if is_http && !allow_loopback_http {
        return Err(GrantError::Relay);
    }
    let host = url_host(url).ok_or(GrantError::Relay)?.to_ascii_lowercase();
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or(GrantError::Relay)?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let port = if let Some(after_bracket) = authority.strip_prefix('[') {
        after_bracket
            .split_once("]:")
            .and_then(|(_, p)| p.parse::<u16>().ok())
    } else {
        authority
            .rsplit_once(':')
            .and_then(|(_, p)| p.parse::<u16>().ok())
    };
    Ok((host, port, is_http && allow_loopback_http))
}

/// Exchanges an authorization `code` for tokens.
pub fn exchange_code(
    transport: &dyn OAuthTransport,
    reg: &Registration,
    token_url: &str,
    client_id: &str,
    code: &str,
    redirect_uri: &str,
    code_verifier: Option<&str>,
) -> Result<TokenReply, GrantError> {
    let mut fields: Vec<(&str, &str)> = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect_uri),
    ];
    if !reg.is_relay() {
        fields.push(("client_id", client_id));
        if reg.id == "google-calendar"
            && let Some(secret) = super::registry::GOOGLE_CALENDAR_CLIENT_SECRET
            && !secret.is_empty()
        {
            fields.push(("client_secret", secret));
        }
    }
    if let Some(verifier) = code_verifier
        && !reg.is_relay()
    {
        fields.push(("code_verifier", verifier));
    }
    let resp = transport
        .post_form(token_url, &fields, TOKEN_REPLY_BODY_BYTES)
        .map_err(|e| GrantError::from_transport(&e))?;
    parse_token_response(reg, &resp, false)
}

/// Refreshes an access token using a stored `refresh_token`.
pub fn refresh_token(
    transport: &dyn OAuthTransport,
    reg: &Registration,
    token_url: &str,
    client_id: &str,
    refresh: &str,
) -> Result<TokenReply, GrantError> {
    let mut fields: Vec<(&str, &str)> =
        vec![("grant_type", "refresh_token"), ("refresh_token", refresh)];
    if !reg.is_relay() {
        fields.push(("client_id", client_id));
        if reg.id == "google-calendar"
            && let Some(secret) = super::registry::GOOGLE_CALENDAR_CLIENT_SECRET
            && !secret.is_empty()
        {
            fields.push(("client_secret", secret));
        }
    }
    let resp = transport
        .post_form(token_url, &fields, TOKEN_REPLY_BODY_BYTES)
        .map_err(|e| GrantError::from_transport(&e))?;
    parse_token_response(reg, &resp, true)
}

/// Revokes a token at the provider or relay (single best-effort attempt).
pub fn revoke_token(
    transport: &dyn OAuthTransport,
    reg: &Registration,
    revoke_url: &str,
    token: &str,
    is_refresh: bool,
) -> bool {
    let mut fields: Vec<(&str, &str)> = vec![("token", token)];
    if !reg.is_relay() && is_refresh && reg.reply_shape == ReplyShape::Rfc6749 {
        fields.push(("token_type_hint", "refresh_token"));
    }
    matches!(
        transport.post_form(revoke_url, &fields, TOKEN_REPLY_BODY_BYTES),
        Ok(resp) if (200..300).contains(&resp.status)
    )
}

/// Starts an RFC 8628 device authorization flow.
pub fn start_device_flow(
    transport: &dyn OAuthTransport,
    device_url: &str,
    client_id: &str,
    scopes: &[String],
    scope_separator: &str,
) -> Result<DeviceStartReply, GrantError> {
    let scope_joined = scopes.join(scope_separator);
    let mut fields: Vec<(&str, &str)> = vec![("client_id", client_id)];
    if !scope_joined.is_empty() {
        fields.push(("scope", &scope_joined));
    }
    let resp = transport
        .post_form(device_url, &fields, TOKEN_REPLY_BODY_BYTES)
        .map_err(|e| GrantError::from_transport(&e))?;
    if resp.status == 429 {
        return Err(GrantError::RateLimited);
    }
    if !(200..300).contains(&resp.status) {
        if let Ok(err_obj) = serde_json::from_slice::<Rfc6749Error>(&resp.body)
            && !err_obj.error.is_empty()
        {
            return Err(map_oauth_error(&err_obj.error, false));
        }
        return Err(GrantError::Relay);
    }
    let raw: RawDeviceStart = serde_json::from_slice(&resp.body).map_err(|_| GrantError::Relay)?;
    if raw.device_code.is_empty()
        || raw.user_code.is_empty()
        || raw.verification_uri.is_empty()
        || !is_printable_ascii_no_space(&raw.device_code)
    {
        return Err(GrantError::Relay);
    }
    Ok(DeviceStartReply {
        device_code: raw.device_code,
        user_code: raw.user_code,
        verification_uri: raw.verification_uri,
        expires_in: raw.expires_in,
        interval: raw.interval,
    })
}

/// Polls an RFC 8628 device-code token endpoint once.
pub fn poll_device_flow(
    transport: &dyn OAuthTransport,
    reg: &Registration,
    token_url: &str,
    client_id: &str,
    device_code: &str,
) -> DevicePollOutcome {
    let fields = [
        ("client_id", client_id),
        ("device_code", device_code),
        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
    ];
    let resp = match transport.post_form(token_url, &fields, TOKEN_REPLY_BODY_BYTES) {
        Ok(r) => r,
        Err(e) => return DevicePollOutcome::Failed(GrantError::from_transport(&e)),
    };
    if resp.status == 429 {
        return DevicePollOutcome::RateLimited(resp.header("retry-after").map(str::to_owned));
    }
    // GitHub may return RFC 8628 / custom error codes with HTTP 200 or 400.
    if let Ok(err_obj) = serde_json::from_slice::<Rfc6749Error>(&resp.body)
        && !err_obj.error.is_empty()
    {
        return match err_obj.error.as_str() {
            "authorization_pending" => DevicePollOutcome::Pending,
            "slow_down" => DevicePollOutcome::SlowDown,
            "access_denied" => DevicePollOutcome::Failed(GrantError::Declined),
            "expired_token" => DevicePollOutcome::Failed(GrantError::CodeExpired),
            other => DevicePollOutcome::Failed(GrantError::Provider(other.to_owned())),
        };
    }
    match parse_token_response(reg, &resp, false) {
        Ok(reply) => DevicePollOutcome::Granted(reply),
        Err(err) => DevicePollOutcome::Failed(err),
    }
}

/// Parses a token endpoint HTTP response according to `reg.reply_shape` and relay rules.
pub fn parse_token_response(
    reg: &Registration,
    resp: &FirstPartyResponse,
    is_refresh: bool,
) -> Result<TokenReply, GrantError> {
    if resp.body.len() > TOKEN_REPLY_BODY_BYTES {
        return Err(GrantError::Relay);
    }
    if resp.status == 429 {
        return Err(GrantError::RateLimited);
    }
    if reg.is_relay() {
        match resp.status {
            404 => return Err(GrantError::Unavailable),
            502 | 503 => return Err(GrantError::Relay),
            _ => {}
        }
    }
    match reg.reply_shape {
        ReplyShape::Rfc6749 => parse_rfc6749_reply(resp.status, &resp.body, is_refresh),
        ReplyShape::SlackV2 => parse_slack_v2_reply(resp.status, &resp.body, is_refresh),
    }
}

#[derive(Deserialize)]
struct Rfc6749Error {
    #[serde(default)]
    error: String,
}

#[derive(Deserialize)]
struct RawRfc6749Token {
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    token_type: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Deserialize)]
struct RawDeviceStart {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: u64,
    #[serde(default)]
    interval: Option<u64>,
}

/// Parses an RFC 6749 section 5.1/5.2 JSON token response.
pub fn parse_rfc6749_reply(
    status: u16,
    body: &[u8],
    is_refresh: bool,
) -> Result<TokenReply, GrantError> {
    if body.len() > TOKEN_REPLY_BODY_BYTES {
        return Err(GrantError::Relay);
    }
    if let Ok(raw) = serde_json::from_slice::<RawRfc6749Token>(body) {
        if let Some(err) = raw.error
            && !err.is_empty()
        {
            return Err(map_oauth_error(&err, is_refresh));
        }
        if !(200..300).contains(&status) {
            return Err(GrantError::Relay);
        }
        if let Some(ref tt) = raw.token_type
            && !tt.eq_ignore_ascii_case("bearer")
        {
            return Err(GrantError::Relay);
        }
        let access_token = raw.access_token.ok_or(GrantError::Relay)?;
        validate_access_token(&access_token)?;
        if let Some(ref rt) = raw.refresh_token {
            validate_stored_token(rt)?;
        } else if raw.expires_in.is_none() {
            // Long-lived token stored directly in keychain must also fit the stored cap.
            validate_stored_token(&access_token)?;
        }
        let expires_in = match (raw.expires_in, raw.refresh_token.is_some()) {
            (Some(s), _) => Some(s),
            (None, true) => Some(ACCESS_TOKEN_DEFAULT_S),
            (None, false) => None,
        };
        return Ok(TokenReply {
            access_token,
            refresh_token: raw.refresh_token,
            expires_in,
            scope: raw.scope,
        });
    }
    Err(GrantError::Relay)
}

#[derive(Deserialize)]
struct RawSlackReply {
    ok: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    authed_user: Option<RawSlackUserToken>,
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    token_type: Option<String>,
}

#[derive(Deserialize)]
struct RawSlackUserToken {
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    token_type: Option<String>,
}

/// Parses a Slack `oauth.v2.access` JSON response (`ok`, `authed_user` or top-level rotation).
pub fn parse_slack_v2_reply(
    status: u16,
    body: &[u8],
    is_refresh: bool,
) -> Result<TokenReply, GrantError> {
    if body.len() > TOKEN_REPLY_BODY_BYTES || !(200..300).contains(&status) {
        return Err(GrantError::Relay);
    }
    let raw: RawSlackReply = serde_json::from_slice(body).map_err(|_| GrantError::Relay)?;
    if !raw.ok {
        let code = raw.error.unwrap_or_else(|| "unknown_error".to_owned());
        if is_refresh && (code == "invalid_refresh_token" || code == "token_revoked") {
            return Err(GrantError::Expired);
        }
        return Err(GrantError::Provider(code));
    }
    let (access, refresh, expires_in, scope, token_type) = if let Some(user) = raw.authed_user {
        (
            user.access_token,
            user.refresh_token,
            user.expires_in,
            user.scope,
            user.token_type,
        )
    } else {
        (
            raw.access_token,
            raw.refresh_token,
            raw.expires_in,
            raw.scope,
            raw.token_type,
        )
    };
    if let Some(ref tt) = token_type
        && !tt.eq_ignore_ascii_case("user")
        && !tt.eq_ignore_ascii_case("bearer")
    {
        return Err(GrantError::Relay);
    }
    let access_token = access.ok_or(GrantError::Relay)?;
    validate_access_token(&access_token)?;
    if let Some(ref rt) = refresh {
        validate_stored_token(rt)?;
    }
    let eff_expires = match (expires_in, refresh.is_some()) {
        (Some(s), _) => Some(s),
        (None, true) => Some(ACCESS_TOKEN_DEFAULT_S),
        (None, false) => None,
    };
    Ok(TokenReply {
        access_token,
        refresh_token: refresh,
        expires_in: eff_expires,
        scope,
    })
}

fn map_oauth_error(code: &str, is_refresh: bool) -> GrantError {
    match code {
        "access_denied" => GrantError::Declined,
        "expired_token" => GrantError::CodeExpired,
        "invalid_grant" if is_refresh => GrantError::Expired,
        "consent_required" | "interaction_required" => GrantError::AdminConsent,
        other => GrantError::Provider(other.to_owned()),
    }
}

fn validate_access_token(token: &str) -> Result<(), GrantError> {
    if token.is_empty() || token.len() > ACCESS_TOKEN_BYTES || !is_printable_ascii_no_space(token) {
        return Err(GrantError::Relay);
    }
    Ok(())
}

fn validate_stored_token(token: &str) -> Result<(), GrantError> {
    if token.is_empty() || !is_printable_ascii_no_space(token) {
        return Err(GrantError::Relay);
    }
    if token.len() > STORED_TOKEN_BYTES {
        return Err(GrantError::SecretStore(0));
    }
    Ok(())
}

fn is_printable_ascii_no_space(s: &str) -> bool {
    s.bytes().all(|b| (0x21..=0x7E).contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc6749_mapper_handles_success_errors_and_caps() {
        let body = br#"{"access_token":"at_1","refresh_token":"rt_1","token_type":"bearer","expires_in":3600,"scope":"read write"}"#;
        let reply = parse_rfc6749_reply(200, body, false).expect("ok");
        assert_eq!(reply.access_token, "at_1");
        assert_eq!(reply.refresh_token.as_deref(), Some("rt_1"));
        assert_eq!(reply.expires_in, Some(3600));
        assert_eq!(reply.scope.as_deref(), Some("read write"));

        let long_lived = br#"{"access_token":"gho_1","token_type":"Bearer"}"#;
        let ll = parse_rfc6749_reply(200, long_lived, false).expect("long lived");
        assert_eq!(ll.refresh_token, None);
        assert_eq!(ll.expires_in, None);

        let err_400 = br#"{"error":"invalid_grant"}"#;
        assert_eq!(
            parse_rfc6749_reply(400, err_400, true),
            Err(GrantError::Expired)
        );
        assert_eq!(
            parse_rfc6749_reply(401, br#"{"error":"consent_required"}"#, false),
            Err(GrantError::AdminConsent)
        );
        assert_eq!(
            parse_rfc6749_reply(200, br#"{"error":"access_denied"}"#, false),
            Err(GrantError::Declined)
        );

        let bad_space = br#"{"access_token":"bad token"}"#;
        assert_eq!(
            parse_rfc6749_reply(200, bad_space, false),
            Err(GrantError::Relay)
        );

        let oversized = vec![b' '; TOKEN_REPLY_BODY_BYTES + 1];
        assert_eq!(
            parse_rfc6749_reply(200, &oversized, false),
            Err(GrantError::Relay)
        );
    }

    #[test]
    fn slack_v2_mapper_handles_authed_user_and_errors() {
        let ok_body = br#"{"ok":true,"authed_user":{"access_token":"xoxe.xoxp-1","refresh_token":"xoxe-1","token_type":"user","expires_in":43200,"scope":"search:read"}}"#;
        let reply = parse_slack_v2_reply(200, ok_body, false).expect("slack ok");
        assert_eq!(reply.access_token, "xoxe.xoxp-1");
        assert_eq!(reply.refresh_token.as_deref(), Some("xoxe-1"));
        assert_eq!(reply.expires_in, Some(43200));

        let err_body = br#"{"ok":false,"error":"invalid_refresh_token"}"#;
        assert_eq!(
            parse_slack_v2_reply(200, err_body, true),
            Err(GrantError::Expired)
        );
        assert_eq!(
            parse_slack_v2_reply(200, br#"{"ok":false,"error":"invalid_code"}"#, false),
            Err(GrantError::Provider("invalid_code".to_owned()))
        );
    }

    #[test]
    fn token_reply_debug_redacts_secrets() {
        let reply = TokenReply {
            access_token: "canary_access_999".to_owned(),
            refresh_token: Some("canary_refresh_888".to_owned()),
            expires_in: Some(3600),
            scope: Some("secret_scope".to_owned()),
        };
        let dbg = format!("{reply:?}");
        assert!(!dbg.contains("canary_access_999"));
        assert!(!dbg.contains("canary_refresh_888"));
        assert!(!dbg.contains("secret_scope"));
        assert!(dbg.contains("***"));
    }
}
