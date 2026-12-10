//! The bodies of `/v1/auth/*`, `/v1/account/*` and `/v1/device/*`: the site's pages send and read
//! these. Every type that carries a password, code, token or seed prints it as `***` in `Debug`.

use serde::{Deserialize, Serialize};

use crate::account::TwoFactorRecovery;
use crate::passkey::AuthenticationResponseJson;
use crate::redact::redacted_debug;

/// `POST /v1/auth/sign-up`: the address the sign-up link goes to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SignUpRequest {
    pub email: String,
}

/// `POST /v1/auth/sign-up/complete`: the link's token and the new account's password.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SignUpComplete {
    pub token: String,
    pub password: String,
}
redacted_debug!(SignUpComplete { ; token, password });

/// `POST /v1/auth/sign-in`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SignInRequest {
    pub email: String,
    pub password: String,
}
redacted_debug!(SignInRequest { email ; password });

/// What a correct password (and second factor) leads to.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(tag = "status", rename_all = "snake_case")]
#[non_exhaustive]
pub enum SignInOutcome {
    /// Signed in: the response sets the session cookie.
    SignedIn,
    /// The account has two-factor sign-in: post a code with this challenge, or, without any
    /// code, start or finish a two-factor recovery with it.
    SecondFactorRequired {
        challenge: String,
        /// The account's two-factor recovery, when one is waiting or can be finished.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        two_factor_recovery: Option<TwoFactorRecovery>,
        /// The proofs the account can give; absent from a server before passkeys.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        methods: Vec<SecondFactorMethod>,
    },
    /// The account is due for deletion: post this challenge to cancel it and sign in.
    DeletionPending {
        challenge: String,
        /// When the account is removed, in Unix seconds.
        purge_at: i64,
    },
    /// The provider identity has no account yet and its address must be confirmed by mail first:
    /// post an address to `/v1/auth/oauth/confirm-email`, prefilled with the suggestion.
    EmailConfirmationRequired {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        suggested_email: Option<String>,
    },
    /// An account with the provider's address exists: sign in to it, then connect the provider
    /// from the account page. Nothing was connected.
    AccountExists { provider: Provider },
    /// A status newer than this crate. The server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl std::fmt::Debug for SignInOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SignedIn => f.write_str("SignedIn"),
            Self::SecondFactorRequired {
                two_factor_recovery,
                methods,
                ..
            } => f
                .debug_struct("SecondFactorRequired")
                .field("challenge", &crate::redact::Redacted)
                .field("two_factor_recovery", two_factor_recovery)
                .field("methods", methods)
                .finish(),
            Self::DeletionPending { purge_at, .. } => f
                .debug_struct("DeletionPending")
                .field("challenge", &crate::redact::Redacted)
                .field("purge_at", purge_at)
                .finish(),
            Self::EmailConfirmationRequired { suggested_email } => f
                .debug_struct("EmailConfirmationRequired")
                .field("suggested_email", suggested_email)
                .finish(),
            Self::AccountExists { provider } => f
                .debug_struct("AccountExists")
                .field("provider", provider)
                .finish(),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

/// A proof of the second factor the account can give.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SecondFactorMethod {
    /// A code from the authenticator app.
    Totp,
    /// One of the backup codes.
    BackupCode,
    /// A passkey assertion.
    Passkey,
    /// A method newer than this crate. The server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// A provider an account can sign in with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Provider {
    Google,
    Microsoft,
    Github,
    /// A provider newer than this crate. The server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// `GET /v1/auth/methods`: the providers that are on and whether passkeys work on this site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct SignInMethodsAvailable {
    pub providers: Vec<Provider>,
    pub passkeys: bool,
}

impl SignInMethodsAvailable {
    #[must_use]
    pub fn new(providers: Vec<Provider>, passkeys: bool) -> Self {
        Self {
            providers,
            passkeys,
        }
    }
}

/// `POST /v1/auth/oauth/{provider}/start`: where to go after the sign-in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OAuthStartRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

/// The provider's authorization page to send the browser to. Its query binds the flow, so it is
/// never printed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct OAuthStart {
    pub authorization_url: String,
}
redacted_debug!(OAuthStart { ; authorization_url });

impl OAuthStart {
    #[must_use]
    pub fn new(authorization_url: String) -> Self {
        Self { authorization_url }
    }
}

