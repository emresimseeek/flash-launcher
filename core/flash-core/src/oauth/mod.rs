//! Core OAuth 2.0 client engine shared by external plugins and native features.
//!
//! Handles PKCE SHA-256, ephemeral loopback listeners, RFC 8628 device flow, token exchange/refresh,
//! Flash's stateless Notion relay, chunked keychain storage, and grant metadata persistence.

pub mod authorize;
pub mod callback;
pub mod exchange;
pub mod grants;
#[cfg(test)]
mod net_tests;
pub mod outcome;
pub mod pkce;
pub mod registry;
mod revoke;
pub mod service;
mod service_flows;
pub mod store;
#[cfg(test)]
pub mod testing;

pub use outcome::{
    GrantError, OAUTH_FLAG_DEVELOPMENT_REGISTRATION, OAUTH_FLAG_DEVICE_FLOW,
    OAUTH_FLAG_REVOKE_UNREACHED, OAUTH_FLAG_SCOPES_PARTIAL, OAUTH_FLAG_THROUGH_FLASH_SERVER,
    OAUTH_FLAG_USER_CLIENT_ID, OAuthReason, OAuthState,
};
pub use registry::{
    ClientAuth, ClientIdSource, CustomRegistration, FlowKind, REGISTRATIONS, RedirectMode,
    Registration, RegistrationIds, ReplyShape, registration_by_id,
};
pub use service::{
    AccessToken, AuthorizationProgress, FORCED_REFRESH_MIN_GAP_S, GrantSpec, GrantTicket,
    OAuthService, ProgressCallback,
};
