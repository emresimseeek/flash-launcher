//! Bearer token generation/verification, DNS-rebinding `Origin` guard, and `gateway-{port}.json`
//! metadata for Embedded vs Attached external `mcpgw` daemon coexistence.

use std::fmt;
use std::fs;
use std::net::{Ipv4Addr, Ipv6Addr, TcpStream};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::McpError;
use crate::paths::{McpPaths, write_atomic_secure};

const TOKEN_RAW_BYTES: usize = 32;
const BASE64URL_TABLE: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Secret bearer token wrapper whose `Debug` implementation always redacts the value.
#[derive(Clone, PartialEq, Eq)]
pub struct GatewayToken(String);

impl GatewayToken {
    /// Wraps a raw token string.
    #[must_use]
    pub fn new(raw: String) -> Self {
        Self(raw)
    }

    /// Generates a fresh 32-byte CSPRNG base64url token (43 chars, no padding).
    pub fn generate() -> Result<Self, McpError> {
        let mut bytes = [0_u8; TOKEN_RAW_BYTES];
        getrandom::fill(&mut bytes)
            .map_err(|e| McpError::Internal(format!("csprng failed: {e}")))?;
        Ok(Self(encode_base64url_nopad(&bytes)))
    }

    /// Exposes the raw token string solely for Authorization headers or one-shot copy.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Constant-time comparison against a candidate bearer token string.
    #[must_use]
    pub fn verify(&self, candidate: &str) -> bool {
        constant_time_eq(self.0.as_bytes(), candidate.as_bytes())
    }
}

impl fmt::Debug for GatewayToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GatewayToken(***)")
    }
}

/// Constant-time byte slice equality check (avoids early exit timing side-channels).
#[must_use]
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let max_len = a.len().max(b.len());
    let mut diff: u8 = u8::from(a.len() != b.len());
    for i in 0..max_len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        diff |= x ^ y;
    }
    diff == 0
}

/// Reads `gateway.token` if present and non-empty.
pub fn read_token(paths: &McpPaths) -> Result<Option<GatewayToken>, McpError> {
    let path = paths.token_path();
    match fs::read_to_string(&path) {
        Ok(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(GatewayToken::new(trimmed.to_owned())))
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(McpError::Io {
            op: "read_token",
            detail: e.to_string(),
        }),
    }
}

/// Loads `gateway.token` or creates a fresh `0600` token atomically if missing.
pub fn ensure_token(paths: &McpPaths) -> Result<GatewayToken, McpError> {
    if let Some(existing) = read_token(paths)? {
        return Ok(existing);
    }
    rotate_token(paths)
}

/// Generates a new `gateway.token` and writes it atomically with `0600` permissions.
pub fn rotate_token(paths: &McpPaths) -> Result<GatewayToken, McpError> {
    let token = GatewayToken::generate()?;
    let mut payload = token.expose().to_owned();
    payload.push('\n');
    write_atomic_secure(&paths.token_path(), payload.as_bytes())?;
    Ok(token)
}

/// Canonical `mcpgw` `gateway-{port}.json` metadata written while a gateway listens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GatewayMeta {
    /// Gateway binary or crate version.
    pub version: String,
    /// Owning process PID.
    pub pid: u32,
    /// Executable path.
    pub exe: String,
    /// Bound host (e.g. `127.0.0.1`).
    pub bind: String,
    /// Bound TCP port.
    pub port: u16,
    /// RFC3339 or Unix timestamp string when started.
    pub started_at: String,
}

/// Writes `gateway-{port}.json` atomically (`0600`).
pub fn write_gateway_meta(paths: &McpPaths, meta: &GatewayMeta) -> Result<(), McpError> {
    let bytes = serde_json::to_vec_pretty(meta)
        .map_err(|e| McpError::Internal(format!("serialize gateway meta: {e}")))?;
    write_atomic_secure(&paths.gateway_meta_path(meta.port), &bytes)
}

