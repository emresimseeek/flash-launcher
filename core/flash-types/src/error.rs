use serde::{Deserialize, Serialize};

/// The media type an [`ErrorBody`] is sent with: RFC 9457 problem details as JSON.
pub const CONTENT_TYPE: &str = "application/problem+json";

/// RFC 9457's problem type for a problem with no meaning beyond its HTTP status; also the value a
/// body without a `type` member stands for.
const ABOUT_BLANK: &str = "about:blank";

/// What went wrong, as a stable name a client can act on.
///
/// Wire names are append-only: a name is never renamed, removed or reused, and a new code goes at
/// the end. Clients meet codes newer than themselves, so a body keeps the name as sent and
/// [`ErrorCode::parse`] answers `None` for a name this version does not know, instead of failing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorCode {
    /// `internal`: the server failed (500).
    Internal,
    /// `unavailable`: the server or something it depends on cannot answer now (503).
    Unavailable,
    /// `not_found`: no such resource (404).
    NotFound,
    /// `method_not_allowed`: the resource exists but not for this method (405).
    MethodNotAllowed,
    /// `bad_request`: the request is malformed (400).
    BadRequest,
    /// `unauthorized`: no credentials, or credentials the server does not accept (401).
    Unauthorized,
    /// `forbidden`: the credentials are valid but not for this request (403).
    Forbidden,
    /// `payload_too_large`: the request body is over the route's limit (413).
    PayloadTooLarge,
    /// `unsupported_media_type`: the body is not in the media type the route takes (415).
    UnsupportedMediaType,
    /// `invalid_input`: a member breaks its rule; `field` names the member (422).
    InvalidInput,
    /// `rate_limited`: too many requests; `retry-after` says when to try again (429).
    RateLimited,
    /// `conflict`: the request conflicts with the resource's state (409).
    Conflict,
    /// `invalid_credentials`: the email or the password is wrong, without saying which (401).
    InvalidCredentials,
    /// `second_factor_invalid`: the two-factor or backup code was not accepted (401).
    SecondFactorInvalid,
    /// `recent_auth_required`: the action needs a sign-in within the last few minutes (403).
    RecentAuthRequired,
    /// `token_invalid`: a link or challenge is unknown, expired or used, without saying which (400).
    TokenInvalid,
    /// `weak_password`: the new password is not accepted; `field` names the member (422).
    WeakPassword,
    /// `user_code_invalid`: the device code is unknown, expired or no longer waiting (400).
    UserCodeInvalid,
    /// `device_limit_reached`: the account has as many signed-in devices as it may (409).
    DeviceLimitReached,
    /// `oauth_flow_invalid`: the provider sign-in attempt is unknown, expired, used or started in
    /// another browser (400).
    OAuthFlowInvalid,
    /// `provider_denied`: the sign-in was cancelled at the provider (400).
    ProviderDenied,
    /// `provider_failed`: the provider did not answer, or answered something not accepted (502).
    ProviderFailed,
    /// `identity_in_use`: the provider account signs in to another flash account (409).
    IdentityInUse,
    /// `identity_mismatch`: the provider account is not connected to this flash account (400).
    IdentityMismatch,
    /// `last_sign_in_method`: removing this would leave the account no way to sign in (409).
    LastSignInMethod,
    /// `passkey_invalid`: the passkey assertion was not accepted, without saying why (401).
    PasskeyInvalid,
    /// `passkey_rejected`: the new passkey could not be added (400).
    PasskeyRejected,
    /// `two_factor_required`: the action requires two-factor sign-in to be enabled (403).
    TwoFactorRequired,
    /// `scope_required`: the token does not carry the required scope (403).
    ScopeRequired,
    /// `publishing_paused`: publishing is temporarily paused after an account recovery or email revert (403).
    PublishingPaused,
    /// `bundle_invalid`: the uploaded plugin bundle failed format or cap validation (422).
    BundleInvalid,
    /// `manifest_invalid`: the plugin manifest failed validation; `field` names the member (422).
    ManifestInvalid,
    /// `handle_mismatch`: the plugin's author handle does not match the account's claimed handle (403).
    HandleMismatch,
    /// `handle_unavailable`: the author handle is reserved or already claimed (409).
    HandleUnavailable,
    /// `submission_in_progress`: another publish submission for this plugin is already open (409).
    SubmissionInProgress,
    /// `version_exists`: this version was already listed for this plugin (409).
    VersionExists,
    /// `version_not_greater`: the submitted version is not above the newest listed version (422).
    VersionNotGreater,
    /// `sync_storage_full`: the account's sync item or byte quota would be exceeded; `field` names `items` or `bytes` (413).
    SyncStorageFull,
    /// `sync_item_too_large`: a pushed item exceeds the per-item size cap; `field` names its index (413).
    SyncItemTooLarge,
    /// `sync_rate_limited`: the account's sync write bucket is empty; `retry-after` says when to try again (429).
    SyncRateLimited,
    /// `sync_generation_changed`: synced data was erased and the account moved to a new generation (409).
    SyncGenerationChanged,
    /// `sync_cursor_expired`: the pull cursor is older than pruned tombstones; run a full resync (409).
    SyncCursorExpired,
    /// `ticket_required`: rating a store plugin requires an install ticket (422).
    TicketRequired,
    /// `ticket_invalid`: the install ticket is malformed, unknown, or for another plugin (422).
    TicketInvalid,
    /// `ticket_in_use`: the install ticket was already bound to another account (409).
    TicketInUse,
    /// `account_too_new`: the account is not old enough to rate store plugins (403).
    AccountTooNew,
    /// `own_plugin`: authors cannot rate or report their own plugins (403).
    OwnPlugin,
    /// `relay_upstream_failed`: the OAuth relay could not reach or read the upstream provider (502).
    RelayUpstreamFailed,
}

