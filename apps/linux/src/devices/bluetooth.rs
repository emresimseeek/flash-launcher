//! BlueZ (`org.bluez`) Bluetooth client over `gio::DBusConnection`.
//! Supports injectable connection so tests run against a fake BlueZ service on a private bus.

use std::sync::{Arc, Mutex};

use flash_core::Core;
use flash_core::abi_monitor::{
    BLUETOOTH_DEVICE_FLAG_CONNECTED, RadioAccess, RadioPower, RadioStatus,
};
use flash_core::plugins::bluetooth::BluetoothDeviceRecord;
use gtk4::gio;
use gtk4::glib;

const BLUEZ_BUS: &str = "org.bluez";
const BLUEZ_TIMEOUT_MS: i32 = 3000;
const CONNECT_TIMEOUT_MS: i32 = 15_000;

/// One paired Bluetooth device with optional `org.bluez.Battery1` percentage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothDevice {
    pub object_path: String,
    pub address: String,
    pub name: String,
    pub connected: bool,
    pub class_major: u32,
    pub class_minor: u32,
    pub battery_percent: Option<u8>,
}

impl BluetoothDevice {
    pub fn is_audio(&self) -> bool {
        self.class_major == 0x04
    }

    pub fn is_low_battery(&self) -> bool {
        // BluetoothHudMetrics.lowBatteryThreshold = 20.
        self.battery_percent.is_some_and(|p| p <= 20)
    }

    pub fn to_core_record(&self) -> BluetoothDeviceRecord {
        BluetoothDeviceRecord {
            address: self.address.clone(),
            name: self.name.clone(),
            last_used_s: 0,
            class_major: self.class_major,
            class_minor: self.class_minor,
            flags: if self.connected {
                BLUETOOTH_DEVICE_FLAG_CONNECTED
            } else {
                0
            },
        }
    }
}

/// Snapshot of adapter power state and paired Bluetooth devices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BluetoothSnapshot {
    pub status: RadioStatus,
    pub devices: Vec<BluetoothDevice>,
    pub error: Option<String>,
}

/// Extracts `(major, minor)` from a Bluetooth Class of Device 24-bit integer.
pub const fn decode_cod(class: u32) -> (u32, u32) {
    let major = (class >> 8) & 0x1F;
    let minor = (class >> 2) & 0x3F;
    (major, minor)
}

#[derive(Clone)]
pub struct BluetoothService {
    conn: Arc<Mutex<Option<gio::DBusConnection>>>,
}

impl BluetoothService {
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
            .map_err(|_| "Bluetooth lock poisoned.".to_owned())?;
        if g.is_none() {
            *g = Some(
                gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE)
                    .map_err(|e| format!("System D-Bus unavailable: {e}"))?,
            );
        }
        Ok(g.clone().expect("connection initialized"))
    }

    pub fn read_snapshot(&self) -> BluetoothSnapshot {
        let conn = match self.connection() {
            Ok(c) => c,
            Err(e) => {
                return BluetoothSnapshot {
                    status: RadioStatus {
                        power: RadioPower::Unavailable,
                        access: RadioAccess::Unknown,
                    },
                    devices: Vec::new(),
                    error: Some(e),
                };
            }
        };
        let reply = match conn.call_sync(
            Some(BLUEZ_BUS),
            "/",
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
            None,
            Some(glib::VariantTy::new("(a{oa{sa{sv}}})").expect("valid signature")),
            gio::DBusCallFlags::NONE,
            BLUEZ_TIMEOUT_MS,
            gio::Cancellable::NONE,
        ) {
            Ok(r) => r,
            Err(e) => {
                return BluetoothSnapshot {
                    status: RadioStatus {
                        power: RadioPower::Unavailable,
                        access: RadioAccess::Unknown,
                    },
                    devices: Vec::new(),
                    error: Some(format!("BlueZ unavailable: {e}")),
                };
            }
        };

        parse_managed_objects(&reply.child_value(0))
    }

    pub fn sync_core(&self, core: &Core) -> BluetoothSnapshot {
        let snap = self.read_snapshot();
        let records: Vec<BluetoothDeviceRecord> = snap
            .devices
            .iter()
            .map(BluetoothDevice::to_core_record)
            .collect();
        if let Err(err) = core.set_bluetooth_devices(snap.status, &records) {
            crate::panel::report_core_error("set_bluetooth_devices", &err);
        }
        snap
    }

    pub fn set_connection(&self, address: &str, connect: bool) -> Result<(), String> {
        let snap = self.read_snapshot();
        let Some(dev) = snap
            .devices
            .iter()
            .find(|d| d.address.eq_ignore_ascii_case(address))
        else {
            return Err("Bluetooth device is no longer available.".to_owned());
        };
        let conn = self.connection()?;
        let method = if connect { "Connect" } else { "Disconnect" };
        conn.call_sync(
            Some(BLUEZ_BUS),
            &dev.object_path,
            "org.bluez.Device1",
            method,
            None,
            None,
            gio::DBusCallFlags::NONE,
            CONNECT_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .map_err(|e| format!("Bluetooth {method} failed: {e}"))?;
        Ok(())
    }
}

