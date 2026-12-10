//! Wire types and route constants for the stateless OAuth token relay on the Flash API.
//!
//! Providers that require a client secret (such as Notion) route token exchanges, refreshes, and
//! revocations through the Flash API relay, which attaches Flash's client secret and returns the
//! provider's response without storing or logging any token.

use serde::{Deserialize, Serialize};

/// Route template for the relay token exchange and refresh endpoint.
pub const RELAY_TOKEN_PATH: &str = "/v1/oauth-relay/{provider}/token";

/// Route template for the relay token revocation endpoint.
pub const RELAY_REVOKE_PATH: &str = "/v1/oauth-relay/{provider}/revoke";

/// Maximum request body size accepted by the relay routes (8 KiB).
pub const RELAY_REQUEST_BYTES: usize = 8192;

/// A provider served by the Flash OAuth token relay.
///
/// Unknown wire names decode to [`RelayProvider::Unknown`] so older clients survive newer
/// servers. `Unknown` is never serialized.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RelayProvider {
    /// Notion public integration relay.
    Notion,
    /// A provider newer than this crate; never serialized.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl RelayProvider {
    /// Every known relay provider, in declaration order.
    pub const ALL: &'static [RelayProvider] = &[Self::Notion];

    /// The wire name; `"unknown"` for a provider this crate does not know.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Notion => "notion",
            Self::Unknown => "unknown",
        }
    }

    /// Parses an exact wire name, returning `None` for an unknown name.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|provider| provider.as_str() == name)
    }

    /// Concrete token-relay path for a known provider, or `None` for `Unknown`.
    #[must_use]
    pub const fn token_path(self) -> Option<&'static str> {
        match self {
            Self::Notion => Some("/v1/oauth-relay/notion/token"),
            Self::Unknown => None,
        }
    }

    /// Concrete revoke-relay path for a known provider, or `None` for `Unknown`.
    #[must_use]
    pub const fn revoke_path(self) -> Option<&'static str> {
        match self {
            Self::Notion => Some("/v1/oauth-relay/notion/revoke"),
            Self::Unknown => None,
        }
    }
}