/// `POST /v1/auth/oauth/{provider}/complete`: the query the provider sent the browser back with.
/// `code` on success, `error` when the provider refused; `iss` when the provider names itself.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OAuthCompleteRequest {
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iss: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
redacted_debug!(OAuthCompleteRequest { iss, error ; state, code });

/// `POST /v1/auth/oauth/confirm-email`: the address that confirms a provider sign-up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ConfirmEmailRequest {
    pub email: String,
}

/// `POST /v1/auth/oauth/sign-up/complete`: the token of the provider sign-up link.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ProviderSignUpComplete {
    pub token: String,
}
redacted_debug!(ProviderSignUpComplete { ; token });

/// What connecting a provider from the account page led to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(tag = "status", rename_all = "snake_case")]
#[non_exhaustive]
pub enum LinkOutcome {
    /// The provider identity now signs in to this account.
    Linked,
    /// The provider identity already signed in to this account.
    AlreadyLinked,
    /// A status newer than this crate. The server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// What a re-authentication through a provider led to.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(tag = "status", rename_all = "snake_case")]
#[non_exhaustive]
pub enum ReauthOutcome {
    /// The session counts as freshly signed in: the response sets the new session cookie.
    Reauthenticated,
    /// Two-factor sign-in is on: post a proof with this challenge to
    /// `/v1/auth/reauth/second-factor`.
    SecondFactorRequired {
        challenge: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        methods: Vec<SecondFactorMethod>,
    },
    /// A status newer than this crate. The server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl std::fmt::Debug for ReauthOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Reauthenticated => f.write_str("Reauthenticated"),
            Self::SecondFactorRequired { methods, .. } => f
                .debug_struct("SecondFactorRequired")
                .field("challenge", &crate::redact::Redacted)
                .field("methods", methods)
                .finish(),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

/// A plain answer that carries only its status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(tag = "status", rename_all = "snake_case")]
#[non_exhaustive]
pub enum StatusReply {
    /// The request was taken; a mail follows when there is something to send.
    CheckEmail,
    /// The password was reset; sign in with it.
    PasswordReset,
    /// An address change was undone and the password replaced; sign in with the previous
    /// address and the new password.
    EmailRestored,
    /// A status newer than this crate. The server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// `POST /v1/auth/sign-in/second-factor` and `POST /v1/auth/reauth/second-factor`: exactly one of
/// `code`, `backup_code` and `passkey`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SecondFactorRequest {
    pub challenge: String,
    /// The six digits of the authenticator app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// One of the backup codes, with or without its dashes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_code: Option<String>,
    /// A passkey assertion, from options of `/v1/auth/sign-in/passkey-options`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passkey: Option<AuthenticationResponseJson>,
}
redacted_debug!(SecondFactorRequest { ; challenge, code, backup_code, passkey });

/// `POST /v1/auth/deletion/cancel`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ChallengeRequest {
    pub challenge: String,
}
redacted_debug!(ChallengeRequest { ; challenge });

/// `POST /v1/auth/reauth`: the password, plus one second-factor proof when two-factor sign-in is
/// on.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ReauthRequest {
    pub password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_code: Option<String>,
    /// A passkey assertion, from options of `/v1/auth/reauth/passkey-options`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passkey: Option<AuthenticationResponseJson>,
}
redacted_debug!(ReauthRequest { ; password, code, backup_code, passkey });

/// `POST /v1/auth/password-reset`: the address the reset link goes to, if it has an account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PasswordResetRequest {
    pub email: String,
}

/// `POST /v1/auth/password-reset/complete`: the link's token, the new password, and the connected
/// providers to remove from the account (ids from `/v1/auth/password-reset/identities`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PasswordResetComplete {
    pub token: String,
    pub password: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remove_identities: Vec<i64>,
}
redacted_debug!(PasswordResetComplete { remove_identities ; token, password });

/// `POST /v1/account/password`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PasswordChange {
    pub new_password: String,
}
redacted_debug!(PasswordChange { ; new_password });

/// `POST /v1/account/totp/setup`: what an authenticator app needs. The seed is sent only here,
/// once, before it is confirmed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct TotpSetup {
    /// The seed in Base32 without padding, for typing it in by hand.
    pub secret_base32: String,
    /// The `otpauth://` URI the QR code holds.
    pub otpauth_uri: String,
    /// The QR code as one SVG element.
    pub qr_svg: String,
    /// When the unconfirmed setup is dropped, in Unix seconds.
    pub expires_at: i64,
}
redacted_debug!(TotpSetup { expires_at ; secret_base32, otpauth_uri, qr_svg });

