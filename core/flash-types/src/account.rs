//! The signed-in account and its sessions, as `GET /v1/account` and `GET /v1/account/sessions`
//! answer them.

use serde::{Deserialize, Serialize};

use crate::auth::Provider;
use crate::sync::SyncMarker;

/// The account of the caller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct Account {
    /// The verified address, as entered at sign-up or at the last address change.
    pub email: String,
    /// When the account was created, in Unix seconds.
    pub created_at: i64,
    /// Whether an authenticator app guards sign-in (TOTP only; see `second_factor_on`).
    pub two_factor: bool,
    /// Unused backup codes; zero without two-factor sign-in.
    pub backup_codes_left: u32,
    /// The pending deletion, if one was requested.
    pub deletion: Option<Deletion>,
    /// A two-factor recovery that is waiting or can be finished, if one was started.
    pub two_factor_recovery: Option<TwoFactorRecovery>,
    /// The last address change, while the previous address can still undo it.
    pub email_change: Option<EmailChange>,
    /// The second address the security notices also go to, if one was confirmed.
    pub notification_address: Option<NotificationAddress>,
    /// The ways in the account has; absent from a server before provider sign-in and passkeys.
    #[serde(default)]
    pub sign_in: SignInMethods,
    /// Whether a password or provider sign-in also needs a second factor: an authenticator app or
    /// a passkey. The store's two-factor rule reads this, never `two_factor` alone.
    #[serde(default)]
    pub second_factor_on: bool,
    /// Current sync generation and revision; absent for an account that has never synced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<SyncMarker>,
}

/// What an [`Account`] is made of; a struct, because the answer has more members than a
/// constructor should take one by one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountParts {
    pub email: String,
    pub created_at: i64,
    pub two_factor: bool,
    pub backup_codes_left: u32,
    pub deletion: Option<Deletion>,
    pub two_factor_recovery: Option<TwoFactorRecovery>,
    pub email_change: Option<EmailChange>,
    pub notification_address: Option<NotificationAddress>,
    pub sign_in: SignInMethods,
    pub second_factor_on: bool,
}

impl Account {
    #[must_use]
    pub fn new(parts: AccountParts) -> Self {
        let AccountParts {
            email,
            created_at,
            two_factor,
            backup_codes_left,
            deletion,
            two_factor_recovery,
            email_change,
            notification_address,
            sign_in,
            second_factor_on,
        } = parts;
        Self {
            email,
            created_at,
            two_factor,
            backup_codes_left,
            deletion,
            two_factor_recovery,
            email_change,
            notification_address,
            sign_in,
            second_factor_on,
            sync: None,
        }
    }

    /// Attaches or clears the account's sync marker.
    #[must_use]
    pub const fn with_sync(mut self, sync: Option<SyncMarker>) -> Self {
        self.sync = sync;
        self
    }
}

/// The ways into an account: a password, connected providers and passkeys.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct SignInMethods {
    pub password: bool,
    pub identities: u32,
    pub passkeys: u32,
}

impl SignInMethods {
    #[must_use]
    pub fn new(password: bool, identities: u32, passkeys: u32) -> Self {
        Self {
            password,
            identities,
            passkeys,
        }
    }
}

/// A provider account connected to the flash account, as `GET /v1/account/identities` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct Identity {
    /// The id, for `DELETE /v1/account/identities/{id}`.
    pub id: i64,
    pub provider: Provider,
    /// The address the provider gave, for display; it never decides anything.
    pub provider_email: Option<String>,
    /// In Unix seconds.
    pub created_at: i64,
    /// The last sign-in through it, in Unix seconds.
    pub last_used_at: i64,
}

impl Identity {
    #[must_use]
    pub fn new(
        id: i64,
        provider: Provider,
        provider_email: Option<String>,
        created_at: i64,
        last_used_at: i64,
    ) -> Self {
        Self {
            id,
            provider,
            provider_email,
            created_at,
            last_used_at,
        }
    }
}

/// A two-factor recovery: from `completes_at` it can be finished with the password alone, which
/// turns two-factor sign-in off; until then any signed-in session can cancel it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct TwoFactorRecovery {
    /// When the account's address confirmed it, in Unix seconds.
    pub requested_at: i64,
    /// When it can be finished, in Unix seconds.
    pub completes_at: i64,
    /// Whether it can be finished now.
    pub ready: bool,
}

impl TwoFactorRecovery {
    #[must_use]
    pub fn new(requested_at: i64, completes_at: i64, ready: bool) -> Self {
        Self {
            requested_at,
            completes_at,
            ready,
        }
    }
}

/// An address change that the previous address can still undo until `revert_until`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct EmailChange {
    /// When the address changed, in Unix seconds.
    pub changed_at: i64,
    /// Until when the previous address can undo it, in Unix seconds.
    pub revert_until: i64,
}

impl EmailChange {
    #[must_use]
    pub fn new(changed_at: i64, revert_until: i64) -> Self {
        Self {
            changed_at,
            revert_until,
        }
    }
}

/// A second address for the account's security notices. It can never be used to sign in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct NotificationAddress {
    /// The address, as entered.
    pub email: String,
    /// When its link was used, in Unix seconds.
    pub verified_at: i64,
}

impl NotificationAddress {
    #[must_use]
    pub fn new(email: String, verified_at: i64) -> Self {
        Self { email, verified_at }
    }
}

/// A deletion that runs at `purge_at` unless it is cancelled first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct Deletion {
    /// When the account and its data are removed, in Unix seconds.
    pub purge_at: i64,
}

impl Deletion {
    #[must_use]
    pub fn new(purge_at: i64) -> Self {
        Self { purge_at }
    }
}

/// One signed-in browser or app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct Session {
    /// The session's id, for `DELETE /v1/account/sessions/{id}`.
    pub id: i64,
    pub kind: SessionKind,
    /// The app's display name for an app session; absent for a browser.
    pub client: Option<String>,
    /// When the session was created, in Unix seconds.
    pub created_at: i64,
    /// When the session was last used, in Unix seconds, to within a few minutes.
    pub last_seen_at: i64,
    /// Whether this is the session that asked.
    pub current: bool,
}

impl Session {
    #[must_use]
    pub fn new(
        id: i64,
        kind: SessionKind,
        client: Option<String>,
        created_at: i64,
        last_seen_at: i64,
        current: bool,
    ) -> Self {
        Self {
            id,
            kind,
            client,
            created_at,
            last_seen_at,
            current,
        }
    }
}

/// What a session signs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SessionKind {
    /// A browser, through the session cookie.
    Web,
    /// A desktop app, through access and refresh tokens.
    App,
    /// A kind newer than this crate. The server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}
