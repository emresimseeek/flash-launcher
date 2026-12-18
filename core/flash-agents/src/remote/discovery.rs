//! Tailscale and Cloudflare Tunnel (`cloudflared`) discovery & lifecycle adapters.
//!
//! - Uses argv-only subprocess invocation (`flash_plugin_host::program::run` / `spawn_contained`),
//!   never shell interpolation.
//! - macOS Tailscale discovery prefers the GUI app bundle CLI first to avoid Unix socket mismatch.
//! - Tailscale Serve uses a dedicated HTTPS port (`tailscale serve --bg --https=<port>`) and tears
//!   down ONLY that port (`--https=<port> off`), never calling `tailscale serve reset`.

use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use flash_plugin_host::program::{
    Capture, ProcessTree, RunOutcome, RunSpec, RunStop, run as run_program, spawn_contained,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::AgentError;
use crate::policy::{scrub_child_env, scrubbed_env_keys_from_current};

const TAILSCALE_TIMEOUT: Duration = Duration::from_secs(8);
const TAILSCALE_OUTPUT_CAP: usize = 512 * 1024;
const QUICKTUNNEL_STARTUP_TIMEOUT: Duration = Duration::from_secs(15);

/// Redacted summary of one peer on the local Tailscale tailnet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TailscalePeer {
    /// Tailnet machine hostname.
    pub hostname: String,
    /// Trimmed `MagicDNS` FQDN (trailing dot removed), if present.
    pub dns_name: Option<String>,
    /// Peer OS reported by Tailscale (`"macOS"`, `"windows"`, `"linux"`, etc.).
    pub os: String,
    /// Primary Tailscale CGNAT IPv4 (`100.64.0.0/10`), if present.
    pub ipv4: Option<String>,
    /// Whether Tailscale reports this peer as currently online.
    pub online: bool,
}

/// Result of probing local Tailscale daemon status (`tailscale status --json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TailscaleStatus {
    /// True when a working Tailscale CLI binary was found.
    pub cli_found: bool,
    /// True when `BackendState == "Running"`.
    pub running: bool,
    /// Self Tailscale CGNAT IPv4 (`100.64.0.0/10`), if running.
    pub self_ipv4: Option<String>,
    /// Self trimmed `MagicDNS` FQDN (e.g., `emre-pc.tailxxxx.ts.net`), if running.
    pub self_dns_name: Option<String>,
    /// Domains allowed for Tailscale HTTPS certificates (`CertDomains`).
    pub cert_domains: Vec<String>,
    /// Other tailnet peers discovered (sorted online-first, then hostname).
    pub peers: Vec<TailscalePeer>,
}

/// Active `tailscale serve` verification result for Flash's dedicated HTTPS port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TailscaleServeInfo {
    /// Private tailnet HTTPS URL (`https://<self_dns_name>:<https_port>`).
    pub https_url: String,
    /// Dedicated Tailscale HTTPS port.
    pub https_port: u16,
    /// Loopback HTTP port proxied on localhost.
    pub local_port: u16,
    /// Guaranteed `false` — Funnel (public internet exposure) is refused by default.
    pub funnel_enabled: bool,
}

/// Returns `true` if `ip` belongs to the Tailscale CGNAT range (`100.64.0.0/10`).
#[must_use]
pub const fn is_cgnat_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    octets[0] == 100 && (octets[1] & 0b1100_0000) == 64
}

/// Candidate Tailscale CLI binary paths in platform-correct priority order.
#[must_use]
pub fn find_tailscale_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(target_os = "macos")]
    {
        for p in [
            "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
            "/opt/homebrew/bin/tailscale",
            "/usr/local/bin/tailscale",
        ] {
            let pb = PathBuf::from(p);
            if pb.is_file() {
                out.push(pb);
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Ok(base) = std::env::var(env_key) {
                let pb = PathBuf::from(base).join("Tailscale").join("tailscale.exe");
                if pb.is_file() && !out.contains(&pb) {
                    out.push(pb);
                }
            }
        }
    }
    if let Some(in_path) = find_in_path(if cfg!(target_os = "windows") {
        "tailscale.exe"
    } else {
        "tailscale"
    }) && !out.contains(&in_path)
    {
        out.push(in_path);
    }
    out
}

/// Returns the highest-priority Tailscale CLI binary found on disk, if any.
#[must_use]
pub fn find_tailscale_binary() -> Option<PathBuf> {
    find_tailscale_candidates().into_iter().next()
}

