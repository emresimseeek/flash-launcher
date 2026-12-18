//! Dedicated `ureq 3.5.2` peer HTTP/1.1 + SSE E2EE client for Flash Sparks remote environments.
//!
//! Deliberately separate from `flash-http` so Tailscale CGNAT (`100.64.0.0/10`), Tailscale IPv6
//! (`fd7a:115c:a1e0::/48`), `MagicDNS` (`*.ts.net`), and loopback endpoints work cleanly while still
//! blocking cloud metadata IMDS (`169.254.169.254`), link-local, multicast, and HTTP redirects.

use std::io::{BufRead, BufReader};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use flash_plugin_host::secret::SecretBytes;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;

use crate::AgentError;
use crate::remote::crypto::{
    EncryptedRpcFrame, EncryptedSseFrame, HostHandshake, MachineIdentity, PeerKeyMaterial,
    SessionKeys, SseOpenResponse, complete_session_handshake, complete_sse_stream,
    initiate_session_handshake, open_sse_stream,
};
use crate::remote::discovery::is_cgnat_ipv4;
use crate::remote::pairing::{
    FlashLinkBundle, PairChallengeResponse, PairDecisionState, PairStatusResponse,
    PairingClientPending, client_begin_sas_pair, client_finish_sas_pair, client_reveal_sas_pair,
};
use crate::remote::server::{OutboxRecord, now_ms};

const RPC_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const RPC_TOTAL_TIMEOUT: Duration = Duration::from_secs(30);
const SSE_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const SSE_READ_TIMEOUT: Duration = Duration::from_secs(35);
const MAX_RPC_RESPONSE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_SSE_LINE_BYTES: usize = 512 * 1024;

/// Configuration for connecting to one paired remote Flash Sparks environment.
#[derive(Clone)]
pub struct RemoteClientConfig {
    /// Base URL of the remote host (e.g. `https://emre-pc.tailxxxx.ts.net:18443` or `http://127.0.0.1:<port>`).
    pub endpoint_url: String,
    /// Local machine's long-term `Ed25519` identity.
    pub local_identity: Arc<MachineIdentity>,
    /// Pinned peer key material for the remote host.
    pub peer: PeerKeyMaterial,
}

/// Decrypted JSON reply returned by a remote Sparks RPC call.
#[derive(Debug, Clone)]
pub struct RemoteRpcResponse {
    /// True when the remote command succeeded (`{"ok": true, "result": ...}`).
    pub ok: bool,
    /// Result payload when `ok == true`.
    pub result: Value,
    /// Error message when `ok == false`.
    pub error: Option<String>,
}

/// Event delivered by [`RemoteSseSubscriber`] to the local coordinator (`AgentsService`).
#[derive(Debug, Clone)]
pub enum RemoteSseEvent {
    /// SSE stream connected and authenticated via fresh ephemeral X25519 handshake.
    Connected,
    /// Decrypted outbox or live event record from the remote host.
    Record(OutboxRecord),
    /// Stream disconnected or encountered an error (will reconnect with backoff unless stopped).
    Disconnected {
        /// Static or sanitized reason string.
        reason: String,
    },
}

/// Validates a remote Sparks endpoint URL and blocks unsafe schemes, IMDS, link-local, and
/// multicast targets.
///
/// - `https://` is permitted for any non-link-local/non-multicast host.
/// - `http://` is permitted ONLY for loopback (`127.0.0.1`, `::1`, `localhost`), Tailscale CGNAT
///   (`100.64.0.0/10`, `fd7a:115c:a1e0::/48`), or private RFC1918 LAN addresses (all still wrapped
///   in Flash's application-layer ChaCha20-Poly1305 E2EE).
pub fn validate_endpoint_url(raw: &str) -> Result<String, AgentError> {
    let trimmed = raw.trim().trim_end_matches('/');
    let (is_https, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(AgentError::InvalidInput(
            "endpoint URL must start with https:// or http://".into(),
        ));
    };
    if rest.is_empty()
        || rest.contains('@')
        || rest.contains('?')
        || rest.contains('#')
        || rest.chars().any(char::is_whitespace)
    {
        return Err(AgentError::InvalidInput(
            "endpoint URL must not contain credentials, query, fragment, or whitespace".into(),
        ));
    }
    let authority = rest.split('/').next().unwrap_or("");
    let host = extract_host(authority)?;
    if host.is_empty() {
        return Err(AgentError::InvalidInput("endpoint URL missing host".into()));
    }
    let lower = host.to_ascii_lowercase();
    if let Ok(ip) = lower.parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err(AgentError::PolicyDenied {
                reason: "endpoint IP is link-local, IMDS, or multicast".into(),
            });
        }
        if !is_https && !is_private_or_tailscale_ip(ip) {
            return Err(AgentError::PolicyDenied {
                reason: "plaintext http:// is only allowed for loopback, Tailscale, or LAN".into(),
            });
        }
    } else if !is_https && lower != "localhost" && !lower.ends_with(".ts.net") {
        return Err(AgentError::PolicyDenied {
            reason: "public hostnames must use https://".into(),
        });
    }
    Ok(trimmed.to_owned())
}

