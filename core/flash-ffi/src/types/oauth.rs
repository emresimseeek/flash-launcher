//! Plugin OAuth C ABI enums, flags, and record layout. Append-only.

use super::core::FlashTextRef;

/// Lifecycle state of a plugin OAuth grant (`uint32_t` on the wire). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashOAuthState {
    /// Not signed in.
    SignedOut = 0,
    /// Binding the loopback listener or requesting a device code.
    Starting = 1,
    /// Waiting for the browser redirect.
    InBrowser = 2,
    /// Showing the device-flow user code and polling.
    CodeShown = 3,
    /// Exchanging the authorization code.
    Finishing = 4,
    /// Signed in with a stored grant.
    SignedIn = 5,
    /// Revoking the grant and clearing local storage.
    SigningOut = 6,
}

/// Why the last OAuth operation failed or sign-in is required (`uint32_t` on the wire).
/// Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashOAuthReason {
    /// No error.
    None = 0,
    /// Network unreachable or timed out.
    Offline = 1,
    /// Proxy refused `CONNECT`.
    Proxy = 2,
    /// OS reports automatic proxy configuration only.
    ProxyAutoUnsupported = 3,
    /// TLS certificate was not trusted.
    Tls = 4,
    /// Access was not allowed in the browser.
    Declined = 5,
    /// Sign-in timed out before a redirect arrived.
    TimedOut = 6,
    /// Device code expired.
    CodeExpired = 7,
    /// Grant expired or was revoked.
    Expired = 8,
    /// Plugin manifest added scopes after sign-in.
    ScopesChanged = 9,
    /// User Client ID changed after sign-in.
    ClientIdChanged = 10,
    /// Required user Client ID is missing.
    ClientIdMissing = 11,
    /// Fixed loopback port is already in use.
    PortInUse = 12,
    /// Provider returned an OAuth error.
    Provider = 13,
    /// Flash relay or provider had a server error.
    Server = 14,
    /// Rate limited by provider or relay.
    RateLimited = 15,
    /// OS keychain failed or denied access; `host_status` holds the OS number.
    SecretStore = 16,
    /// Registration is not active in this build.
    Unavailable = 17,
    /// Organization admin consent is required.
    AdminConsent = 18,
}

/// `FlashOAuthGrantRecord.flags` bit: uses a development OAuth registration.
pub const FLASH_OAUTH_FLAG_DEVELOPMENT_REGISTRATION: u32 = 1;
/// `FlashOAuthGrantRecord.flags` bit: token exchange and refresh pass through Flash's server.
pub const FLASH_OAUTH_FLAG_THROUGH_FLASH_SERVER: u32 = 2;
/// `FlashOAuthGrantRecord.flags` bit: uses the user's own Client ID setting.
pub const FLASH_OAUTH_FLAG_USER_CLIENT_ID: u32 = 4;
/// `FlashOAuthGrantRecord.flags` bit: uses RFC 8628 device flow.
pub const FLASH_OAUTH_FLAG_DEVICE_FLOW: u32 = 8;
/// `FlashOAuthGrantRecord.flags` bit: provider granted fewer scopes than requested.
pub const FLASH_OAUTH_FLAG_SCOPES_PARTIAL: u32 = 16;
/// `FlashOAuthGrantRecord.flags` bit: last sign-out could not revoke the grant at the provider.
pub const FLASH_OAUTH_FLAG_REVOKE_UNREACHED: u32 = 32;

