//! OAuth lifecycle states, failure reasons, flags, and typed engine outcomes.

use flash_http::FirstPartyError;
use thiserror::Error;

/// Lifecycle state of a plugin or native OAuth grant (`FlashOAuthState`). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OAuthState {
    /// No active grant and no sign-in in progress.
    #[default]
    SignedOut = 0,
    /// Binding the loopback listener or requesting a device code.
    Starting = 1,
    /// Waiting for the browser redirect to the loopback callback.
    InBrowser = 2,
    /// Showing the device-flow user code and polling the token endpoint.
    CodeShown = 3,
    /// Exchanging the authorization code for tokens.
    Finishing = 4,
    /// A grant is stored and active.
    SignedIn = 5,
    /// Revoking the grant at the provider and clearing local storage.
    SigningOut = 6,
}

impl OAuthState {
    /// Converts a raw C enum value.
    #[must_use]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::SignedOut),
            1 => Some(Self::Starting),
            2 => Some(Self::InBrowser),
            3 => Some(Self::CodeShown),
            4 => Some(Self::Finishing),
            5 => Some(Self::SignedIn),
            6 => Some(Self::SigningOut),
            _ => None,
        }
    }

    /// Stable lowercase wire name for logs and tests.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SignedOut => "signed_out",
            Self::Starting => "starting",
            Self::InBrowser => "in_browser",
            Self::CodeShown => "code_shown",
            Self::Finishing => "finishing",
            Self::SignedIn => "signed_in",
            Self::SigningOut => "signing_out",
        }
    }
}

/// Why the last OAuth operation failed or a grant requires sign-in again (`FlashOAuthReason`).
/// Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OAuthReason {
    /// No error.
    #[default]
    None = 0,
    /// Network unreachable or timed out.
    Offline = 1,
    /// Proxy refused `CONNECT`.
    Proxy = 2,
    /// OS reports automatic proxy configuration only.
    ProxyAutoUnsupported = 3,
    /// TLS certificate was not trusted.
    Tls = 4,
    /// User denied consent in the browser.
    Declined = 5,
    /// Browser authorization timed out before a callback arrived.
    TimedOut = 6,
    /// Device code expired before approval.
    CodeExpired = 7,
    /// Grant expired or was revoked at the provider or keychain.
    Expired = 8,
    /// Plugin manifest added scopes after the grant was issued.
    ScopesChanged = 9,
    /// User-supplied Client ID changed after the grant was issued.
    ClientIdChanged = 10,
    /// Required user-supplied Client ID setting is empty or invalid.
    ClientIdMissing = 11,
    /// A fixed loopback port could not be bound.
    PortInUse = 12,
    /// Provider returned an OAuth error code.
    Provider = 13,
    /// Flash relay or provider returned an unexpected server error.
    Server = 14,
    /// Provider or relay rate-limited the request.
    RateLimited = 15,
    /// OS keychain failed, denied access, or rejected the value size.
    SecretStore = 16,
    /// Registration is not active in this build (or missing active API origin for relay).
    Unavailable = 17,
    /// Organization administrator consent is required first.
    AdminConsent = 18,
}

impl OAuthReason {
    /// Converts a raw C enum value.
    #[must_use]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::Offline),
            2 => Some(Self::Proxy),
            3 => Some(Self::ProxyAutoUnsupported),
            4 => Some(Self::Tls),
            5 => Some(Self::Declined),
            6 => Some(Self::TimedOut),
            7 => Some(Self::CodeExpired),
            8 => Some(Self::Expired),
            9 => Some(Self::ScopesChanged),
            10 => Some(Self::ClientIdChanged),
            11 => Some(Self::ClientIdMissing),
            12 => Some(Self::PortInUse),
            13 => Some(Self::Provider),
            14 => Some(Self::Server),
            15 => Some(Self::RateLimited),
            16 => Some(Self::SecretStore),
            17 => Some(Self::Unavailable),
            18 => Some(Self::AdminConsent),
            _ => None,
        }
    }

    /// Stable lowercase wire name for logs and tests.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Offline => "offline",
            Self::Proxy => "proxy",
            Self::ProxyAutoUnsupported => "proxy_auto_unsupported",
            Self::Tls => "tls",
            Self::Declined => "declined",
            Self::TimedOut => "timed_out",
            Self::CodeExpired => "code_expired",
            Self::Expired => "expired",
            Self::ScopesChanged => "scopes_changed",
            Self::ClientIdChanged => "client_id_changed",
            Self::ClientIdMissing => "client_id_missing",
            Self::PortInUse => "port_in_use",
            Self::Provider => "provider",
            Self::Server => "server",
            Self::RateLimited => "rate_limited",
            Self::SecretStore => "secret_store",
            Self::Unavailable => "unavailable",
            Self::AdminConsent => "admin_consent",
        }
    }
}

