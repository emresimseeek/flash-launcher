//! Cloud account client, host-services seam, and background cloud worker.

pub mod api;
#[cfg(test)]
mod fake_api;
pub(crate) mod gated_host;
#[cfg(test)]
mod net_tests;
pub mod origin;
#[cfg(test)]
mod origin_tests;
pub mod schedule;
pub mod session;
#[cfg(test)]
mod tests;
pub mod worker;

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use flash_http::{ProxyChoice, ProxySetting, ProxySettings, resolve_proxy_choice};

use crate::clock::CoreClock;
use crate::core::EventSink;

pub use origin::{CloudOrigins, Origin};
pub use session::{SECRET_KEY_BYTES, SECRET_VALUE_BYTES};
pub use worker::CloudService;

/// Host callback status codes (`FLASH_HOST_*`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostStatus {
    /// Operation succeeded.
    Ok = 0,
    /// Key was not found in the secret store.
    NotFound = 1,
    /// User denied access or the secret store cannot prompt.
    Denied = 2,
    /// Value exceeded the buffer capacity.
    TooLarge = 3,
    /// Any other host error.
    Failed = 4,
}

impl HostStatus {
    /// Converts a raw C status code; unknown values map to `Failed`.
    #[must_use]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Ok,
            1 => Self::NotFound,
            2 => Self::Denied,
            3 => Self::TooLarge,
            _ => Self::Failed,
        }
    }
}

/// Result of a host secret read.
#[derive(Debug, PartialEq, Eq)]
pub enum SecretReadResult {
    /// Secret bytes found.
    Found(Vec<u8>),
    /// Key does not exist in the store.
    NotFound,
    /// Access denied with OS status number.
    Denied(i32),
    /// Stored value exceeded the read buffer with OS status number.
    TooLarge(i32),
    /// Other failure with OS status number.
    Failed(i32),
}

/// App-provided OS keychain and proxy-settings callbacks (`FlashHostServices`).
///
/// Called only from the core's cloud worker (or `flash_test_host_services_roundtrip`), never on
/// the search, keystroke, or UI thread.
pub trait HostServices: Send + Sync {
    /// Reads the secret stored under opaque ASCII `key`.
    fn secret_read(&self, key: &str) -> SecretReadResult;

    /// Replaces or inserts `value` under opaque ASCII `key`.
    fn secret_write(&self, key: &str, value: &[u8]) -> Result<(), (HostStatus, i32)>;

    /// Deletes `key`. Deleting a missing key returns `Ok(())`.
    fn secret_delete(&self, key: &str) -> Result<(), (HostStatus, i32)>;

    /// Reads the OS proxy settings text (`key=value` lines, at most `PROXY_TEXT_BYTES`).
    fn proxy_read(&self) -> Result<String, (HostStatus, i32)>;
}

/// Lifecycle state of the Flash account (`FlashAccountState`). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccountState {
    /// Signed out.
    #[default]
    SignedOut = 0,
    /// Requesting a device sign-in code.
    Starting = 1,
    /// Showing the code and polling for approval.
    AwaitingApproval = 2,
    /// Signed in.
    SignedIn = 3,
    /// Revoking session and clearing local credentials.
    SigningOut = 4,
}

impl AccountState {
    /// Converts a raw C enum value.
    #[must_use]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::SignedOut),
            1 => Some(Self::Starting),
            2 => Some(Self::AwaitingApproval),
            3 => Some(Self::SignedIn),
            4 => Some(Self::SigningOut),
            _ => None,
        }
    }
}

/// Why the last account operation failed or the user was signed out (`FlashAccountReason`).
/// Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccountReason {
    /// No error.
    #[default]
    None = 0,
    /// Server unreachable.
    Offline = 1,
    /// Proxy refused `CONNECT`.
    Proxy = 2,
    /// OS reports automatic proxy configuration only.
    ProxyAutoUnsupported = 3,
    /// TLS certificate was not trusted.
    Tls = 4,
    /// Sign-in declined in browser.
    Declined = 5,
    /// Device code expired before approval.
    CodeExpired = 6,
    /// Session ended on the server.
    SessionEnded = 7,
    /// Keychain failed or denied access.
    SecretStore = 8,
    /// Unexpected server response or protocol error.
    Server = 9,
    /// Rate limited by the server.
    RateLimited = 10,
    /// Signed out locally, but server revoke could not be reached.
    SignOutUnreached = 11,
}

impl AccountReason {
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
            6 => Some(Self::CodeExpired),
            7 => Some(Self::SessionEnded),
            8 => Some(Self::SecretStore),
            9 => Some(Self::Server),
            10 => Some(Self::RateLimited),
            11 => Some(Self::SignOutUnreached),
            _ => None,
        }
    }
}

