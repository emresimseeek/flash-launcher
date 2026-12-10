//! Host-services callback table and Flash account C ABI types.

use std::ffi::c_void;

use super::core::FlashTextRef;

/// Host callback succeeded.
pub const FLASH_HOST_OK: u32 = 0;
/// Key was not found in the host secret store.
pub const FLASH_HOST_NOT_FOUND: u32 = 1;
/// User denied access or the secret store cannot prompt (for example a locked keychain).
pub const FLASH_HOST_DENIED: u32 = 2;
/// Value did not fit in the caller-supplied buffer.
pub const FLASH_HOST_TOO_LARGE: u32 = 3;
/// Any other host error; `*out_os_status` carries the OS error number.
pub const FLASH_HOST_FAILED: u32 = 4;

/// Reads a secret from the OS keychain into `buf[..buf_cap]`, writing its length to `*out_len`
/// and the OS error number to `*out_os_status`.
pub type FlashSecretReadFn = Option<
    unsafe extern "C" fn(
        ctx: *mut c_void,
        key: *const u8,
        key_len: usize,
        buf: *mut u8,
        buf_cap: usize,
        out_len: *mut usize,
        out_os_status: *mut i32,
    ) -> u32,
>;

/// Replaces or inserts `value[..value_len]` under `key[..key_len]` in the OS keychain.
pub type FlashSecretWriteFn = Option<
    unsafe extern "C" fn(
        ctx: *mut c_void,
        key: *const u8,
        key_len: usize,
        value: *const u8,
        value_len: usize,
        out_os_status: *mut i32,
    ) -> u32,
>;

/// Deletes `key[..key_len]` from the OS keychain; deleting a missing key returns `FLASH_HOST_OK`.
pub type FlashSecretDeleteFn = Option<
    unsafe extern "C" fn(
        ctx: *mut c_void,
        key: *const u8,
        key_len: usize,
        out_os_status: *mut i32,
    ) -> u32,
>;

/// Reads the OS proxy settings as plain UTF-8 `key=value` lines into `buf[..buf_cap]`.
pub type FlashProxyReadFn = Option<
    unsafe extern "C" fn(
        ctx: *mut c_void,
        buf: *mut u8,
        buf_cap: usize,
        out_len: *mut usize,
        out_os_status: *mut i32,
    ) -> u32,
>;

/// Minimum valid `struct_size` of `FlashHostServices` (48 bytes).
pub const FLASH_HOST_SERVICES_V1_SIZE: usize = 48;

/// App-provided OS keychain and proxy-settings callbacks copied during `flash_core_new`.
///
/// `ctx` must stay usable from any thread until `flash_core_free` returns. Callbacks run only on
/// core worker threads (the cloud worker, an OAuth authorization or refresh, the calendar worker,
/// or `flash_test_host_services_roundtrip`), never on the keystroke, search, or UI thread; they
/// may block and must not call back into the core. Fields are only ever appended after
/// `struct_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashHostServices {
    /// `sizeof(FlashHostServices)` as the caller sees it; must be at least 48.
    pub struct_size: u32,
    /// Passed back to every callback unchanged.
    pub ctx: *mut c_void,
    /// Required secret-read callback.
    pub secret_read: FlashSecretReadFn,
    /// Required secret-write callback.
    pub secret_write: FlashSecretWriteFn,
    /// Required secret-delete callback.
    pub secret_delete: FlashSecretDeleteFn,
    /// Required OS proxy-settings reader callback.
    pub proxy_read: FlashProxyReadFn,
}

/// Payload for `FLASH_EVENT_KIND_ACCOUNT_CHANGED`, borrowed for the callback only (8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashAccountChange {
    /// `sizeof(FlashAccountChange)` (8).
    pub struct_size: u32,
    /// `FLASH_ACCOUNT_NOTICE_*` bits to post once now.
    pub notices: u32,
}

/// Notice bit: a two-factor recovery was started and is in its waiting period.
pub const FLASH_ACCOUNT_NOTICE_RECOVERY_WAITING: u32 = 1;
/// Notice bit: a two-factor recovery waiting period elapsed and can now be finished.
pub const FLASH_ACCOUNT_NOTICE_RECOVERY_DUE: u32 = 2;

/// Lifecycle state of the Flash account. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashAccountState {
    /// Not signed in.
    SignedOut = 0,
    /// Asking the server for a device sign-in code.
    Starting = 1,
    /// Showing the user code and polling for browser approval.
    AwaitingApproval = 2,
    /// Signed in.
    SignedIn = 3,
    /// Revoking the session and clearing local credentials.
    SigningOut = 4,
}

