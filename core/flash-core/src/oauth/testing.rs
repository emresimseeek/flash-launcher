//! Test doubles for the OAuth engine: `FakeAuthServer`, `FakeBrowser`, and `FakeGrant`.
//!
//! Used by `flash-core` unit/integration tests and future native callers (such as `aa-6a`).

#![cfg(test)]

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use percent_encoding::percent_decode_str;

use crate::cloud::HostServices;

use super::grants::{GrantIndexEntry, client_fingerprint, load_index, save_index};
use super::pkce::sha256_challenge;
use super::store::{TokenValue, write_token};

/// Recorded HTTP request seen by [`FakeAuthServer`].
#[derive(Debug, Clone)]
pub struct RecordedOAuthRequest {
    /// Request method (`GET` or `POST`).
    pub method: String,
    /// Request path (without query).
    pub path: String,
    /// Parsed query or form parameters.
    pub params: HashMap<String, String>,
    /// Lowercased request headers.
    pub headers: HashMap<String, String>,
}

/// Scripted behavior for [`FakeAuthServer`].
#[derive(Debug, Clone)]
pub struct FakeAuthBehavior {
    /// Access token returned on code exchange.
    pub access_token: String,
    /// Optional refresh token returned on code exchange.
    pub refresh_token: Option<String>,
    /// Access token returned on refresh.
    pub refreshed_access_token: String,
    /// Optional rotated refresh token returned on refresh.
    pub rotated_refresh_token: Option<String>,
    /// Lifetime in seconds returned on exchange/refresh.
    pub expires_in: Option<u64>,
    /// If set, authorize redirects with `error=<val>` instead of `code`.
    pub authorize_error: Option<String>,
    /// If set, refresh-token exchanges fail with this OAuth error (for testing expired grants).
    pub refresh_error: Option<String>,
    /// Optional scope string returned on code exchange (for testing partial-scope grants).
    pub granted_scope: Option<String>,
    /// Number of `authorization_pending` responses before device poll succeeds.
    pub device_pending_count: usize,
    /// Number of `slow_down` responses after pending before device poll succeeds.
    pub device_slow_down_count: usize,
}

impl Default for FakeAuthBehavior {
    fn default() -> Self {
        Self {
            access_token: "canary_access_tok_1".to_owned(),
            refresh_token: Some("canary_refresh_tok_1".to_owned()),
            refreshed_access_token: "canary_access_tok_2".to_owned(),
            rotated_refresh_token: Some("canary_refresh_tok_2".to_owned()),
            expires_in: Some(3600),
            authorize_error: None,
            refresh_error: None,
            granted_scope: None,
            device_pending_count: 0,
            device_slow_down_count: 0,
        }
    }
}

struct ServerState {
    behavior: FakeAuthBehavior,
    requests: Vec<RecordedOAuthRequest>,
    last_challenge: Option<String>,
    device_polls: usize,
}

/// Scripted local loopback HTTP authorization server for OAuth integration tests.
pub struct FakeAuthServer {
    port: u16,
    closing: Arc<AtomicBool>,
    state: Arc<Mutex<ServerState>>,
    handle: Option<JoinHandle<()>>,
}

impl FakeAuthServer {
    /// Starts a new fake OAuth server on `127.0.0.1:0`.
    #[must_use]
    pub fn start(behavior: FakeAuthBehavior) -> Self {
        let listener =
            TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).expect("bind fake auth");
        let port = listener.local_addr().expect("addr").port();
        let closing = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(ServerState {
            behavior,
            requests: Vec::new(),
            last_challenge: None,
            device_polls: 0,
        }));
        let c = Arc::clone(&closing);
        let s = Arc::clone(&state);
        let handle = thread::Builder::new()
            .name("flash.oauth.fake-server".to_owned())
            .spawn(move || serve_loop(&listener, port, &c, &s))
            .expect("spawn fake auth");
        Self {
            port,
            closing,
            state,
            handle: Some(handle),
        }
    }

    /// Base URL (`http://127.0.0.1:<port>`) passed to `set_source_override`.
    #[must_use]
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Snapshot of all requests received so far.
    #[must_use]
    pub fn requests(&self) -> Vec<RecordedOAuthRequest> {
        self.state.lock().expect("lock").requests.clone()
    }
}

