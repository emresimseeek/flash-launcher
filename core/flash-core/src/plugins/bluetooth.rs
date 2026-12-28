//! Paired Bluetooth devices plugin, held in RAM only while the Bluetooth Devices scope is open.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use crate::abi::{MAX_APP_STRING_BYTES, Pick, PluginId, RecordKind, Scope};
use crate::abi_monitor::{
    BLUETOOTH_DEVICE_FLAG_CONNECTED, BLUETOOTH_DEVICE_FLAG_CONNECTING,
    BLUETOOTH_DEVICE_FLAG_DISCONNECTING, BLUETOOTH_DEVICE_FLAGS_MASK, RadioAccess, RadioPower,
    RadioStatus,
};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
#[cfg(target_os = "macos")]
use crate::row_actions::PRIMARY_ENTER;
use crate::row_actions::{ActionsOut, ENTER, RowAction, RowPlace, Shortcut, shortcuts_of_actions};
use crate::sync::lock;

/// Maximum paired Bluetooth device records accepted in one feed.
pub const MAX_BLUETOOTH_DEVICES: usize = 128;
/// Maximum byte length of a Bluetooth device address string.
pub const MAX_BLUETOOTH_ADDRESS_BYTES: usize = 32;

const CONNECT_ACTION: RowAction = RowAction::activate(Pick::Primary, ENTER, "Connect", "Connect");
const DISCONNECT_ACTION: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Disconnect", "Disconnect");

#[cfg(target_os = "macos")]
const OPEN_BT_SETTINGS: RowAction = RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Open Bluetooth Settings",
    "Open Bluetooth Settings",
);
#[cfg(target_os = "macos")]
const OPEN_BT_SETTINGS_PRIMARY: RowAction = RowAction::activate(
    Pick::Primary,
    ENTER,
    "Open Bluetooth Settings",
    "Open Bluetooth Settings",
);
#[cfg(target_os = "macos")]
const OPEN_PRIVACY_PRIMARY: RowAction = RowAction::activate(
    Pick::Primary,
    ENTER,
    "Open Privacy & Security",
    "Open Privacy & Security",
);
#[cfg(target_os = "macos")]
const BT_SETTINGS_URL: &str = "x-apple.systempreferences:com.apple.BluetoothSettings";
#[cfg(target_os = "macos")]
const PRIVACY_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension";

/// One paired Bluetooth device fed by the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothDeviceRecord {
    /// OS-formatted Bluetooth device address; unique and non-empty.
    pub address: String,
    /// Display name; may be empty (falls back to address).
    pub name: String,
    /// Unix seconds of last use; `0` when unknown.
    pub last_used_s: i64,
    /// Bluetooth Class of Device major part.
    pub class_major: u32,
    /// Bluetooth Class of Device minor part.
    pub class_minor: u32,
    /// `BLUETOOTH_DEVICE_FLAG_*` bits.
    pub flags: u32,
}

/// Maps Bluetooth Class of Device `(major, minor)` to `(label, icon_key)`.
#[must_use]
pub fn classify_device(major: u32, minor: u32) -> (&'static str, &'static str) {
    match major {
        0x01 => ("Computer", "bluetooth.computer"),
        0x02 => ("Phone", "bluetooth.phone"),
        0x04 => match minor {
            0x01 | 0x02 => ("Headset", "bluetooth.headphones"),
            0x05 | 0x07 | 0x08 | 0x0a | 0x0f => ("Speaker", "bluetooth.speaker"),
            0x06 => ("Headphones", "bluetooth.headphones"),
            _ => ("", "bluetooth.other"),
        },
        0x05 => {
            let sub1 = minor & 0x30;
            let sub2 = minor & 0x0f;
            if sub2 == 0x01 || sub2 == 0x02 {
                ("Game Controller", "bluetooth.gamepad")
            } else if sub1 == 0x10 {
                ("Keyboard", "bluetooth.keyboard")
            } else if sub1 == 0x20 {
                ("Mouse", "bluetooth.mouse")
            } else if sub1 == 0x30 {
                ("Keyboard", "bluetooth.keyboard")
            } else {
                ("", "bluetooth.other")
            }
        }
        0x07 if minor == 0x01 => ("Watch", "bluetooth.watch"),
        _ => ("", "bluetooth.other"),
    }
}

