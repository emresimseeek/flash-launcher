//! Offline JSON fixture network backend for plugin harness and integration tests.
//!
//! Enforces the same host, URL, method, and header rules as the live transport before matching
//! fixture entries, records every attempted request, and never opens sockets or resolves DNS.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use flash_plugin_protocol::capability::{
    NetTransferDirection, NetTransferParams, NetTransferResult,
};
use flash_plugin_protocol::limits::{
    CAP_REPLY_BODY_BYTES, CAP_REQUEST_BODY_BYTES, NET_MAX_HEADER_BYTES, NET_MAX_HEADERS,
    NET_MAX_HOSTS, NET_TOTAL_MS, NET_UPLOAD_BYTES, TRANSFER_BYTES_MAX,
    TRANSFER_SERVER_TIMING_MAX_BYTES, URL_BYTES,
};
use flash_plugin_protocol::manifest::{is_valid_declared_host, is_valid_hostname};
use flash_plugin_protocol::web_url::{
    extract_url_host_port, is_loopback_ip, is_private_lan_ip, is_valid_lan_entry,
    is_valid_loopback_entry, parse_local_endpoint,
};
use serde::{Deserialize, Deserializer, Serialize};

use crate::CapError;
use crate::service::{
    BodyOpener, Fetch, FetchRequest, FetchResponse, FetchStreamRequest, LocalTargetScope,
};

const SYNTHETIC_UNMATCHED_STATUS: u16 = 503;

const FORBIDDEN_HEADERS: &[&str] = &[
    "host",
    "connection",
    "keep-alive",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "content-length",
    "expect",
    "accept-encoding",
];

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum RawHeaders {
    Pairs(Vec<[String; 2]>),
    Map(BTreeMap<String, String>),
}

fn deserialize_headers<'de, D>(deserializer: D) -> Result<Vec<[String; 2]>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw: Option<RawHeaders> = Option::deserialize(deserializer)?;
    Ok(match raw {
        None => Vec::new(),
        Some(RawHeaders::Pairs(pairs)) => pairs,
        Some(RawHeaders::Map(map)) => map.into_iter().map(|(k, v)| [k, v]).collect(),
    })
}

/// One fixture response entry loaded from a `--net-fixture` JSON array.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixtureEntry {
    /// Expected uppercase HTTP method (`GET`, `POST`, ...).
    pub method: String,
    /// Exact URL expected from the plugin (including query string, excluding fragment).
    pub url: String,
    /// HTTP status code returned to the plugin.
    pub status: u16,
    /// Response headers (`[["k","v"]]` or `{"k":"v"}`).
    #[serde(default, deserialize_with = "deserialize_headers")]
    pub headers: Vec<[String; 2]>,
    /// Plain UTF-8 response body.
    #[serde(default)]
    pub body: Option<String>,
    /// Base64-encoded binary response body (takes precedence over `body`).
    #[serde(default)]
    pub body_base64: Option<String>,
    /// Optional artificial delay in milliseconds before answering.
    #[serde(default)]
    pub delay_ms: Option<u64>,
    /// Optional simulated response URL (for testing redirect checks).
    #[serde(default)]
    pub response_url: Option<String>,
    /// Optional simulated time-to-first-byte in milliseconds.
    #[serde(default)]
    pub first_byte_ms: Option<u64>,
    /// Optional simulated total transfer time in milliseconds.
    #[serde(default)]
    pub total_ms: Option<u64>,
    /// Optional override indicating `maxMs` cutoff was reached.
    #[serde(default)]
    pub stopped_at_max_ms: Option<bool>,
    /// Optional explicit transferred byte count override.
    #[serde(default)]
    pub bytes: Option<u64>,
    /// Optional explicit raw `Server-Timing` value override.
    #[serde(default)]
    pub server_timing: Option<String>,
}

/// Full record of one fetch attempt seen by [`FixtureFetch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedRequest {
    /// Plugin identifier passed to `Fetch::fetch`.
    pub plugin_id: String,
    /// HTTP method attempted.
    pub method: String,
    /// Full URL attempted.
    pub url: String,
    /// URL with any query string and fragment removed.
    pub url_without_query: String,
    /// Raw request headers `[name, value]`.
    pub headers: Vec<[String; 2]>,
    /// Lowercased request header names.
    pub header_names: Vec<String>,
    /// Request body length in bytes.
    pub body_bytes: usize,
    /// HTTP status returned (`None` when denied before matching).
    pub status: Option<u16>,
    /// Whether host/URL/method/header policy rejected the request.
    pub denied: bool,
}