impl TotpSetup {
    #[must_use]
    pub fn new(
        secret_base32: String,
        otpauth_uri: String,
        qr_svg: String,
        expires_at: i64,
    ) -> Self {
        Self {
            secret_base32,
            otpauth_uri,
            qr_svg,
            expires_at,
        }
    }
}

/// `POST /v1/account/totp/confirm`: one code from the authenticator app.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TotpConfirm {
    pub code: String,
}
redacted_debug!(TotpConfirm { ; code });

/// `POST /v1/account/totp/disable`: exactly one of `code`, `backup_code` and `passkey`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SecondFactorProof {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_code: Option<String>,
    /// A passkey assertion, from options of `/v1/account/passkey-proof/options`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passkey: Option<AuthenticationResponseJson>,
}
redacted_debug!(SecondFactorProof { ; code, backup_code, passkey });

/// `POST /v1/account/backup-codes/regenerate`: exactly one of a code from the authenticator app
/// and a passkey assertion. A backup code never buys new codes.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RegenerateRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// A passkey assertion, from options of `/v1/account/passkey-proof/options`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passkey: Option<AuthenticationResponseJson>,
}
redacted_debug!(RegenerateRequest { ; code, passkey });

/// Ten new single-use backup codes, shown once.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct BackupCodes {
    pub backup_codes: Vec<String>,
}
redacted_debug!(BackupCodes { ; backup_codes });

impl BackupCodes {
    #[must_use]
    pub fn new(backup_codes: Vec<String>) -> Self {
        Self { backup_codes }
    }
}

/// `POST /v1/device/lookup`, `approve` and `deny`: the code the app shows.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DeviceCodeRequest {
    pub user_code: String,
}
redacted_debug!(DeviceCodeRequest { ; user_code });

/// The device sign-in a looked-up code belongs to, for the page to confirm.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct DeviceRequestView {
    /// The app's display name.
    pub client_name: String,
    /// The code in its canonical `XXXX-XXXX` form, for the user to compare with the app's.
    pub user_code: String,
    /// When the app asked, in Unix seconds.
    pub requested_at: i64,
    /// When the code stops working, in Unix seconds.
    pub expires_at: i64,
    /// The requested scope, when the grant is scoped (for example `store:publish`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}
redacted_debug!(DeviceRequestView { client_name, requested_at, expires_at, scope ; user_code });

impl DeviceRequestView {
    #[must_use]
    pub fn new(client_name: String, user_code: String, requested_at: i64, expires_at: i64) -> Self {
        Self {
            client_name,
            user_code,
            requested_at,
            expires_at,
            scope: None,
        }
    }

    /// Attaches the requested scope to this device view.
    #[must_use]
    pub fn with_scope(mut self, scope: Option<String>) -> Self {
        self.scope = scope;
        self
    }
}

/// `POST /v1/account/deletion`: when the account goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct DeletionScheduled {
    /// In Unix seconds.
    pub purge_at: i64,
}

impl DeletionScheduled {
    #[must_use]
    pub fn new(purge_at: i64) -> Self {
        Self { purge_at }
    }
}

/// `POST /v1/account/email`: the new address the confirmation link goes to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmailChangeRequest {
    pub email: String,
}

/// The token of a mail link that needs nothing else: the address change's and the second
/// address's confirmations, the two-factor recovery's, and the reset link's read of the connected
/// providers (`/v1/auth/password-reset/identities`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LinkToken {
    pub token: String,
}
redacted_debug!(LinkToken { ; token });

/// `POST /v1/account/email/confirm`: the account's address from now on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct EmailChanged {
    pub email: String,
}

impl EmailChanged {
    #[must_use]
    pub fn new(email: String) -> Self {
        Self { email }
    }
}

/// `POST /v1/auth/email/revert`: the link's token, the new password, and at most one of `code`,
/// `backup_code` and `passkey` when a second factor of the account was on well before the
/// change.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmailRevert {
    pub token: String,
    pub password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_code: Option<String>,
    /// A passkey assertion, from options of `/v1/auth/email/revert/passkey-options`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passkey: Option<AuthenticationResponseJson>,
}
redacted_debug!(EmailRevert { ; token, password, code, backup_code, passkey });

/// `POST /v1/account/notification-address`: the second address the confirmation link goes to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NotificationAddressRequest {
    pub email: String,
}
