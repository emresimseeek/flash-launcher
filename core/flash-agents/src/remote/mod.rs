//! Flash Sparks Phase 2 — Multi-Machine Remote Environments (Tailscale, Tunnels, E2EE).
//!
//! Pure-Rust, zero-new-crate remote protocol shared by macOS and Windows Flash installations:
//! - Loopback-only HTTP/1.1 + SSE daemon (`127.0.0.1`) paired with `tailscale serve` (primary),
//!   `cloudflared` (named or quick tunnel), or custom HTTPS reverse proxy.
//! - Unified `ring 0.17` pairing engine: Vaudenay 3-message hash-committed visual SAS modal AND
//!   256-bit single-use `flash-link://` bundle.
//! - Forward-secret 1-RTT ephemeral X25519 + Ed25519 + ChaCha20-Poly1305 AEAD envelope for RPCs,
//!   dedicated fixed-bucket padded secret delivery with post-secret key ratcheting, and
//!   per-stream ephemeral X25519 SSE with strict monotonic sequence checking.

pub mod client;
mod client_net;
pub mod crypto;
pub mod discovery;
pub mod encoding;
pub mod pairing;
mod pairing_host;
pub mod server;
mod server_http;
mod session_crypto;
mod sse_crypto;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

pub use self::client::{
    PeerHttpClient, RemoteClientConfig, RemoteRpcResponse, RemoteSseEvent, RemoteSseSubscriber,
    validate_endpoint_url,
};
pub use self::crypto::{
    ClientHandshake, EncryptedRpcFrame, EncryptedSseFrame, HostHandshake, MAX_SESSION_FRAMES,
    MachineIdentity, PeerKeyMaterial, SESSION_TTL_MS, SecretFrameMeta, SessionKeys, SessionRole,
    SlidingReplayWindow, SseOpenRequest, SseOpenResponse, SseStreamKeys, accept_session_handshake,
    accept_sse_stream, complete_session_handshake, complete_sse_stream, initiate_session_handshake,
    open_sse_stream,
};
pub use self::discovery::{
    ManagedQuickTunnel, TailscalePeer, TailscaleServeInfo, TailscaleStatus,
    disable_tailscale_serve, enable_tailscale_serve, find_cloudflared_binary,
    find_tailscale_binary, is_cgnat_ipv4, parse_quicktunnel_url, parse_tailscale_serve_status_json,
    parse_tailscale_status_json, probe_tailscale,
};
pub use self::pairing::{
    FlashLinkBundle, HostPairingCoordinator, MAX_PAIRING_ATTEMPTS, PAIRING_LINK_TTL_MS,
    PAIRING_WINDOW_TTL_MS, PairChallengeResponse, PairCommitRequest, PairDecisionState,
    PairRevealRequest, PairStatusResponse, PairingClientPending, PendingHostPairView,
    client_begin_sas_pair, client_finish_sas_pair, client_reveal_sas_pair,
    derive_pair_sas_and_secret,
};
pub use self::server::{
    MAX_RPC_CONNS, MAX_SSE_CONNS, OutboxRecord, RemoteHostConfig, RemoteRpcHandler,
    RemoteSparksServer,
};

/// Wire protocol version for Flash Sparks remote environments.
pub const REMOTE_PROTOCOL_VERSION: u32 = 1;

/// Default loopback port for the local Sparks remote daemon.
pub const DEFAULT_REMOTE_DAEMON_PORT: u16 = 8139;

/// Default dedicated HTTPS port used with `tailscale serve --bg --https=<port>`.
pub const DEFAULT_TAILSCALE_SERVE_PORT: u16 = 18443;

/// Transport mechanism used to reach a linked remote environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RemoteTransportKind {
    /// Tailscale Serve private tailnet HTTPS (`https://<node>.ts.net:<port>`).
    #[default]
    TailscaleServe,
    /// Direct Tailscale IP (`http://100.x.y.z:<port>` with Flash E2EE).
    TailscaleDirect,
    /// Cloudflare Tunnel (`cloudflared` named or quick tunnel).
    CloudflareTunnel,
    /// Custom HTTPS reverse proxy or SSH port forward.
    CustomHttps,
    /// Direct private LAN address (still wrapped in Flash E2EE).
    Lan,
}

impl RemoteTransportKind {
    /// Stable `snake_case` identifier for SQLite and JSON.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TailscaleServe => "tailscale_serve",
            Self::TailscaleDirect => "tailscale_direct",
            Self::CloudflareTunnel => "cloudflare_tunnel",
            Self::CustomHttps => "custom_https",
            Self::Lan => "lan",
        }
    }

    /// Parses a stored `snake_case` transport kind, defaulting safely to `CustomHttps`.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "tailscale_serve" => Self::TailscaleServe,
            "tailscale_direct" => Self::TailscaleDirect,
            "cloudflare_tunnel" => Self::CloudflareTunnel,
            "lan" => Self::Lan,
            _ => Self::CustomHttps,
        }
    }
}