/// Privacy-safe summary of one recorded request (omits query strings and header values).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordedSummary {
    /// HTTP method attempted.
    pub method: String,
    /// URL with query string and fragment stripped.
    pub url_without_query: String,
    /// Lowercased request header names (never values).
    pub header_names: Vec<String>,
    /// Request body byte count.
    pub body_bytes: usize,
    /// Returned status code when not denied.
    pub status: Option<u16>,
    /// Whether policy rejected the attempt.
    pub denied: bool,
}

/// In-memory fixture transport implementing [`Fetch`] without touching DNS or sockets.
pub struct FixtureFetch {
    entries: Vec<FixtureEntry>,
    used: Mutex<Vec<bool>>,
    recorded: Mutex<Vec<RecordedRequest>>,
    record_path: Option<PathBuf>,
}

impl FixtureFetch {
    /// Parses a JSON array of [`FixtureEntry`] items and pre-validates any base64 bodies.
    pub fn from_json_str(json: &str) -> Result<Self, String> {
        let entries: Vec<FixtureEntry> =
            serde_json::from_str(json).map_err(|e| format!("invalid net fixture JSON: {e}"))?;
        for (idx, entry) in entries.iter().enumerate() {
            if let Some(b64) = &entry.body_base64 {
                decode_base64(b64).map_err(|e| format!("fixture entry {idx}: {e}"))?;
            }
        }
        let len = entries.len();
        Ok(Self {
            entries,
            used: Mutex::new(vec![false; len]),
            recorded: Mutex::new(Vec::new()),
            record_path: None,
        })
    }

    /// Loads a JSON fixture array from disk.
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("cannot read net fixture {}: {e}", path.display()))?;
        Self::from_json_str(&text)
    }

    /// Configures an optional path where privacy-safe [`RecordedSummary`] arrays are flushed.
    #[must_use]
    pub fn with_record_path(mut self, path: Option<PathBuf>) -> Self {
        self.record_path = path;
        self
    }

    /// Returns a snapshot of all requests observed so far (including denied and unmatched calls).
    #[must_use]
    pub fn recorded(&self) -> Vec<RecordedRequest> {
        self.lock_recorded().clone()
    }

    fn lock_used(&self) -> MutexGuard<'_, Vec<bool>> {
        self.used.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_recorded(&self) -> MutexGuard<'_, Vec<RecordedRequest>> {
        self.recorded.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn push_record(&self, record: RecordedRequest) {
        let mut guard = self.lock_recorded();
        guard.push(record);
        if let Some(path) = &self.record_path {
            let summaries: Vec<RecordedSummary> = guard
                .iter()
                .map(|item| RecordedSummary {
                    method: item.method.clone(),
                    url_without_query: item.url_without_query.clone(),
                    header_names: item.header_names.clone(),
                    body_bytes: item.body_bytes,
                    status: item.status,
                    denied: item.denied,
                })
                .collect();
            if let Ok(json) = serde_json::to_vec(&summaries) {
                let _ = fs::write(path, json);
            }
        }
    }

    fn take_match(&self, method: &str, url: &str) -> Option<&FixtureEntry> {
        let mut used = self.lock_used();
        let mut last_match: Option<usize> = None;
        for (idx, entry) in self.entries.iter().enumerate() {
            if entry.method.eq_ignore_ascii_case(method) && entry.url == url {
                if !used[idx] {
                    used[idx] = true;
                    return Some(entry);
                }
                last_match = Some(idx);
            }
        }
        last_match.map(|idx| &self.entries[idx])
    }
}

impl Fetch for FixtureFetch {
    fn fetch(
        &self,
        plugin_id: &str,
        req: FetchRequest,
        declared_hosts: &[String],
    ) -> Result<FetchResponse, CapError> {
        let body_bytes = req.body.as_ref().map_or(0, Vec::len);
        self.run_fixture_fetch(
            plugin_id,
            &req.method,
            req.url,
            &req.headers,
            body_bytes,
            None,
            declared_hosts,
            CAP_REQUEST_BODY_BYTES as u64,
        )
    }

