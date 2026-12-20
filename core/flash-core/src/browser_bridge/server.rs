//! Pure-Rust loopback TCP NDJSON server for the Flash Browser Extension bridge.
//!
//! Binds `127.0.0.1:0`, writes `<data_dir>/browser/bridge.json` (`0600`, atomic rename), verifies
//! every connecting Native Messaging host using constant-time token comparison, and removes
//! `bridge.json` on stop/shutdown.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::oauth::pkce::constant_time_eq;
use ring::rand::{SecureRandom, SystemRandom};
use serde::Deserialize;

use crate::clock::CoreClock;
use crate::notice::Notice;
use crate::search::Shared;
use crate::sync::lock;

use super::focus_rules::FocusRulesPayload;
use super::privacy::{
    MAX_TAB_MARKDOWN_BYTES, MAX_TAB_TITLE_BYTES, MAX_TAB_URL_BYTES, blocked_reason_for_url,
    sanitize_markdown, truncate_utf8_bytes,
};
use super::{ActiveTabSnapshot, BridgeTabInfo, BrowserBridgeSettings, ConnectedBrowserInfo};

const MAX_LINE_BYTES: usize = 1024 * 1024;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const READ_POLL_TIMEOUT: Duration = Duration::from_millis(150);
const ACCEPT_POLL_INTERVAL: Duration = Duration::from_millis(20);
const MAX_CONNECTED_BROWSERS: usize = 16;
const MAX_CACHED_TABS_PER_BROWSER: usize = 500;

pub(super) type TabsObserver = Arc<dyn Fn(Vec<BridgeTabInfo>) + Send + Sync>;

#[derive(Debug, Deserialize)]
struct AuthMessage {
    #[serde(rename = "type")]
    kind: String,
    token: String,
}

pub(super) struct ClientSession {
    pub id: u64,
    pub browser: String,
    pub version: String,
    pub connected_at_ms: i64,
    pub last_active_ms: i64,
    pub tx: mpsc::Sender<String>,
}

pub(super) struct BridgeHub {
    pub clock: Arc<CoreClock>,
    pub shared: Mutex<Option<Arc<Shared>>>,
    pub settings: Mutex<BrowserBridgeSettings>,
    pub clients: Mutex<HashMap<u64, ClientSession>>,
    pub pending: Mutex<HashMap<String, mpsc::Sender<serde_json::Value>>>,
    pub active_tab: Mutex<Option<ActiveTabSnapshot>>,
    pub tabs_by_conn: Mutex<HashMap<u64, Vec<BridgeTabInfo>>>,
    pub tabs_observer: Mutex<Option<TabsObserver>>,
    pub focus_rules: Mutex<FocusRulesPayload>,
    next_conn_id: AtomicU64,
    next_req_id: AtomicU64,
}

impl BridgeHub {
    pub fn new(clock: Arc<CoreClock>) -> Self {
        Self {
            clock,
            shared: Mutex::new(None),
            settings: Mutex::new(BrowserBridgeSettings::default()),
            clients: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
            active_tab: Mutex::new(None),
            tabs_by_conn: Mutex::new(HashMap::new()),
            tabs_observer: Mutex::new(None),
            focus_rules: Mutex::new(FocusRulesPayload::inactive()),
            next_conn_id: AtomicU64::new(1),
            next_req_id: AtomicU64::new(1),
        }
    }

    pub fn next_conn_id(&self) -> u64 {
        self.next_conn_id.fetch_add(1, Ordering::Relaxed)
    }

    pub fn next_req_id(&self) -> String {
        let n = self.next_req_id.fetch_add(1, Ordering::Relaxed);
        format!("flash-{n}")
    }

    pub fn notify_changed(&self) {
        if let Some(shared) = lock(&self.shared).clone() {
            shared.post(Notice::BrowserBridgeChanged);
        }
    }

