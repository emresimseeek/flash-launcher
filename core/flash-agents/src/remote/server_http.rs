//! HTTP/1.1 framing, SSE streaming loop, and replay-nonce cache helpers for `RemoteSparksServer`.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::remote::crypto::SseStreamKeys;
use crate::remote::server::{ActiveSseSubscriber, OutboxRecord, ServerState};

const MAX_HTTP_BODY_BYTES: usize = 2 * 1024 * 1024;
const MAX_HTTP_HEADER_LINES: usize = 64;
const MAX_NONCE_CACHE: usize = 4_096;
const NONCE_REPLAY_TTL_MS: i64 = 120_000;
const SSE_WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const SSE_HEARTBEAT_INTERVAL: Duration = Duration::from_secs(15);
const SSE_CHANNEL_CAPACITY: usize = 256;

pub(super) struct HttpRequest {
    pub(super) method: String,
    pub(super) path: String,
    pub(super) query: String,
    pub(super) origin: Option<String>,
    pub(super) body: Vec<u8>,
}

pub(super) fn serve_sse_stream(mut stream: TcpStream, state: &Arc<ServerState>, stream_id: &str) {
    let slot = {
        let mut pending = state
            .pending_sse
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        pending.remove(stream_id)
    };
    let Some(mut slot) = slot else {
        write_json_response(&mut stream, 401, &json!({ "error": "stream_unknown" }));
        return;
    };

    let _ = stream.set_write_timeout(Some(SSE_WRITE_TIMEOUT));
    let _ = stream.set_nodelay(true);

    // Register live subscriber BEFORE replaying outbox so no event between replay and tail is missed.
    let (tx, rx) = mpsc::sync_channel::<OutboxRecord>(SSE_CHANNEL_CAPACITY);
    let cancel = Arc::new(AtomicBool::new(false));
    let cloned_stream = stream.try_clone().ok();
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
    }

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

pub(super) fn read_http_request(stream: &mut TcpStream) -> Result<HttpRequest, u16> {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    let n = reader.read_line(&mut request_line).map_err(|_| 400u16)?;
    if n == 0 || request_line.len() > 4096 {
        return Err(400);
    }
    let mut parts = request_line
        .trim_end_matches(['\r', '\n'])
        .split_whitespace();
    let method = parts.next().ok_or(400u16)?.to_owned();
    let raw_target = parts.next().ok_or(400u16)?;
    let _version = parts.next().ok_or(400u16)?;

    let (path, query) = match raw_target.split_once('?') {
        Some((p, q)) => (p.to_owned(), q.to_owned()),
        None => (raw_target.to_owned(), String::new()),
    };

    let mut content_length: usize = 0;
    let mut origin: Option<String> = None;
    for _ in 0..MAX_HTTP_HEADER_LINES {
        let mut line = String::new();
        let read_n = reader.read_line(&mut line).map_err(|_| 400u16)?;
        if read_n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if let Some((name, val)) = trimmed.split_once(':') {
            let lower = name.trim().to_ascii_lowercase();
            let v = val.trim();
            if lower == "content-length" {
                content_length = v.parse::<usize>().map_err(|_| 400u16)?;
                if content_length > MAX_HTTP_BODY_BYTES {
                    return Err(413);
                }
            } else if lower == "origin" && !v.is_empty() {
                origin = Some(v.to_owned());
            }
        }
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body).map_err(|_| 400u16)?;
    }

    Ok(HttpRequest {
        method,
        path,
        query,
        origin,
        body,
    })
}

pub(super) fn write_json_response(stream: &mut TcpStream, status: u16, body: &Value) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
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

pub(super) fn record_handshake_nonce(state: &Arc<ServerState>, key: &str, now_ms: i64) -> bool {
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
    if cache.iter().any(|(k, _)| k == key) {
        return false;
    }
    if cache.len() >= MAX_NONCE_CACHE {
        cache.pop_front();
    }
    cache.push_back((key.to_owned(), now_ms));
    true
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
