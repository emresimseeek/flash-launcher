//! NetworkManager Wi-Fi client over `gio::DBusConnection`, with honest detection when
//! another service (`iwd` or `systemd-networkd`) manages networking instead.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use flash_core::Core;
use flash_core::abi_monitor::{
    RadioAccess, RadioPower, RadioStatus, WIFI_BAND_2GHZ, WIFI_BAND_5GHZ, WIFI_BAND_6GHZ,
    WIFI_NETWORK_FLAG_CURRENT, WIFI_NETWORK_FLAG_KNOWN, WIFI_NETWORK_FLAG_SECURED,
};
use flash_core::plugins::wifi::WifiNetworkRecord;
use gtk4::gio::{self, prelude::*};
use gtk4::glib;

use super::bluetooth::dict_lookup;

const NM_BUS: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM_IFACE: &str = "org.freedesktop.NetworkManager";
const NM_DEVICE_IFACE: &str = "org.freedesktop.NetworkManager.Device";
const NM_WIRELESS_IFACE: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const NM_AP_IFACE: &str = "org.freedesktop.NetworkManager.AccessPoint";
const NM_SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const NM_SETTINGS_IFACE: &str = "org.freedesktop.NetworkManager.Settings";
const NM_CONNECTION_IFACE: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const NM_DEVICE_TYPE_WIFI: u32 = 2;
const DBUS_TIMEOUT_MS: i32 = 3000;

/// Which daemon manages Wi-Fi on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WifiManager {
    NetworkManager,
    Iwd,
    Networkd,
    None,
}

