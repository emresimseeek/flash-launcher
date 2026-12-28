//! Wi-Fi power, current link, access prompt, and nearby networks plugin, held in RAM only while
//! the Wi-Fi scope is open.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::abi_monitor::{
    RadioAccess, RadioPower, RadioStatus, WIFI_BAND_2GHZ, WIFI_BAND_5GHZ, WIFI_BAND_6GHZ,
    WIFI_BANDS_MASK, WIFI_NETWORK_FLAG_CURRENT, WIFI_NETWORK_FLAG_JOINING, WIFI_NETWORK_FLAG_KNOWN,
    WIFI_NETWORK_FLAG_SECURED, WIFI_NETWORK_FLAGS_MASK,
};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::row_actions::{
    ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut, shortcuts_of_actions,
};
use crate::sync::lock;

/// Maximum raw Wi-Fi scan records accepted in one feed (covers dense buildings with many BSSIDs).
pub const MAX_WIFI_RECORDS: usize = 512;
/// Maximum merged nearby network rows shown after deduplication by SSID.
pub const MAX_WIFI_ROWS: usize = 64;
/// Maximum UTF-8 byte length of a macOS-decoded SSID (32 `WinLatin1` octets × up to 3 UTF-8 bytes).
pub const MAX_WIFI_SSID_BYTES: usize = 96;

/// Strong signal threshold in dBm.
const RSSI_STRONG_DBM: i32 = -60;
/// Fair signal threshold in dBm.
const RSSI_FAIR_DBM: i32 = -70;

const JOIN_NETWORK: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Join Network", "Join Network");
const ALLOW_NAMES: RowAction = RowAction::activate(
    Pick::Primary,
    ENTER,
    "Show Network Names",
    "Show Network Names",
);
const TURN_OFF: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Turn Wi-Fi Off", "Turn Wi-Fi Off");
const TURN_ON: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Turn Wi-Fi On", "Turn Wi-Fi On");
const COPY_NAME: RowAction = RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Copy Network Name",
    "Copy Network Name",
);

#[cfg(target_os = "macos")]
const OPEN_WIFI_SETTINGS: RowAction = RowAction::activate(
    Pick::Primary,
    ENTER,
    "Open Wi-Fi Settings",
    "Open Wi-Fi Settings",
);
#[cfg(target_os = "macos")]
const JOIN_IN_WIFI_SETTINGS: RowAction = RowAction::activate(
    Pick::Primary,
    ENTER,
    "Join in Wi-Fi Settings",
    "Join in Wi-Fi Settings",
);
#[cfg(target_os = "macos")]
const OPEN_PRIVACY: RowAction = RowAction::activate(
    Pick::Primary,
    ENTER,
    "Open Privacy & Security",
    "Open Privacy & Security",
);
#[cfg(target_os = "macos")]
const WIFI_SETTINGS_URL: &str = "x-apple.systempreferences:com.apple.wifi-settings-extension";
#[cfg(target_os = "macos")]
const PRIVACY_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension";

/// One Wi-Fi network record fed by the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNetworkRecord {
    /// UTF-8 SSID (at most 96 bytes; empty allowed only on the `CURRENT` record when names are hidden).
    pub ssid: String,
    /// Signal strength in dBm; `0` when unknown.
    pub rssi_dbm: i32,
    /// `WIFI_BAND_*` bitmask; `0` when unknown.
    pub bands: u32,
    /// `WIFI_NETWORK_FLAG_*` bitmask.
    pub flags: u32,
    /// Link transmit rate in Mbps (`CURRENT` only; `0` when unknown).
    pub transmit_rate_mbps: u32,
}

/// Signal strength label and bar count (`1..=3`) for an RSSI reading in dBm.
#[must_use]
pub const fn signal_level(rssi_dbm: i32) -> (&'static str, u8) {
    if rssi_dbm == 0 {
        ("", 3)
    } else if rssi_dbm >= RSSI_STRONG_DBM {
        ("Strong signal", 3)
    } else if rssi_dbm >= RSSI_FAIR_DBM {
        ("Fair signal", 2)
    } else {
        ("Weak signal", 1)
    }
}

