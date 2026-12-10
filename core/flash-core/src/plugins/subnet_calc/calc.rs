//! Pure-Rust offline IPv4/IPv6 CIDR subnet calculator and membership checker (`std::net`).

use std::fmt::Write as _;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Complete calculation result for an IPv4 CIDR block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ipv4Subnet {
    /// Input host address.
    pub input_ip: Ipv4Addr,
    /// Prefix length (`0..=32`).
    pub prefix: u8,
    /// Network base address.
    pub network: Ipv4Addr,
    /// Broadcast address.
    pub broadcast: Ipv4Addr,
    /// Subnet mask.
    pub subnet_mask: Ipv4Addr,
    /// Wildcard mask (`!subnet_mask`).
    pub wildcard_mask: Ipv4Addr,
    /// First usable host address (RFC-3021 `/31` and `/32` handled accurately).
    pub first_usable: Ipv4Addr,
    /// Last usable host address.
    pub last_usable: Ipv4Addr,
    /// Total addresses in block (`2^(32 - prefix)`).
    pub total_addresses: u64,
    /// Usable host count (`total - 2` for `<= /30`, `2` for `/31`, `1` for `/32`).
    pub usable_hosts: u64,
    /// Address class/scope label.
    pub scope_label: &'static str,
    /// Two equal child subnets (`/(prefix+1)`) when `prefix < 32`.
    pub split_halves: Option<(String, String)>,
}

/// Complete calculation result for an IPv6 CIDR block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ipv6Subnet {
    /// Input IPv6 address.
    pub input_ip: Ipv6Addr,
    /// Prefix length (`0..=128`).
    pub prefix: u8,
    /// Network base prefix address.
    pub network: Ipv6Addr,
    /// Address scope label.
    pub scope_label: &'static str,
}

/// Outcome of a `<ip> in <cidr>` membership check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MembershipCheck {
    /// Tested IP address string.
    pub ip: String,
    /// Target CIDR string.
    pub cidr: String,
    /// Normalized network CIDR.
    pub network_cidr: String,
    /// True when `ip` lies inside `cidr`.
    pub inside: bool,
}

/// Parsed and evaluated query outcome for `Scope::SubnetCalc`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubnetResult {
    /// Evaluated IPv4 CIDR subnet.
    V4(Ipv4Subnet),
    /// Evaluated IPv6 CIDR subnet.
    V6(Ipv6Subnet),
    /// Evaluated `<ip> in <cidr>` membership check.
    Membership(MembershipCheck),
}

impl SubnetResult {
    /// Normalized network CIDR string (e.g. `192.168.1.0/24` or `2001:db8::/64`).
    #[must_use]
    pub fn network_cidr(&self) -> String {
        match self {
            Self::V4(v4) => format!("{}/{}", v4.network, v4.prefix),
            Self::V6(v6) => format!("{}/{}", v6.network, v6.prefix),
            Self::Membership(m) => m.network_cidr.clone(),
        }
    }

    /// Usable host range string for clipboard export.
    #[must_use]
    pub fn usable_range(&self) -> String {
        match self {
            Self::V4(v4) => format!("{} - {}", v4.first_usable, v4.last_usable),
            Self::V6(v6) => format!("{}/{}", v6.network, v6.prefix),
            Self::Membership(m) => format!(
                "{} {} {}",
                m.ip,
                if m.inside { "in" } else { "not in" },
                m.network_cidr,
            ),
        }
    }

