//! Proxy settings parsing, bypass matching, and per-request proxy selection.

use std::net::{IpAddr, Ipv4Addr};

/// Maximum UTF-8 byte length accepted from the OS proxy reader callback.
pub const PROXY_TEXT_BYTES: usize = 8 * 1024;

/// A validated HTTP CONNECT proxy endpoint (`host:port`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProxyEndpoint {
    /// Lowercased host name or bare IP literal (without IPv6 brackets).
    pub host: String,
    /// TCP port in `1..=65535`.
    pub port: u16,
}

impl ProxyEndpoint {
    /// Formats the endpoint as `host:port` (wrapping IPv6 literals in brackets).
    #[must_use]
    pub fn authority(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    /// Formats the endpoint as an `http://` proxy URL for `ureq::Proxy`.
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://{}", self.authority())
    }
}

/// User-configured `[network] proxy` setting.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ProxySetting {
    /// Use the operating system's HTTPS proxy and bypass settings.
    #[default]
    System,
    /// Always connect directly.
    Off,
    /// Route every non-loopback request through this fixed HTTP CONNECT proxy.
    Manual(ProxyEndpoint),
}

/// Effective proxy choice for one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProxyChoice {
    /// Connect directly to the target host.
    Direct {
        /// True when the OS only reports automatic configuration (PAC / WPAD) with no static proxy,
        /// so a transport failure can be reported as unsupported automatic proxy configuration.
        auto_only: bool,
    },
    /// Connect through the given HTTP CONNECT proxy.
    Proxy(ProxyEndpoint),
}

impl Default for ProxyChoice {
    fn default() -> Self {
        Self::Direct { auto_only: false }
    }
}

/// Parsed OS proxy settings text (plain `key=value` lines from the host callback).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProxySettings {
    /// Configured static HTTPS proxy, if any.
    pub https: Option<ProxyEndpoint>,
    /// Bypass patterns (host names, wildcards, IPv4 prefixes, IPv4 CIDRs, `<local>`).
    pub bypass: Vec<BypassRule>,
    /// True when simple host names (without a dot) bypass the proxy.
    pub bypass_simple: bool,
    /// True when automatic proxy configuration (PAC or WPAD) is enabled in the OS.
    pub auto: bool,
}

/// One parsed bypass entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BypassRule {
    /// `*` — bypass everything.
    All,
    /// `<local>` — bypass host names without a dot.
    Local,
    /// Exact lowercased host name (`example.com`).
    Exact(String),
    /// Domain suffix (`*.example.com` or `.example.com`), stored as `"example.com"`.
    Suffix(String),
    /// IPv4 leading-octet wildcard (`10.*`, `192.168.*`).
    Ipv4Prefix(Vec<u8>),
    /// IPv4 CIDR (`10.0.0.0/8`, `169.254/16`).
    Ipv4Cidr { network: u32, mask: u32 },
}

/// Validates and parses the `[network] proxy` setting value.
///
/// Accepts `"system"`, `"off"`, or `"http://host:port"` (no userinfo, path, query, or fragment).
pub fn parse_network_proxy_setting(raw: &str) -> Result<ProxySetting, &'static str> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("system") {
        return Ok(ProxySetting::System);
    }
    if trimmed.eq_ignore_ascii_case("off") {
        return Ok(ProxySetting::Off);
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err("expected \"system\", \"off\", or \"http://host:port\"");
    };
    if !scheme.eq_ignore_ascii_case("http") {
        return Err("proxy scheme must be http");
    }
    if rest.contains('@') {
        return Err("proxy passwords are not supported");
    }
    if rest.contains(['/', '?', '#']) {
        return Err("proxy must not contain a path, query, or fragment");
    }
    let endpoint =
        parse_host_port(rest).ok_or("proxy must be http://host:port with a valid port")?;
    Ok(ProxySetting::Manual(endpoint))
}