    pub fn cached_tabs(&self) -> Vec<BridgeTabInfo> {
        let map = lock(&self.tabs_by_conn);
        let mut keys: Vec<u64> = map.keys().copied().collect();
        keys.sort_unstable();
        let mut out = Vec::new();
        for key in keys {
            if let Some(list) = map.get(&key) {
                out.extend(list.iter().cloned());
            }
        }
        out
    }

    pub fn publish_cached_tabs(&self) {
        let tabs = self.cached_tabs();
        if let Some(cb) = lock(&self.tabs_observer).clone() {
            cb(tabs);
        }
        if let Some(shared) = lock(&self.shared).clone() {
            shared.mark_stale();
        }
    }

    pub fn clear_cached_tabs(&self) {
        let had_any = {
            let mut map = lock(&self.tabs_by_conn);
            let non_empty = !map.is_empty();
            map.clear();
            non_empty
        };
        if had_any {
            self.publish_cached_tabs();
        }
    }

    pub fn replace_cached_tabs_from_list(&self, tabs: Vec<BridgeTabInfo>) {
        {
            let mut map = lock(&self.tabs_by_conn);
            map.clear();
            if !tabs.is_empty() {
                map.insert(0, tabs);
            }
        }
        self.publish_cached_tabs();
    }

    pub fn connected_info(&self) -> Vec<ConnectedBrowserInfo> {
        let mut out: Vec<ConnectedBrowserInfo> = lock(&self.clients)
            .values()
            .map(|c| ConnectedBrowserInfo {
                id: c.id,
                browser: c.browser.clone(),
                version: c.version.clone(),
                connected_at_ms: c.connected_at_ms,
            })
            .collect();
        out.sort_by_key(|c| c.id);
        out
    }

    pub fn broadcast_focus_rules(&self, rules: &FocusRulesPayload) {
        let payload = serde_json::json!({
            "type": "set_focus_rules",
            "active": rules.active,
            "mode": rules.mode,
            "domains": rules.domains,
        });
        let Ok(encoded) = serde_json::to_string(&payload) else {
            return;
        };
        let senders: Vec<mpsc::Sender<String>> =
            lock(&self.clients).values().map(|c| c.tx.clone()).collect();
        for tx in senders {
            let _ = tx.send(encoded.clone());
        }
    }

    /// Sends one RPC to the matching connected browser (or most recently active) and waits up to
    /// `timeout`.
    pub fn send_rpc_for_browser(
        &self,
        preferred_browser: Option<&str>,
        mut request: serde_json::Value,
        timeout: Duration,
    ) -> Option<(String, serde_json::Value)> {
        let target = {
            let clients = lock(&self.clients);
            preferred_browser
                .and_then(|wanted| {
                    clients
                        .values()
                        .filter(|c| c.browser.eq_ignore_ascii_case(wanted))
                        .max_by_key(|c| (c.last_active_ms, c.id))
                })
                .or_else(|| clients.values().max_by_key(|c| (c.last_active_ms, c.id)))
                .map(|c| (c.browser.clone(), c.tx.clone()))
        }?;
        let req_id = self.next_req_id();
        if let Some(obj) = request.as_object_mut() {
            obj.insert("id".to_owned(), serde_json::Value::String(req_id.clone()));
        }
        let encoded = serde_json::to_string(&request).ok()?;
        let (reply_tx, reply_rx) = mpsc::channel();
        lock(&self.pending).insert(req_id.clone(), reply_tx);
        if target.1.send(encoded).is_err() {
            lock(&self.pending).remove(&req_id);
            return None;
        }
        let reply = reply_rx.recv_timeout(timeout).ok();
        lock(&self.pending).remove(&req_id);
        reply.map(|val| (target.0, val))
    }

    /// Sends one RPC to the most recently active connected browser and waits up to `timeout`.
    pub fn send_rpc(
        &self,
        request: serde_json::Value,
        timeout: Duration,
    ) -> Option<(String, serde_json::Value)> {
        self.send_rpc_for_browser(None, request, timeout)
    }

