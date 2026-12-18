//! Endpoint URL validation, post-DNS SSRF filtering, and `ureq 3.5.2` agent builders for remote
//! Flash Sparks peers.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, DefaultConnector, NextTimeout, Transport,
};

use crate::AgentError;
use crate::remote::discovery::is_cgnat_ipv4;

pub(super) const RPC_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub(super) const RPC_TOTAL_TIMEOUT: Duration = Duration::from_secs(30);
pub(super) const SSE_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
pub(super) const SSE_POLL_READ_TIMEOUT: Duration = Duration::from_millis(500);

/// Validates a remote Sparks endpoint URL and blocks unsafe schemes, authority smuggling, IMDS,
/// link-local, and multicast targets.
///
/// - `https://` is permitted for any non-link-local/non-multicast/non-IMDS host.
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
        || rest.contains('\\')
        || rest.contains('%')
        || rest
            .bytes()
            .any(|b| b <= 0x20 || b == 0x7f || b.is_ascii_control())
    {
        return Err(AgentError::InvalidInput(
            "endpoint URL contains forbidden characters, credentials, query, or fragment".into(),
        ));
    }
    let authority = rest.split('/').next().unwrap_or("");
    let host = parse_authority_host(authority)?;
    let lower = host.to_ascii_lowercase();
    let lower_no_dot = lower.trim_end_matches('.');

    if let Ok(ip) = lower_no_dot.parse::<IpAddr>() {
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
    } else {
        if is_obfuscated_ip_host(lower_no_dot) {
            return Err(AgentError::PolicyDenied {
                reason: "obfuscated numeric IP hostnames are rejected".into(),
            });
        }
        if !is_https && lower_no_dot != "localhost" && !lower_no_dot.ends_with(".ts.net") {
            return Err(AgentError::PolicyDenied {
                reason: "public hostnames must use https://".into(),
            });
        }
    }
    Ok(trimmed.to_owned())
}

#[derive(Debug)]
struct RemoteAddressDenied;

impl fmt::Display for RemoteAddressDenied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("resolved remote peer IP violates Flash Sparks network policy")
    }
}

impl std::error::Error for RemoteAddressDenied {}

#[derive(Debug, Default)]
struct RemotePeerResolver {
    inner: DefaultResolver,
}

impl Resolver for RemotePeerResolver {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let addrs = self.inner.resolve(uri, config, timeout)?;
        if addrs.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        let is_https = uri.scheme_str() == Some("https");
        for addr in &addrs {
            let ip = addr.ip();
            if is_blocked_ip(ip) || (!is_https && !is_private_or_tailscale_ip(ip)) {
                return Err(ureq::Error::Other(Box::new(RemoteAddressDenied)));
            }
        }
        Ok(addrs)
    }
}

pub(super) fn build_rpc_agent(endpoint_url: &str) -> ureq::Agent {
    let mut cfg = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(RPC_CONNECT_TIMEOUT))
        .timeout_global(Some(RPC_TOTAL_TIMEOUT));
    if bypass_proxy_for_url(endpoint_url) {
        cfg = cfg.proxy(None);
    }
    ureq::Agent::with_parts(
        cfg.build(),
        DefaultConnector::default(),
        RemotePeerResolver::default(),
    )
}

#[derive(Debug)]
struct SseBodyPollTransport {
    inner: Box<dyn Transport>,
    in_body: Arc<AtomicBool>,
}

impl Transport for SseBodyPollTransport {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.inner.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), ureq::Error> {
        self.inner.transmit_output(amount, timeout)
    }

    fn await_input(&mut self, mut timeout: NextTimeout) -> Result<bool, ureq::Error> {
        if self.in_body.load(Ordering::Acquire) {
            timeout.per_read = Some(SSE_POLL_READ_TIMEOUT.into());
        }
        self.inner.await_input(timeout)
    }

    fn is_open(&mut self) -> bool {
        self.inner.is_open()
    }

    fn is_tls(&self) -> bool {
        self.inner.is_tls()
    }
}

#[derive(Debug)]
struct SseBodyPollConnector {
    inner: DefaultConnector,
    in_body: Arc<AtomicBool>,
}

impl Connector<()> for SseBodyPollConnector {
    type Out = SseBodyPollTransport;

    fn connect(
        &self,
        details: &ConnectionDetails,
        chained: Option<()>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        let Some(transport) = self.inner.connect(details, chained)? else {
            return Ok(None);
        };
        Ok(Some(SseBodyPollTransport {
            inner: transport.boxed(),
            in_body: Arc::clone(&self.in_body),
        }))
    }
}