/// Returns the `cloudflared` binary path if installed on the system.
#[must_use]
pub fn find_cloudflared_binary() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        for p in [
            "/opt/homebrew/bin/cloudflared",
            "/usr/local/bin/cloudflared",
        ] {
            let pb = PathBuf::from(p);
            if pb.is_file() {
                return Some(pb);
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Ok(base) = std::env::var(env_key) {
                let pb = PathBuf::from(base)
                    .join("cloudflared")
                    .join("cloudflared.exe");
                if pb.is_file() {
                    return Some(pb);
                }
            }
        }
    }
    find_in_path(if cfg!(target_os = "windows") {
        "cloudflared.exe"
    } else {
        "cloudflared"
    })
}

/// Probes the local Tailscale daemon via `tailscale status --json`, trying fallback CLI paths
/// if the primary path fails (e.g., Homebrew CLI vs GUI app daemon socket mismatch on macOS).
pub fn probe_tailscale(stop: &RunStop) -> TailscaleStatus {
    let candidates = find_tailscale_candidates();
    if candidates.is_empty() {
        return TailscaleStatus {
            cli_found: false,
            running: false,
            self_ipv4: None,
            self_dns_name: None,
            cert_domains: Vec::new(),
            peers: Vec::new(),
        };
    }

    for bin in candidates {
        if let Ok(stdout) = run_tailscale_argv(&bin, &["status", "--json"], stop)
            && let Ok(parsed) = parse_tailscale_status_json(&stdout)
        {
            return parsed;
        }
    }

    TailscaleStatus {
        cli_found: true,
        running: false,
        self_ipv4: None,
        self_dns_name: None,
        cert_domains: Vec::new(),
        peers: Vec::new(),
    }
}

/// Configures private tailnet-only HTTPS serving on `https_port -> http://127.0.0.1:<local_port>`
/// and verifies that Tailscale Funnel (public internet exposure) is NOT enabled for that port.
pub fn enable_tailscale_serve(
    https_port: u16,
    local_port: u16,
    stop: &RunStop,
) -> Result<TailscaleServeInfo, AgentError> {
    if https_port == 0 || local_port == 0 {
        return Err(AgentError::InvalidInput("ports must be non-zero".into()));
    }
    let status = probe_tailscale(stop);
    if !status.running {
        return Err(AgentError::InvalidInput(
            "Tailscale is not running on this machine".into(),
        ));
    }
    let dns_name = status.self_dns_name.ok_or_else(|| {
        AgentError::InvalidInput(
            "Tailscale MagicDNS is not enabled (required for tailscale serve HTTPS)".into(),
        )
    })?;
    let bin = find_working_tailscale(stop)
        .ok_or_else(|| AgentError::InvalidInput("Tailscale CLI not found or unreachable".into()))?;

    let https_arg = format!("--https={https_port}");
    let target = format!("http://127.0.0.1:{local_port}");
    run_tailscale_argv(&bin, &["serve", "--bg", &https_arg, &target], stop)?;

    // Fail closed: verify `tailscale serve status --json` succeeds and reports Funnel inactive.
    let funnel_active = match run_tailscale_argv(&bin, &["serve", "status", "--json"], stop) {
        Ok(serve_json) => {
            parse_tailscale_serve_status_json(&serve_json, https_port).unwrap_or(true)
        }
        Err(_) => true,
    };
    if funnel_active {
        let _ = disable_tailscale_serve(https_port, stop);
        return Err(AgentError::PolicyDenied {
            reason: "Tailscale Funnel safety verification failed; rolled back serve port".into(),
        });
    }

    Ok(TailscaleServeInfo {
        https_url: format!("https://{dns_name}:{https_port}"),
        https_port,
        local_port,
        funnel_enabled: false,
    })
}

/// Tears down ONLY Flash's dedicated Tailscale Serve port (`--https=<port> off`), never calling
/// `tailscale serve reset` so other user services on the tailnet remain untouched.
pub fn disable_tailscale_serve(https_port: u16, stop: &RunStop) -> Result<(), AgentError> {
    if https_port == 0 {
        return Ok(());
    }
    let Some(bin) = find_working_tailscale(stop) else {
        return Ok(());
    };
    let https_arg = format!("--https={https_port}");
    let _ = run_tailscale_argv(&bin, &["serve", &https_arg, "off"], stop);
    Ok(())
}