    /// Sends one RPC to EVERY connected browser and returns all responses received within `timeout`.
    pub fn send_rpc_all(
        &self,
        template: &serde_json::Value,
        timeout: Duration,
    ) -> Vec<(String, serde_json::Value)> {
        let targets: Vec<(String, mpsc::Sender<String>)> = lock(&self.clients)
            .values()
            .map(|c| (c.browser.clone(), c.tx.clone()))
            .collect();
        if targets.is_empty() {
            return Vec::new();
        }
        let mut waiters = Vec::with_capacity(targets.len());
        for (browser, tx) in targets {
            let req_id = self.next_req_id();
            let mut msg = template.clone();
            if let Some(obj) = msg.as_object_mut() {
                obj.insert("id".to_owned(), serde_json::Value::String(req_id.clone()));
            }
            let Ok(encoded) = serde_json::to_string(&msg) else {
                continue;
            };
            let (reply_tx, reply_rx) = mpsc::channel();
            lock(&self.pending).insert(req_id.clone(), reply_tx);
            if tx.send(encoded).is_ok() {
                waiters.push((browser, req_id, reply_rx));
            } else {
                lock(&self.pending).remove(&req_id);
            }
        }
        let mut results = Vec::new();
        for (browser, req_id, rx) in waiters {
            if let Ok(val) = rx.recv_timeout(timeout) {
                results.push((browser, val));
            }
            lock(&self.pending).remove(&req_id);
        }
        results
    }

    fn on_inbound(&self, conn_id: u64, tx: &mpsc::Sender<String>, msg: &serde_json::Value) {
        let kind = msg
            .get("type")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        match kind {
            "hello" => {
                let browser = msg
                    .get("browser")
                    .and_then(serde_json::Value::as_str)
                    .map_or_else(
                        || "unknown".to_owned(),
                        |s| truncate_utf8_bytes(s.trim(), 32),
                    );
                let version = msg
                    .get("version")
                    .and_then(serde_json::Value::as_str)
                    .map_or_else(String::new, |s| truncate_utf8_bytes(s.trim(), 32));
                let now = self.clock.now_ms();
                {
                    let mut clients = lock(&self.clients);
                    if let Some(slot) = clients.get_mut(&conn_id) {
                        slot.browser = browser;
                        slot.version = version;
                        slot.last_active_ms = now;
                    }
                }
                // Always clear any legacy Focus rules on newly connected browser extensions.
                let push = serde_json::json!({
                    "type": "set_focus_rules",
                    "active": false,
                    "mode": "block",
                    "domains": [],
                });
                if let Ok(encoded) = serde_json::to_string(&push) {
                    let _ = tx.send(encoded);
                }
                self.notify_changed();
            }
            "active_tab_changed" => self.on_active_tab_changed(conn_id, msg),
            "tabs_updated" | "tabs_snapshot" => self.on_tabs_updated(conn_id, msg),
            "response" | "pong" => {
                if let Some(id) = msg.get("id").and_then(serde_json::Value::as_str)
                    && let Some(waiter) = lock(&self.pending).remove(id)
                {
                    let _ = waiter.send(msg.clone());
                }
            }
            _ => {}
        }
    }

