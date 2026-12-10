//! Web panel URL classification and IP reachability predicates.
//!
//! Pure functions over strings and `std::net` addresses, shared between plugin wire validation
//! and `flash-http`. No I/O and no threads live here.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::limits::URL_BYTES;

/// Returns true only when `ip` is globally reachable.
#[must_use]
pub fn is_globally_reachable(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_globally_reachable_v4(v4),
        IpAddr::V6(v6) => is_globally_reachable_v6(v6),
    }
}

/// IPv4 deny-list matching the IANA IPv4 Special-Purpose Address Registry: every block whose
/// Globally Reachable flag is False or N/A, plus multicast and `0.0.0.0/8`.
#[must_use]
pub fn is_globally_reachable_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    // 0.0.0.0/8 ("This network")
    if a == 0 {
        return false;
    }
    // 10.0.0.0/8 (Private-Use)
    if a == 10 {
        return false;
    }
    // 100.64.0.0/10 (Shared Address Space / CGNAT)
    if a == 100 && (64..=127).contains(&b) {
        return false;
    }
    // 127.0.0.0/8 (Loopback)
    if a == 127 {
        return false;
    }
    // 169.254.0.0/16 (Link Local / Cloud Metadata)
    if a == 169 && b == 254 {
        return false;
    }
    // 172.16.0.0/12 (Private-Use)
    if a == 172 && (16..=31).contains(&b) {
        return false;
    }
    // 192.0.0.0/24 (IETF Protocol Assignments), 192.0.2.0/24 (TEST-NET-1)
    if a == 192 && b == 0 && (c == 0 || c == 2) {
        return false;
    }
    // 192.88.99.0/24 (Deprecated 6to4 Relay Anycast)
    if a == 192 && b == 88 && c == 99 {
        return false;
    }
    // 192.168.0.0/16 (Private-Use)
    if a == 192 && b == 168 {
        return false;
    }
    // 198.18.0.0/15 (Benchmarking)
    if a == 198 && (b == 18 || b == 19) {
        return false;
    }
    // 198.51.100.0/24 (TEST-NET-2)
    if a == 198 && b == 51 && c == 100 {
        return false;
    }
    // 203.0.113.0/24 (TEST-NET-3)
    if a == 203 && b == 0 && c == 113 {
        return false;
    }
    // 224.0.0.0/4 (Multicast) and 240.0.0.0/4 (Reserved + Limited Broadcast 255.255.255.255/32)
    if a >= 224 {
        return false;
    }
    true
}

/// IPv6 allow-list: only `2000::/3` Global Unicast minus its non-globally-reachable special-purpose
/// blocks (`2001::/23`, `2001:db8::/32`, `2002::/16`, `3fff::/20`), plus IPv4-mapped
/// `::ffff:0:0/96` and NAT64 well-known `64:ff9b::/96` judged by their embedded IPv4 address.
#[must_use]
pub fn is_globally_reachable_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    // IPv4-mapped ::ffff:0:0/96
    if s[0..5] == [0, 0, 0, 0, 0] && s[5] == 0xffff {
        let v4 = Ipv4Addr::new(
            (s[6] >> 8) as u8,
            (s[6] & 0xFF) as u8,
            (s[7] >> 8) as u8,
            (s[7] & 0xFF) as u8,
        );
        return is_globally_reachable_v4(v4);
    }
    // NAT64 well-known prefix 64:ff9b::/96 (RFC 6052)
    if s[0] == 0x0064 && s[1] == 0xff9b && s[2..6] == [0, 0, 0, 0] {
        let v4 = Ipv4Addr::new(
            (s[6] >> 8) as u8,
            (s[6] & 0xFF) as u8,
            (s[7] >> 8) as u8,
            (s[7] & 0xFF) as u8,
        );
        return is_globally_reachable_v4(v4);
    }
    // Must lie in 2000::/3 Global Unicast.
    if (s[0] & 0xE000) != 0x2000 {
        return false;
    }
    // 2001::/23 (IETF protocol assignments including Teredo 2001::/32)
    if s[0] == 0x2001 && s[1] < 0x0200 {
        return false;
    }
    // 2001:db8::/32 (Documentation)
    if s[0] == 0x2001 && s[1] == 0x0db8 {
        return false;
    }
    // 2002::/16 (6to4)
    if s[0] == 0x2002 {
        return false;
    }
    // 3fff::/20 (Documentation, RFC 9637)
    if s[0] == 0x3fff && s[1] < 0x1000 {
        return false;
    }
    true
}