pub(super) fn build_sse_agent(endpoint_url: &str, in_body: Arc<AtomicBool>) -> ureq::Agent {
    let mut cfg = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(None)
        .timeout_connect(Some(SSE_CONNECT_TIMEOUT))
        .timeout_send_request(Some(SSE_CONNECT_TIMEOUT))
        .timeout_recv_response(Some(SSE_CONNECT_TIMEOUT));
    if bypass_proxy_for_url(endpoint_url) {
        cfg = cfg.proxy(None);
    }
    ureq::Agent::with_parts(
        cfg.build(),
        SseBodyPollConnector {
            inner: DefaultConnector::default(),
            in_body,
        },
        RemotePeerResolver::default(),
    )
}

fn bypass_proxy_for_url(endpoint_url: &str) -> bool {
    let rest = endpoint_url
        .strip_prefix("https://")
        .or_else(|| endpoint_url.strip_prefix("http://"))
        .unwrap_or(endpoint_url);
    let authority = rest.split('/').next().unwrap_or("");
    let Ok(host) = parse_authority_host(authority) else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    let clean = lower.trim_end_matches('.');
    if clean == "localhost" || clean.ends_with(".ts.net") {
        return true;
    }
    clean
        .parse::<IpAddr>()
        .is_ok_and(is_private_or_tailscale_ip)
}

fn parse_authority_host(authority: &str) -> Result<&str, AgentError> {
    if authority.is_empty() {
        return Err(AgentError::InvalidInput("endpoint URL missing host".into()));
    }
    if let Some(rest) = authority.strip_prefix('[') {
        let (ip_str, after) = rest
            .split_once(']')
            .ok_or_else(|| AgentError::InvalidInput("unclosed IPv6 host bracket".into()))?;
        if ip_str.parse::<Ipv6Addr>().is_err() {
            return Err(AgentError::InvalidInput("invalid IPv6 host literal".into()));
        }
        if !after.is_empty() {
            let port_str = after.strip_prefix(':').ok_or_else(|| {
                AgentError::InvalidInput("unexpected trailing characters after IPv6 literal".into())
            })?;
            parse_valid_port(port_str)?;
        }
        return Ok(ip_str);
    }
    if authority.contains('[') || authority.contains(']') {
        return Err(AgentError::InvalidInput(
            "unexpected bracket in endpoint authority".into(),
        ));
    }
    let (host, port_opt) = match authority.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    if host.is_empty() {
        return Err(AgentError::InvalidInput("endpoint URL missing host".into()));
    }
    if let Some(port_str) = port_opt {
        parse_valid_port(port_str)?;
    }
    Ok(host)
}

fn parse_valid_port(port_str: &str) -> Result<u16, AgentError> {
    let port: u16 = port_str
        .parse()
        .map_err(|_| AgentError::InvalidInput("invalid endpoint port".into()))?;
    if port == 0 {
        return Err(AgentError::InvalidInput(
            "endpoint port must be non-zero".into(),
        ));
    }
    Ok(port)
}

fn is_obfuscated_ip_host(host: &str) -> bool {
    if host.is_empty() {
        return false;
    }
    // Single integer IPv4 (e.g. `2852039166`) or hex IPv4 (`0xa9fea9fe`).
    if host.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    if let Some(hex) = host.strip_prefix("0x")
        && !hex.is_empty()
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return true;
    }
    // Dotted numeric forms with octal/hex components (e.g. `0251.0376.0251.0376`, `0xa9.254.169.254`).
    let parts: Vec<&str> = host.split('.').collect();
    (2..=4).contains(&parts.len())
        && parts.iter().all(|p| {
            !p.is_empty()
                && (p.bytes().all(|b| b.is_ascii_digit())
                    || p.strip_prefix("0x")
                        .is_some_and(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit())))
        })
}

pub(super) fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_link_local()
                || v4.is_multicast()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4 == Ipv4Addr::new(169, 254, 169, 254)
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_blocked_ip(IpAddr::V4(mapped));
            }
            let seg = v6.segments();
            // AWS EC2 IPv6 IMDS (`fd00:ec2::254`).
            let is_aws_imds_v6 = seg == [0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254];
            is_aws_imds_v6
                || v6.is_multicast()
                || v6.is_unspecified()
                || ((seg[0] & 0xffc0) == 0xfe80)
        }
    }
}

pub(super) fn is_private_or_tailscale_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || is_cgnat_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_private_or_tailscale_ip(IpAddr::V4(mapped));
            }
            if is_blocked_ip(IpAddr::V6(v6)) {
                return false;
            }
            v6.is_loopback() || is_tailscale_ipv6(v6) || is_ula_ipv6(v6)
        }
    }
}

const fn is_tailscale_ipv6(v6: Ipv6Addr) -> bool {
    let seg = v6.segments();
    seg[0] == 0xfd7a && seg[1] == 0x115c && seg[2] == 0xa1e0
}

const fn is_ula_ipv6(v6: Ipv6Addr) -> bool {
    (v6.segments()[0] & 0xfe00) == 0xfc00
}