impl ProxySettings {
    /// Parses the OS proxy text (`key=value` lines).
    ///
    /// Returns `(settings, had_invalid)` so callers can log invalid settings once without logging
    /// any host, port, or bypass entry.
    #[must_use]
    pub fn parse(text: &str) -> (Self, bool) {
        if text.len() > PROXY_TEXT_BYTES {
            return (Self::default(), true);
        }
        let mut out = Self::default();
        let mut had_invalid = false;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, val)) = line.split_once('=') else {
                continue;
            };
            let val = val.trim();
            match key.trim() {
                "https" => match parse_host_port(val) {
                    Some(ep) => out.https = Some(ep),
                    None => had_invalid = true,
                },
                "proxy" => match parse_windows_proxy_list(val) {
                    WindowsProxyParse::Found(ep) => out.https = Some(ep),
                    WindowsProxyParse::NoHttps => {}
                    WindowsProxyParse::Invalid => had_invalid = true,
                },
                "bypass" => {
                    for entry in val.split(';') {
                        if let Some(rule) = parse_bypass_rule(entry) {
                            out.bypass.push(rule);
                        }
                    }
                }
                "bypass_simple" => {
                    out.bypass_simple = val == "1";
                }
                "auto" => {
                    out.auto = val == "1";
                }
                _ => {}
            }
        }
        (out, had_invalid)
    }

    /// Chooses whether a request to `target_host` goes direct or through a proxy.
    #[must_use]
    pub fn choice(&self, target_host: &str) -> ProxyChoice {
        let host = normalize_host(target_host);
        if is_loopback_host(&host) {
            return ProxyChoice::Direct { auto_only: false };
        }
        if let Some(endpoint) = &self.https {
            if self.is_bypassed(&host) {
                return ProxyChoice::Direct { auto_only: false };
            }
            return ProxyChoice::Proxy(endpoint.clone());
        }
        ProxyChoice::Direct {
            auto_only: self.auto,
        }
    }

    fn is_bypassed(&self, host: &str) -> bool {
        if self.bypass_simple && is_simple_hostname(host) {
            return true;
        }
        let ip = host.parse::<IpAddr>().ok();
        for rule in &self.bypass {
            if rule.matches(host, ip) {
                return true;
            }
        }
        false
    }
}

/// Computes the effective [`ProxyChoice`] from the user's `[network] proxy` setting and the OS
/// proxy settings for `target_host`.
#[must_use]
pub fn resolve_proxy_choice(
    setting: &ProxySetting,
    os_settings: Option<&ProxySettings>,
    target_host: &str,
) -> ProxyChoice {
    let host = normalize_host(target_host);
    if is_loopback_host(&host) {
        return ProxyChoice::Direct { auto_only: false };
    }
    match setting {
        ProxySetting::Off => ProxyChoice::Direct { auto_only: false },
        ProxySetting::Manual(endpoint) => ProxyChoice::Proxy(endpoint.clone()),
        ProxySetting::System => os_settings.map_or_default(|s| s.choice(&host)),
    }
}

/// Returns true if `host` is a loopback name or address (`localhost`, `127.0.0.0/8`, `::1`).
#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    let normalized = normalize_host(host);
    if normalized == "localhost" {
        return true;
    }
    match normalized.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => v4.is_loopback(),
        Ok(IpAddr::V6(v6)) => v6.is_loopback(),
        Err(_) => false,
    }
}

fn normalize_host(host: &str) -> String {
    let trimmed = host.trim().trim_end_matches('.');
    let unbracketed = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    unbracketed.to_ascii_lowercase()
}

fn is_simple_hostname(host: &str) -> bool {
    !host.is_empty() && !host.contains('.') && !host.contains(':')
}

enum WindowsProxyParse {
    Found(ProxyEndpoint),
    NoHttps,
    Invalid,
}

fn parse_windows_proxy_list(raw: &str) -> WindowsProxyParse {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return WindowsProxyParse::NoHttps;
    }
    if !trimmed.contains('=') {
        return match parse_host_port(trimmed) {
            Some(ep) => WindowsProxyParse::Found(ep),
            None => WindowsProxyParse::Invalid,
        };
    }
    for part in trimmed.split(';') {
        let part = part.trim();
        let Some((scheme, target)) = part.split_once('=') else {
            continue;
        };
        if scheme.trim().eq_ignore_ascii_case("https") {
            return match parse_host_port(target.trim()) {
                Some(ep) => WindowsProxyParse::Found(ep),
                None => WindowsProxyParse::Invalid,
            };
        }
    }
    WindowsProxyParse::NoHttps
}