    fn fetch_stream(
        &self,
        plugin_id: &str,
        req: FetchStreamRequest,
        declared_hosts: &[String],
        open_body: BodyOpener<'_>,
    ) -> Result<FetchResponse, CapError> {
        let body_bytes = drain_stream_count(req.content_length, open_body)?;
        self.run_fixture_fetch(
            plugin_id,
            &req.method,
            req.url,
            &req.headers,
            body_bytes,
            None,
            declared_hosts,
            NET_UPLOAD_BYTES,
        )
    }

    fn fetch_local(
        &self,
        plugin_id: &str,
        scope: LocalTargetScope,
        req: FetchRequest,
        declared_endpoints: &[String],
    ) -> Result<FetchResponse, CapError> {
        let body_bytes = req.body.as_ref().map_or(0, Vec::len);
        self.run_fixture_fetch(
            plugin_id,
            &req.method,
            req.url,
            &req.headers,
            body_bytes,
            Some(scope),
            declared_endpoints,
            CAP_REQUEST_BODY_BYTES as u64,
        )
    }

    fn fetch_local_stream(
        &self,
        plugin_id: &str,
        scope: LocalTargetScope,
        req: FetchStreamRequest,
        declared_endpoints: &[String],
        open_body: BodyOpener<'_>,
    ) -> Result<FetchResponse, CapError> {
        let body_bytes = drain_stream_count(req.content_length, open_body)?;
        self.run_fixture_fetch(
            plugin_id,
            &req.method,
            req.url,
            &req.headers,
            body_bytes,
            Some(scope),
            declared_endpoints,
            NET_UPLOAD_BYTES,
        )
    }

    fn transfer(
        &self,
        plugin_id: &str,
        req: NetTransferParams,
        declared_hosts: &[String],
    ) -> Result<NetTransferResult, CapError> {
        let meta = transfer_record_meta(&req);
        if req.max_ms == 0 {
            return Err(CapError::invalid_params("maxMs must be positive"));
        }
        if req.bytes > TRANSFER_BYTES_MAX || u64::from(req.max_ms) > NET_TOTAL_MS {
            return Err(CapError::quota("transfer request exceeds cap"));
        }
        if let Err(err) = validate_declared_hosts(declared_hosts)
            .and_then(|()| validate_url(&req.url, declared_hosts))
        {
            self.push_record(meta.into_record(plugin_id, req.url, None, true));
            return Err(err);
        }

        let Some(entry) = self.take_match(&meta.method, &req.url) else {
            self.push_record(meta.into_record(
                plugin_id,
                req.url,
                Some(SYNTHETIC_UNMATCHED_STATUS),
                false,
            ));
            return Ok(NetTransferResult {
                status: SYNTHETIC_UNMATCHED_STATUS,
                bytes: 0,
                first_byte_ms: 0.0,
                total_ms: 0.0,
                stopped_at_max_ms: false,
                server_timing: None,
            });
        };

        if let Some(delay) = entry.delay_ms
            && delay > 0
        {
            std::thread::sleep(Duration::from_millis(delay));
        }

        if let Some(resp_url) = &entry.response_url
            && let Err(err) = validate_url(resp_url, declared_hosts)
        {
            self.push_record(meta.into_record(plugin_id, req.url, None, true));
            return Err(err);
        }

        let result = build_fixture_transfer_result(entry, &req)?;
        self.push_record(meta.into_record(plugin_id, req.url, Some(entry.status), false));
        Ok(result)
    }
}

struct TransferRecordMeta {
    method: String,
    url_without_query: String,
    header_names: Vec<String>,
    headers: Vec<[String; 2]>,
    body_bytes: usize,
}

impl TransferRecordMeta {
    fn into_record(
        self,
        plugin_id: &str,
        url: String,
        status: Option<u16>,
        denied: bool,
    ) -> RecordedRequest {
        RecordedRequest {
            plugin_id: plugin_id.to_owned(),
            method: self.method,
            url,
            url_without_query: self.url_without_query,
            headers: self.headers,
            header_names: self.header_names,
            body_bytes: self.body_bytes,
            status,
            denied,
        }
    }
}