/// Authenticated E2EE RPC + pairing client for one remote Flash Sparks host.
pub struct PeerHttpClient {
    endpoint_url: String,
    identity: Arc<MachineIdentity>,
    peer: PeerKeyMaterial,
    rpc_agent: ureq::Agent,
    session: Mutex<Option<SessionKeys>>,
}

impl PeerHttpClient {
    /// Creates a new peer client after validating `cfg.endpoint_url`.
    pub fn new(cfg: RemoteClientConfig) -> Result<Self, AgentError> {
        let endpoint_url = validate_endpoint_url(&cfg.endpoint_url)?;
        let rpc_agent = build_rpc_agent(&endpoint_url);
        Ok(Self {
            endpoint_url,
            identity: cfg.local_identity,
            peer: cfg.peer,
            rpc_agent,
            session: Mutex::new(None),
        })
    }

    /// Validated endpoint base URL.
    #[must_use]
    pub fn endpoint_url(&self) -> &str {
        &self.endpoint_url
    }

    /// Peer environment ID.
    #[must_use]
    pub fn peer_env_id(&self) -> &str {
        &self.peer.peer_env_id
    }

    /// Probes `GET /sparks/v1/health` (unauthenticated reachability check).
    pub fn ping_health(endpoint_url: &str) -> Result<bool, AgentError> {
        let base = validate_endpoint_url(endpoint_url)?;
        let agent = build_rpc_agent(&base);
        let url = format!("{base}/sparks/v1/health");
        let mut resp = agent
            .get(&url)
            .call()
            .map_err(|_| AgentError::InvalidInput("remote host unreachable".into()))?;
        if resp.status().as_u16() != 200 {
            return Ok(false);
        }
        let body_bytes = resp
            .body_mut()
            .with_config()
            .limit(64 * 1024)
            .read_to_vec()
            .map_err(|_| AgentError::InvalidInput("invalid health response".into()))?;
        let v: Value = serde_json::from_slice(&body_bytes)
            .map_err(|_| AgentError::InvalidInput("invalid health JSON".into()))?;
        Ok(v.get("ok").and_then(Value::as_bool).unwrap_or(false))
    }

    /// Runs steps 1–3 of interactive visual SAS pairing (`commit` -> `challenge` -> `reveal`).
    ///
    /// After this returns, display `pending.sas_code()` on Client and poll [`Self::poll_sas_pair`]
    /// until the user clicks "Approve Link" on Host.
    pub fn begin_interactive_pair(
        endpoint_url: &str,
        identity: &MachineIdentity,
        client_name: &str,
        client_os: &str,
    ) -> Result<(PairingClientPending, PairStatusResponse), AgentError> {
        let base = validate_endpoint_url(endpoint_url)?;
        let agent = build_rpc_agent(&base);
        let (commit_req, mut pending) = client_begin_sas_pair(identity, client_name, client_os)?;
        let challenge: PairChallengeResponse = post_json_plain(
            &agent,
            &format!("{base}/sparks/v1/pair/commit"),
            &commit_req,
        )?;
        let reveal_req = client_reveal_sas_pair(identity, &mut pending, &challenge, None, None)?;
        let status: PairStatusResponse = post_json_plain(
            &agent,
            &format!("{base}/sparks/v1/pair/reveal"),
            &reveal_req,
        )?;
        Ok((pending, status))
    }

