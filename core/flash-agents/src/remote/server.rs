//! Pure-Rust loopback HTTP/1.1 + SSE E2EE server for Flash Sparks remote environments.
//!
//! - Binds strictly to `127.0.0.1:<port>` (0% idle CPU blocking `accept()` with self-connect wake).
//! - Rejects any non-empty browser `Origin` header (prevents CSRF / DNS rebinding).
//! - Never trusts `X-Forwarded-For` or peer IP (all auth is cryptographic Ed25519 + ChaCha20-Poly1305).
//! - Separate RAII connection caps (`48` RPC / `16` SSE), bounded `sync_channel(256)` per SSE
//!   subscriber, 15s encrypted heartbeats, and instant peer revocation via `Shutdown::Both`.

use std::collections::{HashMap, VecDeque};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use flash_plugin_host::secret::SecretBytes;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AgentError;
use crate::remote::REMOTE_PROTOCOL_VERSION;
use crate::remote::crypto::{
    ClientHandshake, EncryptedRpcFrame, MachineIdentity, PeerKeyMaterial, SessionKeys,
    SseOpenRequest, SseStreamKeys, accept_session_handshake, accept_sse_stream,
};
use crate::remote::encoding::b64url_decode_16;
use crate::remote::pairing::{
    FlashLinkBundle, HostPairingCoordinator, PairCommitRequest, PairRevealRequest,
    PendingHostPairView,
};
pub(crate) use crate::remote::server_http::now_ms;
use crate::remote::server_http::{
    HttpRequest, NonceKey, NonceReject, PENDING_SSE_TTL_MS, parse_query_param, read_http_request,
    record_handshake_nonce, serve_sse_stream, write_json_response,
};

/// Maximum concurrent RPC HTTP connections accepted by the remote host daemon.
pub const MAX_RPC_CONNS: usize = 48;

/// Maximum concurrent live SSE subscriber streams accepted by the remote host daemon.
pub const MAX_SSE_CONNS: usize = 16;

const MAX_SESSIONS_PER_PEER: usize = 4;
const MAX_PENDING_STREAMS_PER_PEER: usize = 4;
const RPC_IO_TIMEOUT: Duration = Duration::from_secs(30);

/// One durable outbox record replayed over SSE when a peer connects with `since_seq`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutboxRecord {
    /// Monotonic outbox sequence number (`> 0` for durable records, `0` for ephemeral deltas).
    pub outbox_seq: i64,
    /// Event kind (`"agents_changed"`, `"run_event"`, `"approval_requested"`, `"secret_requested"`,
    /// `"run_terminal"`, `"heartbeat"`, `"stream_end"`).
    pub kind: String,
    /// Redacted JSON payload.
    pub payload: Value,
}

/// Callback interface implemented by `AgentsService` in `flash-core` to serve authenticated
/// remote Sparks RPCs, secret submissions, outbox replay, and peer pairing/revocation events.
pub trait RemoteRpcHandler: Send + Sync + 'static {
    /// Executes an authenticated JSON command on behalf of `peer_env_id`.
    fn handle_rpc(&self, peer_env_id: &str, command: Value) -> Result<Value, AgentError>;

    /// Delivers a decrypted, zero-persistence secret directly into the target run's `SecretGate`.
    fn handle_secret(
        &self,
        peer_env_id: &str,
        run_id: &str,
        request_id: &str,
        secret: SecretBytes,
    ) -> Result<bool, AgentError>;

    /// Loads durable outbox records with `seq > since_seq` intended for `peer_env_id`.
    fn replay_outbox(&self, peer_env_id: &str, since_seq: i64) -> Vec<OutboxRecord>;

    /// Called when a new peer completes pairing (either via SAS approval or `flash-link://`).
    fn on_peer_paired(&self, peer: &PeerKeyMaterial, client_name: &str, client_os: &str);

    /// Called immediately when a peer is revoked so in-flight remote runs/gates are cancelled.
    fn on_peer_revoked(&self, peer_env_id: &str);
}