    fn on_active_tab_changed(&self, conn_id: u64, msg: &serde_json::Value) {
        let settings = lock(&self.settings).clone();
        let incognito = msg
            .get("incognito")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        if incognito && !settings.allow_incognito_context {
            *lock(&self.active_tab) = None;
            return;
        }
        let url = msg
            .get("url")
            .and_then(serde_json::Value::as_str)
            .map_or_else(String::new, |s| {
                truncate_utf8_bytes(s.trim(), MAX_TAB_URL_BYTES)
            });
        if blocked_reason_for_url(&url, &settings.sensitive_domains).is_some() {
            *lock(&self.active_tab) = None;
            return;
        }
        let title = msg
            .get("title")
            .and_then(serde_json::Value::as_str)
            .map_or_else(String::new, |s| {
                truncate_utf8_bytes(s.trim(), MAX_TAB_TITLE_BYTES)
            });
        let tab_id = msg
            .get("tabId")
            .or_else(|| msg.get("tab_id"))
            .and_then(serde_json::Value::as_i64);
        let window_id = msg
            .get("windowId")
            .or_else(|| msg.get("window_id"))
            .and_then(serde_json::Value::as_i64);
        let markdown = if settings.allow_page_content {
            msg.get("markdown")
                .and_then(serde_json::Value::as_str)
                .map(sanitize_markdown)
                .filter(|s| !s.is_empty())
                .map(|s| truncate_utf8_bytes(&s, MAX_TAB_MARKDOWN_BYTES))
        } else {
            None
        };
        let now = self.clock.now_ms();
        let browser = {
            let mut clients = lock(&self.clients);
            if let Some(slot) = clients.get_mut(&conn_id) {
                slot.last_active_ms = now;
                slot.browser.clone()
            } else {
                "unknown".to_owned()
            }
        };
        let browser_for_cache = browser.clone();
        let url_for_cache = url.clone();
        let title_for_cache = title.clone();
        *lock(&self.active_tab) = Some(ActiveTabSnapshot {
            browser,
            url,
            title,
            markdown,
            tab_id,
            window_id,
            incognito,
            updated_at_ms: now,
        });
        if !incognito
            && let Some(tid) = tab_id
            && !url_for_cache.is_empty()
        {
            let wid = window_id.unwrap_or(0);
            {
                let mut map = lock(&self.tabs_by_conn);
                let list = map.entry(conn_id).or_default();
                for existing in list.iter_mut() {
                    if existing.window_id == wid {
                        existing.active = existing.id == tid;
                    }
                }
                if let Some(slot) = list.iter_mut().find(|t| t.id == tid) {
                    slot.window_id = wid;
                    slot.url = url_for_cache;
                    slot.title = title_for_cache;
                    slot.active = true;
                } else if list.len() < MAX_CACHED_TABS_PER_BROWSER {
                    list.push(BridgeTabInfo {
                        browser: browser_for_cache,
                        id: tid,
                        window_id: wid,
                        url: url_for_cache,
                        title: title_for_cache,
                        active: true,
                    });
                }
            }
            self.publish_cached_tabs();
        }
    }

