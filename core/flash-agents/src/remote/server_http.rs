//! HTTP/1.1 framing, SSE streaming loop, and replay-nonce cache helpers for `RemoteSparksServer`.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::remote::crypto::SseStreamKeys;
use crate::remote::server::{ActiveSseSubscriber, OutboxRecord, ServerState};

const MAX_HTTP_BODY_BYTES: usize = 2 * 1024 * 1024;
const MAX_HTTP_HEADER_LINE_BYTES: usize = 8 * 1024;
const MAX_HTTP_HEADERS_TOTAL_BYTES: usize = 32 * 1024;
const MAX_HTTP_HEADER_LINES: usize = 64;
const MAX_HTTP_INITIAL_BODY_CAP: usize = 16 * 1024;
const HTTP_REQUEST_DEADLINE: Duration = Duration::from_secs(15);
const MAX_NONCE_CACHE: usize = 4_096;
const NONCE_REPLAY_TTL_MS: i64 = 120_000;
pub(super) const PENDING_SSE_TTL_MS: i64 = 30_000;
const SSE_WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const SSE_HEARTBEAT_INTERVAL: Duration = Duration::from_secs(15);
const SSE_CHANNEL_CAPACITY: usize = 256;

/// Fixed-size handshake replay-cache key (inserted only after signature verification).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NonceKey {
    pub(super) is_sse: bool,
    pub(super) peer_env_id: String,
    pub(super) nonce: [u8; 16],
}

/// Reason a verified handshake nonce was rejected by the replay cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NonceReject {
    Replay,
    CacheFull,
}

pub(super) struct HttpRequest {
    pub(super) method: String,
    pub(super) path: String,
    pub(super) query: String,
    pub(super) has_origin: bool,
    pub(super) body: Vec<u8>,
}