/// An account server is configured (`FLASH_ACCOUNT_FLAG_SERVER`).
pub const ACCOUNT_FLAG_SERVER: u32 = 1;
/// Active server is a development origin (`FLASH_ACCOUNT_FLAG_DEVELOPMENT_SERVER`).
pub const ACCOUNT_FLAG_DEVELOPMENT_SERVER: u32 = 2;
/// Signed in, last read failed or not yet completed (`FLASH_ACCOUNT_FLAG_STALE`).
pub const ACCOUNT_FLAG_STALE: u32 = 4;
/// Two-factor sign-in is enabled (`FLASH_ACCOUNT_FLAG_TWO_FACTOR`).
pub const ACCOUNT_FLAG_TWO_FACTOR: u32 = 8;
/// Account deletion is pending (`FLASH_ACCOUNT_FLAG_DELETION_PENDING`).
pub const ACCOUNT_FLAG_DELETION_PENDING: u32 = 16;
/// Two-factor recovery is in its waiting period (`FLASH_ACCOUNT_FLAG_RECOVERY_WAITING`).
pub const ACCOUNT_FLAG_RECOVERY_WAITING: u32 = 32;
/// Two-factor recovery can now be finished (`FLASH_ACCOUNT_FLAG_RECOVERY_DUE`).
pub const ACCOUNT_FLAG_RECOVERY_DUE: u32 = 64;
/// Recent email change can still be reverted (`FLASH_ACCOUNT_FLAG_EMAIL_CHANGE_OPEN`).
pub const ACCOUNT_FLAG_EMAIL_CHANGE_OPEN: u32 = 128;

/// One-shot notice bit: two-factor recovery started (`FLASH_ACCOUNT_NOTICE_RECOVERY_WAITING`).
pub const ACCOUNT_NOTICE_RECOVERY_WAITING: u32 = 1;
/// One-shot notice bit: two-factor recovery is now due (`FLASH_ACCOUNT_NOTICE_RECOVERY_DUE`).
pub const ACCOUNT_NOTICE_RECOVERY_DUE: u32 = 2;

/// Payload of `Event::AccountChanged`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AccountChange {
    /// `ACCOUNT_NOTICE_*` bits to post once now.
    pub notices: u32,
}

/// Lock-free snapshot read by `flash_account_get`.
///
/// Hand-written `Debug` redacts email, `user_code`, verification URIs, and `server_origin` so no
/// user-identifying or code text reaches debug logs.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct AccountSnapshot {
    /// Current lifecycle state.
    pub state: AccountState,
    /// Last failure or sign-out reason.
    pub reason: AccountReason,
    /// `ACCOUNT_FLAG_*` bits.
    pub flags: u32,
    /// Remaining backup codes.
    pub backup_codes_left: u32,
    /// Device code expiry in Unix seconds, or 0.
    pub code_expires_at: i64,
    /// Last successful account read in Unix seconds, or 0.
    pub checked_at: i64,
    /// Pending deletion purge time in Unix seconds, or 0.
    pub deletion_purge_at: i64,
    /// Recovery requested timestamp in Unix seconds, or 0.
    pub recovery_requested_at: i64,
    /// Recovery completion timestamp in Unix seconds, or 0.
    pub recovery_completes_at: i64,
    /// Email change timestamp in Unix seconds, or 0.
    pub email_changed_at: i64,
    /// Email change revert deadline in Unix seconds, or 0.
    pub email_revert_until: i64,
    /// OS status number for `AccountReason::SecretStore`, or 0.
    pub host_status: i32,
    /// Signed-in account email address.
    pub email: String,
    /// User-visible sign-in code while awaiting approval.
    pub user_code: String,
    /// Verification page URL shown to the user.
    pub verification_uri: String,
    /// Verification URL with pre-filled code opened in the browser.
    pub verification_uri_complete: String,
    /// Website account management URL (`<site>/account`).
    pub manage_url: String,
    /// Active development origin, or empty.
    pub server_origin: String,
}

impl fmt::Debug for AccountSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountSnapshot")
            .field("state", &self.state)
            .field("reason", &self.reason)
            .field("flags", &self.flags)
            .field("backup_codes_left", &self.backup_codes_left)
            .field("code_expires_at", &self.code_expires_at)
            .field("checked_at", &self.checked_at)
            .field("host_status", &self.host_status)
            .field("email", &"***")
            .field("user_code", &"***")
            .field("verification_uri", &"***")
            .field("verification_uri_complete", &"***")
            .field("manage_url", &"***")
            .field("server_origin", &"***")
            .finish_non_exhaustive()
    }
}