    /// Polls `GET /sparks/v1/pair/status/{pair_id}` during interactive visual SAS pairing.
    pub fn poll_interactive_pair(
        endpoint_url: &str,
        pair_id: &str,
    ) -> Result<PairStatusResponse, AgentError> {
        let base = validate_endpoint_url(endpoint_url)?;
        let agent = build_rpc_agent(&base);
        let encoded = utf8_percent_encode(pair_id, NON_ALPHANUMERIC);
        let url = format!("{base}/sparks/v1/pair/status/{encoded}");
        let mut resp = agent
            .get(&url)
            .call()
            .map_err(|_| AgentError::InvalidInput("failed to poll pairing status".into()))?;
        if resp.status().as_u16() != 200 {
            return Err(AgentError::PolicyDenied {
                reason: "pairing status request rejected".into(),
            });
        }
        let body_bytes = resp
            .body_mut()
            .with_config()
            .limit(64 * 1024)
            .read_to_vec()
            .map_err(|_| AgentError::InvalidInput("failed reading pairing status".into()))?;
        serde_json::from_slice(&body_bytes)
            .map_err(|_| AgentError::InvalidInput("invalid pairing status JSON".into()))
    }

    /// Completes one-step headless pairing from a `flash-link://pair/v1?ep=...&fp=...#<psk>` URI.
    pub fn pair_with_flash_link(
        bundle: &FlashLinkBundle,
        identity: &MachineIdentity,
        client_name: &str,
        client_os: &str,
    ) -> Result<(PeerKeyMaterial, String, String, String), AgentError> {
        let base = validate_endpoint_url(&bundle.endpoint_url)?;
        let agent = build_rpc_agent(&base);
        let (commit_req, mut pending) = client_begin_sas_pair(identity, client_name, client_os)?;
        let challenge: PairChallengeResponse = post_json_plain(
            &agent,
            &format!("{base}/sparks/v1/pair/commit"),
            &commit_req,
        )?;
        let reveal_req = client_reveal_sas_pair(
            identity,
            &mut pending,
            &challenge,
            Some(&bundle.host_fingerprint_hex),
            Some(&bundle.psk),
        )?;
        let status: PairStatusResponse = post_json_plain(
            &agent,
            &format!("{base}/sparks/v1/pair/reveal"),
            &reveal_req,
        )?;
        if status.state != PairDecisionState::Approved {
            return Err(AgentError::PolicyDenied {
                reason: "flash-link pairing was not approved by host".into(),
            });
        }
        let host_name = pending.host_name().unwrap_or("Remote Host").to_owned();
        let host_os = pending.host_os().unwrap_or("unknown").to_owned();
        let peer = client_finish_sas_pair(pending, &status)?;
        Ok((peer, base, host_name, host_os))
    }

    /// Sends an E2EE JSON RPC command (`POST /sparks/v1/rpc`), transparently establishing or
    /// rotating the 1-RTT ephemeral session (and retrying once on `401 session_unknown` after a
    /// remote host restart).
    pub fn call_rpc(&self, command: &Value) -> Result<RemoteRpcResponse, AgentError> {
        let pt = serde_json::to_vec(command)
            .map_err(|_| AgentError::InvalidInput("failed to serialize RPC command".into()))?;
        for attempt in 0..2 {
            self.ensure_session(attempt > 0)?;
            let enc_req = {
                let mut guard = self
                    .session
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let sess = guard.as_mut().ok_or_else(|| AgentError::PolicyDenied {
                    reason: "remote session unavailable".into(),
                })?;
                sess.encrypt_rpc_request("POST", "/sparks/v1/rpc", &pt, now_ms())?
            };
            let req_seq = enc_req.req_seq;
            let url = format!("{}/sparks/v1/rpc", self.endpoint_url);
            let req_body = serde_json::to_vec(&enc_req).map_err(|_| {
                AgentError::InvalidInput("failed to serialize encrypted RPC request".into())
            })?;
            let mut resp = self
                .rpc_agent
                .post(&url)
                .header("Content-Type", "application/json")
                .send(&req_body[..])
                .map_err(|_| AgentError::InvalidInput("remote RPC transport failed".into()))?;
            let status = resp.status().as_u16();
            if status == 401 && attempt == 0 {
                self.invalidate_session();
                continue;
            }
            if status != 200 {
                return Err(AgentError::PolicyDenied {
                    reason: format!("remote RPC rejected with HTTP {status}"),
                });
            }
            let reply_bytes = resp
                .body_mut()
                .with_config()
                .limit(MAX_RPC_RESPONSE_BYTES)
                .read_to_vec()
                .map_err(|_| AgentError::InvalidInput("failed reading RPC response".into()))?;
            let reply_frame: EncryptedRpcFrame = serde_json::from_slice(&reply_bytes)
                .map_err(|_| AgentError::InvalidInput("invalid encrypted RPC response".into()))?;
            let dec = {
                let mut guard = self
                    .session
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let sess = guard.as_mut().ok_or_else(|| AgentError::PolicyDenied {
                    reason: "remote session cleared during call".into(),
                })?;
                sess.decrypt_rpc_response(
                    "POST",
                    "/sparks/v1/rpc",
                    req_seq,
                    &reply_frame,
                    now_ms(),
                )?
            };
            let parsed: Value = serde_json::from_slice(&dec)
                .map_err(|_| AgentError::InvalidInput("invalid decrypted RPC JSON".into()))?;
            let ok = parsed.get("ok").and_then(Value::as_bool).unwrap_or(false);
            let result = parsed.get("result").cloned().unwrap_or(Value::Null);
            let error = parsed
                .get("error")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            return Ok(RemoteRpcResponse { ok, result, error });
        }
        Err(AgentError::PolicyDenied {
            reason: "remote session re-handshake failed".into(),
        })
    }