/// Grant record flag: uses a development OAuth registration.
pub const OAUTH_FLAG_DEVELOPMENT_REGISTRATION: u32 = 1;
/// Grant record flag: token exchange and refresh pass through Flash's relay server.
pub const OAUTH_FLAG_THROUGH_FLASH_SERVER: u32 = 2;
/// Grant record flag: uses the user's own Client ID setting.
pub const OAUTH_FLAG_USER_CLIENT_ID: u32 = 4;
/// Grant record flag: uses RFC 8628 device authorization flow.
pub const OAUTH_FLAG_DEVICE_FLOW: u32 = 8;
/// Grant record flag: provider granted fewer scopes than requested.
pub const OAUTH_FLAG_SCOPES_PARTIAL: u32 = 16;
/// Grant record flag: last sign-out could not revoke the grant at the provider.
pub const OAUTH_FLAG_REVOKE_UNREACHED: u32 = 32;

/// Typed outcome error returned by the OAuth engine.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum GrantError {
    /// User declined authorization in the browser.
    #[error("authorization declined")]
    Declined,
    /// Refresh token or stored grant is expired, revoked, or corrupt.
    #[error("grant expired")]
    Expired,
    /// Device code expired before user approved.
    #[error("device code expired")]
    CodeExpired,
    /// Browser authorization timed out.
    #[error("authorization timed out")]
    TimedOut,
    /// Network unreachable or timed out.
    #[error("offline")]
    Offline,
    /// Proxy refused connection.
    #[error("proxy refused connection")]
    Proxy,
    /// OS reports automatic proxy configuration only.
    #[error("automatic proxy configuration is not supported")]
    ProxyAutoUnsupported,
    /// TLS verification failed.
    #[error("tls verification failed")]
    Tls,
    /// Organization admin consent is required.
    #[error("admin consent required")]
    AdminConsent,
    /// Rate limited by provider or relay.
    #[error("rate limited")]
    RateLimited,
    /// Provider returned an OAuth or Slack error code (wire name only, never description).
    #[error("provider error: {0}")]
    Provider(String),
    /// Flash relay or upstream server failed unexpectedly.
    #[error("relay or server error")]
    Relay,
    /// OS keychain operation failed or was denied; carries OS status number.
    #[error("secret store error ({0})")]
    SecretStore(i32),
    /// Fixed loopback port is already in use.
    #[error("port in use")]
    PortInUse,
    /// Registration is not active in this build.
    #[error("registration unavailable")]
    Unavailable,
    /// Required user Client ID is missing or invalid.
    #[error("client id missing")]
    ClientIdMissing,
    /// Stored grant's Client ID fingerprint does not match the current Client ID.
    #[error("client id changed")]
    ClientIdChanged,
    /// Stored grant's scopes do not cover the current requested scopes.
    #[error("scopes changed")]
    ScopesChanged,
}

impl GrantError {
    /// Maps a [`FirstPartyError`] into a [`GrantError`].
    #[must_use]
    pub fn from_transport(err: &FirstPartyError) -> Self {
        match err {
            FirstPartyError::Offline => Self::Offline,
            FirstPartyError::Proxy => Self::Proxy,
            FirstPartyError::ProxyAutoUnsupported => Self::ProxyAutoUnsupported,
            FirstPartyError::Tls => Self::Tls,
            FirstPartyError::Server(_) => Self::Relay,
        }
    }

    /// Maps this error to its bridge [`OAuthReason`] and optional OS status number.
    #[must_use]
    pub fn to_reason(&self) -> (OAuthReason, i32) {
        match self {
            Self::Declined => (OAuthReason::Declined, 0),
            Self::Expired => (OAuthReason::Expired, 0),
            Self::CodeExpired => (OAuthReason::CodeExpired, 0),
            Self::TimedOut => (OAuthReason::TimedOut, 0),
            Self::Offline => (OAuthReason::Offline, 0),
            Self::Proxy => (OAuthReason::Proxy, 0),
            Self::ProxyAutoUnsupported => (OAuthReason::ProxyAutoUnsupported, 0),
            Self::Tls => (OAuthReason::Tls, 0),
            Self::AdminConsent => (OAuthReason::AdminConsent, 0),
            Self::RateLimited => (OAuthReason::RateLimited, 0),
            Self::Provider(_) => (OAuthReason::Provider, 0),
            Self::Relay => (OAuthReason::Server, 0),
            Self::SecretStore(status) => (OAuthReason::SecretStore, *status),
            Self::PortInUse => (OAuthReason::PortInUse, 0),
            Self::Unavailable => (OAuthReason::Unavailable, 0),
            Self::ClientIdMissing => (OAuthReason::ClientIdMissing, 0),
            Self::ClientIdChanged => (OAuthReason::ClientIdChanged, 0),
            Self::ScopesChanged => (OAuthReason::ScopesChanged, 0),
        }
    }
}