/// Reads `gateway-{port}.json` if present and valid.
#[must_use]
pub fn read_gateway_meta(paths: &McpPaths, port: u16) -> Option<GatewayMeta> {
    let raw = fs::read_to_string(paths.gateway_meta_path(port)).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Removes `gateway-{port}.json` only when owned by the current process PID.
pub fn remove_own_gateway_meta(paths: &McpPaths, port: u16) {
    let my_pid = std::process::id();
    if let Some(meta) = read_gateway_meta(paths, port)
        && meta.pid == my_pid
    {
        let _ = fs::remove_file(paths.gateway_meta_path(port));
    }
}

/// Computes a keyed BLAKE3 proof for `challenge` using the gateway bearer token so a client can
/// verify an external gateway owns the same secret without transmitting the token on the wire.
#[must_use]
pub fn compute_attach_proof(token: &GatewayToken, challenge: &str) -> String {
    let key = *blake3::hash(token.expose().as_bytes()).as_bytes();
    let mut hasher = blake3::Hasher::new_keyed(&key);
    hasher.update(b"flash-mcp-attach-v1:");
    hasher.update(challenge.as_bytes());
    hasher.finalize().to_hex().to_string()
}

/// Validates a hex challenge nonce received on `GET /mcp?challenge=...`.
#[must_use]
pub fn is_valid_attach_challenge(challenge: &str) -> bool {
    (16..=64).contains(&challenge.len()) && challenge.bytes().all(|b| b.is_ascii_hexdigit())
}

fn generate_attach_challenge() -> Option<String> {
    let mut raw = [0_u8; 16];
    getrandom::fill(&mut raw).ok()?;
    let mut hex = String::with_capacity(32);
    for byte in raw {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Some(hex)
}

fn gateway_meta_has_safe_permissions(path: &std::path::Path) -> bool {
    let Ok(md) = fs::symlink_metadata(path) else {
        return false;
    };
    if !md.file_type().is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if (md.permissions().mode() & 0o077) != 0 {
            return false;
        }
    }
    true
}

/// Result of probing `127.0.0.1:<port>/mcp` + `gateway-{port}.json` for an external daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalGatewayProbe {
    /// True when an HTTP gateway answered `200 OK` on `GET /mcp`.
    pub reachable: bool,
    /// True ONLY when the reachable gateway belongs to another process, carries a safe-permission
    /// `gateway-{port}.json` metadata file, AND proves knowledge of `gateway.token` via a keyed
    /// challenge-response without disclosing the token.
    pub is_external: bool,
    /// Parsed `gateway-{port}.json` if present.
    pub meta: Option<GatewayMeta>,
}

/// Probes `bind_host:port` `GET /mcp` with a short timeout to detect and cryptographically verify
/// a live external gateway daemon before Flash will attach to it.
#[must_use]
pub fn probe_gateway(paths: &McpPaths, bind_host: &str, port: u16) -> ExternalGatewayProbe {
    let meta_path = paths.gateway_meta_path(port);
    let meta_safe = gateway_meta_has_safe_permissions(&meta_path);
    let meta = if meta_safe {
        read_gateway_meta(paths, port)
    } else {
        None
    };
    let host = if bind_host.trim().is_empty() {
        "127.0.0.1"
    } else {
        bind_host.trim()
    };
    let addr = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let challenge = generate_attach_challenge();
    let probe_resp = http_liveness_probe_with_challenge(&addr, challenge.as_deref());
    let reachable = probe_resp.is_some();
    let my_pid = std::process::id();

    let meta_matches = meta
        .as_ref()
        .is_some_and(|m| m.pid != my_pid && m.pid != 0 && m.port == port);

    let proof_valid = if reachable && meta_matches {
        if let (Some(chal), Some(body), Ok(Some(token))) = (
            challenge.as_deref(),
            probe_resp.as_deref(),
            read_token(paths),
        ) {
            serde_json::from_str::<serde_json::Value>(body)
                .ok()
                .and_then(|v| {
                    v.get("proof")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                })
                .is_some_and(|returned| {
                    let expected = compute_attach_proof(&token, chal);
                    constant_time_eq(returned.as_bytes(), expected.as_bytes())
                })
        } else {
            false
        }
    } else {
        false
    };

    let is_external = reachable && meta_matches && proof_valid;
    ExternalGatewayProbe {
        reachable,
        is_external,
        meta,
    }
}

/// Fast synchronous `GET /mcp` HTTP/1.1 liveness check over a raw loopback TCP stream.
#[must_use]
pub fn http_liveness_probe(addr: &str) -> bool {
    http_liveness_probe_with_challenge(addr, None).is_some()
}