#[derive(Debug, Clone)]
enum BtRowKind {
    StatusNone,
    StatusPrivacy,
    StatusBtSettings,
    Device {
        address: String,
        connected: bool,
        pending: bool,
    },
}

#[derive(Debug, Clone)]
struct BtRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: &'static str,
    icon_key: &'static str,
    kind: BtRowKind,
}

#[derive(Debug, Default)]
struct BluetoothView {
    rows: Vec<BtRow>,
    keys: KeySet,
}

impl BluetoothView {
    fn build(status: RadioStatus, ordered: &[BluetoothDeviceRecord]) -> Self {
        let mut rows: Vec<BtRow> = Vec::new();
        let mut key_groups: Vec<Vec<String>> = Vec::new();
        if let Some((row, keys)) = status_row(status, ordered.is_empty()) {
            rows.push(row);
            key_groups.push(keys);
        } else if status.power == RadioPower::On {
            for dev in ordered {
                let (row, keys) = device_row(dev);
                rows.push(row);
                key_groups.push(keys);
            }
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

#[cfg(not(target_os = "linux"))]
const NO_BLUETOOTH: &str = "No Bluetooth on this Mac";
#[cfg(target_os = "linux")]
const NO_BLUETOOTH: &str = "No Bluetooth on this computer";

fn status_row(status: RadioStatus, empty: bool) -> Option<(BtRow, Vec<String>)> {
    if status.power == RadioPower::Unavailable {
        return Some((
            BtRow {
                stable_id: "status.unavailable".to_owned(),
                title: NO_BLUETOOTH.to_owned(),
                subtitle: String::new(),
                accessory: "",
                icon_key: "bluetooth.other",
                kind: BtRowKind::StatusNone,
            },
            vec![NO_BLUETOOTH.to_owned()],
        ));
    }
    if status.access == RadioAccess::Denied {
        return Some((
            BtRow {
                stable_id: "status.denied".to_owned(),
                title: "Flash can't see your Bluetooth devices".to_owned(),
                subtitle: "Allow Flash under Bluetooth in Privacy & Security".to_owned(),
                accessory: "",
                icon_key: "bluetooth.other",
                kind: BtRowKind::StatusPrivacy,
            },
            vec!["Bluetooth".to_owned(), "Privacy".to_owned()],
        ));
    }
    if status.power == RadioPower::Off {
        return Some((
            BtRow {
                stable_id: "status.off".to_owned(),
                title: "Bluetooth is off".to_owned(),
                subtitle: String::new(),
                accessory: "",
                icon_key: "bluetooth.other",
                kind: BtRowKind::StatusBtSettings,
            },
            vec!["Bluetooth is off".to_owned()],
        ));
    }
    if status.power == RadioPower::On && empty {
        return Some((
            BtRow {
                stable_id: "status.empty".to_owned(),
                title: "No paired devices".to_owned(),
                subtitle: String::new(),
                accessory: "",
                icon_key: "bluetooth.other",
                kind: BtRowKind::StatusBtSettings,
            },
            vec!["No paired devices".to_owned()],
        ));
    }
    None
}

fn device_row(dev: &BluetoothDeviceRecord) -> (BtRow, Vec<String>) {
    let title = if dev.name.is_empty() {
        dev.address.clone()
    } else {
        dev.name.clone()
    };
    let connected = dev.flags & BLUETOOTH_DEVICE_FLAG_CONNECTED != 0;
    let connecting = dev.flags & BLUETOOTH_DEVICE_FLAG_CONNECTING != 0;
    let disconnecting = dev.flags & BLUETOOTH_DEVICE_FLAG_DISCONNECTING != 0;
    let pending = connecting || disconnecting;
    let state_word = if connecting {
        "Connecting\u{2026}"
    } else if disconnecting {
        "Disconnecting\u{2026}"
    } else if connected {
        "Connected"
    } else {
        "Not connected"
    };
    let (class_word, icon_key) = classify_device(dev.class_major, dev.class_minor);
    let subtitle = if class_word.is_empty() {
        state_word.to_owned()
    } else {
        format!("{state_word} \u{00b7} {class_word}")
    };
    let accessory = if connected && !pending {
        "Connected"
    } else {
        ""
    };
    let mut keys = vec![title.clone()];
    if !class_word.is_empty() {
        keys.push(class_word.to_owned());
    }
    (
        BtRow {
            stable_id: format!("device.{}", dev.address),
            title,
            subtitle,
            accessory,
            icon_key,
            kind: BtRowKind::Device {
                address: dev.address.clone(),
                connected,
                pending,
            },
        },
        keys,
    )
}

impl PluginView for BluetoothView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() {
            for (slot, _) in (0_u32..).zip(&self.rows).take(out.capacity()) {
                out.push(Hit {
                    plugin: PluginId::BLUETOOTH,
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
        search_keys(&self.keys, PluginId::BLUETOOTH, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let row = self.rows.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::BluetoothDevice,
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

/// Paired Bluetooth devices plugin with per-visit stable ordering.
pub struct BluetoothPlugin {
    view: ArcSwap<BluetoothView>,
    visit_order: Mutex<Vec<String>>,
}

impl Default for BluetoothPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl BluetoothPlugin {
    /// Creates an empty Bluetooth plugin.
    #[must_use]
    pub fn new() -> Self {
        Self {
            view: ArcSwap::from_pointee(BluetoothView::default()),
            visit_order: Mutex::new(Vec::new()),
        }
    }

    /// Validates and replaces the paired device snapshot.
    ///
    /// A count of 0 with `power == RadioPower::Unknown` clears the scope and resets visit order.
    pub fn set_devices(
        &self,
        status: RadioStatus,
        records: &[BluetoothDeviceRecord],
    ) -> Result<(), Error> {
        if records.len() > MAX_BLUETOOTH_DEVICES {
            return Err(Error::InvalidArgument { what: "count" });
        }
        let mut seen: HashSet<&str> = HashSet::with_capacity(records.len());
        for rec in records {
            if rec.address.is_empty() || rec.address.len() > MAX_BLUETOOTH_ADDRESS_BYTES {
                return Err(Error::InvalidArgument { what: "address" });
            }
            if !seen.insert(rec.address.as_str()) {
                return Err(Error::InvalidArgument { what: "address" });
            }
            if rec.name.len() > MAX_APP_STRING_BYTES {
                return Err(Error::InvalidArgument { what: "name" });
            }
            if rec.flags & !BLUETOOTH_DEVICE_FLAGS_MASK != 0 {
                return Err(Error::InvalidArgument { what: "flags" });
            }
        }

        let mut order = lock(&self.visit_order);
        if records.is_empty() && status.power == RadioPower::Unknown {
            order.clear();
            self.view.store(Arc::new(BluetoothView::default()));
            return Ok(());
        }

        let mut sorted: Vec<BluetoothDeviceRecord> = records.to_vec();
        if order.is_empty() {
            sorted.sort_by(|a, b| {
                let a_conn = a.flags & BLUETOOTH_DEVICE_FLAG_CONNECTED != 0;
                let b_conn = b.flags & BLUETOOTH_DEVICE_FLAG_CONNECTED != 0;
                b_conn
                    .cmp(&a_conn)
                    .then_with(|| b.last_used_s.cmp(&a.last_used_s))
                    .then_with(|| {
                        let na = if a.name.is_empty() {
                            &a.address
                        } else {
                            &a.name
                        };
                        let nb = if b.name.is_empty() {
                            &b.address
                        } else {
                            &b.name
                        };
                        na.to_ascii_lowercase().cmp(&nb.to_ascii_lowercase())
                    })
            });
            *order = sorted.iter().map(|d| d.address.clone()).collect();
        } else {
            let pos: HashMap<String, usize> = order
                .iter()
                .enumerate()
                .map(|(i, a)| (a.clone(), i))
                .collect();
            sorted.sort_by_key(|d| pos.get(&d.address).copied().unwrap_or(usize::MAX));
            for d in &sorted {
                if !pos.contains_key(&d.address) {
                    order.push(d.address.clone());
                }
            }
        }

        self.view
            .store(Arc::new(BluetoothView::build(status, &sorted)));
        Ok(())
    }
}

fn bt_settings_action() -> Action {
    #[cfg(target_os = "macos")]
    {
        Action::OpenUrl(BT_SETTINGS_URL.to_owned())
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

impl Plugin for BluetoothPlugin {
    fn id(&self) -> u16 {
        PluginId::BLUETOOTH
    }

    fn name(&self) -> &'static str {
        "bluetooth"
    }

    fn scope(&self) -> Scope {
        Scope::Bluetooth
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
                what: "bluetooth device",
            })?;
        match (&row.kind, pick) {
            (BtRowKind::StatusNone, Pick::Primary | Pick::Alternate)
            | (BtRowKind::StatusPrivacy | BtRowKind::StatusBtSettings, Pick::Alternate) => {
                Ok(Action::None)
            }
            (BtRowKind::StatusPrivacy, Pick::Primary) => Ok(privacy_settings_action()),
            (BtRowKind::StatusBtSettings, Pick::Primary)
            | (BtRowKind::Device { .. }, Pick::Alternate) => Ok(bt_settings_action()),
            (
                BtRowKind::Device {
                    address,
                    connected,
                    pending,
                },
                Pick::Primary,
            ) => {
                if *pending {
                    Ok(Action::None)
                } else {
                    let op = if *connected { "disconnect" } else { "connect" };
                    Ok(Action::SetBluetoothConnection(format!("{op}\n{address}")))
                }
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
            BtRowKind::StatusNone => {}
            BtRowKind::StatusPrivacy => {
                #[cfg(target_os = "macos")]
                out.push(OPEN_PRIVACY_PRIMARY);
            }
            BtRowKind::StatusBtSettings => {
                #[cfg(target_os = "macos")]
                out.push(OPEN_BT_SETTINGS_PRIMARY);
            }
            BtRowKind::Device {
                connected, pending, ..
            } => {
                if !*pending {
                    out.push(if *connected {
                        DISCONNECT_ACTION
                    } else {
                        CONNECT_ACTION
                    });
                }
                #[cfg(target_os = "macos")]
                out.push(OPEN_BT_SETTINGS);
            }
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        #[cfg(target_os = "macos")]
        {
            shortcuts_of_actions(&[CONNECT_ACTION, OPEN_BT_SETTINGS], out);
        }
        #[cfg(not(target_os = "macos"))]
        {
            shortcuts_of_actions(&[CONNECT_ACTION], out);
        }
    }
}

#[cfg(test)]
mod tests {
    use flash_search::{Boosts, CHUNK, DefaultMatcher, FoldedQuery, Matcher, Query, Sink};

    use super::{BluetoothDeviceRecord, BluetoothPlugin, classify_device};
    use crate::abi::Pick;
    use crate::abi_monitor::{
        BLUETOOTH_DEVICE_FLAG_CONNECTED, BLUETOOTH_DEVICE_FLAG_CONNECTING, RadioAccess, RadioPower,
        RadioStatus,
    };
    use crate::action::Action;
    use crate::plugin::{Plugin, RowInput, RowScratch};

    fn dev(addr: &str, name: &str, last_used: i64, flags: u32) -> BluetoothDeviceRecord {
        BluetoothDeviceRecord {
            address: addr.to_owned(),
            name: name.to_owned(),
            last_used_s: last_used,
            class_major: 0x04,
            class_minor: 0x06,
            flags,
        }
    }

    fn browse(plugin: &BluetoothPlugin) -> Vec<(String, String, String)> {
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
                    r.stable_id.to_owned(),
                    r.title.to_owned(),
                    r.subtitle.to_owned(),
                ))
            })
            .collect()
    }

    #[test]
    fn status_rows_cover_unavailable_denied_off_and_empty() {
        let plugin = BluetoothPlugin::new();
        plugin
            .set_devices(
                RadioStatus {
                    power: RadioPower::Unavailable,
                    access: RadioAccess::Allowed,
                },
                &[],
            )
            .unwrap();
        let expected = if cfg!(target_os = "linux") {
            "No Bluetooth on this computer"
        } else {
            "No Bluetooth on this Mac"
        };
        assert_eq!(browse(&plugin)[0].1, expected);

        plugin
            .set_devices(
                RadioStatus {
                    power: RadioPower::On,
                    access: RadioAccess::Denied,
                },
                &[dev("aa-bb", "AirPods", 10, BLUETOOTH_DEVICE_FLAG_CONNECTED)],
            )
            .unwrap();
        let denied = browse(&plugin);
        assert_eq!(denied.len(), 1);
        assert_eq!(denied[0].1, "Flash can't see your Bluetooth devices");

        plugin
            .set_devices(
                RadioStatus {
                    power: RadioPower::Off,
                    access: RadioAccess::Allowed,
                },
                &[],
            )
            .unwrap();
        assert_eq!(browse(&plugin)[0].1, "Bluetooth is off");

        plugin
            .set_devices(
                RadioStatus {
                    power: RadioPower::On,
                    access: RadioAccess::Allowed,
                },
                &[],
            )
            .unwrap();
        assert_eq!(browse(&plugin)[0].1, "No paired devices");
    }

    #[test]
    fn class_words_and_icon_keys() {
        assert_eq!(
            classify_device(0x04, 0x06),
            ("Headphones", "bluetooth.headphones")
        );
        assert_eq!(
            classify_device(0x04, 0x01),
            ("Headset", "bluetooth.headphones")
        );
        assert_eq!(
            classify_device(0x04, 0x05),
            ("Speaker", "bluetooth.speaker")
        );
        assert_eq!(
            classify_device(0x05, 0x10),
            ("Keyboard", "bluetooth.keyboard")
        );
        assert_eq!(classify_device(0x05, 0x20), ("Mouse", "bluetooth.mouse"));
        assert_eq!(
            classify_device(0x05, 0x02),
            ("Game Controller", "bluetooth.gamepad")
        );
        assert_eq!(classify_device(0x02, 0x00), ("Phone", "bluetooth.phone"));
        assert_eq!(
            classify_device(0x01, 0x00),
            ("Computer", "bluetooth.computer")
        );
        assert_eq!(classify_device(0x07, 0x01), ("Watch", "bluetooth.watch"));
        assert_eq!(classify_device(0x1f, 0x00), ("", "bluetooth.other"));
    }

    #[test]
    fn first_feed_orders_connected_then_recent_and_later_feeds_keep_order() {
        let plugin = BluetoothPlugin::new();
        let on = RadioStatus {
            power: RadioPower::On,
            access: RadioAccess::Allowed,
        };
        plugin
            .set_devices(
                on,
                &[
                    dev("22", "Keyboard", 200, 0),
                    dev("11", "AirPods Pro", 100, BLUETOOTH_DEVICE_FLAG_CONNECTED),
                    dev("33", "Mouse", 50, 0),
                ],
            )
            .unwrap();
        let ids: Vec<String> = browse(&plugin).into_iter().map(|r| r.0).collect();
        assert_eq!(ids, vec!["device.11", "device.22", "device.33"]);

        // Now "33" connects and "44" appears; original order is preserved and "44" appends.
        plugin
            .set_devices(
                on,
                &[
                    dev("33", "Mouse", 300, BLUETOOTH_DEVICE_FLAG_CONNECTED),
                    dev("11", "AirPods Pro", 100, 0),
                    dev("22", "Keyboard", 200, 0),
                    dev("44", "Speaker", 400, 0),
                ],
            )
            .unwrap();
        let ids2: Vec<String> = browse(&plugin).into_iter().map(|r| r.0).collect();
        assert_eq!(
            ids2,
            vec!["device.11", "device.22", "device.33", "device.44"]
        );
    }

    #[test]
    fn primary_actions_and_pending_state() {
        let plugin = BluetoothPlugin::new();
        let on = RadioStatus {
            power: RadioPower::On,
            access: RadioAccess::Allowed,
        };
        plugin
            .set_devices(
                on,
                &[
                    dev("11", "AirPods", 100, BLUETOOTH_DEVICE_FLAG_CONNECTED),
                    dev("22", "Keyboard", 90, 0),
                    dev("33", "Mouse", 80, BLUETOOTH_DEVICE_FLAG_CONNECTING),
                ],
            )
            .unwrap();
        assert_eq!(
            plugin.activate("device.11", "", Pick::Primary).unwrap(),
            Action::SetBluetoothConnection("disconnect\n11".to_owned())
        );
        assert_eq!(
            plugin.activate("device.22", "", Pick::Primary).unwrap(),
            Action::SetBluetoothConnection("connect\n22".to_owned())
        );
        assert_eq!(
            plugin.activate("device.33", "", Pick::Primary).unwrap(),
            Action::None
        );
        assert!(plugin.activate("device.99", "", Pick::Primary).is_err());
    }

    #[test]
    fn feed_rules_refuse_repeats_and_empty_addresses() {
        let plugin = BluetoothPlugin::new();
        let on = RadioStatus {
            power: RadioPower::On,
            access: RadioAccess::Allowed,
        };
        assert!(plugin.set_devices(on, &[dev("", "Bad", 0, 0)]).is_err());
        assert!(
            plugin
                .set_devices(on, &[dev("aa", "A", 0, 0), dev("aa", "B", 0, 0)])
                .is_err()
        );
    }
}