/// Active device-code flow kept in RAM only on the cloud worker.
#[derive(Clone)]
pub struct DeviceFlow {
    /// Opaque device code polled against `/oauth/token`.
    pub device_code: String,
    /// User-visible verification code.
    pub user_code: String,
    /// Verification URL shown to the user.
    pub verification_uri: String,
    /// Optional verification URL with pre-filled code.
    pub verification_uri_complete: String,
    /// Device code expiry timestamp in Unix seconds.
    pub expires_at: i64,
    /// Current polling interval in seconds.
    pub interval_s: u64,
    /// Next scheduled poll timestamp in Unix seconds.
    pub next_poll_at: i64,
    /// Canonical API origin this flow belongs to.
    pub api_origin: String,
}

impl fmt::Debug for DeviceFlow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceFlow")
            .field("device_code", &"***")
            .field("user_code", &"***")
            .field("verification_uri", &"***")
            .field("verification_uri_complete", &"***")
            .field("expires_at", &self.expires_at)
            .field("interval_s", &self.interval_s)
            .field("next_poll_at", &self.next_poll_at)
            .finish_non_exhaustive()
    }
}

/// Inputs used to construct a [`CloudService`].
pub struct CloudServiceConfig {
    /// Core data directory (holds `cloud/session.json`).
    pub data_dir: PathBuf,
    /// Core clock.
    pub clock: Arc<CoreClock>,
    /// Event sink for `Event::AccountChanged`.
    pub events: Option<EventSink>,
    /// App-provided keychain and proxy callbacks.
    pub host: Arc<dyn HostServices>,
    /// Factory creating one transport per network operation.
    pub transport: Arc<dyn api::CloudTransportFactory>,
    /// Initial `core.developer_mode` value.
    pub developer_mode: bool,
    /// Initial `[cloud] origin` value.
    pub dev_origin: String,
    /// Initial `[network] proxy` value.
    pub proxy_setting: ProxySetting,
}

/// Reads the OS proxy text once (when `setting` is `System`) and computes the effective
/// [`ProxyChoice`] for `target_host`.
#[must_use]
pub fn read_proxy_choice(
    host: &dyn HostServices,
    setting: &ProxySetting,
    target_host: &str,
) -> ProxyChoice {
    if !matches!(setting, ProxySetting::System) {
        return resolve_proxy_choice(setting, None, target_host);
    }
    match host.proxy_read() {
        Ok(text) => {
            let (parsed, invalid) = ProxySettings::parse(&text);
            if invalid {
                tracing::warn!(target: "flash::cloud", "proxy_settings_invalid");
            }
            resolve_proxy_choice(setting, Some(&parsed), target_host)
        }
        Err((status, os_status)) => {
            tracing::warn!(
                target: "flash::cloud",
                host_status = ?status,
                os_status,
                "proxy settings read failed; using direct"
            );
            ProxyChoice::default()
        }
    }
}

/// Exercises `secret_write`, `secret_read`, `secret_delete`, and `proxy_read` on the calling
/// thread for `flash_test_host_services_roundtrip`. Never logs the value.
pub fn roundtrip_host_services(host: &dyn HostServices) -> Result<(), String> {
    const TEST_KEY: &str = "host-services-roundtrip";
    static SEQ: AtomicU64 = AtomicU64::new(1);

    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let now_nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut hasher = blake3::Hasher::new();
    hasher.update(&seq.to_le_bytes());
    hasher.update(&now_nanos.to_le_bytes());
    hasher.update(&std::process::id().to_le_bytes());
    hasher.update(&Instant::now().elapsed().as_nanos().to_le_bytes());
    let value = *hasher.finalize().as_bytes();

    if let Err((status, os)) = host.secret_write(TEST_KEY, &value) {
        return Err(format!("secret_write failed: status={status:?} os={os}"));
    }
    match host.secret_read(TEST_KEY) {
        SecretReadResult::Found(got) if got.as_slice() == value.as_slice() => {}
        SecretReadResult::Found(_) => {
            let _ = host.secret_delete(TEST_KEY);
            return Err("secret_read returned mismatched bytes".to_owned());
        }
        other => {
            let _ = host.secret_delete(TEST_KEY);
            return Err(format!("secret_read failed: {other:?}"));
        }
    }
    if let Err((status, os)) = host.secret_delete(TEST_KEY) {
        return Err(format!("secret_delete failed: status={status:?} os={os}"));
    }
    match host.secret_read(TEST_KEY) {
        SecretReadResult::NotFound => {}
        other => {
            return Err(format!(
                "secret_read after delete expected NotFound, got {other:?}"
            ));
        }
    }
    match host.proxy_read() {
        Ok(text) => {
            let _ = ProxySettings::parse(&text);
            Ok(())
        }
        Err((status, os)) => Err(format!("proxy_read failed: status={status:?} os={os}")),
    }
}