    fn on_tabs_updated(&self, conn_id: u64, msg: &serde_json::Value) {
        let settings = lock(&self.settings).clone();
        if !settings.enabled {
            self.clear_cached_tabs();
            return;
        }
        let browser = lock(&self.clients)
            .get(&conn_id)
            .map_or_else(|| "unknown".to_owned(), |c| c.browser.clone());
        let Some(raw_tabs) = msg.get("tabs").and_then(serde_json::Value::as_array) else {
            return;
        };
        let mut sanitized = Vec::with_capacity(raw_tabs.len().min(MAX_CACHED_TABS_PER_BROWSER));
        for tab in raw_tabs.iter().take(MAX_CACHED_TABS_PER_BROWSER) {
            if tab
                .get("incognito")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
            {
                continue;
            }
            let url = tab
                .get("url")
                .and_then(serde_json::Value::as_str)
                .map_or_else(String::new, |s| {
                    truncate_utf8_bytes(s.trim(), MAX_TAB_URL_BYTES)
                });
            if url.is_empty() || blocked_reason_for_url(&url, &settings.sensitive_domains).is_some()
            {
                continue;
            }
            let Some(id) = tab
                .get("id")
                .or_else(|| tab.get("tabId"))
                .and_then(serde_json::Value::as_i64)
            else {
                continue;
            };
            let title = tab
                .get("title")
                .and_then(serde_json::Value::as_str)
                .map_or_else(String::new, |s| {
                    truncate_utf8_bytes(s.trim(), MAX_TAB_TITLE_BYTES)
                });
            let window_id = tab
                .get("windowId")
                .or_else(|| tab.get("window_id"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            let active = tab
                .get("active")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            sanitized.push(BridgeTabInfo {
                browser: browser.clone(),
                id,
                window_id,
                url,
                title,
                active,
            });
        }
        lock(&self.tabs_by_conn).insert(conn_id, sanitized);
        self.publish_cached_tabs();
    }
}

/// Running loopback TCP bridge instance.
pub(super) struct BridgeServer {
    pub port: u16,
    discovery_path: PathBuf,
    stop: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
}

impl BridgeServer {
    pub fn start(data_dir: &Path, hub: Arc<BridgeHub>) -> Result<Self, String> {
        let token = generate_token_hex()?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .map_err(|_| "cannot bind loopback browser bridge listener".to_owned())?;
        let port = listener
            .local_addr()
            .map_err(|_| "cannot read loopback listener port".to_owned())?
            .port();
        listener
            .set_nonblocking(true)
            .map_err(|_| "cannot configure nonblocking listener".to_owned())?;

        let discovery_path = data_dir.join("browser").join("bridge.json");
        write_discovery_file(&discovery_path, port, &token)?;

        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop);
        let token_arc = Arc::new(token);

        let accept_thread = thread::Builder::new()
            .name("flash-browser-bridge".to_owned())
            .spawn(move || {
                accept_loop(&listener, &stop_clone, &token_arc, &hub);
            })
            .map_err(|_| "cannot spawn browser bridge listener thread".to_owned())?;

        Ok(Self {
            port,
            discovery_path,
            stop,
            accept_thread: Some(accept_thread),
        })
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = fs::remove_file(&self.discovery_path);
        // Best-effort loopback poke to wake nonblocking accept quickly.
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), self.port);
        let _ = TcpStream::connect_timeout(&addr, Duration::from_millis(50));
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for BridgeServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn generate_token_hex() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "entropy source failed".to_owned())?;
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    Ok(out)
}

fn write_discovery_file(path: &Path, port: u16, token: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| "cannot create browser directory".to_owned())?;
    }
    let body = serde_json::json!({
        "version": 1,
        "pid": std::process::id(),
        "port": port,
        "token": token,
    });
    let encoded =
        serde_json::to_vec(&body).map_err(|_| "cannot serialize bridge.json".to_owned())?;
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(&tmp)
        .map_err(|_| "cannot create temporary bridge.json".to_owned())?;
    file.write_all(&encoded)
        .and_then(|()| file.sync_all())
        .map_err(|_| "cannot write temporary bridge.json".to_owned())?;
    drop(file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
        return Err("cannot install bridge.json".to_owned());
    }
    Ok(())
}

fn accept_loop(
    listener: &TcpListener,
    stop: &Arc<AtomicBool>,
    expected_token: &Arc<String>,
    hub: &Arc<BridgeHub>,
) {
    let mut workers: Vec<JoinHandle<()>> = Vec::new();
    while !stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _peer)) => {
                if stop.load(Ordering::Acquire) {
                    let _ = stream.shutdown(Shutdown::Both);
                    break;
                }
                if lock(&hub.clients).len() >= MAX_CONNECTED_BROWSERS {
                    let _ = stream.shutdown(Shutdown::Both);
                    continue;
                }
                let stop_c = Arc::clone(stop);
                let token_c = Arc::clone(expected_token);
                let hub_c = Arc::clone(hub);
                if let Ok(handle) = thread::Builder::new()
                    .name("flash-browser-conn".to_owned())
                    .spawn(move || handle_connection(stream, &stop_c, &token_c, &hub_c))
                {
                    workers.push(handle);
                }
                // Reap finished connection threads opportunistically.
                workers.retain(|h| !h.is_finished());
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_POLL_INTERVAL);
            }
            Err(_) => {
                if stop.load(Ordering::Acquire) {
                    break;
                }
                thread::sleep(ACCEPT_POLL_INTERVAL);
            }
        }
    }
    // Drop all client channels so writer threads exit, then join worker threads.
    lock(&hub.clients).clear();
    lock(&hub.pending).clear();
    hub.clear_cached_tabs();
    for handle in workers {
        let _ = handle.join();
    }
}

