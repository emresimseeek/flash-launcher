//! Cloud sync HTTP endpoints over `CloudTransport` (`GET/DELETE /v1/sync`, `GET/POST
//! /v1/sync/changes`, `GET /v1/sync/conflicts`, `DELETE /v1/sync/conflicts/{id}`).

use flash_http::{FirstPartyError, FirstPartyResponse};
use flash_types::sync::{ChangesPage, Conflict, PushReply, PushRequest, SyncSummary};
use flash_types::{ErrorBody, ErrorCode};

use crate::cloud::api::CloudTransport;
use crate::cloud::origin::Origin;
use crate::cloud::schedule::parse_retry_after;
use crate::sync_engine::SyncReason;
use crate::sync_engine::ids::os_scope_str;

/// Maximum reply body size for sync endpoints (4 MiB: 2 MiB page plus JSON escaping overhead).
pub const SYNC_REPLY_BODY_BYTES: usize = 4 * 1024 * 1024;

/// Total HTTP timeout for sync requests (60 seconds: allows a 2 MiB push on a slow link).
pub const SYNC_TOTAL_MS: u64 = 60_000;

/// Classified failure from a sync API call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncApiError {
    /// Access token rejected; caller (`authorized`) should refresh and retry once.
    Unauthorized,
    /// Network or DNS unreachable.
    Offline,
    /// Proxy refused `CONNECT`.
    Proxy,
    /// OS reports automatic proxy configuration only.
    ProxyAutoUnsupported,
    /// TLS certificate verification failed.
    Tls,
    /// Server error or malformed response.
    Server,
    /// Rate limited (`429`), with clamped retry-after seconds (at least 1).
    RateLimited(u64),
    /// Account storage quota exceeded (`413 sync_storage_full`).
    StorageFull,
    /// Single item exceeded value byte cap (`413 sync_item_too_large`).
    ItemTooLarge,
    /// Account sync generation changed (`409 sync_generation_changed`).
    GenerationChanged,
    /// Pull cursor predates pruned tombstones (`409 sync_cursor_expired`).
    CursorExpired,
    /// Conflict id not found (`404`).
    NotFound,
}

impl SyncApiError {
    /// Maps a sync API error to the user-facing [`SyncReason`].
    #[must_use]
    pub const fn to_reason(&self) -> SyncReason {
        match self {
            Self::Offline => SyncReason::Offline,
            Self::Proxy => SyncReason::Proxy,
            Self::ProxyAutoUnsupported => SyncReason::ProxyAutoUnsupported,
            Self::Tls => SyncReason::Tls,
            Self::RateLimited(_) => SyncReason::RateLimited,
            Self::StorageFull => SyncReason::StorageFull,
            Self::GenerationChanged => SyncReason::GenerationChanged,
            Self::Unauthorized
            | Self::Server
            | Self::ItemTooLarge
            | Self::CursorExpired
            | Self::NotFound => SyncReason::Server,
        }
    }
}

/// `GET /v1/sync`
pub fn fetch_summary(
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
) -> Result<SyncSummary, SyncApiError> {
    let url = format!("{}/v1/sync", api_origin.canonical());
    let resp = transport
        .get(&url, Some(bearer), SYNC_REPLY_BODY_BYTES)
        .map_err(|e| map_transport(&e))?;
    decode_json_response(&resp)
}

/// `GET /v1/sync/changes?since=<rev>&generation=<g>&os=<os>`
pub fn pull_changes(
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
    since: i64,
    generation: u32,
) -> Result<ChangesPage, SyncApiError> {
    let os = os_scope_str();
    let path = format!("/v1/sync/changes?since={since}&generation={generation}&os={os}");
    let url = format!("{}{path}", api_origin.canonical());
    let resp = transport
        .get(&url, Some(bearer), SYNC_REPLY_BODY_BYTES)
        .map_err(|e| map_transport(&e))?;
    decode_json_response(&resp)
}

