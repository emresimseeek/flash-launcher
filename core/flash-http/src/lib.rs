//! Pure-Rust HTTPS client for Flash plugins and cloud calls.
//!
//! Enforces declared-host membership, HTTPS-only URLs on port 443, globally-reachable IP
//! resolution (checked in the resolver before any dial), explicit `proxy(None)`, an owned redirect
//! loop, header validation, and strict response body size caps.
#![forbid(unsafe_code)]

pub mod addr;
mod client;
mod connect;
pub mod first_party;
pub mod local;
pub mod policy;
pub mod proxy;
#[cfg(feature = "test-hooks")]
pub mod test_support;
pub mod transfer;
pub mod web;

use thiserror::Error;

pub use client::{
    HttpClient, HttpRequest, HttpResponse, HttpStreamRequest, HttpStreamSummary, HttpTimeouts,
    MAX_STREAM_REQUEST_BYTES,
};
pub use first_party::{
    FirstPartyClient, FirstPartyConfig, FirstPartyError, FirstPartyResponse,
    is_icloud_caldav_partition,
};
pub use local::{LocalHttpClient, LocalScope, validate_local_url};
pub use proxy::{
    PROXY_TEXT_BYTES, ProxyChoice, ProxyEndpoint, ProxySetting, ProxySettings,
    parse_network_proxy_setting, resolve_proxy_choice,
};
pub use transfer::{TransferDirection, TransferRequest, TransferResponse};
pub use web::{
    WEB_CHECK_FLAG_NOT_SECURE, WEB_URL_MAX_BYTES, WebTargetKind, WebUrlCheck, check_web_url,
    normalize_web_url,
};

/// Why a plugin HTTPS request failed.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum HttpError {
    /// Refused by host, URL, address, header, method, or redirect policy.
    #[error("denied: {0}")]
    Denied(&'static str),
    /// Request or response exceeded a size or header-count cap.
    #[error("quota exceeded: {0}")]
    Quota(&'static str),
    /// DNS, TCP connect, TLS, timeout, or transport failure.
    #[error("network error: {0}")]
    Network(&'static str),
}