/// Configuration for starting [`RemoteSparksServer`].
pub struct RemoteHostConfig {
    /// Loopback port (`0` allocates an ephemeral port for tests).
    pub port: u16,
    /// Local machine display name shown during pairing.
    pub host_name: String,
    /// Local OS tag (`"macos"`, `"windows"`, `"linux"`).
    pub host_os: String,
    /// Long-term `Ed25519` machine identity.
    pub identity: Arc<MachineIdentity>,
    /// Initially trusted paired peers loaded from Keychain/DPAPI.
    pub initial_peers: Vec<PeerKeyMaterial>,
    /// Authenticated RPC/secret/outbox handler.
    pub handler: Arc<dyn RemoteRpcHandler>,
}

pub(super) struct PendingSseSlot {
    pub(super) peer_env_id: String,
    pub(super) since_seq: i64,
    pub(super) keys: SseStreamKeys,
    pub(super) created_at_ms: i64,
}

pub(super) struct ActiveSseSubscriber {
    pub(super) stream_id: String,
    pub(super) peer_env_id: String,
    pub(super) tx: mpsc::SyncSender<OutboxRecord>,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) raw_stream: Option<TcpStream>,
}

pub(super) struct ServerState {
    identity: Arc<MachineIdentity>,
    pub(super) handler: Arc<dyn RemoteRpcHandler>,
    pub(super) peers: Mutex<HashMap<String, PeerKeyMaterial>>,
    sessions: Mutex<HashMap<String, SessionKeys>>,
    pub(super) pending_sse: Mutex<HashMap<String, PendingSseSlot>>,
    pub(super) subscribers: Mutex<Vec<ActiveSseSubscriber>>,
    pairing: Mutex<HostPairingCoordinator>,
    pub(super) nonce_cache: Mutex<VecDeque<(NonceKey, i64)>>,
    rpc_conns: Arc<AtomicUsize>,
    sse_conns: Arc<AtomicUsize>,
    pub(super) stop: AtomicBool,
}

/// Running loopback HTTP/1.1 + SSE E2EE server handle.
pub struct RemoteSparksServer {
    addr: SocketAddr,
    state: Arc<ServerState>,
    accept_thread: Mutex<Option<JoinHandle<()>>>,
}

impl RemoteSparksServer {
    /// Binds `127.0.0.1:<port>` and spawns the blocking accept loop.
    pub fn start(cfg: RemoteHostConfig) -> Result<Self, AgentError> {
        let listener = TcpListener::bind(("127.0.0.1", cfg.port)).map_err(|_| {
            AgentError::InvalidInput("failed to bind loopback remote Sparks listener".into())
        })?;
        let addr = listener.local_addr().map_err(|_| {
            AgentError::InvalidInput("failed to read remote Sparks listener address".into())
        })?;

        let mut peer_map = HashMap::new();
        for p in cfg.initial_peers {
            peer_map.insert(p.peer_env_id.clone(), p);
        }

        let state = Arc::new(ServerState {
            identity: cfg.identity,
            handler: cfg.handler,
            peers: Mutex::new(peer_map),
            sessions: Mutex::new(HashMap::new()),
            pending_sse: Mutex::new(HashMap::new()),
            subscribers: Mutex::new(Vec::new()),
            pairing: Mutex::new(HostPairingCoordinator::new(&cfg.host_name, &cfg.host_os)),
            nonce_cache: Mutex::new(VecDeque::new()),
            rpc_conns: Arc::new(AtomicUsize::new(0)),
            sse_conns: Arc::new(AtomicUsize::new(0)),
            stop: AtomicBool::new(false),
        });

        let thread_state = Arc::clone(&state);
        let accept_thread = thread::Builder::new()
            .name("flash-sparks-remote-accept".into())
            .spawn(move || accept_loop(&listener, &thread_state))
            .map_err(|_| {
                AgentError::InvalidInput("failed to spawn remote Sparks accept thread".into())
            })?;

        Ok(Self {
            addr,
            state,
            accept_thread: Mutex::new(Some(accept_thread)),
        })
    }