    /// Sends a private secret through the dedicated fixed-bucket padded E2EE endpoint
    /// (`POST /sparks/v1/runs/{run_id}/secret`), ratcheting the secret key immediately afterward.
    pub fn submit_secret(
        &self,
        run_id: &str,
        request_id: &str,
        secret: &SecretBytes,
    ) -> Result<bool, AgentError> {
        let enc_run = utf8_percent_encode(run_id, NON_ALPHANUMERIC).to_string();
        let enc_req_id = utf8_percent_encode(request_id, NON_ALPHANUMERIC).to_string();
        let path = format!("/sparks/v1/runs/{run_id}/secret");
        let url = format!(
            "{}/sparks/v1/runs/{enc_run}/secret?request_id={enc_req_id}",
            self.endpoint_url
        );

        for attempt in 0..2 {
            self.ensure_session(attempt > 0)?;
            let enc_frame = {
                let mut guard = self
                    .session
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let sess = guard.as_mut().ok_or_else(|| AgentError::PolicyDenied {
                    reason: "remote session unavailable".into(),
                })?;
                sess.encrypt_padded_secret(run_id, request_id, secret, now_ms())?
            };
            let req_seq = enc_frame.req_seq;
            let req_body = serde_json::to_vec(&enc_frame).map_err(|_| {
                AgentError::InvalidInput("failed to serialize encrypted secret request".into())
            })?;
            let mut resp = self
                .rpc_agent
                .post(&url)
                .header("Content-Type", "application/json")
                .send(&req_body[..])
                .map_err(|_| AgentError::InvalidInput("remote secret transport failed".into()))?;
            let status = resp.status().as_u16();
            if status == 401 && attempt == 0 {
                self.invalidate_session();
                continue;
            }
            if status != 200 {
                return Err(AgentError::PolicyDenied {
                    reason: format!("remote secret submission rejected with HTTP {status}"),
                });
            }
            let reply_bytes = resp
                .body_mut()
                .with_config()
                .limit(64 * 1024)
                .read_to_vec()
                .map_err(|_| AgentError::InvalidInput("failed reading secret reply".into()))?;
            let reply_frame: EncryptedRpcFrame = serde_json::from_slice(&reply_bytes)
                .map_err(|_| AgentError::InvalidInput("invalid secret reply frame".into()))?;
            let dec = {
                let mut guard = self
                    .session
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let sess = guard.as_mut().ok_or_else(|| AgentError::PolicyDenied {
                    reason: "remote session cleared during secret submit".into(),
                })?;
                sess.decrypt_rpc_response("POST", &path, req_seq, &reply_frame, now_ms())?
            };
            let parsed: Value = serde_json::from_slice(&dec)
                .map_err(|_| AgentError::InvalidInput("invalid decrypted secret reply".into()))?;
            return Ok(parsed.get("ok").and_then(Value::as_bool).unwrap_or(false));
        }
        Err(AgentError::PolicyDenied {
            reason: "remote secret submission failed after re-handshake".into(),
        })
    }

