//! Local IP addresses and default router plugin, held in RAM only while the IP Address scope is open.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;

use arc_swap::ArcSwap;
use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use crate::abi::{MAX_APP_STRING_BYTES, Pick, PluginId, RecordKind, Scope};
use crate::abi_monitor::{IP_ADDRESS_FLAG_PRIMARY, IP_ADDRESS_FLAG_ROUTER, IP_ADDRESS_FLAGS_MASK};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
#[cfg(target_os = "macos")]
use crate::row_actions::PRIMARY_ENTER;
use crate::row_actions::{ActionsOut, ENTER, RowAction, RowPlace, Shortcut, shortcuts_of_actions};

/// Maximum IP address records accepted in one feed: well above a Mac with Wi-Fi, Ethernet, VPN,
/// and bridges.
pub const MAX_IP_ADDRESSES: usize = 64;

const COPY_ADDRESS: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Copy Address", "Copy Address");

#[cfg(target_os = "macos")]
const OPEN_NETWORK_SETTINGS: RowAction = RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Open Network Settings",
    "Open Network Settings",
);
#[cfg(target_os = "macos")]
const NETWORK_SETTINGS_URL: &str = "x-apple.systempreferences:com.apple.Network-Settings.extension";

/// One IP address or router record fed by the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpAddressRecord {
    /// Network-byte-order address; IPv4 uses the first 4 bytes.
    pub address: [u8; 16],
    /// Address family: `4` (IPv4) or `6` (IPv6).
    pub family: u32,
    /// `IP_ADDRESS_FLAG_*` bits.
    pub flags: u32,
    /// Interface display name (e.g. `"Wi-Fi"`); may be empty.
    pub label: String,
    /// Interface short id (e.g. `"en0"`, `"utun4"`); may be empty.
    pub interface_id: String,
}

#[derive(Debug, Clone)]
struct IpRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: &'static str,
    icon_key: &'static str,
    is_empty_placeholder: bool,
}