    /// Bound loopback socket address (`127.0.0.1:<port>`).
    #[must_use]
    pub const fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Loopback HTTP base URL (`http://127.0.0.1:<port>`).
    #[must_use]
    pub fn loopback_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.addr.port())
    }

    /// Opens an interactive 120s visual SAS pairing window and returns expiry timestamp (ms).
    #[must_use]
    pub fn open_pairing_window(&self) -> i64 {
        let mut guard = self
            .state
            .pairing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.open_window(now_ms())
    }

    /// Generates a single-use 5-minute 256-bit `flash-link://` bundle for `advertised_endpoint`.
    pub fn generate_flash_link(
        &self,
        advertised_endpoint: &str,
    ) -> Result<(FlashLinkBundle, i64), AgentError> {
        let mut guard = self
            .state
            .pairing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.generate_flash_link(advertised_endpoint, &self.state.identity, now_ms())
    }

    /// Closes the pairing window immediately and burns any active `flash-link://` PSK.
    pub fn close_pairing_window(&self) {
        let mut guard = self
            .state
            .pairing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.close_window();
    }

    /// Lists all pending visual SAS pairing requests awaiting Host user approval.
    #[must_use]
    pub fn pending_pair_approvals(&self) -> Vec<PendingHostPairView> {
        let guard = self
            .state
            .pairing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.pending_approvals(now_ms())
    }

    /// Approves a pending visual SAS request, registers the peer, and notifies `on_peer_paired`.
    pub fn approve_pair(&self, pair_id: &str) -> Result<PeerKeyMaterial, AgentError> {
        let (peer, cname, cos) = {
            let mut guard = self
                .state
                .pairing
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard.approve_pending(&self.state.identity, pair_id, now_ms())?
        };
        self.upsert_peer(peer.clone());
        self.state.handler.on_peer_paired(&peer, &cname, &cos);
        Ok(peer)
    }

    /// Rejects a pending visual SAS request.
    #[must_use]
    pub fn reject_pair(&self, pair_id: &str) -> bool {
        let mut guard = self
            .state
            .pairing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.reject_pending(pair_id)
    }

    /// Adds or updates a trusted peer in memory.
    pub fn upsert_peer(&self, peer: PeerKeyMaterial) {
        let mut guard = self
            .state
            .peers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.insert(peer.peer_env_id.clone(), peer);
    }

    /// Immediately revokes `peer_env_id`: removes trust, zeroes all active sessions, shuts down
    /// active SSE TCP sockets (`Shutdown::Both`), and triggers `on_peer_revoked`.
    pub fn revoke_peer(&self, peer_env_id: &str) {
        // Hold `peers` across all sub-table removals to enforce atomic lock order
        // (`peers` -> `sessions` / `pending_sse` / `subscribers`) with zero TOCTOU window.
        {
            let mut peers = self
                .state
                .peers
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            peers.remove(peer_env_id);
            {
                let mut sessions = self
                    .state
                    .sessions
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                sessions.retain(|_, s| s.client_env_id() != peer_env_id);
            }
            {
                let mut pending = self
                    .state
                    .pending_sse
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                pending.retain(|_, s| s.peer_env_id != peer_env_id);
            }
            {
                let mut subs = self
                    .state
                    .subscribers
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                subs.retain_mut(|sub| {
                    if sub.peer_env_id == peer_env_id {
                        sub.cancel.store(true, Ordering::Release);
                        if let Some(ref stream) = sub.raw_stream {
                            let _ = stream.shutdown(Shutdown::Both);
                        }
                        false
                    } else {
                        true
                    }
                });
            }
        }
        self.state.handler.on_peer_revoked(peer_env_id);
    }

    /// Broadcasts an outbox/live event to matching SSE subscribers (slow subscribers are dropped so
    /// they reconnect and catch up via `since_seq`).
    pub fn publish_event(&self, target_peer_env_id: Option<&str>, record: &OutboxRecord) {
        let mut subs = self
            .state
            .subscribers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        subs.retain_mut(|sub| {
            if sub.cancel.load(Ordering::Acquire) {
                return false;
            }
            if let Some(target) = target_peer_env_id
                && sub.peer_env_id != target
            {
                return true;
            }
            match sub.tx.try_send(record.clone()) {
                Ok(()) => true,
                Err(mpsc::TrySendError::Full(_) | mpsc::TrySendError::Disconnected(_)) => {
                    sub.cancel.store(true, Ordering::Release);
                    if let Some(ref stream) = sub.raw_stream {
                        let _ = stream.shutdown(Shutdown::Both);
                    }
                    false
                }
            }
        });
    }

    /// Stops the listener, terminates all SSE streams cleanly, and joins the accept thread.
    pub fn stop(&self) {
        if self.state.stop.swap(true, Ordering::AcqRel) {
            return;
        }
        {
            let mut subs = self
                .state
                .subscribers
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for sub in subs.drain(..) {
                sub.cancel.store(true, Ordering::Release);
                if let Some(ref stream) = sub.raw_stream {
                    let _ = stream.shutdown(Shutdown::Both);
                }
            }
        }
        // Self-connect wakeup unblocks `listener.accept()` immediately with 0% idle polling.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(200));
        let handle = self
            .accept_thread
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(h) = handle {
            let _ = h.join();
        }
    }
}