/// Parses `tailscale status --json` defensively (handles nullable `Peer`/`CertDomains`/`TailscaleIPs`).
pub fn parse_tailscale_status_json(raw: &str) -> Result<TailscaleStatus, AgentError> {
    let v: Value = serde_json::from_str(raw)
        .map_err(|_| AgentError::InvalidInput("invalid tailscale status JSON".into()))?;
    let running = v.get("BackendState").and_then(Value::as_str) == Some("Running");
    let self_obj = v.get("Self");
    let self_ipv4 = self_obj.and_then(extract_cgnat_ipv4);
    let self_dns_name = self_obj.and_then(extract_trimmed_dns);
    let cert_domains = v
        .get("CertDomains")
        .and_then(Value::as_array)
        .map_or_default(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim_end_matches('.').to_owned())
                .filter(|s| !s.is_empty())
                .collect()
        });

    let mut peers = Vec::new();
    if let Some(peer_map) = v.get("Peer").and_then(Value::as_object) {
        for peer_val in peer_map.values() {
            let hostname = peer_val
                .get("HostName")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_owned();
            if hostname.is_empty() {
                continue;
            }
            let dns_name = extract_trimmed_dns(peer_val);
            let os = peer_val
                .get("OS")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .trim()
                .to_owned();
            let ipv4 = extract_cgnat_ipv4(peer_val);
            let online = peer_val
                .get("Online")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            peers.push(TailscalePeer {
                hostname,
                dns_name,
                os,
                ipv4,
                online,
            });
        }
    }
    peers.sort_by(|a, b| {
        b.online
            .cmp(&a.online)
            .then_with(|| a.hostname.to_lowercase().cmp(&b.hostname.to_lowercase()))
    });

    Ok(TailscaleStatus {
        cli_found: true,
        running,
        self_ipv4,
        self_dns_name,
        cert_domains,
        peers,
    })
}

/// Returns `Ok(true)` if `tailscale serve status --json` shows `AllowFunnel` enabled for `port`.
pub fn parse_tailscale_serve_status_json(raw: &str, port: u16) -> Result<bool, AgentError> {
    let v: Value = serde_json::from_str(raw)
        .map_err(|_| AgentError::InvalidInput("invalid tailscale serve status JSON".into()))?;
    let port_suffix = format!(":{port}");
    let Some(funnel_map) = v.get("AllowFunnel").and_then(Value::as_object) else {
        return Ok(false);
    };
    for (host_port, enabled) in funnel_map {
        if host_port.ends_with(&port_suffix) && enabled.as_bool().unwrap_or(false) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Extracts a `https://<slug>.trycloudflare.com` quick-tunnel URL from either the JSON
/// `/quicktunnel` metrics response or a `cloudflared` stderr log line.
#[must_use]
pub fn parse_quicktunnel_url(text: &str) -> Option<String> {
    // 1. JSON metrics format: {"hostname":"foo-bar.trycloudflare.com"}
    if let Ok(v) = serde_json::from_str::<Value>(text)
        && let Some(host) = v.get("hostname").and_then(Value::as_str)
    {
        let clean = host.trim().trim_end_matches('/');
        if is_valid_trycloudflare_host(clean) {
            return Some(format!("https://{clean}"));
        }
    }
    // 2. Stderr log line scan for `https://<host>.trycloudflare.com`
    let mut rest = text;
    while let Some(idx) = rest.find("https://") {
        let candidate = &rest[idx + 8..];
        let end = candidate
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '.'))
            .unwrap_or(candidate.len());
        let host = &candidate[..end];
        if is_valid_trycloudflare_host(host) {
            return Some(format!("https://{host}"));
        }
        rest = &candidate[end..];
    }
    None
}

