//! ABI enums and flag bits for system monitor, IP addresses, Bluetooth, and Wi-Fi feeds.

/// Radio power state reported by the app for Bluetooth and Wi-Fi. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RadioPower {
    /// Power state is unknown or the list is being cleared.
    #[default]
    Unknown = 0,
    /// Radio is powered on.
    On = 1,
    /// Radio is powered off.
    Off = 2,
    /// No such radio is present on this computer.
    Unavailable = 3,
}

impl RadioPower {
    /// Converts a raw ABI integer; unknown values map to [`RadioPower::Unknown`].
    #[must_use]
    pub const fn from_u32(value: u32) -> Self {
        match value {
            1 => Self::On,
            2 => Self::Off,
            3 => Self::Unavailable,
            _ => Self::Unknown,
        }
    }
}

/// OS permission state reported by the app for Bluetooth and Wi-Fi. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RadioAccess {
    /// Permission state is unknown.
    #[default]
    Unknown = 0,
    /// The app is allowed to read this radio.
    Allowed = 1,
    /// The OS has not asked the user yet.
    NotDetermined = 2,
    /// Denied or restricted by the user or system policy.
    Denied = 3,
    /// System-wide Location Services are turned off.
    ServicesOff = 4,
}

impl RadioAccess {
    /// Converts a raw ABI integer; unknown values map to [`RadioAccess::Unknown`].
    #[must_use]
    pub const fn from_u32(value: u32) -> Self {
        match value {
            1 => Self::Allowed,
            2 => Self::NotDetermined,
            3 => Self::Denied,
            4 => Self::ServicesOff,
            _ => Self::Unknown,
        }
    }
}

/// Combined radio power and access state fed alongside Bluetooth or Wi-Fi records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RadioStatus {
    /// Radio power state.
    pub power: RadioPower,
    /// OS permission state.
    pub access: RadioAccess,
}

/// `FlashMonitorSample.flags`: startup volume fields are populated.
pub const MONITOR_FLAG_HAS_DISK: u32 = 1;
/// `FlashMonitorSample.flags`: internal battery is present and battery fields are populated.
pub const MONITOR_FLAG_HAS_BATTERY: u32 = 2;
/// `FlashMonitorSample.flags`: running on external AC power.
pub const MONITOR_FLAG_ON_POWER: u32 = 4;
/// `FlashMonitorSample.flags`: internal battery is actively charging.
pub const MONITOR_FLAG_CHARGING: u32 = 8;
/// `FlashMonitorSample.flags`: internal battery is fully charged.
pub const MONITOR_FLAG_CHARGED: u32 = 16;
/// All defined bits of `FlashMonitorSample.flags`.
pub const MONITOR_FLAGS_MASK: u32 = MONITOR_FLAG_HAS_DISK
    | MONITOR_FLAG_HAS_BATTERY
    | MONITOR_FLAG_ON_POWER
    | MONITOR_FLAG_CHARGING
    | MONITOR_FLAG_CHARGED;

/// `FlashIpAddressRecord.flags`: address belongs to the primary default-route interface.
pub const IP_ADDRESS_FLAG_PRIMARY: u32 = 1;
/// `FlashIpAddressRecord.flags`: record represents the default router rather than a local address.
pub const IP_ADDRESS_FLAG_ROUTER: u32 = 2;
/// All defined bits of `FlashIpAddressRecord.flags`.
pub const IP_ADDRESS_FLAGS_MASK: u32 = IP_ADDRESS_FLAG_PRIMARY | IP_ADDRESS_FLAG_ROUTER;

/// `FlashBluetoothDeviceRecord.flags`: device currently has a baseband connection.
pub const BLUETOOTH_DEVICE_FLAG_CONNECTED: u32 = 1;
/// `FlashBluetoothDeviceRecord.flags`: app started a connect that has not returned yet.
pub const BLUETOOTH_DEVICE_FLAG_CONNECTING: u32 = 2;
/// `FlashBluetoothDeviceRecord.flags`: app started a disconnect that has not returned yet.
pub const BLUETOOTH_DEVICE_FLAG_DISCONNECTING: u32 = 4;
/// All defined bits of `FlashBluetoothDeviceRecord.flags`.
pub const BLUETOOTH_DEVICE_FLAGS_MASK: u32 = BLUETOOTH_DEVICE_FLAG_CONNECTED
    | BLUETOOTH_DEVICE_FLAG_CONNECTING
    | BLUETOOTH_DEVICE_FLAG_DISCONNECTING;