impl Drop for RemoteSparksServer {
    fn drop(&mut self) {
        self.stop();
    }
}

// ---------------------------------------------------------------------------
// Connection loop & HTTP/1.1 + SSE handling
// ---------------------------------------------------------------------------

struct ConnGuard {
    counter: Arc<AtomicUsize>,
}

impl ConnGuard {
    fn try_acquire(counter: &Arc<AtomicUsize>, limit: usize) -> Option<Self> {
        let mut cur = counter.load(Ordering::Acquire);
        loop {
            if cur >= limit {
                return None;
            }
            match counter.compare_exchange_weak(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => {
                    return Some(Self {
                        counter: Arc::clone(counter),
                    });
                }
                Err(actual) => cur = actual,
            }
        }
    }
}

impl Drop for ConnGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::AcqRel);
    }
}

fn accept_loop(listener: &TcpListener, state: &Arc<ServerState>) {
    loop {
        if state.stop.load(Ordering::Acquire) {
            break;
        }
        let Ok((mut stream, _)) = listener.accept() else {
            if state.stop.load(Ordering::Acquire) {
                break;
            }
            thread::sleep(Duration::from_millis(25));
            continue;
        };
        if state.stop.load(Ordering::Acquire) {
            break;
        }
        // Acquire bounded connection permit BEFORE spawning an OS thread to block thread-exhaustion DoS.
        let Some(rpc_guard) = ConnGuard::try_acquire(&state.rpc_conns, MAX_RPC_CONNS) else {
            let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
            write_json_response(
                &mut stream,
                503,
                &json!({ "error": "rpc_capacity_reached" }),
            );
            continue;
        };
        let st = Arc::clone(state);
        if thread::Builder::new()
            .name("flash-sparks-remote-conn".into())
            .spawn(move || handle_connection(stream, &st, rpc_guard))
            .is_err()
        {
            // Permit drops automatically on spawn failure.
        }
    }
}