fn transfer_record_meta(req: &NetTransferParams) -> TransferRecordMeta {
    let (method, header_names, headers, body_bytes) = match req.direction {
        NetTransferDirection::Download => ("GET".to_owned(), Vec::new(), Vec::new(), 0),
        NetTransferDirection::Upload => (
            "POST".to_owned(),
            vec!["content-type".to_owned()],
            vec![[
                "content-type".to_owned(),
                "application/octet-stream".to_owned(),
            ]],
            usize::try_from(req.bytes).unwrap_or(usize::MAX),
        ),
    };
    TransferRecordMeta {
        method,
        url_without_query: strip_query_and_fragment(&req.url),
        header_names,
        headers,
        body_bytes,
    }
}

fn build_fixture_transfer_result(
    entry: &FixtureEntry,
    req: &NetTransferParams,
) -> Result<NetTransferResult, CapError> {
    let payload = decode_entry_body(entry)?;
    let out_bytes = entry.bytes.unwrap_or_else(|| {
        if payload.is_empty() {
            req.bytes
        } else {
            u64::try_from(payload.len()).unwrap_or(u64::MAX)
        }
    });
    let first_raw = entry.first_byte_ms.unwrap_or(0);
    let total_raw = entry.total_ms.unwrap_or(first_raw).max(first_raw);
    let stopped_at_max_ms = entry
        .stopped_at_max_ms
        .unwrap_or(total_raw > u64::from(req.max_ms));
    let server_timing = entry
        .server_timing
        .as_deref()
        .and_then(truncate_server_timing)
        .or_else(|| collect_fixture_server_timing(&entry.headers));
    Ok(NetTransferResult {
        status: entry.status,
        bytes: out_bytes,
        first_byte_ms: u32::try_from(first_raw).map_or(f64::from(u32::MAX), f64::from),
        total_ms: u32::try_from(total_raw).map_or(f64::from(u32::MAX), f64::from),
        stopped_at_max_ms,
        server_timing,
    })
}

fn truncate_server_timing(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.len() <= TRANSFER_SERVER_TIMING_MAX_BYTES {
        return Some(trimmed.to_owned());
    }
    let mut cut = TRANSFER_SERVER_TIMING_MAX_BYTES;
    while !trimmed.is_char_boundary(cut) {
        cut -= 1;
    }
    Some(trimmed[..cut].to_owned())
}

fn collect_fixture_server_timing(headers: &[[String; 2]]) -> Option<String> {
    let mut joined = String::new();
    for [name, value] in headers {
        if !name.eq_ignore_ascii_case("server-timing") {
            continue;
        }
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !joined.is_empty() {
            if joined.len() + 2 >= TRANSFER_SERVER_TIMING_MAX_BYTES {
                break;
            }
            joined.push_str(", ");
        }
        let room = TRANSFER_SERVER_TIMING_MAX_BYTES.saturating_sub(joined.len());
        if trimmed.len() <= room {
            joined.push_str(trimmed);
        } else {
            let mut cut = room;
            while !trimmed.is_char_boundary(cut) {
                cut -= 1;
            }
            joined.push_str(&trimmed[..cut]);
            break;
        }
    }
    (!joined.is_empty()).then_some(joined)
}

fn decode_entry_body(entry: &FixtureEntry) -> Result<Vec<u8>, CapError> {
    if let Some(b64) = &entry.body_base64 {
        return decode_base64(b64).map_err(|_| CapError::network("invalid fixture body"));
    }
    Ok(entry
        .body
        .as_ref()
        .map_or_else(Vec::new, |s| s.as_bytes().to_vec()))
}

fn drain_stream_count(content_length: u64, open_body: BodyOpener<'_>) -> Result<usize, CapError> {
    if content_length > NET_UPLOAD_BYTES {
        return Err(CapError::quota("upload body exceeds limit"));
    }
    let mut reader = open_body()?;
    let mut total: u64 = 0;
    let mut buf = [0u8; 8192];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|_| CapError::internal("failed to read upload stream"))?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > NET_UPLOAD_BYTES {
            return Err(CapError::quota("upload body exceeds limit"));
        }
    }
    Ok(usize::try_from(total).unwrap_or(usize::MAX))
}

