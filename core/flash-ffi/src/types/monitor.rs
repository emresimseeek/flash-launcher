//! C-compatible structs, enums, and bit flags for System Monitor, IP Addresses, Bluetooth, and Wi-Fi.

use super::status::FlashStr;

/// `FlashMonitorSample.flags`: startup volume fields are set.
pub const FLASH_MONITOR_FLAG_HAS_DISK: u32 = 1;
/// `FlashMonitorSample.flags`: an internal battery is present and battery fields are set.
pub const FLASH_MONITOR_FLAG_HAS_BATTERY: u32 = 2;
/// `FlashMonitorSample.flags`: running on external AC power.
pub const FLASH_MONITOR_FLAG_ON_POWER: u32 = 4;
/// `FlashMonitorSample.flags`: internal battery is charging.
pub const FLASH_MONITOR_FLAG_CHARGING: u32 = 8;
/// `FlashMonitorSample.flags`: internal battery is fully charged.
pub const FLASH_MONITOR_FLAG_CHARGED: u32 = 16;

/// One raw System Monitor sample; leads with `struct_size` and only gains fields at its end.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashMonitorSample {
    /// `sizeof(FlashMonitorSample)` (112 bytes, align 8).
    pub struct_size: u32,
    /// `FLASH_MONITOR_FLAG_*` bits.
    pub flags: u32,
    /// Monotonic clock timestamp in nanoseconds; only differences are used.
    pub taken_at_ns: u64,
    /// Cumulative busy CPU ticks (user + system + nice); same unit as `cpu_total_ticks`.
    pub cpu_busy_ticks: u64,
    /// Cumulative total CPU ticks (busy + idle).
    pub cpu_total_ticks: u64,
    /// Total physical memory in bytes.
    pub memory_total_bytes: u64,
    /// Used physical memory in bytes.
    pub memory_used_bytes: u64,
    /// Startup volume total capacity in bytes.
    pub disk_total_bytes: u64,
    /// Startup volume available capacity in bytes.
    pub disk_available_bytes: u64,
    /// Cumulative bytes received over up physical interfaces.
    pub net_received_bytes: u64,
    /// Cumulative bytes sent over up physical interfaces.
    pub net_sent_bytes: u64,
    /// Logical CPU count.
    pub cpu_count: u32,
    /// Battery percentage (0-100).
    pub battery_percent: u32,
    /// Minutes to full while charging or to empty on battery; `-1` when unknown.
    pub battery_minutes: i32,
    /// Must be 0; keeps `disk_name` 8-aligned in every compiler.
    pub reserved_zero: u32,
    /// Startup volume display name; may be empty.
    pub disk_name: FlashStr,
}

/// `FlashIpAddressRecord.flags`: address is on the interface carrying the default route.
pub const FLASH_IP_ADDRESS_FLAG_PRIMARY: u32 = 1;
/// `FlashIpAddressRecord.flags`: record is the default router, not a local interface address.
pub const FLASH_IP_ADDRESS_FLAG_ROUTER: u32 = 2;

/// One IP address or default router record; readers stride by `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashIpAddressRecord {
    /// Address bytes in network byte order; IPv4 uses the first 4 bytes.
    pub address: [u8; 16],
    /// Address family: `4` or `6`.
    pub family: u32,
    /// `FLASH_IP_ADDRESS_FLAG_*` bits.
    pub flags: u32,
    /// Interface display name (e.g. `"Wi-Fi"`); may be empty.
    pub label: FlashStr,
    /// Interface short name (e.g. `"en0"`, `"utun4"`); may be empty.
    pub interface_id: FlashStr,
}

/// Radio power state for Bluetooth and Wi-Fi feeds. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashRadioPower {
    /// Unknown or clearing the scope.
    Unknown = 0,
    /// Radio is powered on.
    On = 1,
    /// Radio is powered off.
    Off = 2,
    /// No such radio is present on this computer.
    Unavailable = 3,
}

/// OS permission state for Bluetooth and Wi-Fi feeds. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashRadioAccess {
    /// Unknown permission state.
    Unknown = 0,
    /// The app is allowed.
    Allowed = 1,
    /// The OS has not asked the user yet.
    NotDetermined = 2,
    /// Denied or restricted.
    Denied = 3,
    /// System-wide Location Services are turned off.
    ServicesOff = 4,
}

/// Combined radio power and access state; leads with `struct_size` and only gains fields at its end.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashRadioStatus {
    /// `sizeof(FlashRadioStatus)` (12 bytes, align 4).
    pub struct_size: u32,
    /// A `FlashRadioPower` value.
    pub power: u32,
    /// A `FlashRadioAccess` value.
    pub access: u32,
}