fn http_liveness_probe_with_challenge(addr: &str, challenge: Option<&str>) -> Option<String> {
    use std::io::{Read, Write};
    let mut stream = if let Ok(sock_addr) = addr.parse::<std::net::SocketAddr>() {
        TcpStream::connect_timeout(&sock_addr, Duration::from_millis(300)).ok()?
    } else {
        TcpStream::connect(addr).ok()?
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
    let target = match challenge {
        Some(c) if is_valid_attach_challenge(c) => format!("/mcp?challenge={c}"),
        _ => "/mcp".to_owned(),
    };
    let req = format!("GET {target} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).ok()?;

    let mut raw = Vec::new();
    let _ = stream.take(4096).read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw);
    if !text.starts_with("HTTP/1.1 200") && !text.starts_with("HTTP/1.0 200") {
        return None;
    }
    let body = text
        .split_once("\r\n\r\n")
        .or_else(|| text.split_once("\n\n"))
        .map_or("", |(_, b)| b.trim());
    Some(body.to_owned())
}

/// Validates the HTTP `Origin` header against DNS-rebinding attacks.
///
/// Missing `Origin` is allowed (native MCP clients). If present, the origin host MUST be loopback
/// (`localhost`, `127.x.x.x`, or `::1`).
#[must_use]
pub fn is_origin_allowed(origin: Option<&str>) -> bool {
    let Some(raw) = origin.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let rest = raw
        .strip_prefix("http://")
        .or_else(|| raw.strip_prefix("https://"));
    let Some(rest) = rest else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = if let Some(after) = authority.strip_prefix('[') {
        let Some((ipv6, _)) = after.split_once(']') else {
            return false;
        };
        ipv6
    } else if let Some((h, _)) = authority.rsplit_once(':') {
        h
    } else {
        authority
    };
    is_loopback_host(host)
}

/// Returns `true` when `host` is a loopback host (`localhost`, `127.0.0.0/8`, or `::1`).
#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    let h = host
        .trim()
        .trim_matches(|c| c == '[' || c == ']')
        .to_ascii_lowercase();
    if h == "localhost" {
        return true;
    }
    if let Ok(ip4) = h.parse::<Ipv4Addr>() {
        return ip4.is_loopback();
    }
    if let Ok(ip6) = h.parse::<Ipv6Addr>() {
        return ip6.is_loopback();
    }
    false
}

/// Formats the current UTC timestamp in ISO-8601 (`YYYY-MM-DDTHH:MM:SSZ`) using `jiff`.
#[must_use]
pub fn now_iso8601() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    jiff::Timestamp::from_second(secs).map_or_else(|_| format!("{secs}"), |ts| ts.to_string())
}

/// Encodes `input` as unpadded RFC 4648 base64url.
#[must_use]
pub fn encode_base64url_nopad(input: &[u8]) -> String {
    let mut out = String::with_capacity((input.len() * 4).div_ceil(3));
    let (chunks, remainder) = input.as_chunks::<3>();
    for chunk in chunks {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(chunk[1]) << 8) | u32::from(chunk[2]);
        out.push(char::from(BASE64URL_TABLE[((n >> 18) & 0x3f) as usize]));
        out.push(char::from(BASE64URL_TABLE[((n >> 12) & 0x3f) as usize]));
        out.push(char::from(BASE64URL_TABLE[((n >> 6) & 0x3f) as usize]));
        out.push(char::from(BASE64URL_TABLE[(n & 0x3f) as usize]));
    }
    match remainder {
        [a] => {
            let n = u32::from(*a) << 16;
            out.push(char::from(BASE64URL_TABLE[((n >> 18) & 0x3f) as usize]));
            out.push(char::from(BASE64URL_TABLE[((n >> 12) & 0x3f) as usize]));
        }
        [a, b] => {
            let n = (u32::from(*a) << 16) | (u32::from(*b) << 8);
            out.push(char::from(BASE64URL_TABLE[((n >> 18) & 0x3f) as usize]));
            out.push(char::from(BASE64URL_TABLE[((n >> 12) & 0x3f) as usize]));
            out.push(char::from(BASE64URL_TABLE[((n >> 6) & 0x3f) as usize]));
        }
        _ => {}
    }
    out
}