/// `POST /v1/sync/changes`
pub fn push_changes(
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
    request: &PushRequest,
) -> Result<PushReply, SyncApiError> {
    let url = format!("{}/v1/sync/changes", api_origin.canonical());
    let body = serde_json::to_vec(request).map_err(|_| SyncApiError::Server)?;
    let resp = transport
        .post_json(&url, &body, Some(bearer), SYNC_REPLY_BODY_BYTES)
        .map_err(|e| map_transport(&e))?;
    decode_json_response(&resp)
}

/// `GET /v1/sync/conflicts?os=<os>`
pub fn fetch_conflicts(
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
) -> Result<Vec<Conflict>, SyncApiError> {
    let os = os_scope_str();
    let path = format!("/v1/sync/conflicts?os={os}");
    let url = format!("{}{path}", api_origin.canonical());
    let resp = transport
        .get(&url, Some(bearer), SYNC_REPLY_BODY_BYTES)
        .map_err(|e| map_transport(&e))?;
    decode_json_response(&resp)
}

/// `DELETE /v1/sync/conflicts/{id}`
pub fn delete_conflict(
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
    conflict_id: i64,
) -> Result<(), SyncApiError> {
    let path = format!("/v1/sync/conflicts/{conflict_id}");
    let url = format!("{}{path}", api_origin.canonical());
    let resp = transport
        .delete(&url, Some(bearer), SYNC_REPLY_BODY_BYTES)
        .map_err(|e| map_transport(&e))?;
    if resp.status == 204 || resp.status == 200 {
        return Ok(());
    }
    Err(classify_http_error(&resp))
}

/// `DELETE /v1/sync`
pub fn erase_sync(
    transport: &dyn CloudTransport,
    api_origin: &Origin,
    bearer: &str,
) -> Result<SyncSummary, SyncApiError> {
    let url = format!("{}/v1/sync", api_origin.canonical());
    let resp = transport
        .delete(&url, Some(bearer), SYNC_REPLY_BODY_BYTES)
        .map_err(|e| map_transport(&e))?;
    decode_json_response(&resp)
}

fn map_transport(err: &FirstPartyError) -> SyncApiError {
    match err {
        FirstPartyError::Offline => SyncApiError::Offline,
        FirstPartyError::Proxy => SyncApiError::Proxy,
        FirstPartyError::ProxyAutoUnsupported => SyncApiError::ProxyAutoUnsupported,
        FirstPartyError::Tls => SyncApiError::Tls,
        FirstPartyError::Server(_) => SyncApiError::Server,
    }
}

fn decode_json_response<T: serde::de::DeserializeOwned>(
    resp: &FirstPartyResponse,
) -> Result<T, SyncApiError> {
    if resp.status == 200 {
        serde_json::from_slice(&resp.body).map_err(|_| SyncApiError::Server)
    } else {
        Err(classify_http_error(resp))
    }
}

fn classify_http_error(resp: &FirstPartyResponse) -> SyncApiError {
    if resp.status == 401 {
        return SyncApiError::Unauthorized;
    }
    if resp.status == 404 {
        return SyncApiError::NotFound;
    }
    if resp.status == 429 {
        let retry = resp
            .header("retry-after")
            .and_then(parse_retry_after)
            .unwrap_or(60)
            .max(1);
        return SyncApiError::RateLimited(retry);
    }
    if let Ok(problem) = serde_json::from_slice::<ErrorBody>(&resp.body) {
        match problem.error_code() {
            Some(ErrorCode::SyncStorageFull) => return SyncApiError::StorageFull,
            Some(ErrorCode::SyncItemTooLarge) => return SyncApiError::ItemTooLarge,
            Some(ErrorCode::SyncRateLimited) => {
                let retry = resp
                    .header("retry-after")
                    .and_then(parse_retry_after)
                    .unwrap_or(60)
                    .max(1);
                return SyncApiError::RateLimited(retry);
            }
            Some(ErrorCode::SyncGenerationChanged) => return SyncApiError::GenerationChanged,
            Some(ErrorCode::SyncCursorExpired) => return SyncApiError::CursorExpired,
            _ => {}
        }
    }
    SyncApiError::Server
}