/// `FlashBluetoothDeviceRecord.flags`: device currently has a baseband connection.
pub const FLASH_BLUETOOTH_DEVICE_FLAG_CONNECTED: u32 = 1;
/// `FlashBluetoothDeviceRecord.flags`: app started a connect that has not returned.
pub const FLASH_BLUETOOTH_DEVICE_FLAG_CONNECTING: u32 = 2;
/// `FlashBluetoothDeviceRecord.flags`: app started a disconnect that has not returned.
pub const FLASH_BLUETOOTH_DEVICE_FLAG_DISCONNECTING: u32 = 4;

/// One paired Bluetooth device record; readers stride by `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashBluetoothDeviceRecord {
    /// Device address as formatted by the OS; unique and non-empty.
    pub address: FlashStr,
    /// Display name; may be empty.
    pub name: FlashStr,
    /// Unix seconds of last use; `0` when unknown.
    pub last_used_s: i64,
    /// Bluetooth Class of Device major part.
    pub class_major: u32,
    /// Bluetooth Class of Device minor part.
    pub class_minor: u32,
    /// `FLASH_BLUETOOTH_DEVICE_FLAG_*` bits.
    pub flags: u32,
    /// Must be 0.
    pub reserved_zero: u32,
}

/// `FlashWifiNetworkRecord.bands`: 2.4 GHz band.
pub const FLASH_WIFI_BAND_2GHZ: u32 = 1;
/// `FlashWifiNetworkRecord.bands`: 5 GHz band.
pub const FLASH_WIFI_BAND_5GHZ: u32 = 2;
/// `FlashWifiNetworkRecord.bands`: 6 GHz band.
pub const FLASH_WIFI_BAND_6GHZ: u32 = 4;

/// `FlashWifiNetworkRecord.flags`: the network this computer is currently joined to.
pub const FLASH_WIFI_NETWORK_FLAG_CURRENT: u32 = 1;
/// `FlashWifiNetworkRecord.flags`: in the OS's list of remembered networks.
pub const FLASH_WIFI_NETWORK_FLAG_KNOWN: u32 = 2;
/// `FlashWifiNetworkRecord.flags`: requires a password or account.
pub const FLASH_WIFI_NETWORK_FLAG_SECURED: u32 = 4;
/// `FlashWifiNetworkRecord.flags`: the app started a join that has not returned.
pub const FLASH_WIFI_NETWORK_FLAG_JOINING: u32 = 8;

/// One Wi-Fi network record; readers stride by `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashWifiNetworkRecord {
    /// UTF-8 SSID (at most 96 bytes); empty only on `CURRENT` when names are hidden.
    pub ssid: FlashStr,
    /// Signal strength in dBm; `0` when unknown.
    pub rssi_dbm: i32,
    /// `FLASH_WIFI_BAND_*` bits; `0` when unknown.
    pub bands: u32,
    /// `FLASH_WIFI_NETWORK_FLAG_*` bits.
    pub flags: u32,
    /// Link transmit rate in Mbps (`CURRENT` only; `0` when unknown).
    pub transmit_rate_mbps: u32,
}

// Compile-time layout assertions pinning every size, alignment, and offset.
const _: () = assert!(std::mem::size_of::<FlashMonitorSample>() == 112);
const _: () = assert!(std::mem::align_of::<FlashMonitorSample>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashMonitorSample, disk_name) == 96);

const _: () = assert!(std::mem::size_of::<FlashIpAddressRecord>() == 56);
const _: () = assert!(std::mem::align_of::<FlashIpAddressRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashIpAddressRecord, family) == 16);
const _: () = assert!(std::mem::offset_of!(FlashIpAddressRecord, label) == 24);
const _: () = assert!(std::mem::offset_of!(FlashIpAddressRecord, interface_id) == 40);

const _: () = assert!(std::mem::size_of::<FlashRadioStatus>() == 12);
const _: () = assert!(std::mem::align_of::<FlashRadioStatus>() == 4);

const _: () = assert!(std::mem::size_of::<FlashBluetoothDeviceRecord>() == 56);
const _: () = assert!(std::mem::align_of::<FlashBluetoothDeviceRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashBluetoothDeviceRecord, last_used_s) == 32);
const _: () = assert!(std::mem::offset_of!(FlashBluetoothDeviceRecord, reserved_zero) == 52);

const _: () = assert!(std::mem::size_of::<FlashWifiNetworkRecord>() == 32);
const _: () = assert!(std::mem::align_of::<FlashWifiNetworkRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashWifiNetworkRecord, rssi_dbm) == 16);
const _: () = assert!(std::mem::offset_of!(FlashWifiNetworkRecord, transmit_rate_mbps) == 28);
