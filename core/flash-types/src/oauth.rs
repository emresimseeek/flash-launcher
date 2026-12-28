//! The desktop apps' sign-in: the OAuth 2.0 device authorization grant (RFC 8628) with refresh
//! (RFC 6749 section 6) and revocation (RFC 7009). These endpoints follow their RFCs exactly, so
//! they take form bodies and answer errors as RFC 6749 section 5.2 JSON, not problem details.

use serde::{Deserialize, Serialize};

use crate::redact::redacted_debug;

/// The `grant_type` of a device-code poll.
pub const DEVICE_CODE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
/// The `grant_type` of a refresh.
pub const REFRESH_TOKEN_GRANT: &str = "refresh_token";
/// The `client_id` of flash for Mac.
pub const CLIENT_ID_MAC: &str = "flash-mac";
/// The `client_id` of flash for Windows.
pub const CLIENT_ID_WINDOWS: &str = "flash-windows";
/// The `client_id` of flash for Linux.
pub const CLIENT_ID_LINUX: &str = "flash-linux";
/// The polling interval a client uses when the server names none: RFC 8628 says clients MUST use 5.
pub const DEFAULT_INTERVAL_S: u64 = 5;
/// How much a `slow_down` answer adds to the interval, for this and every later poll.
pub const SLOW_DOWN_STEP_S: u64 = 5;
/// The only token type the server issues.
pub const TOKEN_TYPE_BEARER: &str = "Bearer";
/// The scope granted for publishing plugins to the store.
pub const SCOPE_STORE_PUBLISH: &str = "store:publish";

/// Form field names.
pub const FIELD_CLIENT_ID: &str = "client_id";
pub const FIELD_SCOPE: &str = "scope";
pub const FIELD_GRANT_TYPE: &str = "grant_type";
pub const FIELD_DEVICE_CODE: &str = "device_code";
pub const FIELD_REFRESH_TOKEN: &str = "refresh_token";
pub const FIELD_TOKEN: &str = "token";
pub const FIELD_TOKEN_TYPE_HINT: &str = "token_type_hint";
/// `token_type_hint` values of RFC 7009.
pub const HINT_ACCESS_TOKEN: &str = "access_token";
pub const HINT_REFRESH_TOKEN: &str = "refresh_token";

/// An OAuth error code. The wire names are fixed by RFC 6749, RFC 8628 and RFC 7009.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum OAuthErrorCode {
    InvalidRequest,
    InvalidClient,
    InvalidGrant,
    UnauthorizedClient,
    UnsupportedGrantType,
    InvalidScope,
    /// The user has not approved yet: poll again after the interval.
    AuthorizationPending,
    /// Polled too fast: add five seconds to the interval, now and for every later poll.
    SlowDown,
    /// The user denied the sign-in.
    AccessDenied,
    /// The device code ran out: start again.
    ExpiredToken,
    UnsupportedTokenType,
    /// A code newer than this crate. The server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl OAuthErrorCode {
    /// Every code the server sends, in declaration order.
    pub const ALL: &'static [OAuthErrorCode] = &[
        Self::InvalidRequest,
        Self::InvalidClient,
        Self::InvalidGrant,
        Self::UnauthorizedClient,
        Self::UnsupportedGrantType,
        Self::InvalidScope,
        Self::AuthorizationPending,
        Self::SlowDown,
        Self::AccessDenied,
        Self::ExpiredToken,
        Self::UnsupportedTokenType,
    ];

    /// The wire name; `unknown` for a code this crate does not know.
    // The serde `rename_all = "snake_case"` derive is the wire source; the oauth tests pin every
    // variant's `as_str` against its serialized name so the two cannot drift.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidRequest => "invalid_request",
            Self::InvalidClient => "invalid_client",
            Self::InvalidGrant => "invalid_grant",
            Self::UnauthorizedClient => "unauthorized_client",
            Self::UnsupportedGrantType => "unsupported_grant_type",
            Self::InvalidScope => "invalid_scope",
            Self::AuthorizationPending => "authorization_pending",
            Self::SlowDown => "slow_down",
            Self::AccessDenied => "access_denied",
            Self::ExpiredToken => "expired_token",
            Self::UnsupportedTokenType => "unsupported_token_type",
            Self::Unknown => "unknown",
        }
    }
}

/// An error answer of the OAuth endpoints (RFC 6749 section 5.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct OAuthError {
    pub error: OAuthErrorCode,
    /// Fixed text for the client's developer, never input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_uri: Option<String>,
}

impl OAuthError {
    #[must_use]
    pub fn new(error: OAuthErrorCode, error_description: Option<String>) -> Self {
        Self {
            error,
            error_description,
            error_uri: None,
        }
    }
}

/// The answer to `POST /oauth/device_authorization` (RFC 8628 section 3.2).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct DeviceAuthorizationResponse {
    /// What the app polls with; never shown to the user.
    pub device_code: String,
    /// What the app shows and the user types or compares.
    pub user_code: String,
    /// The page where the user approves.
    pub verification_uri: String,
    /// The same page with the code filled in, for a link or a QR code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_uri_complete: Option<String>,
    /// Seconds until both codes stop working.
    pub expires_in: u64,
    /// Seconds between polls; without it a client uses [`DEFAULT_INTERVAL_S`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval: Option<u64>,
}
redacted_debug!(DeviceAuthorizationResponse { verification_uri, verification_uri_complete, expires_in, interval ; device_code, user_code });

impl DeviceAuthorizationResponse {
    #[must_use]
    pub fn new(
        device_code: String,
        user_code: String,
        verification_uri: String,
        verification_uri_complete: Option<String>,
        expires_in: u64,
        interval: Option<u64>,
    ) -> Self {
        Self {
            device_code,
            user_code,
            verification_uri,
            verification_uri_complete,
            expires_in,
            interval,
        }
    }
}

/// The answer of `POST /oauth/token` (RFC 6749 section 5.1). Unknown members are ignored, as the
/// RFC asks of clients.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct TokenResponse {
    pub access_token: String,
    /// [`TOKEN_TYPE_BEARER`]; the RFC makes the value case-insensitive.
    pub token_type: String,
    /// Seconds until the access token expires.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_in: Option<u64>,
    /// Replaces the refresh token the client held; store it before using the new access token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}
redacted_debug!(TokenResponse { token_type, expires_in, scope ; access_token, refresh_token });

impl TokenResponse {
    /// A bearer token pair with the access token's lifetime.
    #[must_use]
    pub fn bearer(access_token: String, expires_in: u64, refresh_token: String) -> Self {
        Self {
            access_token,
            token_type: TOKEN_TYPE_BEARER.to_owned(),
            expires_in: Some(expires_in),
            refresh_token: Some(refresh_token),
            scope: None,
        }
    }

    /// A short-lived scoped bearer token with no refresh token, used for publish grants.
    #[must_use]
    pub fn scoped_bearer(access_token: String, expires_in: u64, scope: String) -> Self {
        Self {
            access_token,
            token_type: TOKEN_TYPE_BEARER.to_owned(),
            expires_in: Some(expires_in),
            refresh_token: None,
            scope: Some(scope),
        }
    }
}