fn handle_connection(mut stream: TcpStream, state: &Arc<ServerState>, rpc_guard: ConnGuard) {
    let _ = stream.set_read_timeout(Some(RPC_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(RPC_IO_TIMEOUT));
    let _ = stream.set_nodelay(true);

    let req = match read_http_request(&mut stream) {
        Ok(r) => r,
        Err(status) => {
            write_json_response(&mut stream, status, &json!({ "error": "bad_request" }));
            return;
        }
    };

    // Strict browser CSRF / DNS-rebinding defense: native Rust clients never send `Origin`.
    if req.has_origin {
        write_json_response(
            &mut stream,
            403,
            &json!({ "error": "browser_origin_forbidden" }),
        );
        return;
    }

    // Route SSE stream separately under the dedicated SSE connection cap, releasing `rpc_guard`.
    if req.method == "GET"
        && let Some(stream_id) = req.path.strip_prefix("/sparks/v1/events/")
    {
        let Some(_sse_guard) = ConnGuard::try_acquire(&state.sse_conns, MAX_SSE_CONNS) else {
            write_json_response(
                &mut stream,
                503,
                &json!({ "error": "sse_capacity_reached" }),
            );
            return;
        };
        drop(rpc_guard);
        serve_sse_stream(stream, state, stream_id);
        return;
    }

    let (status, body) = dispatch_rpc_http(state, &req);
    write_json_response(&mut stream, status, &body);
    drop(rpc_guard);
}

fn dispatch_rpc_http(state: &Arc<ServerState>, req: &HttpRequest) -> (u16, Value) {
    let ts = now_ms();
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/sparks/v1/health") => (
            200,
            json!({ "ok": true, "protocol_version": REMOTE_PROTOCOL_VERSION }),
        ),
        ("POST", "/sparks/v1/pair/commit") => {
            let Ok(parsed) = serde_json::from_slice::<PairCommitRequest>(&req.body) else {
                return (400, json!({ "error": "invalid_json" }));
            };
            let mut pairing = state
                .pairing
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match pairing.handle_commit(&state.identity, &parsed, ts) {
                Ok(resp) => (200, serde_json::to_value(resp).unwrap_or_default()),
                Err(e) => (403, json!({ "error": e.to_string() })),
            }
        }
        ("POST", "/sparks/v1/pair/reveal") => {
            let Ok(parsed) = serde_json::from_slice::<PairRevealRequest>(&req.body) else {
                return (400, json!({ "error": "invalid_json" }));
            };
            let result = {
                let mut pairing = state
                    .pairing
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                pairing.handle_reveal(&state.identity, &parsed, ts)
            };
            match result {
                Ok((status_resp, maybe_paired)) => {
                    if let Some((peer, cname, cos)) = maybe_paired {
                        {
                            let mut peers = state
                                .peers
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            peers.insert(peer.peer_env_id.clone(), peer.clone());
                        }
                        state.handler.on_peer_paired(&peer, &cname, &cos);
                    }
                    (200, serde_json::to_value(status_resp).unwrap_or_default())
                }
                Err(e) => (403, json!({ "error": e.to_string() })),
            }
        }
        ("GET", path) if path.starts_with("/sparks/v1/pair/status/") => {
            let Some(raw_pair_id) = path.strip_prefix("/sparks/v1/pair/status/") else {
                return (404, json!({ "error": "not_found" }));
            };
            if raw_pair_id.is_empty() || raw_pair_id.contains('/') {
                return (400, json!({ "error": "invalid_pair_id" }));
            }
            let Ok(pair_id) = percent_encoding::percent_decode_str(raw_pair_id).decode_utf8()
            else {
                return (400, json!({ "error": "invalid_pair_id" }));
            };
            let mut pairing = state
                .pairing
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let resp = pairing.handle_status(&pair_id, ts);
            (200, serde_json::to_value(resp).unwrap_or_default())
        }
        ("POST", "/sparks/v1/session/handshake") => handle_session_handshake(state, &req.body, ts),
        ("POST", "/sparks/v1/events/open") => handle_sse_open(state, &req.body, ts),
        ("POST", "/sparks/v1/rpc") => handle_encrypted_rpc(state, &req.body, ts),
        ("POST", path) => {
            if let Some(rest) = path.strip_prefix("/sparks/v1/runs/")
                && let Some(raw_run_id) = rest.strip_suffix("/secret")
            {
                if raw_run_id.is_empty() || raw_run_id.contains('/') {
                    return (400, json!({ "error": "invalid_run_id" }));
                }
                let Ok(run_id) = percent_encoding::percent_decode_str(raw_run_id).decode_utf8()
                else {
                    return (400, json!({ "error": "invalid_run_id" }));
                };
                let request_id = parse_query_param(&req.query, "request_id").unwrap_or_default();
                if run_id.contains('\0') || request_id.contains('\0') {
                    return (400, json!({ "error": "invalid_secret_target" }));
                }
                return handle_encrypted_secret(state, &run_id, &request_id, &req.body, ts);
            }
            (404, json!({ "error": "not_found" }))
        }
        _ => (404, json!({ "error": "not_found" })),
    }
}