impl FixtureFetch {
    #[expect(
        clippy::too_many_arguments,
        reason = "internal helper consolidating buffered, streaming, public, and local fixture fetches"
    )]
    fn run_fixture_fetch(
        &self,
        plugin_id: &str,
        method: &str,
        url: String,
        headers: &[[String; 2]],
        body_bytes: usize,
        local_scope: Option<LocalTargetScope>,
        declared: &[String],
        max_body_bytes: u64,
    ) -> Result<FetchResponse, CapError> {
        let header_names: Vec<String> = headers
            .iter()
            .map(|[name, _]| name.to_ascii_lowercase())
            .collect();
        let clean_url = strip_query_and_fragment(&url);

        let record = |status: Option<u16>, denied: bool| {
            self.push_record(RecordedRequest {
                plugin_id: plugin_id.to_owned(),
                method: method.to_owned(),
                url: url.clone(),
                url_without_query: clean_url.clone(),
                headers: headers.to_vec(),
                header_names: header_names.clone(),
                body_bytes,
                status,
                denied,
            });
        };

        let validation = validate_fixture_request(
            method,
            &url,
            headers,
            body_bytes,
            local_scope,
            declared,
            max_body_bytes,
        );
        if let Err(err) = validation {
            record(None, true);
            return Err(err);
        }

        let Some(entry) = self.take_match(method, &url) else {
            record(Some(SYNTHETIC_UNMATCHED_STATUS), false);
            return Ok(FetchResponse {
                status: SYNTHETIC_UNMATCHED_STATUS,
                url,
                headers: Vec::new(),
                body: Vec::new(),
            });
        };

        if let Some(delay) = entry.delay_ms
            && delay > 0
        {
            std::thread::sleep(Duration::from_millis(delay));
        }

        let response_url = entry.response_url.clone().unwrap_or_else(|| url.clone());
        if entry.response_url.is_some() {
            let redir_check = match local_scope {
                Some(scope) => validate_local_fixture_url(&response_url, declared, scope),
                None => validate_url(&response_url, declared).map(|_| ()),
            };
            if let Err(err) = redir_check {
                record(None, true);
                return Err(err);
            }
        }

        let payload = decode_entry_body(entry)?;
        if payload.len() > CAP_REPLY_BODY_BYTES {
            record(None, true);
            return Err(CapError::quota("response body too large"));
        }

        record(Some(entry.status), false);

        Ok(FetchResponse {
            status: entry.status,
            url: response_url,
            headers: entry.headers.clone(),
            body: payload,
        })
    }
}

fn validate_fixture_request(
    method: &str,
    url: &str,
    headers: &[[String; 2]],
    body_bytes: usize,
    local_scope: Option<LocalTargetScope>,
    declared: &[String],
    max_body_bytes: u64,
) -> Result<(), CapError> {
    validate_method(method)?;
    validate_headers(headers)?;
    if let Some(scope) = local_scope {
        validate_local_fixture_url(url, declared, scope)?;
    } else {
        validate_declared_hosts(declared)?;
        validate_url(url, declared)?;
    }
    if (body_bytes as u64) > max_body_bytes {
        return Err(CapError::quota("request body too large"));
    }
    Ok(())
}

fn validate_local_fixture_url(
    raw: &str,
    declared_endpoints: &[String],
    scope: LocalTargetScope,
) -> Result<(), CapError> {
    if raw.is_empty() || raw.len() > URL_BYTES || raw.chars().any(char::is_control) {
        return Err(CapError::denied("invalid url"));
    }
    let Some((host, port)) = extract_url_host_port(raw) else {
        return Err(CapError::denied("invalid url"));
    };
    if let Ok(ip) = host.parse::<IpAddr>() {
        let ok = match scope {
            LocalTargetScope::Loopback => is_loopback_ip(ip),
            LocalTargetScope::Lan => is_private_lan_ip(ip),
        };
        if !ok {
            return Err(CapError::denied("address outside local network scope"));
        }
    }
    let matched = declared_endpoints
        .iter()
        .filter(|entry| match scope {
            LocalTargetScope::Loopback => is_valid_loopback_entry(entry),
            LocalTargetScope::Lan => is_valid_lan_entry(entry),
        })
        .filter_map(|entry| parse_local_endpoint(entry))
        .any(|(eh, ep)| eh == host && ep == port);
    if !matched {
        return Err(CapError::denied("local endpoint not declared"));
    }
    Ok(())
}

fn validate_method(method: &str) -> Result<(), CapError> {
    match method {
        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" => Ok(()),
        _ => Err(CapError::denied("http method not allowed")),
    }
}