    /// Drops the cached RAM session key (used on explicit rotate or host restart).
    pub fn invalidate_session(&self) {
        let mut guard = self
            .session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = None;
    }

    fn ensure_session(&self, force: bool) -> Result<(), AgentError> {
        let ts = now_ms();
        if !force {
            let guard = self
                .session
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(ref sess) = *guard
                && !sess.is_expired(ts)
                && !sess.should_rotate(ts)
            {
                return Ok(());
            }
        }
        let (req, pending) =
            initiate_session_handshake(&self.identity, &self.peer.peer_env_id, ts)?;
        let reply: HostHandshake = post_json_plain(
            &self.rpc_agent,
            &format!("{}/sparks/v1/session/handshake", self.endpoint_url),
            &req,
        )?;
        let keys = complete_session_handshake(pending, &self.peer, &reply, now_ms())?;
        let mut guard = self
            .session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = Some(keys);
        Ok(())
    }
}

/// Long-lived background SSE subscriber for one paired remote environment.
///
/// Opens a fresh non-pooled `ureq::Agent` and fresh ephemeral `X25519` SSE stream handshake on
/// every connect/reconnect, advances `since_seq` monotonically, enforces strict `frame_seq`
/// verification, and reconnects with exponential backoff (`1s -> 2s -> 5s -> 15s`).
pub struct RemoteSseSubscriber {
    stop: Arc<AtomicBool>,
    wake_lock: Arc<(Mutex<bool>, Condvar)>,
    last_seq: Arc<AtomicI64>,
    worker: Option<JoinHandle<()>>,
}

impl RemoteSseSubscriber {
    /// Starts the background SSE subscription thread starting from `initial_since_seq`.
    pub fn start<F>(
        cfg: RemoteClientConfig,
        initial_since_seq: i64,
        on_event: F,
    ) -> Result<Self, AgentError>
    where
        F: Fn(RemoteSseEvent) + Send + 'static,
    {
        let endpoint_url = validate_endpoint_url(&cfg.endpoint_url)?;
        let stop = Arc::new(AtomicBool::new(false));
        let wake_lock = Arc::new((Mutex::new(false), Condvar::new()));
        let last_seq = Arc::new(AtomicI64::new(initial_since_seq));

        let t_stop = Arc::clone(&stop);
        let t_wake = Arc::clone(&wake_lock);
        let t_seq = Arc::clone(&last_seq);
        let identity = cfg.local_identity;
        let peer = cfg.peer;

        let worker = thread::Builder::new()
            .name("flash-sparks-remote-sse".into())
            .spawn(move || {
                sse_worker_loop(
                    &endpoint_url,
                    &identity,
                    &peer,
                    &t_stop,
                    &t_wake,
                    &t_seq,
                    &on_event,
                );
            })
            .map_err(|_| {
                AgentError::InvalidInput("failed to spawn SSE subscriber thread".into())
            })?;

        Ok(Self {
            stop,
            wake_lock,
            last_seq,
            worker: Some(worker),
        })
    }

    /// Returns the highest durable outbox sequence number processed so far.
    #[must_use]
    pub fn last_seq(&self) -> i64 {
        self.last_seq.load(Ordering::Acquire)
    }

    /// Signals the subscriber to stop and wakes any backoff sleep immediately.
    pub fn signal_stop(&self) {
        self.stop.store(true, Ordering::Release);
        let (lock, cv) = &*self.wake_lock;
        let mut flag = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *flag = true;
        cv.notify_all();
    }

