//! Globally-reachable IPv4 and IPv6 address checks.
//!
//! Re-exports the IANA special-purpose predicates defined in [`flash_plugin_protocol::web_url`].

pub use flash_plugin_protocol::web_url::{
    is_globally_reachable, is_globally_reachable_v4, is_globally_reachable_v6,
};

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::*;

    #[test]
    fn rejects_every_non_global_ipv4_and_ipv6_block() {
        let denied: &[&str] = &[
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "127.0.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "198.18.0.1",
            "192.0.2.1",
            "192.88.99.1",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fe80::1",
            "fc00::1",
            "::ffff:127.0.0.1",
            "64:ff9b::a00:1",
            "2002:a00:1::1",
            "2001::1",
            "::7f00:1",
            "::a00:1",
            "3fff::1",
            "2001:db8::1",
            "5f00::1",
            "64:ff9b:1::a00:1",
            "100::1",
            "ff02::1",
        ];
        for raw in denied {
            let ip: IpAddr = raw.parse().unwrap();
            assert!(!is_globally_reachable(ip), "{raw} must be denied");
        }
    }

    #[test]
    fn allows_global_ipv4_ipv6_and_public_nat64() {
        let allowed: &[&str] = &[
            "1.1.1.1",
            "8.8.8.8",
            "93.184.216.34",
            "2606:2800:220:1:248:1893:25c8:1946",
            "2606:4700:4700::1111",
            "64:ff9b::808:808",
            "::ffff:93.184.216.34",
        ];
        for raw in allowed {
            let ip: IpAddr = raw.parse().unwrap();
            assert!(is_globally_reachable(ip), "{raw} must be allowed");
        }
    }
}
