//! C-compatible password-manager event types crossing the bridge.

use super::status::FlashStr;

/// Outcome of a password-manager secret fetch (`FlashSecretReady.outcome`). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashSecretOutcome {
    /// `secret` holds the UTF-8 bytes to copy.
    Copied = 0,
    /// `message` says why the fetch failed; `secret` is empty.
    Failed = 1,
}

/// Kind of secret fetched from a password manager (`FlashSecretReady.kind`). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashSecretKind {
    /// A login password.
    Password = 0,
    /// A one-time password code.
    OneTimeCode = 1,
}

/// Payload for `FLASH_EVENT_KIND_SECRET_READY`, 56 bytes, align 8. Borrowed for the callback only.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashSecretReady {
    /// `sizeof(FlashSecretReady)` (56).
    pub struct_size: u32,
    /// A `FlashSecretOutcome` value.
    pub outcome: u32,
    /// The run id written by `flash_secret_fetch`.
    pub run_id: u64,
    /// `COPIED` only: UTF-8 secret bytes. Copy inside the callback; the core overwrites these
    /// bytes with zeros immediately after the callback returns.
    pub secret: FlashStr,
    /// `FAILED` only: user-facing explanation, shown and never logged; empty on `COPIED`.
    pub message: FlashStr,
    /// A `FlashSecretKind` value.
    pub kind: u32,
    /// Clear the copy after this many milliseconds if it is still on the clipboard; 0 means never.
    pub clear_after_ms: u32,
}

/// Lock status of the Bitwarden vault (`FlashVaultState.status`). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashVaultStatus {
    /// The vault is locked; no session key is held.
    Locked = 0,
    /// The vault is unlocked; a session key is held in memory.
    Unlocked = 1,
}

/// Payload for `FLASH_EVENT_KIND_VAULT_STATE`, 40 bytes, align 8. Borrowed for the callback only.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashVaultState {
    /// `sizeof(FlashVaultState)` (40).
    pub struct_size: u32,
    /// A `FlashVaultStatus` value.
    pub status: u32,
    /// The unlock run id this answers; 0 for a lock or a refreshed idle deadline.
    pub run_id: u64,
    /// Failure explanation on a failed unlock; empty otherwise; shown, never logged.
    pub message: FlashStr,
    /// `UNLOCKED`: call `flash_passwords_expire` after this many milliseconds; 0 when `LOCKED`.
    pub lock_after_ms: u64,
}

const _: () = assert!(std::mem::size_of::<FlashSecretReady>() == 56);
const _: () = assert!(std::mem::align_of::<FlashSecretReady>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashSecretReady, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashSecretReady, outcome) == 4);
const _: () = assert!(std::mem::offset_of!(FlashSecretReady, run_id) == 8);
const _: () = assert!(std::mem::offset_of!(FlashSecretReady, secret) == 16);
const _: () = assert!(std::mem::offset_of!(FlashSecretReady, message) == 32);
const _: () = assert!(std::mem::offset_of!(FlashSecretReady, kind) == 48);
const _: () = assert!(std::mem::offset_of!(FlashSecretReady, clear_after_ms) == 52);

const _: () = assert!(std::mem::size_of::<FlashVaultState>() == 40);
const _: () = assert!(std::mem::align_of::<FlashVaultState>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashVaultState, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashVaultState, status) == 4);
const _: () = assert!(std::mem::offset_of!(FlashVaultState, run_id) == 8);
const _: () = assert!(std::mem::offset_of!(FlashVaultState, message) == 16);
const _: () = assert!(std::mem::offset_of!(FlashVaultState, lock_after_ms) == 32);

const _: () =
    assert!(FlashSecretOutcome::Copied as u32 == flash_core::SecretOutcome::Copied as u32);
const _: () =
    assert!(FlashSecretOutcome::Failed as u32 == flash_core::SecretOutcome::Failed as u32);
const _: () = assert!(FlashSecretKind::Password as u32 == flash_core::SecretKind::Password as u32);
const _: () =
    assert!(FlashSecretKind::OneTimeCode as u32 == flash_core::SecretKind::OneTimeCode as u32);
const _: () = assert!(FlashVaultStatus::Locked as u32 == flash_core::VaultStatus::Locked as u32);
const _: () =
    assert!(FlashVaultStatus::Unlocked as u32 == flash_core::VaultStatus::Unlocked as u32);