#[derive(Debug, Default)]
struct IpAddressesView {
    rows: Vec<IpRow>,
    keys: KeySet,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum IpGroup {
    Primary,
    Other,
    Router,
}

struct ParsedIp {
    addr_text: String,
    is_v6: bool,
    group: IpGroup,
    is_self_assigned: bool,
    label: String,
}

fn parse_and_sort(records: &[IpAddressRecord]) -> Vec<ParsedIp> {
    let mut seen: HashSet<(bool, String)> = HashSet::new();
    let mut parsed: Vec<ParsedIp> = Vec::with_capacity(records.len());

    for rec in records {
        let ip = match rec.family {
            4 => IpAddr::V4(Ipv4Addr::new(
                rec.address[0],
                rec.address[1],
                rec.address[2],
                rec.address[3],
            )),
            6 => IpAddr::V6(Ipv6Addr::from(rec.address)),
            _ => continue,
        };
        if is_filtered_addr(ip) {
            continue;
        }
        let addr_text = ip.to_string();
        let is_router = rec.flags & IP_ADDRESS_FLAG_ROUTER != 0;
        if !seen.insert((is_router, addr_text.clone())) {
            continue;
        }
        let group = if is_router {
            IpGroup::Router
        } else if rec.flags & IP_ADDRESS_FLAG_PRIMARY != 0 {
            IpGroup::Primary
        } else {
            IpGroup::Other
        };
        let label = if !rec.label.is_empty() {
            rec.label.clone()
        } else if !rec.interface_id.is_empty() {
            rec.interface_id.clone()
        } else {
            "Network".to_owned()
        };
        parsed.push(ParsedIp {
            addr_text,
            is_v6: rec.family == 6,
            group,
            is_self_assigned: matches!(ip, IpAddr::V4(v4) if v4.is_link_local()),
            label,
        });
    }

    parsed.sort_by(|a, b| {
        a.group
            .cmp(&b.group)
            .then_with(|| {
                if a.group == IpGroup::Other {
                    a.label
                        .to_ascii_lowercase()
                        .cmp(&b.label.to_ascii_lowercase())
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .then_with(|| a.is_v6.cmp(&b.is_v6))
            .then_with(|| a.addr_text.cmp(&b.addr_text))
    });
    parsed
}

impl IpAddressesView {
    fn build(records: &[IpAddressRecord]) -> Self {
        let parsed = parse_and_sort(records);
        if parsed.is_empty() {
            let rows = vec![IpRow {
                stable_id: "none".to_owned(),
                title: "No network connection".to_owned(),
                subtitle: String::new(),
                accessory: "",
                icon_key: "ip.address",
                is_empty_placeholder: true,
            }];
            let mut builder = KeySet::builder();
            builder.push_item("No network connection", &[]);
            return Self {
                rows,
                keys: builder.build(),
            };
        }

        let mut primary_v4_marked = false;
        let mut primary_v6_marked = false;
        let mut rows = Vec::with_capacity(parsed.len());
        let mut key_groups: Vec<Vec<String>> = Vec::with_capacity(parsed.len());

        for item in parsed {
            let family_word = if item.is_v6 { "IPv6" } else { "IPv4" };
            let is_router = item.group == IpGroup::Router;
            let subtitle = if is_router {
                format!("Router \u{00b7} {family_word}")
            } else if item.is_self_assigned {
                format!(
                    "{} \u{00b7} {family_word} \u{00b7} Self-assigned",
                    item.label
                )
            } else {
                format!("{} \u{00b7} {family_word}", item.label)
            };
            let accessory = if item.group == IpGroup::Primary {
                if !item.is_v6 && !primary_v4_marked {
                    primary_v4_marked = true;
                    "Primary"
                } else if item.is_v6 && !primary_v6_marked {
                    primary_v6_marked = true;
                    "Primary"
                } else {
                    ""
                }
            } else {
                ""
            };
            let mut k = vec![item.addr_text.clone(), family_word.to_owned()];
            k.push(if is_router {
                "Router".to_owned()
            } else {
                item.label.clone()
            });
            key_groups.push(k);
            rows.push(IpRow {
                stable_id: if is_router {
                    format!("router.{}", item.addr_text)
                } else {
                    format!("addr.{}", item.addr_text)
                },
                title: item.addr_text,
                subtitle,
                accessory,
                icon_key: if is_router { "ip.router" } else { "ip.address" },
                is_empty_placeholder: false,
            });
        }

        let mut builder = KeySet::builder();
        for (row, alts) in rows.iter().zip(&key_groups) {
            let alt_refs: Vec<&str> = alts.iter().map(String::as_str).collect();
            builder.push_item(&row.title, &alt_refs);
        }
        Self {
            rows,
            keys: builder.build(),
        }
    }
}

fn is_filtered_addr(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_unspecified() || v4.is_multicast(),
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            let is_link_local = (first & 0xffc0) == 0xfe80;
            v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() || is_link_local
        }
    }
}

impl PluginView for IpAddressesView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() {
            for (slot, _) in (0_u32..).zip(&self.rows).take(out.capacity()) {
                out.push(Hit {
                    plugin: PluginId::IP_ADDRESSES,
                    slot,
                    key_index: NO_KEY,
                    key: "",
                    tier: Tier::Exact,
                    score: u16::MAX.saturating_sub(u16::try_from(slot).unwrap_or(u16::MAX)),
                    title_len: 0,
                    pick: f64::NEG_INFINITY,
                    frecency: f64::NEG_INFINITY,
                    exactness: 0,
                });
            }
            return;
        }
        search_keys(&self.keys, PluginId::IP_ADDRESSES, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let row = self.rows.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::IpAddress,
            title: &row.title,
            subtitle: &row.subtitle,
            icon_key: row.icon_key,
            accessory: row.accessory,
            stable_id: &row.stable_id,
            title_is_key: hit.key_index == self.keys.title_key(hit.slot),
            arg: "",
        })
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.rows
            .iter()
            .position(|r| r.stable_id == stable_id)
            .and_then(|i| u32::try_from(i).ok())
    }
}

/// Local IP addresses plugin holding the latest snapshot in RAM while its scope is open.
pub struct IpAddressesPlugin {
    view: ArcSwap<IpAddressesView>,
}

impl Default for IpAddressesPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl IpAddressesPlugin {
    /// Creates an empty IP addresses plugin.
    #[must_use]
    pub fn new() -> Self {
        Self {
            view: ArcSwap::from_pointee(IpAddressesView::default()),
        }
    }