impl Drop for FakeAuthServer {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::Release);
        let _ = TcpStream::connect_timeout(
            &SocketAddr::from((Ipv4Addr::LOCALHOST, self.port)),
            Duration::from_millis(200),
        );
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn serve_loop(
    listener: &TcpListener,
    port: u16,
    closing: &Arc<AtomicBool>,
    state: &Arc<Mutex<ServerState>>,
) {
    while !closing.load(Ordering::Acquire) {
        let Ok((mut stream, _)) = listener.accept() else {
            break;
        };
        if closing.load(Ordering::Acquire) {
            let _ = stream.shutdown(Shutdown::Both);
            break;
        }
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let Some(req) = read_http_request(&mut stream) else {
            continue;
        };
        let (status, location, body) = handle_fake_request(port, &req, state);
        let resp = if let Some(loc) = location {
            format!(
                "HTTP/1.1 {status} Found\r\nLocation: {loc}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
        } else {
            format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.flush();
        let _ = stream.shutdown(Shutdown::Both);
    }
}

fn handle_fake_request(
    port: u16,
    req: &RecordedOAuthRequest,
    state: &Arc<Mutex<ServerState>>,
) -> (u16, Option<String>, String) {
    let mut st = state.lock().expect("lock");
    st.requests.push(req.clone());

    if req.path.ends_with("/authorize") {
        if let Some(ch) = req.params.get("code_challenge") {
            st.last_challenge = Some(ch.clone());
        }
        let redirect_uri = req.params.get("redirect_uri").cloned().unwrap_or_default();
        let state_param = req.params.get("state").cloned().unwrap_or_default();
        let loc = if let Some(ref err) = st.behavior.authorize_error {
            format!("{redirect_uri}?state={state_param}&error={err}")
        } else {
            format!("{redirect_uri}?state={state_param}&code=canary_auth_code_1")
        };
        return (302, Some(loc), String::new());
    }

    if req.path.ends_with("/device") {
        let body = format!(
            r#"{{"device_code":"canary_dev_code_1","user_code":"WDJB-MJHT","verification_uri":"http://127.0.0.1:{port}/github/verify","expires_in":300,"interval":1}}"#
        );
        return (200, None, body);
    }

    if req.path.ends_with("/revoke") {
        return (200, None, r#"{"ok":true}"#.to_owned());
    }

    if req.path.ends_with("/token") {
        let grant_type = req.params.get("grant_type").map_or("", String::as_str);
        if grant_type == "authorization_code" {
            if let Some(ref expected_ch) = st.last_challenge {
                let verifier = req.params.get("code_verifier").map_or("", String::as_str);
                if sha256_challenge(verifier) != *expected_ch {
                    return (400, None, r#"{"error":"invalid_grant"}"#.to_owned());
                }
            }
            let body = format_token_reply(
                &st.behavior.access_token,
                st.behavior.refresh_token.as_deref(),
                st.behavior.expires_in,
                st.behavior.granted_scope.as_deref(),
            );
            return (200, None, body);
        }
        if grant_type == "refresh_token" {
            if let Some(ref err) = st.behavior.refresh_error {
                return (400, None, format!(r#"{{"error":"{err}"}}"#));
            }
            let body = format_token_reply(
                &st.behavior.refreshed_access_token,
                st.behavior.rotated_refresh_token.as_deref(),
                st.behavior.expires_in,
                None,
            );
            return (200, None, body);
        }
        if grant_type == "urn:ietf:params:oauth:grant-type:device_code" {
            st.device_polls += 1;
            let n = st.device_polls;
            if n <= st.behavior.device_pending_count {
                return (200, None, r#"{"error":"authorization_pending"}"#.to_owned());
            }
            if n <= st.behavior.device_pending_count + st.behavior.device_slow_down_count {
                return (200, None, r#"{"error":"slow_down"}"#.to_owned());
            }
            let body = format_token_reply(
                &st.behavior.access_token,
                st.behavior.refresh_token.as_deref(),
                st.behavior.expires_in,
                st.behavior.granted_scope.as_deref(),
            );
            return (200, None, body);
        }
    }

    (404, None, r#"{"error":"not_found"}"#.to_owned())
}

fn format_token_reply(
    access_token: &str,
    refresh_token: Option<&str>,
    expires_in: Option<u64>,
    granted_scope: Option<&str>,
) -> String {
    let rt_part = refresh_token.map_or(String::new(), |r| format!(r#","refresh_token":"{r}""#));
    let exp_part = expires_in.map_or(String::new(), |e| format!(r#","expires_in":{e}"#));
    let scope_part = granted_scope.map_or(String::new(), |s| format!(r#","scope":"{s}""#));
    format!(
        r#"{{"access_token":"{access_token}","token_type":"Bearer"{rt_part}{exp_part}{scope_part}}}"#
    )
}

fn read_http_request(stream: &mut TcpStream) -> Option<RecordedOAuthRequest> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    let mut header_end = None;
    let mut content_len = 0usize;
    loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if header_end.is_none()
            && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
        {
            header_end = Some(pos + 4);
            let head_str = String::from_utf8_lossy(&buf[..pos]);
            for line in head_str.lines() {
                if let Some((k, v)) = line.split_once(':')
                    && k.eq_ignore_ascii_case("content-length")
                {
                    content_len = v.trim().parse().unwrap_or(0);
                }
            }
        }
        if let Some(end) = header_end
            && buf.len() >= end + content_len
        {
            break;
        }
    }
    let end = header_end?;
    let head = String::from_utf8_lossy(&buf[..end - 4]);
    let body = String::from_utf8_lossy(&buf[end..(end + content_len).min(buf.len())]);
    let mut lines = head.split("\r\n");
    let req_line = lines.next()?;
    let mut parts = req_line.split(' ');
    let method = parts.next()?.to_owned();
    let target = parts.next()?;
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_owned(), q),
        None => (target.to_owned(), ""),
    };
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }
    let mut params = parse_form_pairs(query);
    if method == "POST" {
        params.extend(parse_form_pairs(&body));
    }
    Some(RecordedOAuthRequest {
        method,
        path,
        params,
        headers,
    })
}

fn parse_form_pairs(input: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in input.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let dk = percent_decode_str(&k.replace('+', " "))
            .decode_utf8_lossy()
            .into_owned();
        let dv = percent_decode_str(&v.replace('+', " "))
            .decode_utf8_lossy()
            .into_owned();
        map.insert(dk, dv);
    }
    map
}

/// Fake browser that follows an `http://127.0.0.1:<port>/...` authorize URL and its single
/// redirect back to Flash's loopback callback listener.
pub struct FakeBrowser;

impl FakeBrowser {
    /// Follows `authorize_url` (1 request + at most 1 redirect) and returns the callback status.
    #[must_use]
    pub fn follow(authorize_url: &str) -> u16 {
        let (status, location) = http_get_loopback(authorize_url);
        if (300..400).contains(&status)
            && let Some(loc) = location
        {
            let (cb_status, _) = http_get_loopback(&loc);
            return cb_status;
        }
        status
    }
}

fn http_get_loopback(url: &str) -> (u16, Option<String>) {
    let rest = url.strip_prefix("http://").expect("http loopback url");
    let (authority, path_and_q) = rest.split_once('/').map_or((rest, "/"), |(a, p)| (a, p));
    let target = if path_and_q.starts_with('/') {
        path_and_q.to_owned()
    } else {
        format!("/{path_and_q}")
    };
    let port: u16 = authority
        .rsplit_once(':')
        .expect("port")
        .1
        .parse()
        .expect("u16 port");
    let mut stream = TcpStream::connect(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
        .expect("connect loopback");
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let req = format!("GET {target} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).expect("write");
    let mut reply_text = String::new();
    let _ = stream.read_to_string(&mut reply_text);
    let mut lines = reply_text.split("\r\n");
    let status: u16 = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let mut location = None;
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.eq_ignore_ascii_case("location")
        {
            location = Some(v.trim().to_owned());
        }
    }
    (status, location)
}

/// Parameters for seeding a test grant with [`FakeGrant::seed`].
pub struct SeedGrant<'a> {
    /// 32-hex grant identifier.
    pub grant_id: &'a str,
    /// Owner key (`"plugin:<id>"` or `"native:<feature>"`).
    pub owner: &'a str,
    /// Registration id.
    pub registration: &'a str,
    /// Client ID whose fingerprint is recorded.
    pub client_id: &'a str,
    /// Granted scopes joined by the registration separator.
    pub scopes: &'a str,
    /// Stored refresh or long-lived token value.
    pub token: TokenValue,
}

/// Helper for seeding a ready grant directly into `<data>/oauth/grants.json` and `HostServices`.
pub struct FakeGrant;

impl FakeGrant {
    /// Seeds a grant entry and its keychain refresh token.
    pub fn seed(data_dir: &Path, host: &dyn HostServices, seed: &SeedGrant<'_>) {
        write_token(host, seed.grant_id, &seed.token).expect("seed token");
        let mut idx = load_index(data_dir).index;
        assert!(idx.upsert(GrantIndexEntry {
            id: seed.grant_id.to_owned(),
            owner: seed.owner.to_owned(),
            registration: seed.registration.to_owned(),
            client: client_fingerprint(seed.client_id),
            scopes: seed.scopes.to_owned(),
            requested_scopes: seed.scopes.to_owned(),
            signed_in_at: 1_764_374_400,
            removing: false,
            scopes_partial: false,
            development: false,
        }));
        save_index(data_dir, &idx).expect("save index");
    }
}
