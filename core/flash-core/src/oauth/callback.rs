//! Ephemeral loopback HTTP listener for OAuth browser redirects (RFC 8252 section 7.3, 8.3).
//!
//! Opened only during an authorization and closed on cancel, timeout, or completion via
//! self-connect. Validates `Host`, HTTP/1.1 `GET`, exact `/oauth/<registration_id>` path, and
//! constant-time `state`.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use percent_encoding::percent_decode_str;
use tracing::{debug, info};

use super::outcome::GrantError;
use super::pkce::constant_time_eq;
use super::registry::RedirectMode;

/// Per-connection read timeout on the loopback callback socket (5 s).
pub const CALLBACK_READ_TIMEOUT_MS: u64 = 5000;
/// Maximum HTTP request head bytes read from a single callback connection (8 KiB).
pub const CALLBACK_HEAD_BYTES: usize = 8192;
/// Maximum stray/rejected connections before aborting the authorization with `Server`.
pub const CALLBACK_CONNECTIONS_MAX: usize = 32;

static ACTIVE_LISTENERS: AtomicUsize = AtomicUsize::new(0);

/// Returns the number of live OAuth loopback listeners in this process (for idle/lifecycle tests).
#[must_use]
pub fn active_listener_count() -> usize {
    ACTIVE_LISTENERS.load(Ordering::Acquire)
}

/// Outcome parsed from a valid OAuth callback redirect.
#[derive(Clone, PartialEq, Eq)]
pub enum CallbackOutcome {
    /// Provider returned an authorization code with matching `state`.
    Code(String),
    /// Provider returned an OAuth `error` code (never `error_description`).
    Error(String),
    /// Too many rejected connections arrived without a valid callback.
    TooManyConnections,
}

impl std::fmt::Debug for CallbackOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Code(_) => f
                .debug_tuple("CallbackOutcome::Code")
                .field(&"***")
                .finish(),
            Self::Error(code) => f.debug_tuple("CallbackOutcome::Error").field(code).finish(),
            Self::TooManyConnections => f.write_str("CallbackOutcome::TooManyConnections"),
        }
    }
}

/// Classification of one HTTP request arriving on the loopback listener.
#[derive(Clone, PartialEq, Eq)]
pub enum ParsedCallback {
    /// Valid callback with matching `state` and an authorization `code`.
    Code(String),
    /// Valid callback with matching `state` and an OAuth `error` code.
    Error(String),
    /// Path and host matched, but `state` did not match: answer 400 and keep listening.
    StateMismatch,
    /// Invalid method, host, path, or missing parameters: answer 404 and keep listening.
    NotFound(&'static str),
}

impl std::fmt::Debug for ParsedCallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Code(_) => f.debug_tuple("ParsedCallback::Code").field(&"***").finish(),
            Self::Error(code) => f.debug_tuple("ParsedCallback::Error").field(code).finish(),
            Self::StateMismatch => f.write_str("ParsedCallback::StateMismatch"),
            Self::NotFound(reason) => f
                .debug_tuple("ParsedCallback::NotFound")
                .field(reason)
                .finish(),
        }
    }
}

/// Running loopback callback listener handle; dropping or calling [`LoopbackListener::close`]
/// wakes the accept thread(s) via self-connect and closes the sockets.
pub struct LoopbackListener {
    port: u16,
    v6_bound: bool,
    closing: Arc<AtomicBool>,
    rx: Receiver<CallbackOutcome>,
    threads: Vec<JoinHandle<()>>,
}