/// Why the last account operation failed or the user was signed out. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashAccountReason {
    /// No error.
    None = 0,
    /// Could not reach the server.
    Offline = 1,
    /// Proxy refused `CONNECT` (including 407).
    Proxy = 2,
    /// OS reports automatic proxy configuration only, which Flash does not evaluate.
    ProxyAutoUnsupported = 3,
    /// Server certificate was not trusted.
    Tls = 4,
    /// User declined sign-in in the browser.
    Declined = 5,
    /// Device sign-in code expired before approval.
    CodeExpired = 6,
    /// Session ended on the server (`invalid_grant` or repeated 401).
    SessionEnded = 7,
    /// OS keychain failed or refused access; `host_status` carries the OS number.
    SecretStore = 8,
    /// Unexpected server response or protocol error.
    Server = 9,
    /// Rate limited by the server (HTTP 429).
    RateLimited = 10,
    /// Local sign-out succeeded, but the server could not be reached to revoke the session.
    SignOutUnreached = 11,
}

/// An account server is configured; Settings should list the Account page.
pub const FLASH_ACCOUNT_FLAG_SERVER: u32 = 1;
/// The active server is a developer-mode development origin.
pub const FLASH_ACCOUNT_FLAG_DEVELOPMENT_SERVER: u32 = 2;
/// Signed in, but the last account read failed or none has completed yet.
pub const FLASH_ACCOUNT_FLAG_STALE: u32 = 4;
/// Two-factor sign-in is enabled on the account.
pub const FLASH_ACCOUNT_FLAG_TWO_FACTOR: u32 = 8;
/// Account deletion is scheduled (`deletion_purge_at`).
pub const FLASH_ACCOUNT_FLAG_DELETION_PENDING: u32 = 16;
/// Two-factor recovery is in its waiting period.
pub const FLASH_ACCOUNT_FLAG_RECOVERY_WAITING: u32 = 32;
/// Two-factor recovery can now be finished.
pub const FLASH_ACCOUNT_FLAG_RECOVERY_DUE: u32 = 64;
/// A recent email address change can still be reverted (`email_revert_until`).
pub const FLASH_ACCOUNT_FLAG_EMAIL_CHANGE_OPEN: u32 = 128;

/// One account record in a `FLASH_LIST_KIND_ACCOUNT` block (128 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashAccountRecord {
    /// A `FlashAccountState` value.
    pub state: u32,
    /// A `FlashAccountReason` value.
    pub reason: u32,
    /// `FLASH_ACCOUNT_FLAG_*` bits.
    pub flags: u32,
    /// Remaining two-factor backup codes; 0 when off or unknown.
    pub backup_codes_left: u32,
    /// Device code expiry in Unix seconds while `AWAITING_APPROVAL`, else 0.
    pub code_expires_at: i64,
    /// Last successful account read in Unix seconds, or 0 if never read.
    pub checked_at: i64,
    /// Scheduled account deletion timestamp in Unix seconds, or 0 if none.
    pub deletion_purge_at: i64,
    /// Recovery request timestamp in Unix seconds, or 0 if none.
    pub recovery_requested_at: i64,
    /// Recovery completion timestamp in Unix seconds, or 0 if none.
    pub recovery_completes_at: i64,
    /// Email change timestamp in Unix seconds, or 0 if none.
    pub email_changed_at: i64,
    /// Deadline until which the previous address can revert the change, or 0 if none.
    pub email_revert_until: i64,
    /// OS status number behind `FLASH_ACCOUNT_REASON_SECRET_STORE`, else 0.
    pub host_status: i32,
    /// Named padding; always 0.
    pub padding: u32,
    /// Signed-in email address, UTF-8.
    pub email: FlashTextRef,
    /// User-visible sign-in code while `AWAITING_APPROVAL`, UTF-8.
    pub user_code: FlashTextRef,
    /// Verification page URL shown to the user, UTF-8.
    pub verification_uri: FlashTextRef,
    /// Verification URL with pre-filled code opened in the browser; empty means open `verification_uri`.
    pub verification_uri_complete: FlashTextRef,
    /// Account management URL (`<site>/account`), UTF-8.
    pub manage_url: FlashTextRef,
    /// Active development server origin, or empty in production / when no server is configured.
    pub server_origin: FlashTextRef,
}