/// Returns true only when `bytes` consists strictly of RFC 3986 URI characters
/// (unreserved, reserved, and valid `%XX` percent-escapes).
#[must_use]
pub fn is_rfc3986_ascii(bytes: &[u8]) -> bool {
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'%' {
            if i + 2 >= bytes.len()
                || !bytes[i + 1].is_ascii_hexdigit()
                || !bytes[i + 2].is_ascii_hexdigit()
            {
                return false;
            }
            i += 3;
            continue;
        }
        if !is_rfc3986_byte(b) {
            return false;
        }
        i += 1;
    }
    true
}

fn is_rfc3986_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'-' | b'.'
                | b'_'
                | b'~'
                | b':'
                | b'/'
                | b'?'
                | b'#'
                | b'['
                | b']'
                | b'@'
                | b'!'
                | b'$'
                | b'&'
                | b'\''
                | b'('
                | b')'
                | b'*'
                | b'+'
                | b','
                | b';'
                | b'='
        )
}

/// Validates one declared host entry (`host` or `*.host`) in `permissions.network`.
#[must_use]
pub fn is_valid_declared_host(entry: &str) -> bool {
    if entry.is_empty() || entry.len() > 253 || !entry.is_ascii() {
        return false;
    }
    let rest = if let Some(stripped) = entry.strip_prefix("*.") {
        stripped
    } else {
        if entry.contains('*') {
            return false;
        }
        entry
    };
    is_valid_hostname(rest, true)
}

/// Validates a hostname (lowercase when `require_lowercase` is true), refusing IP literals,
/// trailing dots, single-label names, and numeric or `0x`-prefixed final labels.
#[must_use]
pub fn is_valid_hostname(host: &str, require_lowercase: bool) -> bool {
    if host.is_empty() || host.len() > 253 || !host.is_ascii() || host.ends_with('.') {
        return false;
    }
    if host.parse::<IpAddr>().is_ok() {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    for label in &labels {
        let bytes = label.as_bytes();
        if bytes.is_empty()
            || bytes.len() > 63
            || bytes[0] == b'-'
            || bytes[bytes.len() - 1] == b'-'
            || !bytes.iter().all(|&b| {
                if require_lowercase {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'
                } else {
                    b.is_ascii_alphanumeric() || b == b'-'
                }
            })
        {
            return false;
        }
    }
    if let Some(last) = labels.last() {
        let lower = last.to_ascii_lowercase();
        if lower.bytes().all(|b| b.is_ascii_digit()) || lower.starts_with("0x") {
            return false;
        }
    }
    true
}

/// Returns true strictly for loopback addresses (`127.0.0.0/8`, `::1`, or IPv4-mapped loopback).
#[must_use]
pub fn is_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return true;
            }
            v4_mapped_v6(v6).is_some_and(|v4| v4.is_loopback())
        }
    }
}

/// Returns true strictly for private RFC1918 IPv4 (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`)
/// and IPv6 ULA (`fc00::/7`), plus IPv4-mapped RFC1918.
///
/// Explicitly returns `false` for cloud metadata / link-local (`169.254.0.0/16`, `fe80::/10`),
/// unspecified (`0.0.0.0/8`, `::`), CGNAT (`100.64.0.0/10`), loopback (`127.0.0.0/8`, `::1`),
/// multicast, reserved, and globally reachable addresses.
#[must_use]
pub fn is_private_lan_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_rfc1918_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v4_mapped_v6(v6) {
                return is_rfc1918_v4(v4);
            }
            // Unique Local Addresses fc00::/7 (first byte 0xfc or 0xfd).
            (v6.segments()[0] & 0xfe00) == 0xfc00
        }
    }
}

fn is_rfc1918_v4(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    a == 10 || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168)
}