impl LoopbackListener {
    /// Binds `127.0.0.1:0` (and `[::1]:<port>` when `mode` is `LocalhostDualStack` and IPv6 is
    /// available) and starts the accept thread(s).
    pub fn bind(
        mode: RedirectMode,
        registration_id: &str,
        provider_name: String,
        expected_state: String,
    ) -> Result<Self, GrantError> {
        let v4 = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
            .map_err(|_| GrantError::PortInUse)?;
        let port = v4.local_addr().map_err(|_| GrantError::PortInUse)?.port();
        let v6 = if mode == RedirectMode::LocalhostDualStack {
            TcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, port))).ok()
        } else {
            None
        };
        let v6_bound = v6.is_some();

        let (tx, rx) = mpsc::channel();
        let closing = Arc::new(AtomicBool::new(false));
        let connections = Arc::new(AtomicUsize::new(0));
        let expected_path = format!("/oauth/{registration_id}");

        ACTIVE_LISTENERS.fetch_add(1, Ordering::AcqRel);
        let mut threads = Vec::with_capacity(if v6_bound { 2 } else { 1 });

        let ctx = ListenerContext {
            port,
            expected_path,
            provider_name,
            expected_state,
            closing: Arc::clone(&closing),
            connections,
            tx,
        };

        if let Some(v6_listener) = v6 {
            let ctx_v6 = ctx.clone();
            if let Ok(handle) = thread::Builder::new()
                .name("flash.oauth.listen6".to_owned())
                .spawn(move || accept_loop(&v6_listener, &ctx_v6))
            {
                threads.push(handle);
            }
        }

        let Ok(handle) = thread::Builder::new()
            .name("flash.oauth.listen".to_owned())
            .spawn(move || accept_loop(&v4, &ctx))
        else {
            closing.store(true, Ordering::Release);
            if v6_bound {
                let _ = TcpStream::connect_timeout(
                    &SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
                    Duration::from_millis(200),
                );
            }
            for h in threads {
                let _ = h.join();
            }
            ACTIVE_LISTENERS.fetch_sub(1, Ordering::AcqRel);
            return Err(GrantError::Relay);
        };
        threads.push(handle);

        Ok(Self {
            port,
            v6_bound,
            closing,
            rx,
            threads,
        })
    }

    /// Returns the ephemeral TCP port bound by this listener.
    #[must_use]
    pub const fn port(&self) -> u16 {
        self.port
    }

    /// Returns a reference to the outcome receiver channel.
    #[must_use]
    pub const fn receiver(&self) -> &Receiver<CallbackOutcome> {
        &self.rx
    }

    /// Signals the accept loop(s) to exit, wakes them via self-connect, and joins the threads.
    pub fn close(&mut self) {
        if self.closing.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = TcpStream::connect_timeout(
            &SocketAddr::from((Ipv4Addr::LOCALHOST, self.port)),
            Duration::from_millis(200),
        );
        if self.v6_bound {
            let _ = TcpStream::connect_timeout(
                &SocketAddr::from((Ipv6Addr::LOCALHOST, self.port)),
                Duration::from_millis(200),
            );
        }
        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
        ACTIVE_LISTENERS.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Drop for LoopbackListener {
    fn drop(&mut self) {
        self.close();
    }
}

#[derive(Clone)]
struct ListenerContext {
    port: u16,
    expected_path: String,
    provider_name: String,
    expected_state: String,
    closing: Arc<AtomicBool>,
    connections: Arc<AtomicUsize>,
    tx: Sender<CallbackOutcome>,
}

fn accept_loop(listener: &TcpListener, ctx: &ListenerContext) {
    while !ctx.closing.load(Ordering::Acquire) {
        let Ok((mut stream, _addr)) = listener.accept() else {
            break;
        };
        if ctx.closing.load(Ordering::Acquire) {
            let _ = stream.shutdown(Shutdown::Both);
            break;
        }
        let _ = stream.set_read_timeout(Some(Duration::from_millis(CALLBACK_READ_TIMEOUT_MS)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(CALLBACK_READ_TIMEOUT_MS)));

        let Some(head) = read_request_head(&mut stream) else {
            write_response(&mut stream, 404, "");
            if bump_rejected(ctx) {
                break;
            }
            continue;
        };

        match parse_callback_request(&head, ctx.port, &ctx.expected_path, &ctx.expected_state) {
            ParsedCallback::Code(code) => {
                let body = success_html(&ctx.provider_name);
                write_response(&mut stream, 200, &body);
                info!(op = "callback", status = 200, "oauth callback received");
                let _ = ctx.tx.send(CallbackOutcome::Code(code));
                break;
            }
            ParsedCallback::Error(err_code) => {
                let body = error_html();
                write_response(&mut stream, 400, &body);
                info!(op = "callback", status = 400, "oauth callback error");
                let _ = ctx.tx.send(CallbackOutcome::Error(err_code));
                break;
            }
            ParsedCallback::StateMismatch => {
                let body = wrong_state_html();
                write_response(&mut stream, 400, &body);
                debug!(op = "callback", refused = "state_mismatch");
                if bump_rejected(ctx) {
                    break;
                }
            }
            ParsedCallback::NotFound(cause) => {
                write_response(&mut stream, 404, "");
                debug!(op = "callback", refused = cause);
                if bump_rejected(ctx) {
                    break;
                }
            }
        }
    }
}

fn bump_rejected(ctx: &ListenerContext) -> bool {
    let seen = ctx.connections.fetch_add(1, Ordering::AcqRel) + 1;
    if seen > CALLBACK_CONNECTIONS_MAX {
        let _ = ctx.tx.send(CallbackOutcome::TooManyConnections);
        true
    } else {
        false
    }
}

fn read_request_head(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        if buf.len() >= CALLBACK_HEAD_BYTES {
            return None;
        }
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        let allowed = (CALLBACK_HEAD_BYTES - buf.len()).min(n);
        buf.extend_from_slice(&chunk[..allowed]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        if buf.len() >= CALLBACK_HEAD_BYTES {
            return None;
        }
    }
    String::from_utf8(buf).ok()
}

/// Parses an HTTP/1.1 callback request head and validates method, `Host`, path, and `state`.
#[must_use]
pub fn parse_callback_request(
    head: &str,
    port: u16,
    expected_path: &str,
    expected_state: &str,
) -> ParsedCallback {
    if head.len() > CALLBACK_HEAD_BYTES {
        return ParsedCallback::NotFound("head_too_large");
    }
    let mut lines = head.split("\r\n");
    let Some(request_line) = lines.next() else {
        return ParsedCallback::NotFound("empty_request");
    };
    let mut parts = request_line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return ParsedCallback::NotFound("bad_request_line");
    };
    if method != "GET" {
        return ParsedCallback::NotFound("method");
    }
    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        return ParsedCallback::NotFound("version");
    }

    let mut host_header: Option<&str> = None;
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("host")
        {
            if host_header.is_some() {
                return ParsedCallback::NotFound("duplicate_host");
            }
            host_header = Some(value.trim());
        }
    }
    let Some(host) = host_header else {
        return ParsedCallback::NotFound("missing_host");
    };
    if !is_allowed_loopback_host(host, port) {
        return ParsedCallback::NotFound("bad_host");
    }

    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };
    if path != expected_path {
        return ParsedCallback::NotFound("bad_path");
    }

    let mut state: Option<String> = None;
    let mut code: Option<String> = None;
    let mut error: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let decoded = decode_query_value(v);
        match k {
            "state" if state.is_none() => state = Some(decoded),
            "code" if code.is_none() => code = Some(decoded),
            "error" if error.is_none() => error = Some(decoded),
            _ => {}
        }
    }

    let Some(got_state) = state else {
        return ParsedCallback::StateMismatch;
    };
    if !constant_time_eq(got_state.as_bytes(), expected_state.as_bytes()) {
        return ParsedCallback::StateMismatch;
    }

    if let Some(err_code) = error
        && !err_code.is_empty()
    {
        return ParsedCallback::Error(err_code);
    }
    if let Some(auth_code) = code
        && !auth_code.is_empty()
    {
        return ParsedCallback::Code(auth_code);
    }
    ParsedCallback::NotFound("missing_code")
}