const _: () = assert!(std::mem::size_of::<FlashHostServices>() == FLASH_HOST_SERVICES_V1_SIZE);
const _: () = assert!(std::mem::align_of::<FlashHostServices>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashHostServices, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashHostServices, ctx) == 8);
const _: () = assert!(std::mem::offset_of!(FlashHostServices, secret_read) == 16);
const _: () = assert!(std::mem::offset_of!(FlashHostServices, secret_write) == 24);
const _: () = assert!(std::mem::offset_of!(FlashHostServices, secret_delete) == 32);
const _: () = assert!(std::mem::offset_of!(FlashHostServices, proxy_read) == 40);

const _: () = assert!(std::mem::size_of::<FlashAccountChange>() == 8);
const _: () = assert!(std::mem::align_of::<FlashAccountChange>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashAccountChange, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashAccountChange, notices) == 4);

const _: () =
    assert!(std::mem::size_of::<FlashAccountRecord>() == flash_core::lists::ACCOUNT_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashAccountRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, state) == 0);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, reason) == 4);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, flags) == 8);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, backup_codes_left) == 12);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, code_expires_at) == 16);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, checked_at) == 24);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, deletion_purge_at) == 32);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, recovery_requested_at) == 40);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, recovery_completes_at) == 48);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, email_changed_at) == 56);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, email_revert_until) == 64);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, host_status) == 72);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, padding) == 76);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, email) == 80);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, user_code) == 88);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, verification_uri) == 96);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, verification_uri_complete) == 104);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, manage_url) == 112);
const _: () = assert!(std::mem::offset_of!(FlashAccountRecord, server_origin) == 120);

const _: () = assert!(FLASH_HOST_OK == flash_core::HostStatus::Ok as u32);
const _: () = assert!(FLASH_HOST_NOT_FOUND == flash_core::HostStatus::NotFound as u32);
const _: () = assert!(FLASH_HOST_DENIED == flash_core::HostStatus::Denied as u32);
const _: () = assert!(FLASH_HOST_TOO_LARGE == flash_core::HostStatus::TooLarge as u32);
const _: () = assert!(FLASH_HOST_FAILED == flash_core::HostStatus::Failed as u32);
const _: () = assert!(FLASH_ACCOUNT_FLAG_SERVER == flash_core::ACCOUNT_FLAG_SERVER);
const _: () =
    assert!(FLASH_ACCOUNT_FLAG_DEVELOPMENT_SERVER == flash_core::ACCOUNT_FLAG_DEVELOPMENT_SERVER);
const _: () = assert!(FLASH_ACCOUNT_FLAG_STALE == flash_core::ACCOUNT_FLAG_STALE);
const _: () = assert!(FLASH_ACCOUNT_FLAG_TWO_FACTOR == flash_core::ACCOUNT_FLAG_TWO_FACTOR);
const _: () =
    assert!(FLASH_ACCOUNT_FLAG_DELETION_PENDING == flash_core::ACCOUNT_FLAG_DELETION_PENDING);
const _: () =
    assert!(FLASH_ACCOUNT_FLAG_RECOVERY_WAITING == flash_core::ACCOUNT_FLAG_RECOVERY_WAITING);
const _: () = assert!(FLASH_ACCOUNT_FLAG_RECOVERY_DUE == flash_core::ACCOUNT_FLAG_RECOVERY_DUE);
const _: () =
    assert!(FLASH_ACCOUNT_FLAG_EMAIL_CHANGE_OPEN == flash_core::ACCOUNT_FLAG_EMAIL_CHANGE_OPEN);
const _: () =
    assert!(FLASH_ACCOUNT_NOTICE_RECOVERY_WAITING == flash_core::ACCOUNT_NOTICE_RECOVERY_WAITING);
const _: () = assert!(FLASH_ACCOUNT_NOTICE_RECOVERY_DUE == flash_core::ACCOUNT_NOTICE_RECOVERY_DUE);
const _: () =
    assert!(FlashAccountState::SignedOut as u32 == flash_core::AccountState::SignedOut as u32);
const _: () =
    assert!(FlashAccountState::SigningOut as u32 == flash_core::AccountState::SigningOut as u32);
const _: () = assert!(FlashAccountReason::None as u32 == flash_core::AccountReason::None as u32);
const _: () = assert!(
    FlashAccountReason::SignOutUnreached as u32
        == flash_core::AccountReason::SignOutUnreached as u32
);