fn handle_session_handshake(state: &Arc<ServerState>, body: &[u8], ts: i64) -> (u16, Value) {
    let Ok(hs) = serde_json::from_slice::<ClientHandshake>(body) else {
        return (400, json!({ "error": "invalid_json" }));
    };
    let peer = {
        let peers = state
            .peers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        peers.get(&hs.client_env_id).cloned()
    };
    let Some(peer) = peer else {
        return (401, json!({ "error": "unknown_peer" }));
    };
    let Ok(nonce_bytes) = b64url_decode_16(&hs.client_nonce) else {
        return (401, json!({ "error": "invalid_nonce" }));
    };
    let Ok((reply, keys)) = accept_session_handshake(&state.identity, &peer, &hs, ts) else {
        return (401, json!({ "error": "handshake_rejected" }));
    };
    match record_handshake_nonce(
        state,
        NonceKey {
            is_sse: false,
            peer_env_id: peer.peer_env_id.clone(),
            nonce: nonce_bytes,
        },
        ts,
    ) {
        Ok(()) => {}
        Err(NonceReject::Replay) => return (401, json!({ "error": "replayed_nonce" })),
        Err(NonceReject::CacheFull) => return (503, json!({ "error": "nonce_cache_full" })),
    }
    // Re-check peer trust atomically with session insertion to eliminate `revoke_peer` TOCTOU.
    {
        let peers = state
            .peers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !peers.contains_key(&peer.peer_env_id) {
            return (401, json!({ "error": "peer_revoked" }));
        }
        let mut sessions = state
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        sessions.retain(|_, s| !s.is_expired(ts));
        let peer_count = sessions
            .values()
            .filter(|s| s.client_env_id() == peer.peer_env_id)
            .count();
        if peer_count >= MAX_SESSIONS_PER_PEER
            && let Some(oldest) = sessions
                .iter()
                .filter(|(_, s)| s.client_env_id() == peer.peer_env_id)
                .min_by_key(|(_, s)| s.expires_at_ms())
                .map(|(k, _)| k.clone())
        {
            sessions.remove(&oldest);
        }
        sessions.insert(keys.session_id().to_owned(), keys);
    }
    (200, serde_json::to_value(reply).unwrap_or_default())
}

fn handle_sse_open(state: &Arc<ServerState>, body: &[u8], ts: i64) -> (u16, Value) {
    let Ok(open_req) = serde_json::from_slice::<SseOpenRequest>(body) else {
        return (400, json!({ "error": "invalid_json" }));
    };
    let peer = {
        let peers = state
            .peers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        peers.get(&open_req.client_env_id).cloned()
    };
    let Some(peer) = peer else {
        return (401, json!({ "error": "unknown_peer" }));
    };
    let Ok(nonce_bytes) = b64url_decode_16(&open_req.client_nonce) else {
        return (401, json!({ "error": "invalid_nonce" }));
    };
    let Ok((reply, keys)) = accept_sse_stream(&state.identity, &peer, &open_req, ts) else {
        return (401, json!({ "error": "sse_handshake_rejected" }));
    };
    match record_handshake_nonce(
        state,
        NonceKey {
            is_sse: true,
            peer_env_id: peer.peer_env_id.clone(),
            nonce: nonce_bytes,
        },
        ts,
    ) {
        Ok(()) => {}
        Err(NonceReject::Replay) => return (401, json!({ "error": "replayed_nonce" })),
        Err(NonceReject::CacheFull) => return (503, json!({ "error": "nonce_cache_full" })),
    }
    // Re-check peer trust atomically with pending SSE insertion to eliminate `revoke_peer` TOCTOU.
    {
        let peers = state
            .peers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !peers.contains_key(&peer.peer_env_id) {
            return (401, json!({ "error": "peer_revoked" }));
        }
        let mut pending = state
            .pending_sse
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        pending.retain(|_, slot| ts.saturating_sub(slot.created_at_ms) < PENDING_SSE_TTL_MS);
        let peer_count = pending
            .values()
            .filter(|s| s.peer_env_id == peer.peer_env_id)
            .count();
        if peer_count >= MAX_PENDING_STREAMS_PER_PEER
            && let Some(oldest) = pending
                .iter()
                .filter(|(_, s)| s.peer_env_id == peer.peer_env_id)
                .min_by_key(|(_, s)| s.created_at_ms)
                .map(|(k, _)| k.clone())
        {
            pending.remove(&oldest);
        }
        pending.insert(
            reply.stream_id.clone(),
            PendingSseSlot {
                peer_env_id: peer.peer_env_id,
                since_seq: open_req.since_seq,
                keys,
                created_at_ms: ts,
            },
        );
    }
    (200, serde_json::to_value(reply).unwrap_or_default())
}

