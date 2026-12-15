//! Wireless device battery: the charge of connected Bluetooth headsets, mice and keyboards.
//!
//! Windows' Bluetooth stack publishes the level a device reports (the hands-free profile's
//! battery indicator, the GATT battery service) as a one-byte device property on the device's
//! node; Settings > Bluetooth & devices shows the same number. The property is read with the
//! documented `SetupAPI` calls (`SetupDiGetClassDevsW`, `SetupDiEnumDeviceInfo`,
//! `SetupDiGetDevicePropertyW`). Its key is not named in the SDK headers, so it is spelled out by
//! GUID below ([`BATTERY_FMTID`], [`BATTERY_PID`]).
//!
//! Device names are shown in the chip's card only and never logged. Formatting and the choice of
//! the device to show are pure and tested on every OS; the walk runs on Windows only, on the
//! chips worker, once a minute and only while the chip is switched on.

/// The property set of the Bluetooth battery level.
pub const BATTERY_FMTID: u128 = 0x104e_a319_6ee2_4701_bd47_8ddb_f425_bbe5;
/// The property id of the Bluetooth battery level inside [`BATTERY_FMTID`].
pub const BATTERY_PID: u32 = 2;

/// The property set of the node's "is connected" flag, also not named in the SDK headers.
pub const CONNECTED_FMTID: u128 = 0x83da_6326_97a6_4088_9453_a192_3f57_3b29;
/// The property id of the "is connected" flag inside [`CONNECTED_FMTID`].
pub const CONNECTED_PID: u32 = 15;

/// Whether a node with this "is connected" reading should be listed: a node that says it is
/// not connected keeps its last level, which is stale; a node that says nothing is kept.
#[must_use]
pub fn listed(connected: Option<bool>) -> bool {
    connected != Some(false)
}

/// How often the levels are read while the chip shows, in seconds.
pub const POLL_SECONDS: u32 = 60;

/// One device and its charge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// Its friendly name (shown in the card only).
    pub name: String,
    /// Its charge, 0..=100.
    pub percent: u8,
}

/// The devices to list: names trimmed, levels clamped to 100, one entry per name (a headset
/// shows up once per profile), lowest charge first.
#[must_use]
pub fn tidy(mut devices: Vec<Device>) -> Vec<Device> {
    for d in &mut devices {
        d.name = d.name.trim().to_owned();
        d.percent = d.percent.min(100);
    }
    devices.retain(|d| !d.name.is_empty());
    devices.sort_by(|a, b| a.percent.cmp(&b.percent).then_with(|| a.name.cmp(&b.name)));
    let mut seen: Vec<String> = Vec::new();
    devices.retain(|d| {
        if seen.contains(&d.name) {
            false
        } else {
            seen.push(d.name.clone());
            true
        }
    });
    devices
}

/// The level the chip shows: the lowest charge, so the device that needs charging speaks first.
#[must_use]
pub fn lowest(devices: &[Device]) -> Option<u8> {
    devices.iter().map(|d| d.percent).min()
}

/// The chip's text for `percent`.
#[must_use]
pub fn chip_text(percent: u8) -> String {
    format!("{}%", percent.min(100))
}

/// Whether `percent` is low enough to tint the level.
#[must_use]
pub fn is_low(percent: u8) -> bool {
    percent <= 15
}

/// Reads every connected device that reports a level (Windows only; elsewhere none).
#[must_use]
pub fn read() -> Vec<Device> {
    #[cfg(windows)]
    {
        tidy(os::read())
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

#[cfg(windows)]
#[expect(unsafe_code, reason = "SetupAPI device enumeration and property reads")]
mod os {
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        DIGCF_ALLCLASSES, DIGCF_PRESENT, HDEVINFO, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
        SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDevicePropertyW,
    };
    use windows::Win32::Devices::Properties::{
        DEVPKEY_Device_FriendlyName, DEVPROP_TYPE_BOOLEAN, DEVPROP_TYPE_BYTE, DEVPROP_TYPE_STRING,
        DEVPROPTYPE,
    };
    use windows::Win32::Foundation::DEVPROPKEY;
    use windows::core::{GUID, PCWSTR};

    use super::Device;

    /// A device information set, destroyed when dropped.
    struct Set(HDEVINFO);

    impl Drop for Set {
        fn drop(&mut self) {
            // SAFETY: destroying the set this wrapper owns, once.
            let _ = unsafe { SetupDiDestroyDeviceInfoList(self.0) };
        }
    }

    fn property(
        set: &Set,
        info: &SP_DEVINFO_DATA,
        key: &DEVPROPKEY,
        buf: &mut [u8],
    ) -> Option<(DEVPROPTYPE, usize)> {
        let mut kind = DEVPROPTYPE::default();
        let mut needed = 0u32;
        // SAFETY: `info` came from this set; the buffer's length is passed with it.
        unsafe {
            SetupDiGetDevicePropertyW(
                set.0,
                info,
                key,
                &raw mut kind,
                Some(buf),
                Some(&raw mut needed),
                0,
            )
        }
        .ok()?;
        Some((kind, usize::try_from(needed).unwrap_or(0)))
    }

    fn name(set: &Set, info: &SP_DEVINFO_DATA) -> Option<String> {
        let mut buf = [0u8; 512];
        let (kind, len) = property(set, info, &DEVPKEY_Device_FriendlyName, &mut buf)?;
        if kind != DEVPROP_TYPE_STRING {
            return None;
        }
        let units: Vec<u16> = buf
            .get(..len.min(buf.len()))?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[lo, hi]| u16::from_le_bytes([lo, hi]))
            .take_while(|&u| u != 0)
            .collect();
        String::from_utf16(&units).ok()
    }

    pub fn read() -> Vec<Device> {
        let key = DEVPROPKEY {
            fmtid: GUID::from_u128(super::BATTERY_FMTID),
            pid: super::BATTERY_PID,
        };
        let connected_key = DEVPROPKEY {
            fmtid: GUID::from_u128(super::CONNECTED_FMTID),
            pid: super::CONNECTED_PID,
        };
        // SAFETY: every present device node of every class; the set is destroyed by `Set`.
        let Ok(handle) = (unsafe {
            SetupDiGetClassDevsW(None, PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_ALLCLASSES)
        }) else {
            return Vec::new();
        };
        let set = Set(handle);
        let mut out = Vec::new();
        for index in 0..8192u32 {
            let mut info = SP_DEVINFO_DATA {
                cbSize: u32::try_from(size_of::<SP_DEVINFO_DATA>()).unwrap_or(0),
                ..Default::default()
            };
            // SAFETY: `info` is sized as the call requires; the loop ends on the first failure.
            if unsafe { SetupDiEnumDeviceInfo(set.0, index, &raw mut info) }.is_err() {
                break;
            }
            let mut level = [0u8; 1];
            let Some((kind, _)) = property(&set, &info, &key, &mut level) else {
                continue;
            };
            if kind != DEVPROP_TYPE_BYTE {
                continue;
            }
            let mut flag = [0u8; 1];
            let connected = property(&set, &info, &connected_key, &mut flag)
                .filter(|(k, _)| *k == DEVPROP_TYPE_BOOLEAN)
                .map(|_| flag[0] != 0);
            if !super::listed(connected) {
                continue;
            }
            if let Some(name) = name(&set, &info) {
                out.push(Device {
                    name,
                    percent: level[0],
                });
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "wireless_battery_tests.rs"]
mod tests;