/// Persisted metadata for one paired remote Flash Sparks machine (zero secrets stored here).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentEnvironment {
    /// Self-certifying remote peer environment ID (`env_<16 hex>`).
    pub id: String,
    /// User-friendly machine name (e.g. `"Windows PC"`).
    pub label: String,
    /// Operating system tag (`"windows"`, `"macos"`, `"linux"`).
    pub os: String,
    /// Configured transport adapter.
    pub transport: RemoteTransportKind,
    /// Base HTTPS/HTTP URL (never contains credentials).
    pub endpoint_url: String,
    /// Lowercase SHA-256 hex fingerprint of the peer's `Ed25519` public key.
    pub fingerprint_hex: String,
    /// Live connection state (`"online"`, `"offline"`, `"revoked"`, `"pairing"`).
    pub status: String,
    /// Last successful health/RPC/SSE heartbeat timestamp (Unix ms).
    pub last_seen_at_ms: Option<i64>,
    /// Highest durable remote outbox sequence processed by this local coordinator.
    pub last_event_seq: i64,
    /// Maximum approval policy enforced locally for delegations targeting this peer.
    pub remote_max_policy: crate::ApprovalPolicy,
    /// Whether the coordinator maintains an automatic background SSE subscription.
    pub auto_connect: bool,
    /// Opt-in T3 Connect own-device flag: when `true` on the Host, this paired peer may list,
    /// stream, approve, and continue all Host-local sessions in `remote_exposed` projects (never
    /// re-exporting third-party proxy threads).
    #[serde(default)]
    pub share_local_sessions: bool,
    /// Creation timestamp (Unix ms).
    pub created_at_ms: i64,
    /// Last update timestamp (Unix ms).
    pub updated_at_ms: i64,
}

/// Explicit mapping between a local project and its corresponding project on a paired remote host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentProjectLink {
    /// Local project identifier.
    pub local_project_id: String,
    /// Remote peer environment identifier.
    pub environment_id: String,
    /// Project identifier on the remote host.
    pub remote_project_id: String,
    /// Last update timestamp (Unix ms).
    pub updated_at_ms: i64,
}

/// Normalizes a git remote URL (`origin`) into a canonical, credential-free repository identifier
/// suitable for matching the same repository across macOS and Windows paths.
///
/// Examples:
/// - `git@github.com:EmreSimseeek/flash-launcher.git` -> `github.com/emresimseeek/flash-launcher`
/// - `https://user:token@github.com/EmreSimseeek/flash-launcher/` -> `github.com/emresimseeek/flash-launcher`
/// - `ssh://git@gitlab.example.com:2222/team/repo.git` -> `gitlab.example.com/team/repo`
#[must_use]
pub fn normalize_git_remote_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (host_part, path_part) = if let Some(rest) = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .or_else(|| trimmed.strip_prefix("ssh://"))
        .or_else(|| trimmed.strip_prefix("git://"))
    {
        let (authority, path) = rest.split_once('/')?;
        // Strip embedded credentials (`user:pass@host:port` -> `host:port`).
        let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        let host = strip_port(host_port);
        (host, path)
    } else if let Some((left, path)) = trimmed.split_once(':') {
        // SCP-like SSH syntax: `[user@]host:org/repo.git`
        if left.contains('/') || left.contains('\\') {
            return None;
        }
        let host = left.rsplit_once('@').map_or(left, |(_, h)| h);
        (host, path)
    } else {
        return None;
    };

    let host_clean = host_part
        .trim()
        .trim_matches(['[', ']'])
        .to_ascii_lowercase();
    if host_clean.is_empty() || host_clean.chars().any(char::is_whitespace) {
        return None;
    }

    let path_clean = path_part
        .trim()
        .trim_start_matches('/')
        .trim_end_matches('/')
        .strip_suffix(".git")
        .unwrap_or(
            path_part
                .trim()
                .trim_start_matches('/')
                .trim_end_matches('/'),
        )
        .trim_end_matches('/')
        .to_ascii_lowercase();
    if path_clean.is_empty()
        || path_clean.contains("..")
        || path_clean.chars().any(char::is_whitespace)
    {
        return None;
    }

    Some(format!("{host_clean}/{path_clean}"))
}

fn strip_port(host_port: &str) -> &str {
    if let Some(rest) = host_port.strip_prefix('[') {
        // IPv6 literal `[::1]:2222`
        return rest.split_once(']').map_or(host_port, |(ip, _)| ip);
    }
    host_port.split_once(':').map_or(host_port, |(h, _)| h)
}