fn is_allowed_loopback_host(host: &str, port: u16) -> bool {
    let lower = host.to_ascii_lowercase();
    lower == format!("127.0.0.1:{port}")
        || lower == format!("localhost:{port}")
        || lower == format!("[::1]:{port}")
}

fn decode_query_value(raw: &str) -> String {
    let plus_as_space = raw.replace('+', " ");
    percent_decode_str(&plus_as_space)
        .decode_utf8_lossy()
        .into_owned()
}

fn write_response(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        _ => "Not Found",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: text/html; charset=utf-8\r\n\
         Content-Security-Policy: default-src 'none'\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Both);
}

fn success_html(provider: &str) -> String {
    let safe = escape_html(provider);
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Flash</title></head>\
         <body><p>Flash is connected to {safe}. You can close this tab.</p></body></html>"
    )
}

fn error_html() -> String {
    "<!doctype html><html><head><meta charset=\"utf-8\"><title>Flash</title></head>\
     <body><p>Sign-in didn't finish. Go back to Flash to try again.</p></body></html>"
        .to_owned()
}

fn wrong_state_html() -> String {
    "<!doctype html><html><head><meta charset=\"utf-8\"><title>Flash</title></head>\
     <body><p>This sign-in link is not from Flash.</p></body></html>"
        .to_owned()
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parser_table_covers_valid_and_rejected_requests() {
        let port = 51004;
        let path = "/oauth/spotify";
        let state = "state_token_123";

        let ok_req = format!(
            "GET {path}?state={state}&code=auth%2Fcode%2B1 HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
        );
        assert_eq!(
            parse_callback_request(&ok_req, port, path, state),
            ParsedCallback::Code("auth/code+1".to_owned())
        );

        let wrong_state =
            format!("GET {path}?state=wrong&code=abc HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n");
        assert_eq!(
            parse_callback_request(&wrong_state, port, path, state),
            ParsedCallback::StateMismatch
        );

        let denied = format!(
            "GET {path}?state={state}&error=access_denied&error_description=secret HTTP/1.1\r\nHost: [::1]:{port}\r\n\r\n"
        );
        assert_eq!(
            parse_callback_request(&denied, port, path, state),
            ParsedCallback::Error("access_denied".to_owned())
        );

        let bad_host = format!(
            "GET {path}?state={state}&code=abc HTTP/1.1\r\nHost: evil.example:{port}\r\n\r\n"
        );
        assert_eq!(
            parse_callback_request(&bad_host, port, path, state),
            ParsedCallback::NotFound("bad_host")
        );

        let bad_path = format!(
            "GET /oauth/other?state={state}&code=abc HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
        );
        assert_eq!(
            parse_callback_request(&bad_path, port, path, state),
            ParsedCallback::NotFound("bad_path")
        );

        let bad_method = format!(
            "POST {path}?state={state}&code=abc HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
        );
        assert_eq!(
            parse_callback_request(&bad_method, port, path, state),
            ParsedCallback::NotFound("method")
        );

        let missing_code =
            format!("GET {path}?state={state} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
        assert_eq!(
            parse_callback_request(&missing_code, port, path, state),
            ParsedCallback::NotFound("missing_code")
        );

        let oversized = "A".repeat(CALLBACK_HEAD_BYTES + 1);
        assert_eq!(
            parse_callback_request(&oversized, port, path, state),
            ParsedCallback::NotFound("head_too_large")
        );
    }

    #[test]
    fn listener_closes_cleanly_and_aborts_after_max_rejected_connections() {
        let mut listener = LoopbackListener::bind(
            RedirectMode::LoopbackIpv4,
            "spotify",
            "Spotify".to_owned(),
            "expected".to_owned(),
        )
        .expect("bind");
        let port = listener.port();
        assert!(active_listener_count() >= 1);

        for _ in 0..=CALLBACK_CONNECTIONS_MAX {
            if let Ok(mut s) = TcpStream::connect(SocketAddr::from((Ipv4Addr::LOCALHOST, port))) {
                let req = format!("GET /wrong HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
                let _ = s.write_all(req.as_bytes());
                let mut sink = [0u8; 256];
                let _ = s.read(&mut sink);
            }
        }
        let outcome = listener
            .receiver()
            .recv_timeout(Duration::from_secs(2))
            .expect("outcome");
        assert_eq!(outcome, CallbackOutcome::TooManyConnections);
        listener.close();
    }
}
