//! Streaming, measured HTTPS transfers (`net.transfer`) with zero full-body allocation.
//!
//! Enforces the same URL, declared-host, HTTPS-only, port-443, and global-address resolver rules
//! as `HttpClient::send`, never follows redirects, streams downloads/uploads using a single 64 KiB
//! chunk buffer, and stops cleanly when `max_ms` expires.

use std::io::{self, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use flash_plugin_protocol::limits::{
    NET_TOTAL_MS, TRANSFER_BYTES_MAX, TRANSFER_CHUNK_BYTES, TRANSFER_SERVER_TIMING_MAX_BYTES,
};
use http::header::{ACCEPT_ENCODING, CONTENT_LENGTH, CONTENT_TYPE, TRANSFER_ENCODING, USER_AGENT};
use http::{HeaderMap, Method, Uri};
use ureq::SendBody;

use crate::client::map_ureq_error;
use crate::policy::validate_url;
use crate::{HttpClient, HttpError};

/// Transfer direction for a measured transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferDirection {
    /// Download via `GET` and discard body chunks.
    Download,
    /// Upload zero bytes via `POST`.
    Upload,
}

/// Validated input for [`HttpClient::transfer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferRequest {
    /// Target HTTPS URL (declared host, port 443).
    pub url: String,
    /// Download or upload direction.
    pub direction: TransferDirection,
    /// Payload size requested (download query/budget) or sent (upload `Content-Length`).
    pub bytes: u64,
    /// Soft wall-clock deadline in milliseconds (`1..=NET_TOTAL_MS`).
    pub max_ms: u32,
}

/// Timing and byte count output from [`HttpClient::transfer`].
#[derive(Debug, Clone, PartialEq)]
pub struct TransferResponse {
    /// HTTP status code (`0` when an upload stopped at `max_ms` before response headers).
    pub status: u16,
    /// Bytes transferred before EOF or `max_ms` cutoff.
    pub bytes: u64,
    /// Elapsed milliseconds until response headers (or upload cutoff), 3 decimal places.
    pub first_byte_ms: f64,
    /// Total elapsed milliseconds until completion or cutoff, 3 decimal places.
    pub total_ms: f64,
    /// True when the transfer stopped cleanly at `max_ms`.
    pub stopped_at_max_ms: bool,
    /// Joined `Server-Timing` response header values capped at 1 KiB.
    pub server_timing: Option<String>,
}

impl HttpClient {
    /// Executes one streaming transfer without following redirects or allocating the full body.
    pub fn transfer(
        &self,
        req: &TransferRequest,
        declared_hosts: &[String],
    ) -> Result<TransferResponse, HttpError> {
        let billed = AtomicU64::new(0);
        self.transfer_counted(req, declared_hosts, &billed)
    }

    /// Executes one streaming transfer while recording total wire bytes in `billed_bytes`,
    /// including partial bytes read or written before errors and upload response drain bytes.
    pub fn transfer_counted(
        &self,
        req: &TransferRequest,
        declared_hosts: &[String],
        billed_bytes: &AtomicU64,
    ) -> Result<TransferResponse, HttpError> {
        if req.bytes > TRANSFER_BYTES_MAX {
            return Err(HttpError::Quota("transfer bytes exceed limit"));
        }
        if req.max_ms == 0 || u64::from(req.max_ms) > NET_TOTAL_MS {
            return Err(HttpError::Quota("transfer maxMs exceeds limit"));
        }
        let (uri, _host) = validate_url(&req.url, declared_hosts)?;
        let started = Instant::now();
        let deadline = started + Duration::from_millis(u64::from(req.max_ms));
        match req.direction {
            TransferDirection::Download => {
                self.run_download(&uri, req.bytes, started, deadline, billed_bytes)
            }
            TransferDirection::Upload => {
                self.run_upload(&uri, req.bytes, started, deadline, billed_bytes)
            }
        }
    }

    fn run_download(
        &self,
        uri: &Uri,
        requested_bytes: u64,
        started: Instant,
        deadline: Instant,
        billed_bytes: &AtomicU64,
    ) -> Result<TransferResponse, HttpError> {
        let budget = remaining_duration(deadline)?;
        let request = http::Request::builder()
            .method(Method::GET)
            .uri(uri.clone())
            .header(USER_AGENT, self.user_agent.as_str())
            .header(ACCEPT_ENCODING, "identity")
            .body(SendBody::none())
            .map_err(|_| HttpError::Denied("invalid request"))?;
        let configured = self
            .agent
            .configure_request(request)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(budget))
            .timeout_per_read(Some(budget))
            .build();
        let resp = self
            .agent
            .run(configured)
            .map_err(|err| map_ureq_error(&err))?;