pub fn parse_managed_objects(objects: &glib::Variant) -> BluetoothSnapshot {
    let mut has_adapter = false;
    let mut any_powered = false;
    let mut devices = Vec::new();

    for i in 0..objects.n_children() {
        let entry = objects.child_value(i);
        let Some(obj_path) = entry.child_value(0).get::<String>() else {
            continue;
        };
        let ifaces = entry.child_value(1);
        let mut dev: Option<BluetoothDevice> = None;
        let mut paired = false;
        let mut battery: Option<u8> = None;

        for j in 0..ifaces.n_children() {
            let iface_entry = ifaces.child_value(j);
            let Some(iface_name) = iface_entry.child_value(0).get::<String>() else {
                continue;
            };
            let props = iface_entry.child_value(1);
            match iface_name.as_str() {
                "org.bluez.Adapter1" => {
                    has_adapter = true;
                    if dict_lookup(&props, "Powered").and_then(|v| v.get::<bool>()) == Some(true) {
                        any_powered = true;
                    }
                }
                "org.bluez.Device1" => {
                    let address = dict_lookup(&props, "Address")
                        .and_then(|v| v.get::<String>())
                        .unwrap_or_default();
                    if address.is_empty() {
                        continue;
                    }
                    let name = dict_lookup(&props, "Alias")
                        .or_else(|| dict_lookup(&props, "Name"))
                        .and_then(|v| v.get::<String>())
                        .unwrap_or_else(|| address.clone());
                    paired = dict_lookup(&props, "Paired")
                        .and_then(|v| v.get::<bool>())
                        .unwrap_or(false);
                    let connected = dict_lookup(&props, "Connected")
                        .and_then(|v| v.get::<bool>())
                        .unwrap_or(false);
                    let class = dict_lookup(&props, "Class")
                        .and_then(|v| v.get::<u32>())
                        .unwrap_or(0);
                    let (class_major, class_minor) = decode_cod(class);
                    dev = Some(BluetoothDevice {
                        object_path: obj_path.clone(),
                        address,
                        name,
                        connected,
                        class_major,
                        class_minor,
                        battery_percent: None,
                    });
                }
                "org.bluez.Battery1" => {
                    battery = dict_lookup(&props, "Percentage")
                        .and_then(|v| v.get::<u8>())
                        .map(|p| p.min(100));
                }
                _ => {}
            }
        }

        if paired && let Some(mut d) = dev {
            d.battery_percent = battery;
            devices.push(d);
        }
    }

    devices.sort_by(|a, b| {
        b.connected.cmp(&a.connected).then_with(|| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        })
    });

    let power = if !has_adapter {
        RadioPower::Unavailable
    } else if any_powered {
        RadioPower::On
    } else {
        RadioPower::Off
    };

    BluetoothSnapshot {
        status: RadioStatus {
            power,
            access: RadioAccess::Allowed,
        },
        devices,
        error: None,
    }
}

pub(crate) fn dict_lookup(dict: &glib::Variant, key: &str) -> Option<glib::Variant> {
    for i in 0..dict.n_children() {
        let kv = dict.child_value(i);
        if kv.child_value(0).get::<String>().as_deref() == Some(key) {
            let v = kv.child_value(1);
            return if v.type_() == glib::VariantTy::VARIANT {
                v.get::<glib::Variant>()
            } else {
                Some(v)
            };
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_bluetooth_class_of_device_audio_and_peripheral() {
        // 0x240404 (headset) -> major 0x04, minor 0x01
        assert_eq!(decode_cod(0x240404), (0x04, 0x01));
        // 0x002540 (keyboard) -> major 0x05, minor 0x10
        assert_eq!(decode_cod(0x002540), (0x05, 0x10));
        // 0x002580 (mouse) -> major 0x05, minor 0x20
        assert_eq!(decode_cod(0x002580), (0x05, 0x20));
    }
}