    /// Full plain-text subnet report for clipboard export.
    #[must_use]
    pub fn format_report(&self) -> String {
        let mut out = String::new();
        match self {
            Self::V4(v4) => {
                let _ = writeln!(out, "# Flash IPv4 Subnet Report");
                let _ = writeln!(out, "Network CIDR:  {}/{}", v4.network, v4.prefix);
                let _ = writeln!(out, "Subnet Mask:   {}", v4.subnet_mask);
                let _ = writeln!(out, "Wildcard Mask: {}", v4.wildcard_mask);
                let _ = writeln!(out, "Broadcast:     {}", v4.broadcast);
                let _ = writeln!(
                    out,
                    "Usable Range:  {} - {}",
                    v4.first_usable, v4.last_usable
                );
                let _ = writeln!(
                    out,
                    "Hosts:         {} usable / {} total",
                    v4.usable_hosts, v4.total_addresses
                );
                let _ = writeln!(out, "Scope:         {}", v4.scope_label);
                if let Some((a, b)) = &v4.split_halves {
                    let _ = writeln!(out, "Split (/+1):   {a} , {b}");
                }
            }
            Self::V6(v6) => {
                let _ = writeln!(out, "# Flash IPv6 Subnet Report");
                let _ = writeln!(out, "Network Prefix: {}/{}", v6.network, v6.prefix);
                let _ = writeln!(out, "Prefix Length:  /{}", v6.prefix);
                let _ = writeln!(out, "Scope:          {}", v6.scope_label);
            }
            Self::Membership(m) => {
                let verdict = if m.inside {
                    "MATCH (Inside)"
                } else {
                    "NO MATCH (Outside)"
                };
                let _ = writeln!(out, "# Flash CIDR Membership Check");
                let _ = writeln!(out, "Result:  {verdict}");
                let _ = writeln!(out, "IP:      {}", m.ip);
                let _ = writeln!(out, "CIDR:    {} (network {})", m.cidr, m.network_cidr);
            }
        }
        out.trim_end().to_owned()
    }
}

/// Evaluates an IPv4 CIDR, IPv6 CIDR, or `<ip> in <cidr>` membership query.
///
/// # Errors
/// Returns an explanatory error message when the input cannot be parsed as a valid CIDR or check.
pub fn evaluate_query(raw: &str) -> Result<SubnetResult, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Empty subnet query".to_owned());
    }

    if let Some((ip_part, cidr_part)) = split_in_keyword(trimmed) {
        return evaluate_membership(ip_part, cidr_part).map(SubnetResult::Membership);
    }

    if let Some((addr_str, prefix_str)) = trimmed.split_once('/') {
        let ip: IpAddr = addr_str
            .trim()
            .parse()
            .map_err(|_| format!("Invalid IP address: {addr_str}"))?;
        let prefix: u8 = prefix_str
            .trim()
            .parse()
            .map_err(|_| format!("Invalid prefix length: {prefix_str}"))?;
        return match ip {
            IpAddr::V4(v4) => compute_ipv4(v4, prefix).map(SubnetResult::V4),
            IpAddr::V6(v6) => compute_ipv6(v6, prefix).map(SubnetResult::V6),
        };
    }

    // Bare IP defaults to host route (`/32` for IPv4, `/128` for IPv6).
    let ip: IpAddr = trimmed
        .parse()
        .map_err(|_| "Enter CIDR (e.g. 192.168.1.42/24) or '<ip> in <cidr>'".to_owned())?;
    match ip {
        IpAddr::V4(v4) => compute_ipv4(v4, 32).map(SubnetResult::V4),
        IpAddr::V6(v6) => compute_ipv6(v6, 128).map(SubnetResult::V6),
    }
}

fn split_in_keyword(input: &str) -> Option<(&str, &str)> {
    let lower = input.to_ascii_lowercase();
    let idx = lower.find(" in ")?;
    let left = input[..idx].trim();
    let right = input[idx + 4..].trim();
    if left.is_empty() || right.is_empty() {
        return None;
    }
    Some((left, right))
}

fn evaluate_membership(ip_str: &str, cidr_str: &str) -> Result<MembershipCheck, String> {
    let ip: IpAddr = ip_str
        .parse()
        .map_err(|_| format!("Invalid IP address: {ip_str}"))?;
    let (net_str, prefix_str) = cidr_str
        .split_once('/')
        .ok_or_else(|| format!("CIDR requires /prefix: {cidr_str}"))?;
    let net_ip: IpAddr = net_str
        .trim()
        .parse()
        .map_err(|_| format!("Invalid CIDR IP: {net_str}"))?;
    let prefix: u8 = prefix_str
        .trim()
        .parse()
        .map_err(|_| format!("Invalid prefix length: {prefix_str}"))?;

    match (ip, net_ip) {
        (IpAddr::V4(test_v4), IpAddr::V4(cidr_v4)) => {
            let sub = compute_ipv4(cidr_v4, prefix)?;
            let mask = ipv4_mask_u32(prefix);
            let inside = (u32::from(test_v4) & mask) == u32::from(sub.network);
            Ok(MembershipCheck {
                ip: test_v4.to_string(),
                cidr: cidr_str.to_owned(),
                network_cidr: format!("{}/{}", sub.network, sub.prefix),
                inside,
            })
        }
        (IpAddr::V6(test_v6), IpAddr::V6(cidr_v6)) => {
            let sub = compute_ipv6(cidr_v6, prefix)?;
            let mask = ipv6_mask_u128(prefix);
            let inside = (u128::from(test_v6) & mask) == u128::from(sub.network);
            Ok(MembershipCheck {
                ip: test_v6.to_string(),
                cidr: cidr_str.to_owned(),
                network_cidr: format!("{}/{}", sub.network, sub.prefix),
                inside,
            })
        }
        _ => Err("IP address and CIDR must use the same IP family (IPv4 or IPv6)".to_owned()),
    }
}

