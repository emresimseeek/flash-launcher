//! Plain-text IPv4 and IPv6 response parsers for public IP services (icanhazip and ipify).

use std::net::{Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use super::store::RatesReason;

/// Maximum response body size accepted from a public-IP endpoint (64 bytes).
pub const IP_REPLY_BODY_BYTES: usize = 64;

/// Parses a plain-text IPv4 reply, rejecting bodies over 64 bytes, octal/hex octets, and IPv6.
pub fn parse_ipv4(bytes: &[u8]) -> Result<Ipv4Addr, RatesReason> {
    if bytes.len() > IP_REPLY_BODY_BYTES {
        return Err(RatesReason::Server);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| RatesReason::Server)?;
    let trimmed = text.trim_ascii();
    Ipv4Addr::from_str(trimmed).map_err(|_| RatesReason::Server)
}

/// Parses a plain-text IPv6 reply, rejecting bodies over 64 bytes and IPv4 addresses.
pub fn parse_ipv6(bytes: &[u8]) -> Result<Ipv6Addr, RatesReason> {
    if bytes.len() > IP_REPLY_BODY_BYTES {
        return Err(RatesReason::Server);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| RatesReason::Server)?;
    let trimmed = text.trim_ascii();
    Ipv6Addr::from_str(trimmed).map_err(|_| RatesReason::Server)
}