fn v4_mapped_v6(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let s = ip.segments();
    if s[0..5] == [0, 0, 0, 0, 0] && s[5] == 0xffff {
        Some(Ipv4Addr::new(
            (s[6] >> 8) as u8,
            (s[6] & 0xFF) as u8,
            (s[7] >> 8) as u8,
            (s[7] & 0xFF) as u8,
        ))
    } else {
        None
    }
}

/// Parses a strict `host:port` local-network endpoint (non-zero port required; IPv6 must be
/// bracketed as `[::1]:3000`). Returns `(lowercased_host_without_brackets, port)`.
#[must_use]
pub fn parse_local_endpoint(entry: &str) -> Option<(String, u16)> {
    if entry.is_empty()
        || entry.len() > 260
        || entry.chars().any(|c| c.is_control() || c.is_whitespace())
        || entry.contains('/')
        || entry.contains('@')
        || entry.contains('*')
        || entry.contains('%')
    {
        return None;
    }
    let (host, port_str) = if let Some(after_open) = entry.strip_prefix('[') {
        let (ipv6, tail) = after_open.split_once(']')?;
        let port_str = tail.strip_prefix(':')?;
        ipv6.parse::<Ipv6Addr>().ok()?;
        (ipv6.to_ascii_lowercase(), port_str)
    } else {
        let (h, p) = entry.rsplit_once(':')?;
        if h.is_empty() || h.contains([':', '[', ']']) {
            return None;
        }
        (h.to_ascii_lowercase(), p)
    };
    if port_str.is_empty()
        || (port_str.len() > 1 && port_str.starts_with('0'))
        || !port_str.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let port: u16 = port_str.parse().ok()?;
    if port == 0 {
        return None;
    }
    Some((host, port))
}

/// Validates a `permissions.localNetwork.loopback` entry (`localhost:<port>`, `127.x.x.x:<port>`,
/// or `[::1]:<port>`).
#[must_use]
pub fn is_valid_loopback_entry(entry: &str) -> bool {
    let Some((host, _port)) = parse_local_endpoint(entry) else {
        return false;
    };
    if host == "localhost" {
        return true;
    }
    host.parse::<IpAddr>().is_ok_and(is_loopback_ip)
}

/// Validates a `permissions.localNetwork.lan` entry (strict RFC1918/ULA IP literal with port, or
/// `<label>.local:<port>` mDNS hostname).
#[must_use]
pub fn is_valid_lan_entry(entry: &str) -> bool {
    let Some((host, _port)) = parse_local_endpoint(entry) else {
        return false;
    };
    if let Ok(ip) = host.parse::<IpAddr>() {
        return is_private_lan_ip(ip);
    }
    is_valid_dot_local_name(&host)
}

fn is_valid_dot_local_name(host: &str) -> bool {
    if host.len() > 253 || !host.as_bytes().ends_with(b".local") || host == ".local" {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    labels.iter().all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

/// Which local-network allowlist (if any) a URL's `(host, effective_port)` matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalTargetMatch {
    /// Matched an entry in `permissions.localNetwork.loopback`.
    Loopback,
    /// Matched an entry in `permissions.localNetwork.lan`.
    Lan,
}

/// Classifies `url` against a plugin's declared `loopback` and `lan` endpoint lists by matching
/// `(lowercased_host, effective_port)`. Pure string check (no DNS).
#[must_use]
pub fn classify_local_target(
    url: &str,
    loopback: &[String],
    lan: &[String],
) -> Option<LocalTargetMatch> {
    if loopback.is_empty() && lan.is_empty() {
        return None;
    }
    let (host, port) = extract_url_host_port(url)?;
    if loopback
        .iter()
        .filter_map(|e| parse_local_endpoint(e))
        .any(|(eh, ep)| eh == host && ep == port)
    {
        return Some(LocalTargetMatch::Loopback);
    }
    if lan
        .iter()
        .filter_map(|e| parse_local_endpoint(e))
        .any(|(eh, ep)| eh == host && ep == port)
    {
        return Some(LocalTargetMatch::Lan);
    }
    None
}

/// Extracts `(lowercased_host_without_brackets, effective_port)` for an `http://` or `https://` URL.
#[must_use]
pub fn extract_url_host_port(url: &str) -> Option<(String, u16)> {
    let without_fragment = url.split('#').next().unwrap_or(url);
    let (scheme, rest) = without_fragment.split_once("://")?;
    let default_port: u16 = if scheme.eq_ignore_ascii_case("http") {
        80
    } else if scheme.eq_ignore_ascii_case("https") {
        443
    } else {
        return None;
    };
    let authority = rest.split(['/', '?']).next()?;
    if authority.is_empty() || authority.contains('@') || authority.contains('%') {
        return None;
    }
    if let Some(after_open) = authority.strip_prefix('[') {
        let (ipv6, tail) = after_open.split_once(']')?;
        ipv6.parse::<Ipv6Addr>().ok()?;
        let port = if let Some(p) = tail.strip_prefix(':') {
            p.parse::<u16>().ok()?
        } else if tail.is_empty() {
            default_port
        } else {
            return None;
        };
        if port == 0 {
            return None;
        }
        return Some((ipv6.to_ascii_lowercase(), port));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().ok()?),
        None => (authority, default_port),
    };
    if host.is_empty() || host.contains([':', '[', ']']) || port == 0 {
        return None;
    }
    Some((host.to_ascii_lowercase(), port))
}