    /// Validates and replaces the held address list. An empty slice empties the view.
    pub fn set_records(&self, records: &[IpAddressRecord]) -> Result<(), Error> {
        if records.len() > MAX_IP_ADDRESSES {
            return Err(Error::InvalidArgument { what: "count" });
        }
        for rec in records {
            if rec.family != 4 && rec.family != 6 {
                return Err(Error::InvalidArgument { what: "family" });
            }
            if rec.flags & !IP_ADDRESS_FLAGS_MASK != 0 {
                return Err(Error::InvalidArgument { what: "flags" });
            }
            if rec.label.len() > MAX_APP_STRING_BYTES {
                return Err(Error::InvalidArgument { what: "label" });
            }
            if rec.interface_id.len() > MAX_APP_STRING_BYTES {
                return Err(Error::InvalidArgument {
                    what: "interface_id",
                });
            }
        }
        self.view.store(Arc::new(IpAddressesView::build(records)));
        Ok(())
    }
}

impl Plugin for IpAddressesPlugin {
    fn id(&self) -> u16 {
        PluginId::IP_ADDRESSES
    }

    fn name(&self) -> &'static str {
        "ip"
    }

    fn scope(&self) -> Scope {
        Scope::IpAddresses
    }

    fn learns(&self) -> bool {
        false
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.view.load_full()
    }

    fn scope_left(&self, _scope: Scope) {
        self.view.store(Arc::new(IpAddressesView::default()));
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        let view = self.view.load();
        let row = view
            .rows
            .iter()
            .find(|r| r.stable_id == stable_id)
            .ok_or(Error::NotFound { what: "ip address" })?;
        if row.is_empty_placeholder {
            return Ok(Action::None);
        }
        match pick {
            Pick::Primary => Ok(Action::CopyText(row.title.clone())),
            Pick::Alternate => {
                #[cfg(target_os = "macos")]
                {
                    Ok(Action::OpenUrl(NETWORK_SETTINGS_URL.to_owned()))
                }
                #[cfg(not(target_os = "macos"))]
                {
                    Ok(Action::None)
                }
            }
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let view = self.view.load();
        if view
            .rows
            .iter()
            .find(|r| r.stable_id == stable_id)
            .is_some_and(|r| r.is_empty_placeholder)
        {
            return;
        }
        out.push(COPY_ADDRESS);
        #[cfg(target_os = "macos")]
        out.push(OPEN_NETWORK_SETTINGS);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        #[cfg(target_os = "macos")]
        {
            shortcuts_of_actions(&[COPY_ADDRESS, OPEN_NETWORK_SETTINGS], out);
        }
        #[cfg(not(target_os = "macos"))]
        {
            shortcuts_of_actions(&[COPY_ADDRESS], out);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use flash_search::{Boosts, CHUNK, DefaultMatcher, FoldedQuery, Matcher, Query, Sink};

    use super::{IpAddressRecord, IpAddressesPlugin};
    use crate::abi::Pick;
    use crate::abi_monitor::{IP_ADDRESS_FLAG_PRIMARY, IP_ADDRESS_FLAG_ROUTER};
    use crate::action::Action;
    use crate::plugin::{Plugin, RowInput, RowScratch};

    fn v4(addr: [u8; 4], flags: u32, label: &str, iface: &str) -> IpAddressRecord {
        let mut bytes = [0_u8; 16];
        bytes[..4].copy_from_slice(&addr);
        IpAddressRecord {
            address: bytes,
            family: 4,
            flags,
            label: label.to_owned(),
            interface_id: iface.to_owned(),
        }
    }

    fn v6(ip: Ipv6Addr, flags: u32, label: &str, iface: &str) -> IpAddressRecord {
        IpAddressRecord {
            address: ip.octets(),
            family: 6,
            flags,
            label: label.to_owned(),
            interface_id: iface.to_owned(),
        }
    }

    fn browse(plugin: &IpAddressesPlugin) -> Vec<(String, String, String)> {
        let view = plugin.view();
        let mut folded = FoldedQuery::new();
        folded.set("");
        let mut matcher = DefaultMatcher::default();
        matcher.prepare(&folded);
        let mut candidates = Vec::new();
        let boosts = Boosts::default();
        let mut query = Query {
            raw: "",
            folded: &folded,
            matcher: &mut matcher,
            candidates: &mut candidates,
            chunk: CHUNK,
            boosts: &boosts,
        };
        let mut sink = Sink::new(32);
        view.search(&mut query, &mut sink);
        let input = RowInput {
            raw: "",
            folded: &folded,
            query_no: 1,
        };
        let mut scratch = RowScratch::default();
        sink.finish()
            .iter()
            .filter_map(|h| {
                scratch.clear();
                let r = view.row(h, &input, &mut scratch)?;
                Some((
                    r.title.to_owned(),
                    r.subtitle.to_owned(),
                    r.accessory.to_owned(),
                ))
            })
            .collect()
    }

    #[test]
    fn ip_rows_drop_loopback_link_local_and_repeats() {
        let plugin = IpAddressesPlugin::new();
        let recs = vec![
            v4(Ipv4Addr::LOCALHOST.octets(), 0, "Loopback", "lo0"),
            v4([0, 0, 0, 0], 0, "Zero", "en0"),
            v4([224, 0, 0, 1], 0, "Multicast", "en0"),
            v6("fe80::1".parse().unwrap(), 0, "Wi-Fi", "en0"),
            v4([192, 168, 1, 23], IP_ADDRESS_FLAG_PRIMARY, "Wi-Fi", "en0"),
            v4([192, 168, 1, 23], IP_ADDRESS_FLAG_PRIMARY, "Wi-Fi", "en0"),
        ];
        plugin.set_records(&recs).unwrap();
        let rows = browse(&plugin);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "192.168.1.23");
    }

    #[test]
    fn ip_rows_put_the_primary_first_and_the_router_last() {
        let plugin = IpAddressesPlugin::new();
        let recs = vec![
            v4([192, 168, 1, 1], IP_ADDRESS_FLAG_ROUTER, "", ""),
            v4([10, 0, 0, 5], 0, "", "utun4"),
            v6(
                "2001:db8::1".parse().unwrap(),
                IP_ADDRESS_FLAG_PRIMARY,
                "Wi-Fi",
                "en0",
            ),
            v4([192, 168, 1, 23], IP_ADDRESS_FLAG_PRIMARY, "Wi-Fi", "en0"),
        ];
        plugin.set_records(&recs).unwrap();
        let rows = browse(&plugin);
        assert_eq!(rows.len(), 4);
        assert_eq!(
            rows[0],
            (
                "192.168.1.23".into(),
                "Wi-Fi \u{00b7} IPv4".into(),
                "Primary".into()
            )
        );
        assert_eq!(
            rows[1],
            (
                "2001:db8::1".into(),
                "Wi-Fi \u{00b7} IPv6".into(),
                "Primary".into()
            )
        );
        assert_eq!(
            rows[2],
            (
                "10.0.0.5".into(),
                "utun4 \u{00b7} IPv4".into(),
                String::new()
            )
        );
        assert_eq!(
            rows[3],
            (
                "192.168.1.1".into(),
                "Router \u{00b7} IPv4".into(),
                String::new()
            )
        );
    }

    #[test]
    fn ipv6_text_is_rfc_5952_compressed() {
        let plugin = IpAddressesPlugin::new();
        plugin
            .set_records(&[v6(
                "2001:0db8:0000:0000:0000:0000:0000:0001".parse().unwrap(),
                0,
                "Wi-Fi",
                "en0",
            )])
            .unwrap();
        assert_eq!(browse(&plugin)[0].0, "2001:db8::1");
    }

    #[test]
    fn self_assigned_ipv4_says_so() {
        let plugin = IpAddressesPlugin::new();
        plugin
            .set_records(&[v4([169, 254, 10, 2], 0, "Ethernet", "en1")])
            .unwrap();
        assert_eq!(
            browse(&plugin)[0].1,
            "Ethernet \u{00b7} IPv4 \u{00b7} Self-assigned"
        );
    }

    #[test]
    fn an_empty_address_list_shows_no_connection() {
        let plugin = IpAddressesPlugin::new();
        plugin
            .set_records(&[v4(Ipv4Addr::LOCALHOST.octets(), 0, "Loopback", "lo0")])
            .unwrap();
        let rows = browse(&plugin);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "No network connection");
        assert_eq!(
            plugin.activate("none", "", Pick::Primary).unwrap(),
            Action::None
        );
    }
}