impl ErrorCode {
    /// Every code, in declaration order.
    pub const ALL: &'static [ErrorCode] = &[
        Self::Internal,
        Self::Unavailable,
        Self::NotFound,
        Self::MethodNotAllowed,
        Self::BadRequest,
        Self::Unauthorized,
        Self::Forbidden,
        Self::PayloadTooLarge,
        Self::UnsupportedMediaType,
        Self::InvalidInput,
        Self::RateLimited,
        Self::Conflict,
        Self::InvalidCredentials,
        Self::SecondFactorInvalid,
        Self::RecentAuthRequired,
        Self::TokenInvalid,
        Self::WeakPassword,
        Self::UserCodeInvalid,
        Self::DeviceLimitReached,
        Self::OAuthFlowInvalid,
        Self::ProviderDenied,
        Self::ProviderFailed,
        Self::IdentityInUse,
        Self::IdentityMismatch,
        Self::LastSignInMethod,
        Self::PasskeyInvalid,
        Self::PasskeyRejected,
        Self::TwoFactorRequired,
        Self::ScopeRequired,
        Self::PublishingPaused,
        Self::BundleInvalid,
        Self::ManifestInvalid,
        Self::HandleMismatch,
        Self::HandleUnavailable,
        Self::SubmissionInProgress,
        Self::VersionExists,
        Self::VersionNotGreater,
        Self::SyncStorageFull,
        Self::SyncItemTooLarge,
        Self::SyncRateLimited,
        Self::SyncGenerationChanged,
        Self::SyncCursorExpired,
        Self::TicketRequired,
        Self::TicketInvalid,
        Self::TicketInUse,
        Self::AccountTooNew,
        Self::OwnPlugin,
        Self::RelayUpstreamFailed,
    ];

    /// The wire name, in snake case.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Internal => "internal",
            Self::Unavailable => "unavailable",
            Self::NotFound => "not_found",
            Self::MethodNotAllowed => "method_not_allowed",
            Self::BadRequest => "bad_request",
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::PayloadTooLarge => "payload_too_large",
            Self::UnsupportedMediaType => "unsupported_media_type",
            Self::InvalidInput => "invalid_input",
            Self::RateLimited => "rate_limited",
            Self::Conflict => "conflict",
            Self::InvalidCredentials => "invalid_credentials",
            Self::SecondFactorInvalid => "second_factor_invalid",
            Self::RecentAuthRequired => "recent_auth_required",
            Self::TokenInvalid => "token_invalid",
            Self::WeakPassword => "weak_password",
            Self::UserCodeInvalid => "user_code_invalid",
            Self::DeviceLimitReached => "device_limit_reached",
            Self::OAuthFlowInvalid => "oauth_flow_invalid",
            Self::ProviderDenied => "provider_denied",
            Self::ProviderFailed => "provider_failed",
            Self::IdentityInUse => "identity_in_use",
            Self::IdentityMismatch => "identity_mismatch",
            Self::LastSignInMethod => "last_sign_in_method",
            Self::PasskeyInvalid => "passkey_invalid",
            Self::PasskeyRejected => "passkey_rejected",
            Self::TwoFactorRequired => "two_factor_required",
            Self::ScopeRequired => "scope_required",
            Self::PublishingPaused => "publishing_paused",
            Self::BundleInvalid => "bundle_invalid",
            Self::ManifestInvalid => "manifest_invalid",
            Self::HandleMismatch => "handle_mismatch",
            Self::HandleUnavailable => "handle_unavailable",
            Self::SubmissionInProgress => "submission_in_progress",
            Self::VersionExists => "version_exists",
            Self::VersionNotGreater => "version_not_greater",
            Self::SyncStorageFull => "sync_storage_full",
            Self::SyncItemTooLarge => "sync_item_too_large",
            Self::SyncRateLimited => "sync_rate_limited",
            Self::SyncGenerationChanged => "sync_generation_changed",
            Self::SyncCursorExpired => "sync_cursor_expired",
            Self::TicketRequired => "ticket_required",
            Self::TicketInvalid => "ticket_invalid",
            Self::TicketInUse => "ticket_in_use",
            Self::AccountTooNew => "account_too_new",
            Self::OwnPlugin => "own_plugin",
            Self::RelayUpstreamFailed => "relay_upstream_failed",
        }
    }

    /// The code with this exact wire name, or `None` for a name this version does not know.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|code| code.as_str() == name)
    }

    /// The HTTP status the code is sent with.
    const fn status(self) -> u16 {
        match self {
            Self::Internal => 500,
            Self::Unavailable => 503,
            Self::NotFound => 404,
            Self::MethodNotAllowed => 405,
            Self::BadRequest
            | Self::TokenInvalid
            | Self::UserCodeInvalid
            | Self::OAuthFlowInvalid
            | Self::ProviderDenied
            | Self::IdentityMismatch
            | Self::PasskeyRejected => 400,
            Self::Unauthorized
            | Self::InvalidCredentials
            | Self::SecondFactorInvalid
            | Self::PasskeyInvalid => 401,
            Self::Forbidden
            | Self::RecentAuthRequired
            | Self::TwoFactorRequired
            | Self::ScopeRequired
            | Self::PublishingPaused
            | Self::HandleMismatch
            | Self::AccountTooNew
            | Self::OwnPlugin => 403,
            Self::PayloadTooLarge | Self::SyncStorageFull | Self::SyncItemTooLarge => 413,
            Self::UnsupportedMediaType => 415,
            Self::InvalidInput
            | Self::WeakPassword
            | Self::BundleInvalid
            | Self::ManifestInvalid
            | Self::VersionNotGreater
            | Self::TicketRequired
            | Self::TicketInvalid => 422,
            Self::RateLimited | Self::SyncRateLimited => 429,
            Self::Conflict
            | Self::DeviceLimitReached
            | Self::IdentityInUse
            | Self::LastSignInMethod
            | Self::HandleUnavailable
            | Self::SubmissionInProgress
            | Self::VersionExists
            | Self::SyncGenerationChanged
            | Self::SyncCursorExpired
            | Self::TicketInUse => 409,
            Self::ProviderFailed | Self::RelayUpstreamFailed => 502,
        }
    }

    /// The problem type. A code that means exactly its status uses `about:blank`; a code with a
    /// meaning of its own has an absolute URI, which RFC 9457 recommends and allows to be
    /// non-resolvable. Clients never fetch it: they act on `code`.
    const fn problem_type(self) -> &'static str {
        match self {
            Self::InvalidCredentials => "https://flashlauncher.app/problems/invalid-credentials",
            Self::SecondFactorInvalid => "https://flashlauncher.app/problems/second-factor-invalid",
            Self::RecentAuthRequired => "https://flashlauncher.app/problems/recent-auth-required",
            Self::TokenInvalid => "https://flashlauncher.app/problems/token-invalid",
            Self::WeakPassword => "https://flashlauncher.app/problems/weak-password",
            Self::UserCodeInvalid => "https://flashlauncher.app/problems/user-code-invalid",
            Self::DeviceLimitReached => "https://flashlauncher.app/problems/device-limit-reached",
            Self::OAuthFlowInvalid => "https://flashlauncher.app/problems/oauth-flow-invalid",
            Self::ProviderDenied => "https://flashlauncher.app/problems/provider-denied",
            Self::ProviderFailed => "https://flashlauncher.app/problems/provider-failed",
            Self::IdentityInUse => "https://flashlauncher.app/problems/identity-in-use",
            Self::IdentityMismatch => "https://flashlauncher.app/problems/identity-mismatch",
            Self::LastSignInMethod => "https://flashlauncher.app/problems/last-sign-in-method",
            Self::PasskeyInvalid => "https://flashlauncher.app/problems/passkey-invalid",
            Self::PasskeyRejected => "https://flashlauncher.app/problems/passkey-rejected",
            Self::TwoFactorRequired => "https://flashlauncher.app/problems/two-factor-required",
            Self::ScopeRequired => "https://flashlauncher.app/problems/scope-required",
            Self::PublishingPaused => "https://flashlauncher.app/problems/publishing-paused",
            Self::BundleInvalid => "https://flashlauncher.app/problems/bundle-invalid",
            Self::ManifestInvalid => "https://flashlauncher.app/problems/manifest-invalid",
            Self::HandleMismatch => "https://flashlauncher.app/problems/handle-mismatch",
            Self::HandleUnavailable => "https://flashlauncher.app/problems/handle-unavailable",
            Self::SubmissionInProgress => {
                "https://flashlauncher.app/problems/submission-in-progress"
            }
            Self::VersionExists => "https://flashlauncher.app/problems/version-exists",
            Self::VersionNotGreater => "https://flashlauncher.app/problems/version-not-greater",
            Self::SyncStorageFull => "https://flashlauncher.app/problems/sync-storage-full",
            Self::SyncItemTooLarge => "https://flashlauncher.app/problems/sync-item-too-large",
            Self::SyncRateLimited => "https://flashlauncher.app/problems/sync-rate-limited",
            Self::SyncGenerationChanged => {
                "https://flashlauncher.app/problems/sync-generation-changed"
            }
            Self::SyncCursorExpired => "https://flashlauncher.app/problems/sync-cursor-expired",
            Self::TicketRequired => "https://flashlauncher.app/problems/ticket-required",
            Self::TicketInvalid => "https://flashlauncher.app/problems/ticket-invalid",
            Self::TicketInUse => "https://flashlauncher.app/problems/ticket-in-use",
            Self::AccountTooNew => "https://flashlauncher.app/problems/account-too-new",
            Self::OwnPlugin => "https://flashlauncher.app/problems/own-plugin",
            Self::RelayUpstreamFailed => "https://flashlauncher.app/problems/relay-upstream-failed",
            _ => ABOUT_BLANK,
        }
    }

    /// For an `about:blank` code, the status's reason phrase from RFC 9110, which RFC 9457 asks for
    /// as its title; for a code with its own type, a summary of that type. A title never changes
    /// except to be translated.
    const fn title(self) -> &'static str {
        match self {
            Self::Internal => "Internal Server Error",
            Self::Unavailable => "Service Unavailable",
            Self::NotFound => "Not Found",
            Self::MethodNotAllowed => "Method Not Allowed",
            Self::BadRequest => "Bad Request",
            Self::Unauthorized => "Unauthorized",
            Self::Forbidden => "Forbidden",
            Self::PayloadTooLarge => "Content Too Large",
            Self::UnsupportedMediaType => "Unsupported Media Type",
            Self::InvalidInput => "Unprocessable Content",
            Self::RateLimited => "Too Many Requests",
            Self::Conflict => "Conflict",
            Self::InvalidCredentials => "Invalid email or password",
            Self::SecondFactorInvalid => "Invalid two-factor code",
            Self::RecentAuthRequired => "Sign in again to continue",
            Self::TokenInvalid => "Link or code is invalid or expired",
            Self::WeakPassword => "Password not accepted",
            Self::UserCodeInvalid => "Device code not recognised",
            Self::DeviceLimitReached => "Too many signed-in devices",
            Self::OAuthFlowInvalid => "Sign-in attempt expired or invalid",
            Self::ProviderDenied => "Sign-in was cancelled at the provider",
            Self::ProviderFailed | Self::RelayUpstreamFailed => {
                "The sign-in provider did not answer correctly"
            }
            Self::IdentityInUse => "This provider account is connected to another flash account",
            Self::IdentityMismatch => {
                "This provider account is not connected to your flash account"
            }
            Self::LastSignInMethod => "You need another way to sign in first",
            Self::PasskeyInvalid => "Passkey not accepted",
            Self::PasskeyRejected => "Passkey could not be added",
            Self::TwoFactorRequired => "Turn on two-factor sign-in first",
            Self::ScopeRequired => "A publish grant is required",
            Self::PublishingPaused => "Publishing is temporarily paused",
            Self::BundleInvalid => "Plugin bundle is not valid",
            Self::ManifestInvalid => "Plugin manifest is not valid",
            Self::HandleMismatch => "Plugin handle does not match your account",
            Self::HandleUnavailable => "Author handle is unavailable",
            Self::SubmissionInProgress => "A submission for this plugin is already in progress",
            Self::VersionExists => "This version has already been listed",
            Self::VersionNotGreater => "Version must be greater than the newest listed version",
            Self::SyncStorageFull => "Sync storage is full",
            Self::SyncItemTooLarge => "Sync item is too large",
            Self::SyncRateLimited => "Too many sync writes",
            Self::SyncGenerationChanged => "Sync data was reset",
            Self::SyncCursorExpired => "Sync cursor has expired",
            Self::TicketRequired => "Install the plugin from the store first",
            Self::TicketInvalid => "Install ticket is not valid",
            Self::TicketInUse => "Install ticket is already used by another account",
            Self::AccountTooNew => "Account is too new to rate plugins",
            Self::OwnPlugin => "You cannot rate or report your own plugin",
        }
    }
}