/// `FlashWifiNetworkRecord.bands`: 2.4 GHz channel band.
pub const WIFI_BAND_2GHZ: u32 = 1;
/// `FlashWifiNetworkRecord.bands`: 5 GHz channel band.
pub const WIFI_BAND_5GHZ: u32 = 2;
/// `FlashWifiNetworkRecord.bands`: 6 GHz channel band.
pub const WIFI_BAND_6GHZ: u32 = 4;
/// All defined bits of `FlashWifiNetworkRecord.bands`.
pub const WIFI_BANDS_MASK: u32 = WIFI_BAND_2GHZ | WIFI_BAND_5GHZ | WIFI_BAND_6GHZ;

/// `FlashWifiNetworkRecord.flags`: the network this computer is currently joined to.
pub const WIFI_NETWORK_FLAG_CURRENT: u32 = 1;
/// `FlashWifiNetworkRecord.flags`: the network is in the OS's remembered profiles.
pub const WIFI_NETWORK_FLAG_KNOWN: u32 = 2;
/// `FlashWifiNetworkRecord.flags`: the network requires authentication.
pub const WIFI_NETWORK_FLAG_SECURED: u32 = 4;
/// `FlashWifiNetworkRecord.flags`: the app started joining this network and is waiting.
pub const WIFI_NETWORK_FLAG_JOINING: u32 = 8;
/// All defined bits of `FlashWifiNetworkRecord.flags`.
pub const WIFI_NETWORK_FLAGS_MASK: u32 = WIFI_NETWORK_FLAG_CURRENT
    | WIFI_NETWORK_FLAG_KNOWN
    | WIFI_NETWORK_FLAG_SECURED
    | WIFI_NETWORK_FLAG_JOINING;

#[cfg(test)]
mod tests {
    use super::{
        BLUETOOTH_DEVICE_FLAG_CONNECTED, BLUETOOTH_DEVICE_FLAG_CONNECTING,
        BLUETOOTH_DEVICE_FLAG_DISCONNECTING, IP_ADDRESS_FLAG_PRIMARY, IP_ADDRESS_FLAG_ROUTER,
        MONITOR_FLAG_CHARGED, MONITOR_FLAG_CHARGING, MONITOR_FLAG_HAS_BATTERY,
        MONITOR_FLAG_HAS_DISK, MONITOR_FLAG_ON_POWER, RadioAccess, RadioPower, WIFI_BAND_2GHZ,
        WIFI_BAND_5GHZ, WIFI_BAND_6GHZ, WIFI_NETWORK_FLAG_CURRENT, WIFI_NETWORK_FLAG_JOINING,
        WIFI_NETWORK_FLAG_KNOWN, WIFI_NETWORK_FLAG_SECURED,
    };

    #[test]
    fn radio_and_monitor_numbers_are_fixed() {
        assert_eq!(RadioPower::Unknown as u32, 0);
        assert_eq!(RadioPower::On as u32, 1);
        assert_eq!(RadioPower::Off as u32, 2);
        assert_eq!(RadioPower::Unavailable as u32, 3);
        assert_eq!(RadioPower::from_u32(99), RadioPower::Unknown);

        assert_eq!(RadioAccess::Unknown as u32, 0);
        assert_eq!(RadioAccess::Allowed as u32, 1);
        assert_eq!(RadioAccess::NotDetermined as u32, 2);
        assert_eq!(RadioAccess::Denied as u32, 3);
        assert_eq!(RadioAccess::ServicesOff as u32, 4);
        assert_eq!(RadioAccess::from_u32(99), RadioAccess::Unknown);

        assert_eq!(
            (
                MONITOR_FLAG_HAS_DISK,
                MONITOR_FLAG_HAS_BATTERY,
                MONITOR_FLAG_ON_POWER,
                MONITOR_FLAG_CHARGING,
                MONITOR_FLAG_CHARGED,
            ),
            (1, 2, 4, 8, 16)
        );
        assert_eq!((IP_ADDRESS_FLAG_PRIMARY, IP_ADDRESS_FLAG_ROUTER), (1, 2));
        assert_eq!(
            (
                BLUETOOTH_DEVICE_FLAG_CONNECTED,
                BLUETOOTH_DEVICE_FLAG_CONNECTING,
                BLUETOOTH_DEVICE_FLAG_DISCONNECTING,
            ),
            (1, 2, 4)
        );
        assert_eq!((WIFI_BAND_2GHZ, WIFI_BAND_5GHZ, WIFI_BAND_6GHZ), (1, 2, 4));
        assert_eq!(
            (
                WIFI_NETWORK_FLAG_CURRENT,
                WIFI_NETWORK_FLAG_KNOWN,
                WIFI_NETWORK_FLAG_SECURED,
                WIFI_NETWORK_FLAG_JOINING,
            ),
            (1, 2, 4, 8)
        );
    }
}