        let first_byte_at = Instant::now().max(started);
        let status = resp.status().as_u16();
        let server_timing = collect_server_timing(resp.headers());
        let byte_cap = if (200..300).contains(&status) {
            requested_bytes
        } else {
            u64::try_from(TRANSFER_CHUNK_BYTES).unwrap_or(u64::MAX)
        };
        let content_len = parse_content_length(resp.headers());
        if let Some(len) = content_len
            && len > byte_cap
        {
            return Err(HttpError::Quota("transfer response exceeds limit"));
        }
        let (bytes, stopped_at_max_ms) =
            if content_len == Some(0) && !resp.headers().contains_key(TRANSFER_ENCODING) {
                (0, false)
            } else {
                drain_body_until(resp, deadline, byte_cap, billed_bytes)?
            };
        let ended_at = Instant::now().max(first_byte_at);
        let (first_byte_ms, total_ms) = compute_timings(started, first_byte_at, ended_at);
        Ok(TransferResponse {
            status,
            bytes,
            first_byte_ms,
            total_ms,
            stopped_at_max_ms,
            server_timing,
        })
    }

    fn run_upload(
        &self,
        uri: &Uri,
        bytes: u64,
        started: Instant,
        deadline: Instant,
        billed_bytes: &AtomicU64,
    ) -> Result<TransferResponse, HttpError> {
        let budget = remaining_duration(deadline)?;
        let written = Arc::new(AtomicU64::new(0));
        let hit_deadline = Arc::new(AtomicBool::new(false));
        let mut reader = ZeroStreamReader {
            remaining: bytes,
            written: Arc::clone(&written),
            billed_bytes,
            deadline,
            hit_deadline: Arc::clone(&hit_deadline),
        };
        let request = http::Request::builder()
            .method(Method::POST)
            .uri(uri.clone())
            .header(USER_AGENT, self.user_agent.as_str())
            .header(ACCEPT_ENCODING, "identity")
            .header(CONTENT_TYPE, "application/octet-stream")
            .header(CONTENT_LENGTH, bytes.to_string())
            .body(SendBody::from_reader(&mut reader))
            .map_err(|_| HttpError::Denied("invalid request"))?;
        let configured = self
            .agent
            .configure_request(request)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(budget))
            .timeout_per_write(Some(budget))
            .timeout_per_read(Some(budget))
            .build();

        match self.agent.run(configured) {
            Ok(resp) => {
                let first_byte_at = Instant::now().max(started);
                let status = resp.status().as_u16();
                let server_timing = collect_server_timing(resp.headers());
                let sent = written.load(Ordering::Acquire);
                let ack_cap = u64::try_from(TRANSFER_CHUNK_BYTES).unwrap_or(u64::MAX);
                let content_len = parse_content_length(resp.headers());
                if let Some(len) = content_len
                    && len > ack_cap
                {
                    return Err(HttpError::Quota("transfer response exceeds limit"));
                }
                let drain_stopped =
                    if content_len == Some(0) && !resp.headers().contains_key(TRANSFER_ENCODING) {
                        false
                    } else {
                        let (_ignored_bytes, stopped) =
                            drain_body_until(resp, deadline, ack_cap, billed_bytes)?;
                        stopped
                    };
                let upload_completed = sent == bytes && (200..300).contains(&status);
                let ended_at = Instant::now().max(first_byte_at);
                let (first_byte_ms, total_ms) = compute_timings(started, first_byte_at, ended_at);
                Ok(TransferResponse {
                    status,
                    bytes: sent,
                    first_byte_ms,
                    total_ms,
                    stopped_at_max_ms: drain_stopped && !upload_completed,
                    server_timing,
                })
            }
            Err(err) => {
                let sent = written.load(Ordering::Acquire);
                let hit = hit_deadline.load(Ordering::Acquire);
                if hit || matches!(err, ureq::Error::Timeout(_)) {
                    if sent > 0 {
                        let ended_at = Instant::now().max(started);
                        let (first_byte_ms, total_ms) =
                            compute_timings(started, ended_at, ended_at);
                        return Ok(TransferResponse {
                            status: 0,
                            bytes: sent,
                            first_byte_ms,
                            total_ms,
                            stopped_at_max_ms: true,
                            server_timing: None,
                        });
                    }
                    return Err(HttpError::Network("timeout"));
                }
                Err(map_ureq_error(&err))
            }
        }
    }
}