#[expect(
    clippy::too_many_lines,
    reason = "atomic subscriber registration, outbox replay, and heartbeat SSE loop"
)]
pub(super) fn serve_sse_stream(mut stream: TcpStream, state: &Arc<ServerState>, stream_id: &str) {
    let _ = stream.set_write_timeout(Some(SSE_WRITE_TIMEOUT));
    let _ = stream.set_nodelay(true);

    let (tx, rx) = mpsc::sync_channel::<OutboxRecord>(SSE_CHANNEL_CAPACITY);
    let cancel = Arc::new(AtomicBool::new(false));
    let cloned_stream = stream.try_clone().ok();

    // Atomic lock order: `peers` -> `pending_sse` -> `subscribers` prevents `revoke_peer` TOCTOU.
    let slot = {
        let peers = state
            .peers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut pending = state
            .pending_sse
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let ts = now_ms();
        match pending.remove(stream_id) {
            Some(slot)
                if ts.saturating_sub(slot.created_at_ms) < PENDING_SSE_TTL_MS
                    && peers.contains_key(&slot.peer_env_id) =>
            {
                let mut subs = state
                    .subscribers
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                subs.push(ActiveSseSubscriber {
                    stream_id: stream_id.to_owned(),
                    peer_env_id: slot.peer_env_id.clone(),
                    tx,
                    cancel: Arc::clone(&cancel),
                    raw_stream: cloned_stream,
                });
                Some(slot)
            }
            _ => None,
        }
    };

    let Some(mut slot) = slot else {
        write_json_response(&mut stream, 401, &json!({ "error": "stream_unknown" }));
        return;
    };

    let headers = concat!(
        "HTTP/1.1 200 OK\r\n",
        "Content-Type: text/event-stream; charset=utf-8\r\n",
        "Cache-Control: no-cache, no-transform\r\n",
        "X-Accel-Buffering: no\r\n",
        "Transfer-Encoding: chunked\r\n",
        "Connection: close\r\n\r\n"
    );
    if stream.write_all(headers.as_bytes()).is_err() || stream.flush().is_err() {
        unregister_subscriber(state, stream_id);
        return;
    }

    let mut highest_replayed = slot.since_seq;
    for rec in state
        .handler
        .replay_outbox(&slot.peer_env_id, slot.since_seq)
    {
        if cancel.load(Ordering::Acquire) || state.stop.load(Ordering::Acquire) {
            unregister_subscriber(state, stream_id);
            return;
        }
        if rec.outbox_seq > highest_replayed {
            highest_replayed = rec.outbox_seq;
        }
        if !write_encrypted_sse_record(&mut stream, &mut slot.keys, &rec) {
            unregister_subscriber(state, stream_id);
            return;
        }
    }

    loop {
        if cancel.load(Ordering::Acquire) || state.stop.load(Ordering::Acquire) {
            break;
        }
        match rx.recv_timeout(SSE_HEARTBEAT_INTERVAL) {
            Ok(rec) => {
                if rec.outbox_seq > 0 && rec.outbox_seq <= highest_replayed {
                    continue;
                }
                if rec.outbox_seq > highest_replayed {
                    highest_replayed = rec.outbox_seq;
                }
                if !write_encrypted_sse_record(&mut stream, &mut slot.keys, &rec) {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let hb = OutboxRecord {
                    outbox_seq: 0,
                    kind: "heartbeat".into(),
                    payload: json!({ "ts_ms": now_ms() }),
                };
                if !write_encrypted_sse_record(&mut stream, &mut slot.keys, &hb) {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let end = OutboxRecord {
        outbox_seq: 0,
        kind: "stream_end".into(),
        payload: json!({}),
    };
    let _ = write_encrypted_sse_record(&mut stream, &mut slot.keys, &end);
    let _ = stream.write_all(b"0\r\n\r\n");
    let _ = stream.flush();
    unregister_subscriber(state, stream_id);
}

fn unregister_subscriber(state: &Arc<ServerState>, stream_id: &str) {
    let mut subs = state
        .subscribers
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    subs.retain(|s| s.stream_id != stream_id);
}

fn write_encrypted_sse_record(
    stream: &mut TcpStream,
    keys: &mut SseStreamKeys,
    record: &OutboxRecord,
) -> bool {
    let Ok(pt) = serde_json::to_vec(record) else {
        return false;
    };
    let Ok(frame) = keys.encrypt_frame(&pt) else {
        return false;
    };
    let Ok(frame_json) = serde_json::to_string(&frame) else {
        return false;
    };
    let sse_event = format!("id: {}\nevent: enc\ndata: {frame_json}\n\n", frame.seq);
    let chunk = format!("{:x}\r\n{sse_event}\r\n", sse_event.len());
    stream.write_all(chunk.as_bytes()).is_ok() && stream.flush().is_ok()
}

/// Strictly bounded HTTP/1.1 request parser with Slowloris deadline, CL/TE smuggling rejection,
/// header-count & total-header caps, incremental body reading, and unconditional `Origin` flagging.
pub(super) fn read_http_request(stream: &mut TcpStream) -> Result<HttpRequest, u16> {
    let deadline = Instant::now() + HTTP_REQUEST_DEADLINE;
    let mut reader = BufReader::new(stream);
    let mut total_header_bytes = 0usize;

    let request_line = read_bounded_http_line(
        &mut reader,
        4096,
        MAX_HTTP_HEADERS_TOTAL_BYTES,
        &mut total_header_bytes,
        deadline,
    )?;
    if request_line.is_empty() {
        return Err(400);
    }
    let mut parts = request_line
        .trim_end_matches(['\r', '\n'])
        .split_whitespace();
    let method = parts.next().ok_or(400u16)?.to_owned();
    let raw_target = parts.next().ok_or(400u16)?;
    let version = parts.next().ok_or(400u16)?;
    if parts.next().is_some() || !version.starts_with("HTTP/1.") {
        return Err(400);
    }

    let (path, query) = match raw_target.split_once('?') {
        Some((p, q)) => (p.to_owned(), q.to_owned()),
        None => (raw_target.to_owned(), String::new()),
    };

    let mut content_length: Option<usize> = None;
    let mut has_origin = false;
    let mut saw_end_of_headers = false;

    for _ in 0..=MAX_HTTP_HEADER_LINES {
        let line = read_bounded_http_line(
            &mut reader,
            MAX_HTTP_HEADER_LINE_BYTES,
            MAX_HTTP_HEADERS_TOTAL_BYTES,
            &mut total_header_bytes,
            deadline,
        )?;
        if line.is_empty() {
            return Err(400);
        }
        if line == "\r\n" || line == "\n" {
            saw_end_of_headers = true;
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        let Some((name, val)) = trimmed.split_once(':') else {
            return Err(400);
        };
        let lower = name.trim().to_ascii_lowercase();
        let v = val.trim();
        if lower == "transfer-encoding" {
            return Err(501);
        }
        if lower == "content-length" {
            if content_length.is_some() {
                return Err(400);
            }
            let parsed = v.parse::<usize>().map_err(|_| 400u16)?;
            if parsed > MAX_HTTP_BODY_BYTES {
                return Err(413);
            }
            content_length = Some(parsed);
        } else if lower == "origin" {
            // Flag unconditionally even when empty (`Origin:` still indicates browser context).
            has_origin = true;
        }
    }

    if !saw_end_of_headers {
        return Err(431);
    }

    let expected_len = content_length.unwrap_or(0);
    let body = if expected_len == 0 {
        Vec::new()
    } else {
        read_bounded_body(&mut reader, expected_len, deadline)?
    };

    Ok(HttpRequest {
        method,
        path,
        query,
        has_origin,
        body,
    })
}

fn read_bounded_http_line(
    reader: &mut BufReader<&mut TcpStream>,
    max_line_bytes: usize,
    max_total_bytes: usize,
    total_bytes: &mut usize,
    deadline: Instant,
) -> Result<String, u16> {
    let mut raw = Vec::new();
    loop {
        update_stream_deadline(reader.get_mut(), deadline)?;
        let buf = match reader.fill_buf() {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                return Err(408);
            }
            Err(_) => return Err(400),
        };
        if buf.is_empty() {
            break;
        }
        if let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if raw.len().saturating_add(take) > max_line_bytes
                || total_bytes.saturating_add(take) > max_total_bytes
            {
                return Err(431);
            }
            raw.extend_from_slice(&buf[..take]);
            *total_bytes = total_bytes.saturating_add(take);
            reader.consume(take);
            break;
        }
        let len = buf.len();
        if raw.len().saturating_add(len) > max_line_bytes
            || total_bytes.saturating_add(len) > max_total_bytes
        {
            return Err(431);
        }
        raw.extend_from_slice(buf);
        *total_bytes = total_bytes.saturating_add(len);
        reader.consume(len);
    }
    String::from_utf8(raw).map_err(|_| 400u16)
}

fn read_bounded_body(
    reader: &mut BufReader<&mut TcpStream>,
    expected_len: usize,
    deadline: Instant,
) -> Result<Vec<u8>, u16> {
    let mut out = Vec::with_capacity(expected_len.min(MAX_HTTP_INITIAL_BODY_CAP));
    let mut chunk = [0u8; 8192];
    while out.len() < expected_len {
        update_stream_deadline(reader.get_mut(), deadline)?;
        let want = (expected_len - out.len()).min(chunk.len());
        match reader.read(&mut chunk[..want]) {
            Ok(0) => return Err(400),
            Ok(n) => out.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                return Err(408);
            }
            Err(_) => return Err(400),
        }
    }
    Ok(out)
}

fn update_stream_deadline(stream: &mut TcpStream, deadline: Instant) -> Result<(), u16> {
    let now = Instant::now();
    if now >= deadline {
        return Err(408);
    }
    let rem = deadline.saturating_duration_since(now);
    let _ = stream.set_read_timeout(Some(rem));
    Ok(())
}

pub(super) fn write_json_response(stream: &mut TcpStream, status: u16, body: &Value) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        408 => "Request Timeout",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    };
    let payload = serde_json::to_vec(body).unwrap_or_else(|_| b"{}".to_vec());
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(&payload);
    let _ = stream.flush();
}

/// Records an already-verified handshake nonce into the bounded replay cache.
///
/// Never evicts unexpired nonces: returns `Err(NonceReject::CacheFull)` (`503`) if full.
pub(super) fn record_handshake_nonce(
    state: &Arc<ServerState>,
    key: NonceKey,
    now_ms: i64,
) -> Result<(), NonceReject> {
    let mut cache = state
        .nonce_cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    while let Some((_, ts)) = cache.front() {
        if now_ms.saturating_sub(*ts) > NONCE_REPLAY_TTL_MS {
            cache.pop_front();
        } else {
            break;
        }
    }
    if cache.iter().any(|(k, _)| k == &key) {
        return Err(NonceReject::Replay);
    }
    if cache.len() >= MAX_NONCE_CACHE {
        return Err(NonceReject::CacheFull);
    }
    cache.push_back((key, now_ms));
    Ok(())
}

pub(super) fn parse_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return percent_encoding::percent_decode_str(v)
                .decode_utf8()
                .ok()
                .map(std::borrow::Cow::into_owned);
        }
    }
    None
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}