/// One OAuth grant record in a `FLASH_LIST_KIND_PLUGIN_OAUTH` list block (80 bytes, align 8).
/// Readers stride by `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashOAuthGrantRecord {
    /// A `FlashOAuthState` value.
    pub state: u32,
    /// A `FlashOAuthReason` value.
    pub reason: u32,
    /// `FLASH_OAUTH_FLAG_*` bits.
    pub flags: u32,
    /// OS error number behind `FLASH_OAUTH_REASON_SECRET_STORE`, else 0.
    pub host_status: i32,
    /// Unix seconds when signed in, else 0.
    pub signed_in_at: i64,
    /// Unix seconds when the current browser/device authorization expires, else 0.
    pub code_expires_at: i64,
    /// Provider display name (for example `"Spotify"`).
    pub provider_name: FlashTextRef,
    /// URL the app opens in the browser (`IN_BROWSER` or `CODE_SHOWN`).
    pub open_url: FlashTextRef,
    /// Scheme-stripped verification URI (`CODE_SHOWN`).
    pub shown_uri: FlashTextRef,
    /// User-facing device code (`CODE_SHOWN`).
    pub user_code: FlashTextRef,
    /// Portless redirect URI to register in a user-owned app (`USER_CLIENT_ID`).
    pub setup_redirect_uri: FlashTextRef,
    /// Provider page where the user can remove Flash's access.
    pub manage_url: FlashTextRef,
}

const _: () = assert!(
    std::mem::size_of::<FlashOAuthGrantRecord>() == flash_core::lists::OAUTH_GRANT_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashOAuthGrantRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashOAuthGrantRecord, state) == 0);
const _: () = assert!(std::mem::offset_of!(FlashOAuthGrantRecord, reason) == 4);
const _: () = assert!(std::mem::offset_of!(FlashOAuthGrantRecord, flags) == 8);
const _: () = assert!(std::mem::offset_of!(FlashOAuthGrantRecord, host_status) == 12);
const _: () = assert!(std::mem::offset_of!(FlashOAuthGrantRecord, signed_in_at) == 16);
const _: () = assert!(std::mem::offset_of!(FlashOAuthGrantRecord, code_expires_at) == 24);
const _: () = assert!(std::mem::offset_of!(FlashOAuthGrantRecord, provider_name) == 32);
const _: () = assert!(std::mem::offset_of!(FlashOAuthGrantRecord, open_url) == 40);
const _: () = assert!(std::mem::offset_of!(FlashOAuthGrantRecord, shown_uri) == 48);
const _: () = assert!(std::mem::offset_of!(FlashOAuthGrantRecord, user_code) == 56);
const _: () = assert!(std::mem::offset_of!(FlashOAuthGrantRecord, setup_redirect_uri) == 64);
const _: () = assert!(std::mem::offset_of!(FlashOAuthGrantRecord, manage_url) == 72);

const _: () =
    assert!(FlashOAuthState::SignedOut as u32 == flash_core::oauth::OAuthState::SignedOut as u32);
const _: () =
    assert!(FlashOAuthState::SigningOut as u32 == flash_core::oauth::OAuthState::SigningOut as u32);
const _: () = assert!(FlashOAuthReason::None as u32 == flash_core::oauth::OAuthReason::None as u32);
const _: () = assert!(
    FlashOAuthReason::AdminConsent as u32 == flash_core::oauth::OAuthReason::AdminConsent as u32
);
const _: () = assert!(
    FLASH_OAUTH_FLAG_DEVELOPMENT_REGISTRATION
        == flash_core::oauth::OAUTH_FLAG_DEVELOPMENT_REGISTRATION
);
const _: () = assert!(
    FLASH_OAUTH_FLAG_THROUGH_FLASH_SERVER == flash_core::oauth::OAUTH_FLAG_THROUGH_FLASH_SERVER
);
const _: () =
    assert!(FLASH_OAUTH_FLAG_USER_CLIENT_ID == flash_core::oauth::OAUTH_FLAG_USER_CLIENT_ID);
const _: () = assert!(FLASH_OAUTH_FLAG_DEVICE_FLOW == flash_core::oauth::OAUTH_FLAG_DEVICE_FLOW);
const _: () =
    assert!(FLASH_OAUTH_FLAG_SCOPES_PARTIAL == flash_core::oauth::OAUTH_FLAG_SCOPES_PARTIAL);
const _: () =
    assert!(FLASH_OAUTH_FLAG_REVOKE_UNREACHED == flash_core::oauth::OAUTH_FLAG_REVOKE_UNREACHED);
const _: () = assert!(
    super::lists::FlashListKind::PluginOauth as u32
        == flash_core::lists::ListKind::PluginOAuth as u32
);