/// Parses `host:port` (or `[ipv6]:port`) with a non-empty host and a port in `1..=65535`.
pub(crate) fn parse_host_port(raw: &str) -> Option<ProxyEndpoint> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    let (host, port_str) = if let Some(rest) = trimmed.strip_prefix('[') {
        let (ipv6, after) = rest.split_once(']')?;
        let port_str = after.strip_prefix(':')?;
        if ipv6.parse::<std::net::Ipv6Addr>().is_err() {
            return None;
        }
        (ipv6, port_str)
    } else {
        let (h, p) = trimmed.rsplit_once(':')?;
        if h.contains(':') {
            return None;
        }
        (h, p)
    };
    if host.is_empty() || !is_valid_host_chars(host) {
        return None;
    }
    let port: u16 = port_str.parse().ok()?;
    if port == 0 {
        return None;
    }
    Some(ProxyEndpoint {
        host: host.to_ascii_lowercase(),
        port,
    })
}

fn is_valid_host_chars(host: &str) -> bool {
    host.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b':'))
}

fn parse_bypass_rule(raw: &str) -> Option<BypassRule> {
    let entry = raw.trim().to_ascii_lowercase();
    if entry.is_empty() {
        return None;
    }
    if entry == "*" {
        return Some(BypassRule::All);
    }
    if entry == "<local>" {
        return Some(BypassRule::Local);
    }
    if let Some((ip_part, prefix_part)) = entry.split_once('/') {
        return parse_ipv4_cidr(ip_part, prefix_part);
    }
    if let Some(prefix) = entry.strip_suffix(".*")
        && let Some(octets) = parse_ipv4_prefix(prefix)
    {
        return Some(BypassRule::Ipv4Prefix(octets));
    }
    if let Some(suffix) = entry.strip_prefix("*.") {
        let cleaned = suffix.trim_end_matches('.');
        return (!cleaned.is_empty()).then(|| BypassRule::Suffix(cleaned.to_owned()));
    }
    if let Some(suffix) = entry.strip_prefix('.') {
        let cleaned = suffix.trim_end_matches('.');
        return (!cleaned.is_empty()).then(|| BypassRule::Suffix(cleaned.to_owned()));
    }
    let exact = normalize_host(&entry);
    (!exact.is_empty()).then_some(BypassRule::Exact(exact))
}

fn parse_ipv4_prefix(prefix: &str) -> Option<Vec<u8>> {
    let parts: Vec<&str> = prefix.split('.').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let mut octets = Vec::with_capacity(parts.len());
    for p in parts {
        octets.push(p.parse::<u8>().ok()?);
    }
    Some(octets)
}

fn parse_ipv4_cidr(ip_part: &str, prefix_part: &str) -> Option<BypassRule> {
    let bits: u32 = prefix_part.parse().ok()?;
    if bits > 32 {
        return None;
    }
    let parts: Vec<&str> = ip_part.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    let mut octets = [0u8; 4];
    for (idx, p) in parts.iter().enumerate() {
        octets[idx] = p.parse::<u8>().ok()?;
    }
    let addr = u32::from(Ipv4Addr::from(octets));
    let mask = if bits == 0 { 0 } else { !0u32 << (32 - bits) };
    Some(BypassRule::Ipv4Cidr {
        network: addr & mask,
        mask,
    })
}

impl BypassRule {
    fn matches(&self, host: &str, ip: Option<IpAddr>) -> bool {
        match self {
            Self::All => true,
            Self::Local => is_simple_hostname(host),
            Self::Exact(expected) => host == expected,
            Self::Suffix(suffix) => {
                host.len() > suffix.len()
                    && host.ends_with(suffix.as_str())
                    && host.as_bytes()[host.len() - suffix.len() - 1] == b'.'
            }
            Self::Ipv4Prefix(prefix) => {
                let Some(IpAddr::V4(v4)) = ip else {
                    return false;
                };
                v4.octets().starts_with(prefix)
            }
            Self::Ipv4Cidr { network, mask } => {
                let Some(IpAddr::V4(v4)) = ip else {
                    return false;
                };
                (u32::from(v4) & mask) == *network
            }
        }
    }
}