    /// Signals stop and joins the worker thread.
    pub fn stop_and_join(&mut self) {
        self.signal_stop();
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

impl Drop for RemoteSseSubscriber {
    fn drop(&mut self) {
        self.signal_stop();
    }
}

fn sse_worker_loop<F>(
    endpoint_url: &str,
    identity: &MachineIdentity,
    peer: &PeerKeyMaterial,
    stop: &AtomicBool,
    wake_lock: &(Mutex<bool>, Condvar),
    last_seq: &AtomicI64,
    on_event: &F,
) where
    F: Fn(RemoteSseEvent),
{
    let backoffs_ms = [1_000u64, 2_000, 5_000, 15_000];
    let mut backoff_idx = 0usize;

    while !stop.load(Ordering::Acquire) {
        let since_seq = last_seq.load(Ordering::Acquire);
        let agent = build_sse_agent(endpoint_url);
        let reason = match run_single_sse_session(
            &agent,
            endpoint_url,
            identity,
            peer,
            since_seq,
            stop,
            last_seq,
            on_event,
        ) {
            Ok(saw_data) => {
                if saw_data {
                    backoff_idx = 0;
                }
                "stream_closed".to_owned()
            }
            Err(err) => err.to_string(),
        };

        if stop.load(Ordering::Acquire) {
            break;
        }
        on_event(RemoteSseEvent::Disconnected { reason });

        let delay = Duration::from_millis(backoffs_ms[backoff_idx.min(backoffs_ms.len() - 1)]);
        backoff_idx = (backoff_idx + 1).min(backoffs_ms.len() - 1);
        let (lock, cv) = wake_lock;
        let guard = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _ = cv.wait_timeout_while(guard, delay, |_| !stop.load(Ordering::Acquire));
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "single SSE stream session coordinates handshake, decryption, cursor, and stop flag"
)]
fn run_single_sse_session<F>(
    agent: &ureq::Agent,
    endpoint_url: &str,
    identity: &MachineIdentity,
    peer: &PeerKeyMaterial,
    since_seq: i64,
    stop: &AtomicBool,
    last_seq: &AtomicI64,
    on_event: &F,
) -> Result<bool, AgentError>
where
    F: Fn(RemoteSseEvent),
{
    let (open_req, pending) = open_sse_stream(identity, &peer.peer_env_id, since_seq, now_ms())?;
    let opened: SseOpenResponse = post_json_plain(
        agent,
        &format!("{endpoint_url}/sparks/v1/events/open"),
        &open_req,
    )?;
    let mut stream_keys = complete_sse_stream(pending, peer, &opened)?;

    let url = format!("{endpoint_url}/sparks/v1/events/{}", opened.stream_id);
    let resp = agent
        .get(&url)
        .call()
        .map_err(|_| AgentError::InvalidInput("SSE connect failed".into()))?;
    if resp.status().as_u16() != 200 {
        return Err(AgentError::PolicyDenied {
            reason: format!("SSE rejected with HTTP {}", resp.status().as_u16()),
        });
    }

    on_event(RemoteSseEvent::Connected);
    let mut reader = BufReader::new(resp.into_body().into_reader());
    let mut saw_any = false;
    let mut line = String::new();

    while !stop.load(Ordering::Acquire) {
        line.clear();
        let n = read_bounded_sse_line(&mut reader, &mut line)?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        let Some(data) = trimmed.strip_prefix("data:") else {
            continue;
        };
        let frame: EncryptedSseFrame =
            serde_json::from_str(data.trim()).map_err(|_| AgentError::PolicyDenied {
                reason: "malformed SSE frame JSON".into(),
            })?;
        let pt = stream_keys.decrypt_frame(&frame)?;
        let record: OutboxRecord =
            serde_json::from_slice(&pt).map_err(|_| AgentError::PolicyDenied {
                reason: "malformed decrypted SSE payload".into(),
            })?;
        saw_any = true;
        if record.kind == "stream_end" {
            break;
        }
        if record.outbox_seq > 0 {
            last_seq.fetch_max(record.outbox_seq, Ordering::AcqRel);
        }
        if record.kind != "heartbeat" {
            on_event(RemoteSseEvent::Record(record));
        }
    }
    Ok(saw_any)
}

fn read_bounded_sse_line<R: BufRead>(
    reader: &mut R,
    out: &mut String,
) -> Result<usize, AgentError> {
    let mut total = 0usize;
    loop {
        let buf = reader
            .fill_buf()
            .map_err(|_| AgentError::InvalidInput("SSE read error".into()))?;
        if buf.is_empty() {
            return Ok(total);
        }
        if let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if total + take > MAX_SSE_LINE_BYTES {
                return Err(AgentError::PolicyDenied {
                    reason: "SSE line exceeds 512 KiB limit".into(),
                });
            }
            let s = std::str::from_utf8(&buf[..take]).map_err(|_| AgentError::PolicyDenied {
                reason: "invalid UTF-8 in SSE stream".into(),
            })?;
            out.push_str(s);
            reader.consume(take);
            total += take;
            return Ok(total);
        }
        let len = buf.len();
        if total + len > MAX_SSE_LINE_BYTES {
            return Err(AgentError::PolicyDenied {
                reason: "SSE line exceeds 512 KiB limit".into(),
            });
        }
        let s = std::str::from_utf8(buf).map_err(|_| AgentError::PolicyDenied {
            reason: "invalid UTF-8 in SSE stream".into(),
        })?;
        out.push_str(s);
        reader.consume(len);
        total += len;
    }
}

fn post_json_plain<Req: serde::Serialize, Res: serde::de::DeserializeOwned>(
    agent: &ureq::Agent,
    url: &str,
    body: &Req,
) -> Result<Res, AgentError> {
    let encoded = serde_json::to_vec(body)
        .map_err(|_| AgentError::InvalidInput("failed to serialize JSON body".into()))?;
    let mut resp = agent
        .post(url)
        .header("Content-Type", "application/json")
        .send(&encoded[..])
        .map_err(|_| AgentError::InvalidInput("remote HTTP POST failed".into()))?;
    if resp.status().as_u16() != 200 {
        return Err(AgentError::PolicyDenied {
            reason: format!(
                "remote endpoint rejected request with HTTP {}",
                resp.status().as_u16()
            ),
        });
    }
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(MAX_RPC_RESPONSE_BYTES)
        .read_to_vec()
        .map_err(|_| AgentError::InvalidInput("failed reading JSON from remote endpoint".into()))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| AgentError::InvalidInput("invalid JSON from remote endpoint".into()))
}