fn is_valid_trycloudflare_host(host: &str) -> bool {
    let Some(sub) = host.strip_suffix(".trycloudflare.com") else {
        return false;
    };
    !sub.is_empty()
        && sub.len() <= 80
        && sub.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Managed ephemeral `cloudflared` quick tunnel (`https://*.trycloudflare.com -> 127.0.0.1:<port>`).
///
/// Terminates the entire `cloudflared` process tree on `Drop`.
pub struct ManagedQuickTunnel {
    public_url: String,
    child: Option<Child>,
    tree: Option<ProcessTree>,
    stderr_thread: Option<JoinHandle<()>>,
}

impl ManagedQuickTunnel {
    /// Starts a managed `cloudflared` quick tunnel proxying `http://127.0.0.1:<local_port>`.
    pub fn start(local_port: u16, prefer_http2: bool) -> Result<Self, AgentError> {
        let bin = find_cloudflared_binary().ok_or_else(|| {
            AgentError::InvalidInput("cloudflared binary not found on this machine".into())
        })?;
        // Pick an ephemeral loopback metrics port for deterministic `/quicktunnel` discovery.
        let metrics_port = TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .map(|a| a.port())
            .map_err(|_| AgentError::InvalidInput("failed to allocate metrics port".into()))?;

        let mut cmd = Command::new(bin);
        cmd.arg("tunnel")
            .arg("--no-autoupdate")
            .arg("--metrics")
            .arg(format!("127.0.0.1:{metrics_port}"))
            .arg("--url")
            .arg(format!("http://127.0.0.1:{local_port}"));
        if prefer_http2 {
            cmd.arg("--protocol").arg("http2");
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .env_clear()
            .envs(scrub_child_env(std::env::vars_os()));

        let (mut child, tree) = spawn_contained(&mut cmd).map_err(|_| {
            AgentError::InvalidInput("failed to launch cloudflared quick tunnel".into())
        })?;

        let discovered_from_stderr: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let stderr_slot = Arc::clone(&discovered_from_stderr);
        let stderr_thread = child.stderr.take().map(|stderr| {
            thread::Builder::new()
                .name("flash-cloudflared-stderr".into())
                .spawn(move || {
                    let reader = BufReader::new(stderr);
                    for line in reader.lines().map_while(Result::ok) {
                        if let Some(url) = parse_quicktunnel_url(&line) {
                            let mut guard = stderr_slot
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            if guard.is_none() {
                                *guard = Some(url);
                            }
                        }
                    }
                })
                .ok()
        });

        let metrics_url = format!("http://127.0.0.1:{metrics_port}/quicktunnel");
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(2)))
            .proxy(None)
            .build()
            .new_agent();

        let deadline = Instant::now() + QUICKTUNNEL_STARTUP_TIMEOUT;
        let mut found: Option<String> = None;
        while Instant::now() < deadline {
            if let Ok(Some(_)) = child.try_wait() {
                break;
            }
            if let Ok(mut resp) = agent.get(&metrics_url).call()
                && let Ok(body) = resp.body_mut().read_to_string()
                && let Some(url) = parse_quicktunnel_url(&body)
            {
                found = Some(url);
                break;
            }
            if let Some(url) = discovered_from_stderr
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
            {
                found = Some(url);
                break;
            }
            thread::sleep(Duration::from_millis(200));
        }

        if let Some(public_url) = found {
            Ok(Self {
                public_url,
                child: Some(child),
                tree: Some(tree),
                stderr_thread: stderr_thread.flatten(),
            })
        } else {
            let _ = tree.kill_tree();
            let _ = child.kill();
            let _ = child.wait();
            if let Some(h) = stderr_thread.flatten() {
                let _ = h.join();
            }
            Err(AgentError::InvalidInput(
                "cloudflared quick tunnel did not report a public URL in time".into(),
            ))
        }
    }

    /// Public `https://<slug>.trycloudflare.com` endpoint URL.
    #[must_use]
    pub fn public_url(&self) -> &str {
        &self.public_url
    }
}

impl Drop for ManagedQuickTunnel {
    fn drop(&mut self) {
        if let Some(tree) = self.tree.take() {
            let _ = tree.kill_tree();
        }
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(h) = self.stderr_thread.take() {
            let _ = h.join();
        }
    }
}

fn find_working_tailscale(stop: &RunStop) -> Option<PathBuf> {
    find_tailscale_candidates()
        .into_iter()
        .find(|bin| run_tailscale_argv(bin, &["status", "--json"], stop).is_ok())
}

fn run_tailscale_argv(bin: &Path, args: &[&str], stop: &RunStop) -> Result<String, AgentError> {
    let spec = RunSpec {
        program: bin.to_path_buf(),
        args: args.iter().map(OsString::from).collect(),
        cwd: None,
        env_add: Vec::new(),
        env_secret: Vec::new(),
        env_remove: scrubbed_env_keys_from_current(),
        deadline: TAILSCALE_TIMEOUT,
        capture: Some(Capture::plain(TAILSCALE_OUTPUT_CAP, false)),
        purpose: "flash-agents-tailscale",
        is_secret: false,
    };
    let result = run_program(&spec, stop);
    match result.outcome {
        RunOutcome::Exited(0) => Ok(String::from_utf8_lossy(&result.output).into_owned()),
        _ => Err(AgentError::InvalidInput(
            "tailscale CLI command failed".into(),
        )),
    }
}

fn extract_cgnat_ipv4(obj: &Value) -> Option<String> {
    let arr = obj.get("TailscaleIPs")?.as_array()?;
    for item in arr {
        if let Some(s) = item.as_str()
            && let Ok(ip) = s.trim().parse::<Ipv4Addr>()
            && is_cgnat_ipv4(ip)
        {
            return Some(ip.to_string());
        }
    }
    None
}

fn extract_trimmed_dns(obj: &Value) -> Option<String> {
    let s = obj.get("DNSName")?.as_str()?.trim().trim_end_matches('.');
    if s.is_empty() {
        None
    } else {
        Some(s.to_owned())
    }
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}