/// An error response body: an RFC 9457 problem details object with two extension members, `code`
/// and the optional `field`.
///
/// Members are written in declaration order, `field` and `detail` only when set. Decoding ignores
/// members it does not know, as RFC 9457 asks of consumers, so a member added later never breaks
/// an older client; a missing `type` reads as `about:blank`, its defined default. `instance` is
/// not used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ErrorBody {
    /// `type`: a URI reference naming the problem type.
    #[serde(rename = "type", default = "about_blank")]
    pub problem_type: String,
    /// A short summary of the problem type; for `about:blank`, the status's reason phrase.
    pub title: String,
    /// The HTTP status of the response that carries the body.
    pub status: u16,
    /// The [`ErrorCode`] wire name, kept as sent so a code newer than this crate still decodes and
    /// is passed on unchanged; [`ErrorBody::error_code`] reads it.
    pub code: String,
    /// The request member at fault, by name, never its value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// What went wrong in this occurrence. It never holds user input or an internal error text:
    /// the body reaches clients and their logs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl ErrorBody {
    /// The body for `code`, without a field or a detail.
    #[must_use]
    pub fn new(code: ErrorCode) -> Self {
        Self {
            problem_type: code.problem_type().to_owned(),
            title: code.title().to_owned(),
            status: code.status(),
            code: code.as_str().to_owned(),
            field: None,
            detail: None,
        }
    }

    /// The same body naming the request member at fault.
    #[must_use]
    pub fn with_field(mut self, field: &str) -> Self {
        self.field = Some(field.to_owned());
        self
    }

    /// The same body with a fixed explanation. Callers pass their own text, never input.
    #[must_use]
    pub fn with_detail(mut self, detail: &str) -> Self {
        self.detail = Some(detail.to_owned());
        self
    }

    /// The code, or `None` when it is newer than this crate.
    #[must_use]
    pub fn error_code(&self) -> Option<ErrorCode> {
        ErrorCode::parse(&self.code)
    }
}

fn about_blank() -> String {
    ABOUT_BLANK.to_owned()
}
