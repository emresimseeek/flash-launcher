//! The wire types the flash apps and the flash cloud share: the API version, the error codes and
//! the error body, the account and sign-in bodies, the passkey ceremonies, and the OAuth device
//! sign-in of the apps.
//!
//! Rules every release of this crate keeps:
//! - Inside API 1.x only additions happen. A breaking wire change (a rename, a removal, a reused
//!   name, a changed meaning) is API 2.0.
//! - Error code wire names are append-only: never renamed, removed or reused.
//! - Members are snake case, except in the WebAuthn shapes of `passkey`, which keep the W3C's
//!   names because the browser reads and writes them as they are. Timestamps are `i64` Unix seconds in members named `*_at`.
//! - Outcome enums are tagged by a `status` member and carry an `Unknown` variant that every
//!   status newer than the crate decodes to, so an older client survives a newer server. Code
//!   enums do the same.
//! - Request types ignore members they do not know, so a newer client still talks to an older
//!   server during a rollback.
//! - Response types are `#[non_exhaustive]` and built through their constructors, so a new member
//!   is never a breaking change for the code that builds them.
//! - A type that carries a password, code, token or seed prints it as `***` in `Debug`.
//! - serde is the only dependency, so the crate builds wherever its users do, WebAssembly
//!   included. The one exception is the optional `openapi` feature, which derives utoipa's
//!   `ToSchema` for the cloud's API document; nothing else enables it.
#![forbid(unsafe_code)]

pub mod account;
pub mod auth;
pub mod bundle;
mod error;
pub mod oauth;
pub mod oauth_relay;
pub mod passkey;
#[doc(hidden)]
pub mod redact;
#[cfg(feature = "signed-index")]
pub mod signed_index;
pub mod store;
pub mod sync;
mod version;

pub use error::{CONTENT_TYPE, ErrorBody, ErrorCode};
pub use version::{API_VERSION, ApiVersion, ParseApiVersionError};