fn handle_encrypted_rpc(state: &Arc<ServerState>, body: &[u8], ts: i64) -> (u16, Value) {
    let Ok(frame) = serde_json::from_slice::<EncryptedRpcFrame>(body) else {
        return (400, json!({ "error": "invalid_frame" }));
    };
    let (peer_env_id, plaintext) = {
        let mut sessions = state
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(sess) = sessions.get_mut(&frame.sid) else {
            return (401, json!({ "error": "session_unknown" }));
        };
        let peer_id = sess.client_env_id().to_owned();
        match sess.decrypt_rpc_request("POST", "/sparks/v1/rpc", &frame, ts) {
            Ok(pt) => (peer_id, pt),
            Err(_) => return (401, json!({ "error": "auth_failed" })),
        }
    };

    let Ok(cmd_val) = serde_json::from_slice::<Value>(&plaintext) else {
        return (400, json!({ "error": "invalid_rpc_payload" }));
    };
    let reply_val = match state.handler.handle_rpc(&peer_env_id, cmd_val) {
        Ok(ok_val) => json!({ "ok": true, "result": ok_val }),
        Err(err) => json!({ "ok": false, "error": err.to_string() }),
    };
    let reply_bytes = serde_json::to_vec(&reply_val).unwrap_or_default();

    let mut sessions = state
        .sessions
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(sess) = sessions.get_mut(&frame.sid) else {
        return (401, json!({ "error": "session_revoked" }));
    };
    match sess.encrypt_rpc_response(
        "POST",
        "/sparks/v1/rpc",
        frame.req_seq,
        &reply_bytes,
        now_ms(),
    ) {
        Ok(enc) => (200, serde_json::to_value(enc).unwrap_or_default()),
        Err(_) => (401, json!({ "error": "session_expired" })),
    }
}

fn handle_encrypted_secret(
    state: &Arc<ServerState>,
    run_id: &str,
    request_id: &str,
    body: &[u8],
    ts: i64,
) -> (u16, Value) {
    if run_id.is_empty() || request_id.is_empty() {
        return (400, json!({ "error": "missing_secret_target" }));
    }
    let Ok(frame) = serde_json::from_slice::<EncryptedRpcFrame>(body) else {
        return (400, json!({ "error": "invalid_frame" }));
    };
    let (peer_env_id, secret) = {
        let mut sessions = state
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(sess) = sessions.get_mut(&frame.sid) else {
            return (401, json!({ "error": "session_unknown" }));
        };
        let peer_id = sess.client_env_id().to_owned();
        match sess.decrypt_padded_secret_in_place(run_id, request_id, &frame, ts) {
            Ok(sec) => (peer_id, sec),
            Err(_) => return (401, json!({ "error": "secret_auth_failed" })),
        }
    };

    let delivered = match state
        .handler
        .handle_secret(&peer_env_id, run_id, request_id, secret)
    {
        Ok(ok) => json!({ "ok": ok }),
        Err(err) => json!({ "ok": false, "error": err.to_string() }),
    };
    let reply_bytes = serde_json::to_vec(&delivered).unwrap_or_default();
    let path = format!("/sparks/v1/runs/{run_id}/secret");

    let mut sessions = state
        .sessions
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(sess) = sessions.get_mut(&frame.sid) else {
        return (401, json!({ "error": "session_revoked" }));
    };
    match sess.encrypt_rpc_response("POST", &path, frame.req_seq, &reply_bytes, now_ms()) {
        Ok(enc) => (200, serde_json::to_value(enc).unwrap_or_default()),
        Err(_) => (401, json!({ "error": "session_expired" })),
    }
}