/// Computes full IPv4 subnet properties for `ip/prefix`.
///
/// # Errors
/// Returns an error if `prefix > 32`.
pub fn compute_ipv4(ip: Ipv4Addr, prefix: u8) -> Result<Ipv4Subnet, String> {
    if prefix > 32 {
        return Err(format!("IPv4 prefix must be 0..=32, got /{prefix}"));
    }
    let mask = ipv4_mask_u32(prefix);
    let wildcard = !mask;
    let net_u32 = u32::from(ip) & mask;
    let bcast_u32 = net_u32 | wildcard;
    let total = 1u64 << (32 - u32::from(prefix));

    let (first_u32, last_u32, usable) = match prefix {
        32 => (net_u32, net_u32, 1),
        31 => (net_u32, bcast_u32, 2),
        _ => (
            net_u32.saturating_add(1),
            bcast_u32.saturating_sub(1),
            total.saturating_sub(2),
        ),
    };

    let split_halves = if prefix < 32 {
        let next_prefix = prefix + 1;
        let half_size = 1u32 << (32 - u32::from(next_prefix));
        let first_half = format!("{}/{next_prefix}", Ipv4Addr::from(net_u32));
        let second_half = format!(
            "{}/{next_prefix}",
            Ipv4Addr::from(net_u32.wrapping_add(half_size))
        );
        Some((first_half, second_half))
    } else {
        None
    };

    let network = Ipv4Addr::from(net_u32);
    Ok(Ipv4Subnet {
        input_ip: ip,
        prefix,
        network,
        broadcast: Ipv4Addr::from(bcast_u32),
        subnet_mask: Ipv4Addr::from(mask),
        wildcard_mask: Ipv4Addr::from(wildcard),
        first_usable: Ipv4Addr::from(first_u32),
        last_usable: Ipv4Addr::from(last_u32),
        total_addresses: total,
        usable_hosts: usable,
        scope_label: classify_ipv4_scope(network),
        split_halves,
    })
}

/// Computes IPv6 network prefix and scope classification for `ip/prefix`.
///
/// # Errors
/// Returns an error if `prefix > 128`.
pub fn compute_ipv6(ip: Ipv6Addr, prefix: u8) -> Result<Ipv6Subnet, String> {
    if prefix > 128 {
        return Err(format!("IPv6 prefix must be 0..=128, got /{prefix}"));
    }
    let mask = ipv6_mask_u128(prefix);
    let network = Ipv6Addr::from(u128::from(ip) & mask);
    Ok(Ipv6Subnet {
        input_ip: ip,
        prefix,
        network,
        scope_label: classify_ipv6_scope(network),
    })
}

const fn ipv4_mask_u32(prefix: u8) -> u32 {
    if prefix == 0 {
        0
    } else {
        !0u32 << (32 - prefix)
    }
}

const fn ipv6_mask_u128(prefix: u8) -> u128 {
    if prefix == 0 {
        0
    } else {
        !0u128 << (128 - prefix)
    }
}

fn classify_ipv4_scope(ip: Ipv4Addr) -> &'static str {
    let [a, b, _, _] = ip.octets();
    if a == 127 {
        "Loopback"
    } else if a == 169 && b == 254 {
        "Link-Local"
    } else if a == 10 || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168) {
        "RFC-1918 Private"
    } else if a == 100 && (64..=127).contains(&b) {
        "CGNAT 100.64/10"
    } else {
        "Public"
    }
}

fn classify_ipv6_scope(ip: Ipv6Addr) -> &'static str {
    let segs = ip.segments();
    if ip.is_loopback() {
        "Loopback"
    } else if segs[0] == 0x2001 && segs[1] == 0x0db8 {
        "Documentation"
    } else if (segs[0] & 0xfe00) == 0xfc00 {
        "Unique Local fc00::/7"
    } else if (segs[0] & 0xffc0) == 0xfe80 {
        "Link-Local fe80::/10"
    } else {
        "Global Unicast"
    }
}