fn signal_icon(bars: u8) -> &'static str {
    match bars {
        1 => "wifi.signal.1",
        2 => "wifi.signal.2",
        _ => "wifi.signal.3",
    }
}

/// Formats combined band bits (`"2.4 GHz"`, `"5 GHz"`, `"2.4 and 5 GHz"`, `"2.4, 5 and 6 GHz"`).
#[must_use]
pub fn format_bands(bands: u32) -> String {
    let mut parts: Vec<&'static str> = Vec::with_capacity(3);
    if bands & WIFI_BAND_2GHZ != 0 {
        parts.push("2.4");
    }
    if bands & WIFI_BAND_5GHZ != 0 {
        parts.push("5");
    }
    if bands & WIFI_BAND_6GHZ != 0 {
        parts.push("6");
    }
    match parts.as_slice() {
        [a] => format!("{a} GHz"),
        [a, b] => format!("{a} and {b} GHz"),
        [a, b, c] => format!("{a}, {b} and {c} GHz"),
        _ => String::new(),
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

#[derive(Debug, Clone)]
enum WifiRowKind {
    NoRadio,
    PowerOff,
    PowerOn,
    Current { has_name: bool, ssid: String },
    AccessAsk,
    AccessPrivacy,
    NetworkJoin { ssid: String },
    NetworkSettings { ssid: String },
    NetworkJoining { ssid: String },
}

#[derive(Debug, Clone)]
struct WifiRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: &'static str,
    icon_key: &'static str,
    kind: WifiRowKind,
}

#[derive(Debug, Default)]
struct WifiView {
    rows: Vec<WifiRow>,
    keys: KeySet,
}

#[derive(Debug, Clone)]
struct MergedNetwork {
    ssid: String,
    rssi_dbm: i32,
    bands: u32,
    known: bool,
    secured: bool,
    joining: bool,
}

impl WifiView {
    fn build(
        status: RadioStatus,
        current: Option<&WifiNetworkRecord>,
        nearby: &[MergedNetwork],
    ) -> Self {
        let mut rows: Vec<WifiRow> = Vec::new();
        let mut key_groups: Vec<Vec<String>> = Vec::new();

        if status.power == RadioPower::Unavailable {
            let no_wifi = if cfg!(target_os = "linux") {
                "No Wi-Fi on this computer"
            } else {
                "No Wi-Fi on this Mac"
            };
            rows.push(WifiRow {
                stable_id: "power".to_owned(),
                title: no_wifi.to_owned(),
                subtitle: String::new(),
                accessory: "",
                icon_key: "wifi.power",
                kind: WifiRowKind::NoRadio,
            });
            key_groups.push(vec![no_wifi.to_owned()]);
            return Self::finish(rows, &key_groups);
        }

        push_power_row(status.power, &mut rows, &mut key_groups);
        if status.power == RadioPower::On {
            if let Some(cur) = current {
                push_current_row(cur, &mut rows, &mut key_groups);
            }
            push_access_or_nearby_rows(status.access, nearby, &mut rows, &mut key_groups);
        }
        Self::finish(rows, &key_groups)
    }

    fn finish(rows: Vec<WifiRow>, key_groups: &[Vec<String>]) -> Self {
        let mut builder = KeySet::builder();
        for (row, alts) in rows.iter().zip(key_groups) {
            let alt_refs: Vec<&str> = alts.iter().map(String::as_str).collect();
            builder.push_item(&row.title, &alt_refs);
        }
        Self {
            rows,
            keys: builder.build(),
        }
    }
}

fn push_power_row(power: RadioPower, rows: &mut Vec<WifiRow>, key_groups: &mut Vec<Vec<String>>) {
    if power == RadioPower::On {
        rows.push(WifiRow {
            stable_id: "power".to_owned(),
            title: "Turn Wi-Fi Off".to_owned(),
            subtitle: String::new(),
            accessory: "",
            icon_key: "wifi.power",
            kind: WifiRowKind::PowerOff,
        });
        key_groups.push(vec!["Turn Wi-Fi Off".to_owned(), "Wi-Fi Off".to_owned()]);
    } else if power == RadioPower::Off {
        rows.push(WifiRow {
            stable_id: "power".to_owned(),
            title: "Turn Wi-Fi On".to_owned(),
            subtitle: String::new(),
            accessory: "",
            icon_key: "wifi.power",
            kind: WifiRowKind::PowerOn,
        });
        key_groups.push(vec!["Turn Wi-Fi On".to_owned(), "Wi-Fi On".to_owned()]);
    }
}

fn push_current_row(
    cur: &WifiNetworkRecord,
    rows: &mut Vec<WifiRow>,
    key_groups: &mut Vec<Vec<String>>,
) {
    let has_name = !cur.ssid.is_empty();
    let title = if has_name {
        cur.ssid.clone()
    } else {
        "Current network".to_owned()
    };
    let (sig_word, bars) = signal_level(cur.rssi_dbm);
    let band_text = format_bands(cur.bands);
    let mut sub_parts = vec!["Connected".to_owned()];
    if !band_text.is_empty() {
        sub_parts.push(band_text);
    }
    if !sig_word.is_empty() {
        sub_parts.push(sig_word.to_owned());
    }
    if cur.transmit_rate_mbps > 0 {
        sub_parts.push(format!("{} Mbps", cur.transmit_rate_mbps));
    }
    key_groups.push(vec![title.clone(), "Connected".to_owned()]);
    rows.push(WifiRow {
        stable_id: "current".to_owned(),
        title,
        subtitle: sub_parts.join(" \u{00b7} "),
        accessory: "Connected",
        icon_key: signal_icon(bars),
        kind: WifiRowKind::Current {
            has_name,
            ssid: cur.ssid.clone(),
        },
    });
}

fn push_access_or_nearby_rows(
    access: RadioAccess,
    nearby: &[MergedNetwork],
    rows: &mut Vec<WifiRow>,
    key_groups: &mut Vec<Vec<String>>,
) {
    match access {
        RadioAccess::NotDetermined => {
            rows.push(WifiRow {
                stable_id: "access".to_owned(),
                title: "Show Network Names".to_owned(),
                subtitle: if cfg!(target_os = "linux") {
                    "Location access may be required to read Wi-Fi names"
                } else {
                    "macOS asks once to let Flash use Location: Wi-Fi names are hidden without it"
                }
                .to_owned(),
                accessory: "",
                icon_key: "wifi.access",
                kind: WifiRowKind::AccessAsk,
            });
            key_groups.push(vec!["Show Network Names".to_owned(), "Location".to_owned()]);
        }
        RadioAccess::Denied => {
            rows.push(WifiRow {
                stable_id: "access".to_owned(),
                title: "Network names are hidden".to_owned(),
                subtitle: "Allow Flash under Location Services in Privacy & Security".to_owned(),
                accessory: "",
                icon_key: "wifi.access",
                kind: WifiRowKind::AccessPrivacy,
            });
            key_groups.push(vec![
                "Network names are hidden".to_owned(),
                "Location".to_owned(),
            ]);
        }
        RadioAccess::ServicesOff => {
            rows.push(WifiRow {
                stable_id: "access".to_owned(),
                title: "Location Services is off".to_owned(),
                subtitle: "Wi-Fi names need it; turn it on in Privacy & Security".to_owned(),
                accessory: "",
                icon_key: "wifi.access",
                kind: WifiRowKind::AccessPrivacy,
            });
            key_groups.push(vec![
                "Location Services is off".to_owned(),
                "Location".to_owned(),
            ]);
        }
        RadioAccess::Allowed => {
            for net in nearby {
                let (_, bars) = signal_level(net.rssi_dbm);
                let subtitle = if net.joining {
                    "Joining\u{2026}".to_owned()
                } else {
                    let mut parts: Vec<String> = Vec::with_capacity(3);
                    if net.known {
                        parts.push("Known".to_owned());
                    }
                    parts.push(if net.secured { "Secured" } else { "Open" }.to_owned());
                    let bands = format_bands(net.bands);
                    if !bands.is_empty() {
                        parts.push(bands);
                    }
                    parts.join(" \u{00b7} ")
                };
                let kind = if net.joining {
                    WifiRowKind::NetworkJoining {
                        ssid: net.ssid.clone(),
                    }
                } else if net.known || !net.secured {
                    WifiRowKind::NetworkJoin {
                        ssid: net.ssid.clone(),
                    }
                } else {
                    WifiRowKind::NetworkSettings {
                        ssid: net.ssid.clone(),
                    }
                };
                key_groups.push(vec![net.ssid.clone()]);
                rows.push(WifiRow {
                    stable_id: format!("net.{}", hex_encode(net.ssid.as_bytes())),
                    title: net.ssid.clone(),
                    subtitle,
                    accessory: "",
                    icon_key: signal_icon(bars),
                    kind,
                });
            }
        }
        RadioAccess::Unknown => {}
    }
}

impl PluginView for WifiView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() {
            for (slot, _) in (0_u32..).zip(&self.rows).take(out.capacity()) {
                out.push(Hit {
                    plugin: PluginId::WIFI,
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
        search_keys(&self.keys, PluginId::WIFI, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let row = self.rows.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::WifiNetwork,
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

/// Wi-Fi networks plugin with SSID merging and per-visit stable ordering.
pub struct WifiPlugin {
    view: ArcSwap<WifiView>,
    visit_order: Mutex<Vec<String>>,
}

impl Default for WifiPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl WifiPlugin {
    /// Creates an empty Wi-Fi plugin.
    #[must_use]
    pub fn new() -> Self {
        Self {
            view: ArcSwap::from_pointee(WifiView::default()),
            visit_order: Mutex::new(Vec::new()),
        }
    }

    /// Validates, merges, and publishes a new Wi-Fi snapshot.
    ///
    /// A count of 0 with `power == RadioPower::Unknown` clears the scope and resets visit order.
    pub fn set_networks(
        &self,
        status: RadioStatus,
        records: &[WifiNetworkRecord],
    ) -> Result<(), Error> {
        if records.len() > MAX_WIFI_RECORDS {
            return Err(Error::InvalidArgument { what: "count" });
        }
        let mut current: Option<&WifiNetworkRecord> = None;
        for rec in records {
            if rec.bands & !WIFI_BANDS_MASK != 0 {
                return Err(Error::InvalidArgument { what: "bands" });
            }
            if rec.flags & !WIFI_NETWORK_FLAGS_MASK != 0 {
                return Err(Error::InvalidArgument { what: "flags" });
            }
            if rec.ssid.len() > MAX_WIFI_SSID_BYTES {
                return Err(Error::InvalidArgument { what: "ssid" });
            }
            let is_current = rec.flags & WIFI_NETWORK_FLAG_CURRENT != 0;
            if rec.ssid.is_empty() && !is_current {
                return Err(Error::InvalidArgument { what: "ssid" });
            }
            if is_current {
                if current.is_some() {
                    return Err(Error::InvalidArgument { what: "flags" });
                }
                current = Some(rec);
            }
        }

        let mut order = lock(&self.visit_order);
        if records.is_empty() && status.power == RadioPower::Unknown {
            order.clear();
            self.view.store(Arc::new(WifiView::default()));
            return Ok(());
        }

        let current_ssid = current.map(|c| c.ssid.as_str()).filter(|s| !s.is_empty());
        let mut by_ssid: HashMap<&str, MergedNetwork> = HashMap::new();
        for rec in records {
            if rec.flags & WIFI_NETWORK_FLAG_CURRENT != 0 {
                continue;
            }
            if current_ssid == Some(rec.ssid.as_str()) {
                continue;
            }
            let known = rec.flags & WIFI_NETWORK_FLAG_KNOWN != 0;
            let secured = rec.flags & WIFI_NETWORK_FLAG_SECURED != 0;
            let joining = rec.flags & WIFI_NETWORK_FLAG_JOINING != 0;
            by_ssid
                .entry(rec.ssid.as_str())
                .and_modify(|m| {
                    if rec.rssi_dbm != 0 && (m.rssi_dbm == 0 || rec.rssi_dbm > m.rssi_dbm) {
                        m.rssi_dbm = rec.rssi_dbm;
                    }
                    m.bands |= rec.bands;
                    m.known |= known;
                    m.secured |= secured;
                    m.joining |= joining;
                })
                .or_insert_with(|| MergedNetwork {
                    ssid: rec.ssid.clone(),
                    rssi_dbm: rec.rssi_dbm,
                    bands: rec.bands,
                    known,
                    secured,
                    joining,
                });
        }

        let mut merged: Vec<MergedNetwork> = by_ssid.into_values().collect();
        merged.sort_by(|a, b| {
            b.known
                .cmp(&a.known)
                .then_with(|| rssi_cmp(b.rssi_dbm, a.rssi_dbm))
                .then_with(|| a.ssid.cmp(&b.ssid))
        });
        merged.truncate(MAX_WIFI_ROWS);

        if order.is_empty() {
            *order = merged.iter().map(|n| n.ssid.clone()).collect();
        } else {
            let pos: HashMap<String, usize> = order
                .iter()
                .enumerate()
                .map(|(i, s)| (s.clone(), i))
                .collect();
            merged.sort_by_key(|n| pos.get(&n.ssid).copied().unwrap_or(usize::MAX));
            for n in &merged {
                if !pos.contains_key(&n.ssid) {
                    order.push(n.ssid.clone());
                }
            }
        }

        self.view
            .store(Arc::new(WifiView::build(status, current, &merged)));
        Ok(())
    }
}

fn rssi_cmp(a: i32, b: i32) -> std::cmp::Ordering {
    let norm = |v: i32| if v == 0 { i32::MIN } else { v };
    norm(a).cmp(&norm(b))
}

fn wifi_settings_action() -> Action {
    #[cfg(target_os = "macos")]
    {
        Action::OpenUrl(WIFI_SETTINGS_URL.to_owned())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Action::None
    }
}

fn privacy_settings_action() -> Action {
    #[cfg(target_os = "macos")]
    {
        Action::OpenUrl(PRIVACY_SETTINGS_URL.to_owned())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Action::None
    }
}

impl Plugin for WifiPlugin {
    fn id(&self) -> u16 {
        PluginId::WIFI
    }

    fn name(&self) -> &'static str {
        "wifi"
    }

    fn scope(&self) -> Scope {
        Scope::Wifi
    }

    fn learns(&self) -> bool {
        false
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.view.load_full()
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        let view = self.view.load();
        let row = view
            .rows
            .iter()
            .find(|r| r.stable_id == stable_id)
            .ok_or(Error::NotFound {
                what: "wifi network",
            })?;
        match (&row.kind, pick) {
            (WifiRowKind::NoRadio | WifiRowKind::NetworkJoining { .. }, Pick::Primary)
            | (
                WifiRowKind::Current {
                    has_name: false, ..
                }
                | WifiRowKind::NoRadio
                | WifiRowKind::PowerOff
                | WifiRowKind::PowerOn
                | WifiRowKind::AccessAsk
                | WifiRowKind::AccessPrivacy,
                Pick::Alternate,
            ) => Ok(Action::None),
            (WifiRowKind::PowerOff, Pick::Primary) => Ok(Action::System("wifi_off".to_owned())),
            (WifiRowKind::PowerOn, Pick::Primary) => Ok(Action::System("wifi_on".to_owned())),
            (WifiRowKind::Current { .. } | WifiRowKind::NetworkSettings { .. }, Pick::Primary) => {
                Ok(wifi_settings_action())
            }
            (
                WifiRowKind::Current {
                    has_name: true,
                    ssid,
                }
                | WifiRowKind::NetworkJoin { ssid }
                | WifiRowKind::NetworkSettings { ssid }
                | WifiRowKind::NetworkJoining { ssid },
                Pick::Alternate,
            ) => Ok(Action::CopyText(ssid.clone())),
            (WifiRowKind::AccessAsk, Pick::Primary) => Ok(Action::AllowWifiNames),
            (WifiRowKind::AccessPrivacy, Pick::Primary) => Ok(privacy_settings_action()),
            (WifiRowKind::NetworkJoin { ssid }, Pick::Primary) => {
                Ok(Action::JoinWifiNetwork(ssid.clone()))
            }
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let view = self.view.load();
        let Some(row) = view.rows.iter().find(|r| r.stable_id == stable_id) else {
            return;
        };
        match &row.kind {
            WifiRowKind::NoRadio => {}
            WifiRowKind::PowerOff => out.push(TURN_OFF),
            WifiRowKind::PowerOn => out.push(TURN_ON),
            WifiRowKind::Current { has_name, .. } => {
                #[cfg(target_os = "macos")]
                out.push(OPEN_WIFI_SETTINGS);
                if *has_name {
                    out.push(COPY_NAME);
                }
            }
            WifiRowKind::AccessAsk => out.push(ALLOW_NAMES),
            WifiRowKind::AccessPrivacy => {
                #[cfg(target_os = "macos")]
                out.push(OPEN_PRIVACY);
            }
            WifiRowKind::NetworkJoin { .. } => {
                out.push(JOIN_NETWORK);
                out.push(COPY_NAME);
            }
            WifiRowKind::NetworkSettings { .. } => {
                #[cfg(target_os = "macos")]
                out.push(JOIN_IN_WIFI_SETTINGS);
                out.push(COPY_NAME);
            }
            WifiRowKind::NetworkJoining { .. } => {
                out.push(COPY_NAME);
            }
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of_actions(&[JOIN_NETWORK, COPY_NAME], out);
    }
}

#[cfg(test)]
mod tests {
    use flash_search::{Boosts, CHUNK, DefaultMatcher, FoldedQuery, Matcher, Query, Sink};

    use super::{MAX_WIFI_ROWS, WifiNetworkRecord, WifiPlugin, format_bands, signal_level};
    use crate::abi::Pick;
    use crate::abi_monitor::{
        RadioAccess, RadioPower, RadioStatus, WIFI_BAND_2GHZ, WIFI_BAND_5GHZ, WIFI_BAND_6GHZ,
        WIFI_NETWORK_FLAG_CURRENT, WIFI_NETWORK_FLAG_JOINING, WIFI_NETWORK_FLAG_KNOWN,
        WIFI_NETWORK_FLAG_SECURED,
    };
    use crate::action::Action;
    use crate::plugin::{Plugin, RowInput, RowScratch};

    fn net(ssid: &str, rssi: i32, bands: u32, flags: u32) -> WifiNetworkRecord {
        WifiNetworkRecord {
            ssid: ssid.to_owned(),
            rssi_dbm: rssi,
            bands,
            flags,
            transmit_rate_mbps: 0,
        }
    }

    fn browse(plugin: &WifiPlugin) -> Vec<(String, String, String)> {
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
        let mut sink = Sink::new(128);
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
                    r.stable_id.to_owned(),
                    r.title.to_owned(),
                    r.subtitle.to_owned(),
                ))
            })
            .collect()
    }

    #[test]
    fn same_ssid_records_merge_with_the_strongest_signal_and_all_bands() {
        let plugin = WifiPlugin::new();
        let status = RadioStatus {
            power: RadioPower::On,
            access: RadioAccess::Allowed,
        };
        plugin
            .set_networks(
                status,
                &[
                    net("Office", -75, WIFI_BAND_2GHZ, WIFI_NETWORK_FLAG_SECURED),
                    net(
                        "Office",
                        -52,
                        WIFI_BAND_5GHZ,
                        WIFI_NETWORK_FLAG_KNOWN | WIFI_NETWORK_FLAG_SECURED,
                    ),
                ],
            )
            .unwrap();
        let rows = browse(&plugin);
        assert_eq!(rows.len(), 2); // power + merged Office
        assert_eq!(rows[1].1, "Office");
        assert_eq!(rows[1].2, "Known \u{00b7} Secured \u{00b7} 2.4 and 5 GHz");
        assert_eq!(
            format_bands(WIFI_BAND_2GHZ | WIFI_BAND_5GHZ | WIFI_BAND_6GHZ),
            "2.4, 5 and 6 GHz"
        );
    }

    #[test]
    fn signal_words_follow_the_threshold_table() {
        assert_eq!(signal_level(-55), ("Strong signal", 3));
        assert_eq!(signal_level(-60), ("Strong signal", 3));
        assert_eq!(signal_level(-65), ("Fair signal", 2));
        assert_eq!(signal_level(-70), ("Fair signal", 2));
        assert_eq!(signal_level(-71), ("Weak signal", 1));
    }

    #[test]
    fn hidden_names_show_current_network_and_access_row() {
        let plugin = WifiPlugin::new();
        let status = RadioStatus {
            power: RadioPower::On,
            access: RadioAccess::NotDetermined,
        };
        let mut cur = net("", -54, WIFI_BAND_5GHZ, WIFI_NETWORK_FLAG_CURRENT);
        cur.transmit_rate_mbps = 866;
        plugin.set_networks(status, &[cur]).unwrap();
        let rows = browse(&plugin);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].1, "Turn Wi-Fi Off");
        assert_eq!(rows[1].1, "Current network");
        assert_eq!(
            rows[1].2,
            "Connected \u{00b7} 5 GHz \u{00b7} Strong signal \u{00b7} 866 Mbps"
        );
        assert_eq!(rows[2].1, "Show Network Names");
        assert_eq!(
            plugin.activate("access", "", Pick::Primary).unwrap(),
            Action::AllowWifiNames
        );
    }

    #[test]
    fn known_and_open_networks_join_and_others_go_to_settings() {
        let plugin = WifiPlugin::new();
        let status = RadioStatus {
            power: RadioPower::On,
            access: RadioAccess::Allowed,
        };
        plugin
            .set_networks(
                status,
                &[
                    net(
                        "KnownNet",
                        -55,
                        WIFI_BAND_5GHZ,
                        WIFI_NETWORK_FLAG_KNOWN | WIFI_NETWORK_FLAG_SECURED,
                    ),
                    net("OpenCafe", -65, WIFI_BAND_2GHZ, 0),
                    net("Locked", -68, WIFI_BAND_5GHZ, WIFI_NETWORK_FLAG_SECURED),
                    net("JoiningNet", -60, WIFI_BAND_5GHZ, WIFI_NETWORK_FLAG_JOINING),
                ],
            )
            .unwrap();
        let rows = browse(&plugin);
        assert_eq!(
            plugin.activate(&rows[1].0, "", Pick::Primary).unwrap(),
            Action::JoinWifiNetwork("KnownNet".to_owned())
        );
        let open_id = rows.iter().find(|r| r.1 == "OpenCafe").unwrap().0.clone();
        assert_eq!(
            plugin.activate(&open_id, "", Pick::Primary).unwrap(),
            Action::JoinWifiNetwork("OpenCafe".to_owned())
        );
        let joining_id = rows.iter().find(|r| r.1 == "JoiningNet").unwrap().0.clone();
        assert_eq!(
            plugin.activate(&joining_id, "", Pick::Primary).unwrap(),
            Action::None
        );
    }

    #[test]
    fn feed_rules_refuse_two_current_long_ssids_and_unknown_bands() {
        let plugin = WifiPlugin::new();
        let status = RadioStatus {
            power: RadioPower::On,
            access: RadioAccess::Allowed,
        };
        assert!(
            plugin
                .set_networks(
                    status,
                    &[
                        net("A", -50, WIFI_BAND_5GHZ, WIFI_NETWORK_FLAG_CURRENT),
                        net("B", -50, WIFI_BAND_5GHZ, WIFI_NETWORK_FLAG_CURRENT),
                    ]
                )
                .is_err()
        );
        assert!(
            plugin
                .set_networks(status, &[net(&"a".repeat(97), -50, WIFI_BAND_5GHZ, 0)])
                .is_err()
        );
        assert!(
            plugin
                .set_networks(status, &[net(&"a".repeat(96), -50, WIFI_BAND_5GHZ, 0)])
                .is_ok()
        );
        assert!(
            plugin
                .set_networks(status, &[net("BadBand", -50, 1 << 7, 0)])
                .is_err()
        );
    }

    #[test]
    fn the_row_cap_keeps_the_strongest() {
        let plugin = WifiPlugin::new();
        let status = RadioStatus {
            power: RadioPower::On,
            access: RadioAccess::Allowed,
        };
        let recs: Vec<WifiNetworkRecord> = (0..80)
            .map(|i| net(&format!("Net-{i:02}"), -90 + (i % 40), WIFI_BAND_5GHZ, 0))
            .collect();
        plugin.set_networks(status, &recs).unwrap();
        // 1 power row + 64 capped network rows
        assert_eq!(browse(&plugin).len(), 1 + MAX_WIFI_ROWS);
    }
}