/// Returns true when `host` is a local address allowed over plain `http` in Web Panels:
/// `localhost`, an unqualified name (no dot), a `.local` name, or a non-globally-reachable IP
/// literal.
///
/// Plugin `permissions.localNetwork` never uses this helper; it uses the stricter
/// [`is_loopback_ip`] and [`is_private_lan_ip`] allowlists which exclude link-local / cloud
/// metadata (`169.254.0.0/16`, `fe80::/10`), `0.0.0.0/8`, CGNAT, and multicast.
#[must_use]
pub fn is_local_host(host: &str) -> bool {
    if host.starts_with('[') && host.ends_with(']') {
        let inner = &host[1..host.len() - 1];
        return inner
            .parse::<Ipv6Addr>()
            .is_ok_and(|ip| !is_globally_reachable_v6(ip));
    }
    if let Ok(v4) = host.parse::<Ipv4Addr>() {
        return !is_globally_reachable_v4(v4);
    }
    let trimmed = host.strip_suffix('.').unwrap_or(host);
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.eq_ignore_ascii_case("localhost") {
        return true;
    }
    if !trimmed.contains('.') {
        return true;
    }
    let bytes = trimmed.as_bytes();
    bytes.len() > 6 && bytes[bytes.len() - 6..].eq_ignore_ascii_case(b".local")
}

/// Returns true when `url` satisfies the full panel URL rules (`https://` or local `http://`,
/// and `https://`-only when `is_box` is true), with RFC 3986 characters, no userinfo (`@`), and a
/// valid host.
#[must_use]
pub fn is_panel_url_for(url: &str, is_box: bool) -> bool {
    panel_host_range(url, is_box).is_some()
}