fn read_bounded_ndjson_line<R: BufRead>(
    reader: &mut R,
    buf: &mut Vec<u8>,
) -> io::Result<Option<()>> {
    buf.clear();
    let mut limited = reader.take((MAX_LINE_BYTES + 2) as u64);
    let n = limited.read_until(b'\n', buf)?;
    if n == 0 {
        return Ok(None);
    }
    if buf.len() > MAX_LINE_BYTES + 1 && !buf.ends_with(b"\n") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame exceeds 1 MiB cap",
        ));
    }
    while buf.last().is_some_and(|&b| b == b'\n' || b == b'\r') {
        buf.pop();
    }
    if buf.len() > MAX_LINE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame exceeds 1 MiB cap",
        ));
    }
    Ok(Some(()))
}

fn handle_connection(
    mut stream: TcpStream,
    stop: &Arc<AtomicBool>,
    expected_token: &str,
    hub: &Arc<BridgeHub>,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
    let _ = stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT));

    let Ok(read_clone) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_clone);
    let mut line_buf = Vec::new();
    let authed = match read_bounded_ndjson_line(&mut reader, &mut line_buf) {
        Ok(Some(())) => serde_json::from_slice::<AuthMessage>(&line_buf).is_ok_and(|auth| {
            auth.kind == "auth"
                && constant_time_eq(expected_token.as_bytes(), auth.token.as_bytes())
        }),
        _ => false,
    };

    if !authed {
        let _ = stream.write_all(b"{\"type\":\"auth_error\"}\n");
        let _ = stream.flush();
        let _ = stream.shutdown(Shutdown::Both);
        return;
    }

    if stream.write_all(b"{\"type\":\"auth_ok\"}\n").is_err() || stream.flush().is_err() {
        return;
    }

    let _ = reader.get_ref().set_read_timeout(Some(READ_POLL_TIMEOUT));
    let _ = stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT));

    let (tx, rx) = mpsc::channel::<String>();
    let conn_id = hub.next_conn_id();
    let now = hub.clock.now_ms();
    lock(&hub.clients).insert(
        conn_id,
        ClientSession {
            id: conn_id,
            browser: "connecting".to_owned(),
            version: String::new(),
            connected_at_ms: now,
            last_active_ms: now,
            tx: tx.clone(),
        },
    );

    let mut write_stream = stream;
    let writer_handle = thread::Builder::new()
        .name("flash-browser-write".to_owned())
        .spawn(move || {
            for mut line in rx {
                if !line.ends_with('\n') {
                    line.push('\n');
                }
                if write_stream.write_all(line.as_bytes()).is_err() || write_stream.flush().is_err()
                {
                    break;
                }
            }
            let _ = write_stream.shutdown(Shutdown::Both);
        })
        .ok();

    while !stop.load(Ordering::Acquire) {
        match read_bounded_ndjson_line(&mut reader, &mut line_buf) {
            Ok(Some(())) => {
                if line_buf.is_empty() {
                    continue;
                }
                if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&line_buf) {
                    hub.on_inbound(conn_id, &tx, &val);
                }
            }
            Err(err)
                if err.kind() == io::ErrorKind::WouldBlock
                    || err.kind() == io::ErrorKind::TimedOut => {}
            Ok(None) | Err(_) => break,
        }
    }

    let removed = lock(&hub.clients).remove(&conn_id).is_some();
    let removed_tabs = lock(&hub.tabs_by_conn).remove(&conn_id).is_some();
    drop(tx);
    if let Some(handle) = writer_handle {
        let _ = handle.join();
    }
    if removed_tabs {
        hub.publish_cached_tabs();
    }
    if removed {
        if lock(&hub.clients).is_empty() {
            *lock(&hub.active_tab) = None;
        }
        hub.notify_changed();
    }
}