fn validate_declared_hosts(hosts: &[String]) -> Result<(), CapError> {
    if hosts.is_empty() || hosts.len() > NET_MAX_HOSTS {
        return Err(CapError::denied("invalid declared host list"));
    }
    for host in hosts {
        if !is_valid_declared_host(host) {
            return Err(CapError::denied("invalid declared host entry"));
        }
    }
    Ok(())
}

fn match_declared_host(request_host: &str, declared: &[String]) -> bool {
    for entry in declared {
        if let Some(suffix) = entry.strip_prefix("*.") {
            if request_host.len() > suffix.len() + 1
                && request_host.ends_with(suffix)
                && request_host.as_bytes()[request_host.len() - suffix.len() - 1] == b'.'
            {
                return true;
            }
        } else if request_host == entry {
            return true;
        }
    }
    false
}

fn validate_url(raw: &str, declared: &[String]) -> Result<String, CapError> {
    if raw.is_empty() || raw.len() > URL_BYTES || raw.chars().any(char::is_control) {
        return Err(CapError::denied("invalid url"));
    }
    let without_fragment = raw.split('#').next().unwrap_or(raw);
    let Some((scheme, rest)) = without_fragment.split_once("://") else {
        return Err(CapError::denied("invalid url"));
    };
    if !scheme.eq_ignore_ascii_case("https") {
        return Err(CapError::denied("scheme must be https"));
    }
    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return Err(CapError::denied("url missing authority"));
    }
    if authority.contains('@') || authority.contains('%') {
        return Err(CapError::denied("url authority not allowed"));
    }
    let host_raw = if authority.starts_with('[') {
        return Err(CapError::denied("host not allowed"));
    } else if let Some((host_part, port_part)) = authority.split_once(':') {
        let port: u16 = port_part
            .parse()
            .map_err(|_| CapError::denied("invalid url"))?;
        if port != 443 {
            return Err(CapError::denied("port must be 443"));
        }
        host_part
    } else {
        authority
    };
    if !is_valid_hostname(host_raw, false) {
        return Err(CapError::denied("host not allowed"));
    }
    let host_lower = host_raw.to_ascii_lowercase();
    if !match_declared_host(&host_lower, declared) {
        return Err(CapError::denied("host not declared"));
    }
    Ok(host_lower)
}

fn validate_headers(headers: &[[String; 2]]) -> Result<(), CapError> {
    if headers.len() > NET_MAX_HEADERS {
        return Err(CapError::quota("too many request headers"));
    }
    let mut total_bytes: usize = 0;
    for [name, value] in headers {
        total_bytes = total_bytes
            .saturating_add(name.len())
            .saturating_add(value.len());
        if total_bytes > NET_MAX_HEADER_BYTES {
            return Err(CapError::quota("request headers exceed size limit"));
        }
        if !is_rfc9110_token(name) {
            return Err(CapError::denied("invalid header name"));
        }
        if value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
            return Err(CapError::denied("invalid header value"));
        }
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("proxy-") || FORBIDDEN_HEADERS.contains(&lower.as_str()) {
            return Err(CapError::denied("forbidden header name"));
        }
    }
    Ok(())
}

fn is_rfc9110_token(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

fn strip_query_and_fragment(url: &str) -> String {
    let no_frag = url.split('#').next().unwrap_or(url);
    no_frag.split('?').next().unwrap_or(no_frag).to_owned()
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !bytes.len().is_multiple_of(4) {
        return Err("invalid base64 length".to_owned());
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for (chunk_idx, chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let is_last = chunk_idx + 1 == bytes.len() / 4;
        let a = b64_val(chunk[0])?;
        let b = b64_val(chunk[1])?;
        let pad_c = chunk[2] == b'=';
        let pad_d = chunk[3] == b'=';
        if (pad_c || pad_d) && !is_last {
            return Err("unexpected base64 padding".to_owned());
        }
        if pad_c && !pad_d {
            return Err("invalid base64 padding".to_owned());
        }
        out.push((a << 2) | (b >> 4));
        if !pad_c {
            let c = b64_val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if !pad_d {
                let d = b64_val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    Ok(out)
}

fn b64_val(byte: u8) -> Result<u8, String> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err("invalid base64 character".to_owned()),
    }
}