impl WifiManager {
    pub fn unavailable_message(&self) -> Option<&'static str> {
        match self {
            Self::NetworkManager => None,
            Self::Iwd => Some("Wi-Fi is managed by iwd, not NetworkManager."),
            Self::Networkd => Some("Wi-Fi is managed by systemd-networkd, not NetworkManager."),
            Self::None => Some("NetworkManager is not running on this system."),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WifiSnapshot {
    pub status: RadioStatus,
    pub networks: Vec<WifiNetworkRecord>,
    pub message: Option<String>,
}

#[derive(Clone)]
pub struct WifiService {
    conn: Arc<Mutex<Option<gio::DBusConnection>>>,
}

impl WifiService {
    pub fn new() -> Self {
        Self {
            conn: Arc::new(Mutex::new(None)),
        }
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub fn with_connection(conn: gio::DBusConnection) -> Self {
        Self {
            conn: Arc::new(Mutex::new(Some(conn))),
        }
    }

    fn connection(&self) -> Result<gio::DBusConnection, String> {
        let mut g = self
            .conn
            .lock()
            .map_err(|_| "Wi-Fi lock poisoned.".to_owned())?;
        if g.is_none() {
            *g = Some(
                gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE)
                    .map_err(|e| format!("System D-Bus unavailable: {e}"))?,
            );
        }
        Ok(g.clone().expect("connection initialized"))
    }

    pub fn read_snapshot(&self) -> WifiSnapshot {
        let conn = match self.connection() {
            Ok(c) => c,
            Err(e) => {
                return WifiSnapshot {
                    status: RadioStatus {
                        power: RadioPower::Unavailable,
                        access: RadioAccess::Unknown,
                    },
                    networks: Vec::new(),
                    message: Some(e),
                };
            }
        };

        let mgr = detect_manager_on(&conn);
        if let Some(msg) = mgr.unavailable_message() {
            return WifiSnapshot {
                status: RadioStatus {
                    power: RadioPower::Unavailable,
                    access: RadioAccess::Unknown,
                },
                networks: Vec::new(),
                message: Some(msg.to_owned()),
            };
        }

        let Some(dev_path) = find_wifi_device(&conn) else {
            return WifiSnapshot {
                status: RadioStatus {
                    power: RadioPower::Unavailable,
                    access: RadioAccess::Allowed,
                },
                networks: Vec::new(),
                message: None,
            };
        };

        let wireless_on = get_prop(&conn, NM_BUS, NM_PATH, NM_IFACE, "WirelessEnabled")
            .and_then(|v| v.get::<bool>())
            .unwrap_or(false);
        if !wireless_on {
            return WifiSnapshot {
                status: RadioStatus {
                    power: RadioPower::Off,
                    access: RadioAccess::Allowed,
                },
                networks: Vec::new(),
                message: None,
            };
        }

        let active_ap = get_prop(
            &conn,
            NM_BUS,
            &dev_path,
            NM_WIRELESS_IFACE,
            "ActiveAccessPoint",
        )
        .and_then(|v| v.get::<glib::variant::ObjectPath>())
        .map(|p| p.to_string())
        .unwrap_or_default();
        let known_ssids = read_known_ssids(&conn);
        let ap_paths = list_access_points(&conn, &dev_path);
        let mut networks = Vec::new();

        for ap in ap_paths {
            if let Some(rec) = read_access_point(&conn, &ap, &active_ap, &known_ssids) {
                networks.push(rec);
            }
        }

        WifiSnapshot {
            status: RadioStatus {
                power: RadioPower::On,
                access: RadioAccess::Allowed,
            },
            networks,
            message: None,
        }
    }

    pub fn sync_core(&self, core: &Core) -> WifiSnapshot {
        let snap = self.read_snapshot();
        if let Err(err) = core.set_wifi_networks(snap.status, &snap.networks) {
            crate::panel::report_core_error("set_wifi_networks", &err);
        }
        snap
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        let conn = self.connection()?;
        let mgr = detect_manager_on(&conn);
        if let Some(msg) = mgr.unavailable_message() {
            return Err(msg.to_owned());
        }
        conn.call_sync(
            Some(NM_BUS),
            NM_PATH,
            "org.freedesktop.DBus.Properties",
            "Set",
            Some(&(NM_IFACE, "WirelessEnabled", enabled.to_variant()).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            DBUS_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .map_err(|e| format!("Could not change Wi-Fi power: {e}"))?;
        Ok(())
    }

    pub fn toggle_power(&self) -> Result<bool, String> {
        let conn = self.connection()?;
        let mgr = detect_manager_on(&conn);
        if let Some(msg) = mgr.unavailable_message() {
            return Err(msg.to_owned());
        }
        let current = get_prop(&conn, NM_BUS, NM_PATH, NM_IFACE, "WirelessEnabled")
            .and_then(|v| v.get::<bool>())
            .unwrap_or(false);
        let next = !current;
        self.set_enabled(next)?;
        Ok(next)
    }

    pub fn join_network(&self, ssid: &str) -> Result<(), String> {
        let conn = self.connection()?;
        let mgr = detect_manager_on(&conn);
        if let Some(msg) = mgr.unavailable_message() {
            return Err(msg.to_owned());
        }
        let dev_path =
            find_wifi_device(&conn).ok_or_else(|| "No Wi-Fi adapter available.".to_owned())?;
        if let Some(conn_path) = find_saved_connection_for_ssid(&conn, ssid) {
            let dev_op = glib::variant::ObjectPath::try_from(dev_path.as_str())
                .map_err(|_| "Invalid device path.".to_owned())?;
            let conn_op = glib::variant::ObjectPath::try_from(conn_path.as_str())
                .map_err(|_| "Invalid connection path.".to_owned())?;
            let root_op = glib::variant::ObjectPath::try_from("/").expect("valid root path");
            conn.call_sync(
                Some(NM_BUS),
                NM_PATH,
                NM_IFACE,
                "ActivateConnection",
                Some(&(conn_op, dev_op, root_op).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                DBUS_TIMEOUT_MS,
                gio::Cancellable::NONE,
            )
            .map_err(|e| format!("Could not join {ssid}: {e}"))?;
            Ok(())
        } else {
            Err("Secured or unsaved network. Join it in your network settings.".to_owned())
        }
    }
}

pub fn freq_to_band(freq_mhz: u32) -> u32 {
    match freq_mhz {
        2400..=2500 => WIFI_BAND_2GHZ,
        4900..=5900 => WIFI_BAND_5GHZ,
        5925..=7125 => WIFI_BAND_6GHZ,
        _ => 0,
    }
}

pub fn strength_to_rssi(strength: u8) -> i32 {
    -100 + i32::from(strength.min(100)) / 2
}

fn name_has_owner(conn: &gio::DBusConnection, name: &str) -> bool {
    conn.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner",
        Some(&(name,).to_variant()),
        Some(glib::VariantTy::new("(b)").expect("valid signature")),
        gio::DBusCallFlags::NONE,
        1000,
        gio::Cancellable::NONE,
    )
    .ok()
    .and_then(|r| r.child_value(0).get::<bool>())
    .unwrap_or(false)
}

fn detect_manager_on(conn: &gio::DBusConnection) -> WifiManager {
    if name_has_owner(conn, NM_BUS) {
        WifiManager::NetworkManager
    } else if name_has_owner(conn, "net.connman.iwd") {
        WifiManager::Iwd
    } else if name_has_owner(conn, "org.freedesktop.network1") {
        WifiManager::Networkd
    } else {
        WifiManager::None
    }
}

fn get_prop(
    conn: &gio::DBusConnection,
    bus: &str,
    path: &str,
    iface: &str,
    prop: &str,
) -> Option<glib::Variant> {
    let reply = conn
        .call_sync(
            Some(bus),
            path,
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(&(iface, prop).to_variant()),
            Some(glib::VariantTy::new("(v)").expect("valid signature")),
            gio::DBusCallFlags::NONE,
            DBUS_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .ok()?;
    reply.child_value(0).get::<glib::Variant>()
}

fn find_wifi_device(conn: &gio::DBusConnection) -> Option<String> {
    let devices = get_prop(conn, NM_BUS, NM_PATH, NM_IFACE, "Devices")?
        .get::<Vec<glib::variant::ObjectPath>>()?;
    for dev in devices {
        let p = dev.to_string();
        let dtype = get_prop(conn, NM_BUS, &p, NM_DEVICE_IFACE, "DeviceType")
            .and_then(|v| v.get::<u32>())
            .unwrap_or(0);
        if dtype == NM_DEVICE_TYPE_WIFI {
            return Some(p);
        }
    }
    None
}

fn list_access_points(conn: &gio::DBusConnection, dev_path: &str) -> Vec<String> {
    let reply = conn.call_sync(
        Some(NM_BUS),
        dev_path,
        NM_WIRELESS_IFACE,
        "GetAllAccessPoints",
        None,
        Some(glib::VariantTy::new("(ao)").expect("valid signature")),
        gio::DBusCallFlags::NONE,
        DBUS_TIMEOUT_MS,
        gio::Cancellable::NONE,
    );
    let Ok(r) = reply else {
        return Vec::new();
    };
    r.child_value(0)
        .get::<Vec<glib::variant::ObjectPath>>()
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.to_string())
        .collect()
}

fn read_access_point(
    conn: &gio::DBusConnection,
    ap_path: &str,
    active_ap: &str,
    known: &HashSet<String>,
) -> Option<WifiNetworkRecord> {
    let reply = conn
        .call_sync(
            Some(NM_BUS),
            ap_path,
            "org.freedesktop.DBus.Properties",
            "GetAll",
            Some(&(NM_AP_IFACE,).to_variant()),
            Some(glib::VariantTy::new("(a{sv})").expect("valid signature")),
            gio::DBusCallFlags::NONE,
            DBUS_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .ok()?;
    let dict = reply.child_value(0);
    let ssid_bytes = dict_lookup(&dict, "Ssid")
        .and_then(|v| v.get::<Vec<u8>>())
        .unwrap_or_default();
    let ssid = String::from_utf8_lossy(&ssid_bytes).trim().to_owned();
    let is_current = ap_path == active_ap;
    if ssid.is_empty() && !is_current {
        return None;
    }
    let ssid_trunc = if ssid.len() > 96 {
        let mut end = 96;
        while !ssid.is_char_boundary(end) {
            end -= 1;
        }
        ssid[..end].to_owned()
    } else {
        ssid
    };
    let strength = dict_lookup(&dict, "Strength")
        .and_then(|v| v.get::<u8>())
        .unwrap_or(0);
    let freq = dict_lookup(&dict, "Frequency")
        .and_then(|v| v.get::<u32>())
        .unwrap_or(0);
    let flags_raw = dict_lookup(&dict, "Flags")
        .and_then(|v| v.get::<u32>())
        .unwrap_or(0);
    let wpa = dict_lookup(&dict, "WpaFlags")
        .and_then(|v| v.get::<u32>())
        .unwrap_or(0);
    let rsn = dict_lookup(&dict, "RsnFlags")
        .and_then(|v| v.get::<u32>())
        .unwrap_or(0);
    let max_bitrate_kbps = dict_lookup(&dict, "MaxBitrate")
        .and_then(|v| v.get::<u32>())
        .unwrap_or(0);

    let mut flags = 0u32;
    if is_current {
        flags |= WIFI_NETWORK_FLAG_CURRENT;
    }
    if known.contains(&ssid_trunc) {
        flags |= WIFI_NETWORK_FLAG_KNOWN;
    }
    if flags_raw != 0 || wpa != 0 || rsn != 0 {
        flags |= WIFI_NETWORK_FLAG_SECURED;
    }

    Some(WifiNetworkRecord {
        ssid: ssid_trunc,
        rssi_dbm: strength_to_rssi(strength),
        bands: freq_to_band(freq),
        flags,
        transmit_rate_mbps: if is_current {
            max_bitrate_kbps / 1000
        } else {
            0
        },
    })
}

fn read_known_ssids(conn: &gio::DBusConnection) -> HashSet<String> {
    let mut set = HashSet::new();
    let Ok(reply) = conn.call_sync(
        Some(NM_BUS),
        NM_SETTINGS_PATH,
        NM_SETTINGS_IFACE,
        "ListConnections",
        None,
        Some(glib::VariantTy::new("(ao)").expect("valid signature")),
        gio::DBusCallFlags::NONE,
        DBUS_TIMEOUT_MS,
        gio::Cancellable::NONE,
    ) else {
        return set;
    };
    let paths = reply
        .child_value(0)
        .get::<Vec<glib::variant::ObjectPath>>()
        .unwrap_or_default();
    for p in paths {
        if let Some(ssid) = read_connection_ssid(conn, &p) {
            set.insert(ssid);
        }
    }
    set
}

fn find_saved_connection_for_ssid(conn: &gio::DBusConnection, target: &str) -> Option<String> {
    let reply = conn
        .call_sync(
            Some(NM_BUS),
            NM_SETTINGS_PATH,
            NM_SETTINGS_IFACE,
            "ListConnections",
            None,
            Some(glib::VariantTy::new("(ao)").expect("valid signature")),
            gio::DBusCallFlags::NONE,
            DBUS_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .ok()?;
    let paths = reply
        .child_value(0)
        .get::<Vec<glib::variant::ObjectPath>>()
        .unwrap_or_default();
    for p in paths {
        if read_connection_ssid(conn, &p).as_deref() == Some(target) {
            return Some(p.to_string());
        }
    }
    None
}

fn read_connection_ssid(
    conn: &gio::DBusConnection,
    path: &glib::variant::ObjectPath,
) -> Option<String> {
    let reply = conn
        .call_sync(
            Some(NM_BUS),
            path.as_str(),
            NM_CONNECTION_IFACE,
            "GetSettings",
            None,
            Some(glib::VariantTy::new("(a{sa{sv}})").expect("valid signature")),
            gio::DBusCallFlags::NONE,
            DBUS_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .ok()?;
    let outer = reply.child_value(0);
    let wireless = dict_lookup(&outer, "802-11-wireless")?;
    let bytes = dict_lookup(&wireless, "ssid")?.get::<Vec<u8>>()?;
    let s = String::from_utf8_lossy(&bytes).trim().to_owned();
    (!s.is_empty()).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_wifi_frequencies_and_strength_to_bands_and_rssi() {
        assert_eq!(freq_to_band(2437), WIFI_BAND_2GHZ);
        assert_eq!(freq_to_band(5180), WIFI_BAND_5GHZ);
        assert_eq!(freq_to_band(6115), WIFI_BAND_6GHZ);
        assert_eq!(strength_to_rssi(100), -50);
        assert_eq!(strength_to_rssi(60), -70);
    }

    #[test]
    fn reports_honest_messages_for_non_nm_managers() {
        assert_eq!(WifiManager::NetworkManager.unavailable_message(), None);
        assert!(
            WifiManager::Iwd
                .unavailable_message()
                .unwrap()
                .contains("iwd")
        );
        assert!(
            WifiManager::Networkd
                .unavailable_message()
                .unwrap()
                .contains("systemd-networkd")
        );
    }
}