fn build_rpc_agent(endpoint_url: &str) -> ureq::Agent {
    let mut cfg = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(RPC_CONNECT_TIMEOUT))
        .timeout_global(Some(RPC_TOTAL_TIMEOUT));
    if bypass_proxy_for_url(endpoint_url) {
        cfg = cfg.proxy(None);
    }
    cfg.build().new_agent()
}

fn build_sse_agent(endpoint_url: &str) -> ureq::Agent {
    let mut cfg = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(None)
        .timeout_connect(Some(SSE_CONNECT_TIMEOUT))
        .timeout_per_read(Some(SSE_READ_TIMEOUT));
    if bypass_proxy_for_url(endpoint_url) {
        cfg = cfg.proxy(None);
    }
    cfg.build().new_agent()
}

fn bypass_proxy_for_url(endpoint_url: &str) -> bool {
    let rest = endpoint_url
        .strip_prefix("https://")
        .or_else(|| endpoint_url.strip_prefix("http://"))
        .unwrap_or(endpoint_url);
    let authority = rest.split('/').next().unwrap_or("");
    let Ok(host) = extract_host(authority) else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    if lower == "localhost" || lower.ends_with(".ts.net") {
        return true;
    }
    lower
        .parse::<IpAddr>()
        .is_ok_and(is_private_or_tailscale_ip)
}

fn extract_host(authority: &str) -> Result<&str, AgentError> {
    if let Some(rest) = authority.strip_prefix('[') {
        let (ip, _) = rest
            .split_once(']')
            .ok_or_else(|| AgentError::InvalidInput("unclosed IPv6 host bracket".into()))?;
        return Ok(ip);
    }
    Ok(authority.split_once(':').map_or(authority, |(h, _)| h))
}

fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_link_local()
                || v4.is_multicast()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4 == Ipv4Addr::new(169, 254, 169, 254)
        }
        IpAddr::V6(v6) => {
            v6.is_multicast() || v6.is_unspecified() || ((v6.segments()[0] & 0xffc0) == 0xfe80)
        }
    }
}

fn is_private_or_tailscale_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || is_cgnat_ipv4(v4),
        IpAddr::V6(v6) => v6.is_loopback() || is_tailscale_ipv6(v6) || is_ula_ipv6(v6),
    }
}

const fn is_tailscale_ipv6(v6: Ipv6Addr) -> bool {
    let seg = v6.segments();
    seg[0] == 0xfd7a && seg[1] == 0x115c && seg[2] == 0xa1e0
}

const fn is_ula_ipv6(v6: Ipv6Addr) -> bool {
    (v6.segments()[0] & 0xfe00) == 0xfc00
}
