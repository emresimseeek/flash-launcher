//! Local IP addresses and default gateway discovery on Linux using `ip -j` (safe Rust, zero `unsafe`).

use std::net::{Ipv4Addr, Ipv6Addr};
use std::process::Command;

use flash_core::abi_monitor::{IP_ADDRESS_FLAG_PRIMARY, IP_ADDRESS_FLAG_ROUTER};
use flash_core::plugins::ip_addresses::{IpAddressRecord, MAX_IP_ADDRESSES};
use serde_json::Value;

/// Reads active local IPv4/IPv6 addresses and default routers via `ip -j addr` / `ip -j route`.
pub fn collect_ip_records() -> Vec<IpAddressRecord> {
    let default_v4 = read_default_route("-4");
    let default_v6 = read_default_route("-6");
    let primary_dev = default_v4
        .as_ref()
        .map(|(dev, _)| dev.as_str())
        .or_else(|| default_v6.as_ref().map(|(dev, _)| dev.as_str()));

    let mut records = Vec::new();
    if let Ok(out) = Command::new("ip").args(["-j", "addr", "show"]).output()
        && out.status.success()
        && let Ok(Value::Array(ifaces)) = serde_json::from_slice::<Value>(&out.stdout)
    {
        for iface in ifaces {
            if records.len() >= MAX_IP_ADDRESSES {
                break;
            }
            let Some(name) = iface.get("ifname").and_then(Value::as_str) else {
                continue;
            };
            if name == "lo" {
                continue;
            }
            let is_primary = primary_dev == Some(name);
            let label = human_iface_label(name);
            let Some(addr_info) = iface.get("addr_info").and_then(Value::as_array) else {
                continue;
            };
            for info in addr_info {
                if records.len() >= MAX_IP_ADDRESSES {
                    break;
                }
                let Some(local) = info.get("local").and_then(Value::as_str) else {
                    continue;
                };
                let family = info.get("family").and_then(Value::as_str).unwrap_or("");
                let flags = if is_primary {
                    IP_ADDRESS_FLAG_PRIMARY
                } else {
                    0
                };
                match family {
                    "inet" => {
                        if let Ok(ip) = local.parse::<Ipv4Addr>() {
                            let mut bytes = [0u8; 16];
                            bytes[..4].copy_from_slice(&ip.octets());
                            records.push(IpAddressRecord {
                                address: bytes,
                                family: 4,
                                flags,
                                label: label.to_owned(),
                                interface_id: name.to_owned(),
                            });
                        }
                    }
                    "inet6" => {
                        if let Ok(ip) = local.parse::<Ipv6Addr>() {
                            records.push(IpAddressRecord {
                                address: ip.octets(),
                                family: 6,
                                flags,
                                label: label.to_owned(),
                                interface_id: name.to_owned(),
                            });
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    for (family, route) in [(4u32, default_v4), (6u32, default_v6)] {
        if records.len() >= MAX_IP_ADDRESSES {
            break;
        }
        let Some((dev, gw)) = route else {
            continue;
        };
        let mut bytes = [0u8; 16];
        let ok = if family == 4 {
            gw.parse::<Ipv4Addr>()
                .map(|ip| bytes[..4].copy_from_slice(&ip.octets()))
                .is_ok()
        } else {
            gw.parse::<Ipv6Addr>().map(|ip| bytes = ip.octets()).is_ok()
        };
        if ok {
            records.push(IpAddressRecord {
                address: bytes,
                family,
                flags: IP_ADDRESS_FLAG_ROUTER,
                label: "Router".to_owned(),
                interface_id: dev,
            });
        }
    }
    records
}

fn read_default_route(family_flag: &str) -> Option<(String, String)> {
    let out = Command::new("ip")
        .args(["-j", family_flag, "route", "show", "default"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let Value::Array(routes) = serde_json::from_slice::<Value>(&out.stdout).ok()? else {
        return None;
    };
    let first = routes.first()?;
    let dev = first.get("dev")?.as_str()?.to_owned();
    let gw = first.get("gateway")?.as_str()?.to_owned();
    Some((dev, gw))
}

fn human_iface_label(ifname: &str) -> &'static str {
    if ifname.starts_with("wl") {
        "Wi-Fi"
    } else if ifname.starts_with("en") || ifname.starts_with("eth") {
        "Ethernet"
    } else if ifname.starts_with("tun")
        || ifname.starts_with("wg")
        || ifname.starts_with("tailscale")
    {
        "VPN"
    } else if ifname.starts_with("docker")
        || ifname.starts_with("br-")
        || ifname.starts_with("veth")
    {
        "Container Bridge"
    } else {
        "Network"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_common_linux_interface_prefixes() {
        assert_eq!(human_iface_label("wlan0"), "Wi-Fi");
        assert_eq!(human_iface_label("enp3s0"), "Ethernet");
        assert_eq!(human_iface_label("wg0"), "VPN");
        assert_eq!(human_iface_label("docker0"), "Container Bridge");
    }
}