/// Validates `url` against the panel URL policy (`https://` or local `http://`, and `https://`-only
/// when `is_box` is true) without allocating, returning `(is_https, host_offset, host_len)`.
#[must_use]
pub fn panel_host_range(url: &str, is_box: bool) -> Option<(bool, usize, usize)> {
    if url.is_empty() || url.len() > URL_BYTES || !is_rfc3986_ascii(url.as_bytes()) {
        return None;
    }
    let (scheme, rest) = url.split_once(':')?;
    let is_https = if scheme.eq_ignore_ascii_case("https") {
        true
    } else if scheme.eq_ignore_ascii_case("http") {
        false
    } else {
        return None;
    };
    if is_box && !is_https {
        return None;
    }
    let after_slashes = rest.strip_prefix("//")?;
    let authority_end = after_slashes
        .find(['/', '?', '#'])
        .unwrap_or(after_slashes.len());
    let authority = &after_slashes[..authority_end];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port_part) = if authority.starts_with('[') {
        let close = authority.find(']')?;
        let host = &authority[..=close];
        let inner = &authority[1..close];
        if inner.parse::<Ipv6Addr>().is_err() {
            return None;
        }
        let tail = &authority[close + 1..];
        let port = if let Some(p) = tail.strip_prefix(':') {
            Some(p)
        } else if tail.is_empty() {
            None
        } else {
            return None;
        };
        (host, port)
    } else {
        let (host, port) = match authority.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        };
        if host.is_empty() || host.contains(['[', ']']) {
            return None;
        }
        (host, port)
    };
    if let Some(port) = port_part
        && (port.is_empty()
            || !port.bytes().all(|b| b.is_ascii_digit())
            || port.parse::<u16>().is_err())
    {
        return None;
    }
    if !is_https && !is_local_host(host) {
        return None;
    }
    let host_offset = scheme.len() + 3;
    let host_len = host.len();
    if url.get(host_offset..host_offset + host_len) != Some(host) {
        return None;
    }
    Some((is_https, host_offset, host_len))
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    use super::{
        LocalTargetMatch, classify_local_target, is_local_host, is_loopback_ip, is_private_lan_ip,
        is_valid_lan_entry, is_valid_loopback_entry,
    };

    #[test]
    fn is_local_host_handles_multibyte_utf8_without_panic() {
        assert!(!is_local_host("aéb.xyz"));
        assert!(!is_local_host("çalış.org"));
        assert!(is_local_host("mysite.local"));
        assert!(is_local_host("localhost"));
        assert!(is_local_host("127.0.0.1"));
        assert!(is_local_host("192.168.1.50"));
    }

    #[test]
    fn local_network_ip_and_endpoint_allowlists_reject_imds_and_special_ranges() {
        assert!(is_loopback_ip(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert!(is_loopback_ip(IpAddr::V6(Ipv6Addr::LOCALHOST)));
        assert!(!is_loopback_ip(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1))));
        assert!(!is_loopback_ip(IpAddr::V4(Ipv4Addr::new(
            169, 254, 169, 254
        ))));

        assert!(is_private_lan_ip(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5))));
        assert!(is_private_lan_ip(IpAddr::V4(Ipv4Addr::new(172, 16, 0, 1))));
        assert!(is_private_lan_ip(IpAddr::V4(Ipv4Addr::new(
            192, 168, 1, 50
        ))));
        assert!(is_private_lan_ip(IpAddr::V6("fd00::1".parse().unwrap())));

        for denied in [
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "127.0.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "93.184.216.34",
            "::1",
            "fe80::1",
            "ff02::1",
        ] {
            let ip: IpAddr = denied.parse().unwrap();
            assert!(!is_private_lan_ip(ip), "{denied} must not be private LAN");
        }

        assert!(is_valid_loopback_entry("127.0.0.1:11434"));
        assert!(is_valid_loopback_entry("localhost:8080"));
        assert!(is_valid_loopback_entry("[::1]:3000"));
        assert!(!is_valid_loopback_entry("localhost"));
        assert!(!is_valid_loopback_entry("localhost:0"));
        assert!(!is_valid_loopback_entry("192.168.1.50:8123"));
        assert!(!is_valid_loopback_entry("169.254.169.254:80"));

        assert!(is_valid_lan_entry("192.168.1.50:8123"));
        assert!(is_valid_lan_entry("10.0.0.2:8080"));
        assert!(is_valid_lan_entry("[fd00::10]:8443"));
        assert!(is_valid_lan_entry("nas.local:8080"));
        assert!(!is_valid_lan_entry("169.254.169.254:80"));
        assert!(!is_valid_lan_entry("0.0.0.0:8080"));
        assert!(!is_valid_lan_entry("127.0.0.1:11434"));
        assert!(!is_valid_lan_entry("*.local:8080"));
        assert!(!is_valid_lan_entry("nas.local"));

        let lb = vec!["127.0.0.1:11434".to_owned(), "localhost:8080".to_owned()];
        let lan = vec!["192.168.1.50:8123".to_owned()];
        assert_eq!(
            classify_local_target("http://127.0.0.1:11434/api/tags", &lb, &lan),
            Some(LocalTargetMatch::Loopback)
        );
        assert_eq!(
            classify_local_target("http://127.0.0.1:9999/api/tags", &lb, &lan),
            None
        );
        assert_eq!(
            classify_local_target("http://192.168.1.50:8123/api", &lb, &lan),
            Some(LocalTargetMatch::Lan)
        );
    }
}