struct ZeroStreamReader<'a> {
    remaining: u64,
    written: Arc<AtomicU64>,
    billed_bytes: &'a AtomicU64,
    deadline: Instant,
    hit_deadline: Arc<AtomicBool>,
}

impl Read for ZeroStreamReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.remaining == 0 {
            return Ok(0);
        }
        if Instant::now() >= self.deadline {
            self.hit_deadline.store(true, Ordering::Release);
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "transfer deadline reached",
            ));
        }
        let limit = u64::try_from(buf.len().min(TRANSFER_CHUNK_BYTES)).unwrap_or(u64::MAX);
        let n = usize::try_from(self.remaining.min(limit)).unwrap_or(TRANSFER_CHUNK_BYTES);
        buf[..n].fill(0);
        let n_u64 = u64::try_from(n).unwrap_or(0);
        self.remaining -= n_u64;
        self.written.fetch_add(n_u64, Ordering::Release);
        self.billed_bytes.fetch_add(n_u64, Ordering::Release);
        Ok(n)
    }
}

fn remaining_duration(deadline: Instant) -> Result<Duration, HttpError> {
    let rem = deadline.saturating_duration_since(Instant::now());
    if rem.is_zero() {
        return Err(HttpError::Network("timeout"));
    }
    Ok(rem)
}

fn parse_content_length(headers: &HeaderMap) -> Option<u64> {
    headers
        .get_all(CONTENT_LENGTH)
        .iter()
        .filter_map(|v| v.to_str().ok()?.trim().parse::<u64>().ok())
        .max()
}

fn drain_body_until(
    resp: http::Response<ureq::Body>,
    deadline: Instant,
    byte_cap: u64,
    billed_bytes: &AtomicU64,
) -> Result<(u64, bool), HttpError> {
    let mut reader = resp.into_body().into_with_config().limit(u64::MAX).reader();
    let mut chunk = vec![0u8; TRANSFER_CHUNK_BYTES];
    let mut total: u64 = 0;
    loop {
        if Instant::now() >= deadline {
            return Ok((total, true));
        }
        match reader.read(&mut chunk) {
            Ok(0) => return Ok((total, false)),
            Ok(n) => {
                let n_u64 = u64::try_from(n).unwrap_or(u64::MAX);
                billed_bytes.fetch_add(n_u64, Ordering::Release);
                total = total.saturating_add(n_u64);
                if total > byte_cap {
                    return Err(HttpError::Quota("transfer response exceeds limit"));
                }
            }
            Err(err) if is_timeout_io(&err) => return Ok((total, true)),
            Err(_) => return Err(HttpError::Network("body read failed")),
        }
    }
}

fn is_timeout_io(err: &io::Error) -> bool {
    if err.kind() == io::ErrorKind::TimedOut {
        return true;
    }
    err.get_ref()
        .and_then(|inner| inner.downcast_ref::<ureq::Error>())
        .is_some_and(|u| matches!(u, ureq::Error::Timeout(_)))
}

fn compute_timings(started: Instant, first_byte_at: Instant, ended_at: Instant) -> (f64, f64) {
    let first_byte_ms = duration_to_ms_3(first_byte_at.saturating_duration_since(started));
    let total_ms = duration_to_ms_3(ended_at.saturating_duration_since(started)).max(first_byte_ms);
    (first_byte_ms, total_ms)
}

fn duration_to_ms_3(dur: Duration) -> f64 {
    let micros = u32::try_from(dur.as_micros()).unwrap_or(u32::MAX);
    f64::from(micros) / 1000.0
}

fn collect_server_timing(headers: &HeaderMap) -> Option<String> {
    let mut joined = String::new();
    for value in headers.get_all("server-timing") {
        let Ok(text) = value.to_str() else {
            continue;
        };
        let trimmed = text.trim();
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
        if room == 0 {
            break;
        }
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
