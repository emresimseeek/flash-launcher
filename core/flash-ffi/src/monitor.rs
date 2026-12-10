//! FFI exports for System Monitor, IP Addresses, Bluetooth Devices, and Wi-Fi feeds.

use flash_core::plugins::bluetooth::MAX_BLUETOOTH_DEVICES;
use flash_core::plugins::ip_addresses::MAX_IP_ADDRESSES;
use flash_core::plugins::wifi::MAX_WIFI_RECORDS;
use flash_core::{
    BluetoothDeviceRecord, Error, IpAddressRecord, MonitorSample, RadioAccess, RadioPower,
    RadioStatus, WifiNetworkRecord,
};

use crate::boundary::{boundary, str_arg};
use crate::core::core_ref;
use crate::types::{
    FlashBluetoothDeviceRecord, FlashCore, FlashError, FlashIpAddressRecord, FlashMonitorSample,
    FlashRadioStatus, FlashStatus, FlashWifiNetworkRecord,
};

const MONITOR_SAMPLE_SIZE: usize = std::mem::size_of::<FlashMonitorSample>();
const IP_RECORD_SIZE: usize = std::mem::size_of::<FlashIpAddressRecord>();
const RADIO_STATUS_SIZE: usize = std::mem::size_of::<FlashRadioStatus>();
const BT_RECORD_SIZE: usize = std::mem::size_of::<FlashBluetoothDeviceRecord>();
const WIFI_RECORD_SIZE: usize = std::mem::size_of::<FlashWifiNetworkRecord>();

unsafe fn read_radio_status(status: *const FlashRadioStatus) -> Result<RadioStatus, Error> {
    if status.is_null() {
        return Err(Error::InvalidArgument { what: "status" });
    }
    // SAFETY: caller guarantees `status` is valid for reading `struct_size` bytes.
    let size = unsafe { (*status).struct_size } as usize;
    if size < RADIO_STATUS_SIZE {
        return Err(Error::InvalidArgument {
            what: "status.struct_size",
        });
    }
    // SAFETY: `size >= RADIO_STATUS_SIZE`, so the v1 prefix is readable.
    let raw = unsafe { *status };
    Ok(RadioStatus {
        power: RadioPower::from_u32(raw.power),
        access: RadioAccess::from_u32(raw.access),
    })
}

/// Feeds one raw System Monitor sample into the core.
///
/// Posts `FLASH_EVENT_KIND_RESULTS_STALE` when accepted. Validation failures leave the kept
/// samples unchanged. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `sample` must be NULL or point to `sample->struct_size`
/// readable bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_monitor_sample_set(
    core: *const FlashCore,
    sample: *const FlashMonitorSample,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if sample.is_null() {
            return Err(Error::InvalidArgument { what: "sample" });
        }
        // SAFETY: caller guarantees `sample` is readable for at least `struct_size`.
        let size = unsafe { (*sample).struct_size } as usize;
        if size < MONITOR_SAMPLE_SIZE {
            return Err(Error::InvalidArgument {
                what: "struct_size",
            });
        }
        // SAFETY: `size >= MONITOR_SAMPLE_SIZE`, so the v1 prefix is readable.
        let raw = unsafe { *sample };
        if raw.reserved_zero != 0 {
            return Err(Error::InvalidArgument {
                what: "reserved_zero",
            });
        }
        // SAFETY: caller guarantees `disk_name` is readable for its length.
        let disk_name =
            unsafe { str_arg(raw.disk_name.ptr, raw.disk_name.len, "disk_name") }?.to_owned();
        core.set_monitor_sample(MonitorSample {
            flags: raw.flags,
            taken_at_ns: raw.taken_at_ns,
            cpu_busy_ticks: raw.cpu_busy_ticks,
            cpu_total_ticks: raw.cpu_total_ticks,
            memory_total_bytes: raw.memory_total_bytes,
            memory_used_bytes: raw.memory_used_bytes,
            disk_total_bytes: raw.disk_total_bytes,
            disk_available_bytes: raw.disk_available_bytes,
            net_received_bytes: raw.net_received_bytes,
            net_sent_bytes: raw.net_sent_bytes,
            cpu_count: raw.cpu_count,
            battery_percent: raw.battery_percent,
            battery_minutes: raw.battery_minutes,
            disk_name,
        })
    };
    // SAFETY: caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Drops kept System Monitor samples without posting any event. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_monitor_clear(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: caller guarantees a NULL or live handle.
        unsafe { core_ref(core) }?.clear_monitor()
    };
    // SAFETY: caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Replaces the IP Address list with `count` records read `record_size` bytes apart.
///
/// `count` 0 empties the list (`records` may then be NULL). A non-empty feed posts
/// `FLASH_EVENT_KIND_RESULTS_STALE`; an empty feed posts nothing. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `records` must be NULL or point to `count * record_size`
/// readable bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_ip_addresses_set(
    core: *const FlashCore,
    records: *const FlashIpAddressRecord,
    count: usize,
    record_size: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if count == 0 {
            return core.set_ip_addresses(&[]);
        }
        if records.is_null() {
            return Err(Error::InvalidArgument { what: "records" });
        }
        if record_size < IP_RECORD_SIZE {
            return Err(Error::InvalidArgument {
                what: "record_size",
            });
        }
        if count > MAX_IP_ADDRESSES {
            return Err(Error::InvalidArgument { what: "count" });
        }
        let base = records.cast::<u8>();
        let mut parsed = Vec::with_capacity(count);
        for i in 0..count {
            let offset = i.checked_mul(record_size).ok_or(Error::InvalidArgument {
                what: "record_size",
            })?;
            // SAFETY: caller guarantees `count * record_size` readable bytes at `records`.
            let raw = unsafe {
                base.add(offset)
                    .cast::<FlashIpAddressRecord>()
                    .read_unaligned()
            };
            // SAFETY: caller guarantees `label` and `interface_id` are readable for their lengths.
            let label = unsafe { str_arg(raw.label.ptr, raw.label.len, "label") }?.to_owned();
            // SAFETY: caller guarantees `interface_id` is readable for its length.
            let interface_id =
                unsafe { str_arg(raw.interface_id.ptr, raw.interface_id.len, "interface_id") }?
                    .to_owned();
            parsed.push(IpAddressRecord {
                address: raw.address,
                family: raw.family,
                flags: raw.flags,
                label,
                interface_id,
            });
        }
        core.set_ip_addresses(&parsed)
    };
    // SAFETY: caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Replaces the Bluetooth Devices list and radio status with `count` records read `record_size`
/// bytes apart.
///
/// `count` 0 with `status->power == FLASH_RADIO_POWER_UNKNOWN` clears the scope without posting an
/// event. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `status` must point to `status->struct_size` readable
/// bytes; `records` must be NULL or point to `count * record_size` readable bytes; `out_err` must
/// be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_bluetooth_devices_set(
    core: *const FlashCore,
    status: *const FlashRadioStatus,
    records: *const FlashBluetoothDeviceRecord,
    count: usize,
    record_size: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: caller guarantees `status` per this function's contract.
        let radio = unsafe { read_radio_status(status) }?;
        if count == 0 {
            return core.set_bluetooth_devices(radio, &[]);
        }
        if records.is_null() {
            return Err(Error::InvalidArgument { what: "records" });
        }
        if record_size < BT_RECORD_SIZE {
            return Err(Error::InvalidArgument {
                what: "record_size",
            });
        }
        if count > MAX_BLUETOOTH_DEVICES {
            return Err(Error::InvalidArgument { what: "count" });
        }
        let base = records.cast::<u8>();
        let mut parsed = Vec::with_capacity(count);
        for i in 0..count {
            let offset = i.checked_mul(record_size).ok_or(Error::InvalidArgument {
                what: "record_size",
            })?;
            // SAFETY: caller guarantees `count * record_size` readable bytes at `records`.
            let raw = unsafe {
                base.add(offset)
                    .cast::<FlashBluetoothDeviceRecord>()
                    .read_unaligned()
            };
            if raw.reserved_zero != 0 {
                return Err(Error::InvalidArgument {
                    what: "reserved_zero",
                });
            }
            // SAFETY: caller guarantees `address` and `name` are readable for their lengths.
            let address =
                unsafe { str_arg(raw.address.ptr, raw.address.len, "address") }?.to_owned();
            // SAFETY: caller guarantees `name` is readable for its length.
            let name = unsafe { str_arg(raw.name.ptr, raw.name.len, "name") }?.to_owned();
            parsed.push(BluetoothDeviceRecord {
                address,
                name,
                last_used_s: raw.last_used_s,
                class_major: raw.class_major,
                class_minor: raw.class_minor,
                flags: raw.flags,
            });
        }
        core.set_bluetooth_devices(radio, &parsed)
    };
    // SAFETY: caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Replaces the Wi-Fi networks list and radio status with `count` records read `record_size`
/// bytes apart.
///
/// `count` 0 with `status->power == FLASH_RADIO_POWER_UNKNOWN` clears the scope without posting an
/// event. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `status` must point to `status->struct_size` readable
/// bytes; `records` must be NULL or point to `count * record_size` readable bytes; `out_err` must
/// be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_wifi_networks_set(
    core: *const FlashCore,
    status: *const FlashRadioStatus,
    records: *const FlashWifiNetworkRecord,
    count: usize,
    record_size: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: caller guarantees `status` per this function's contract.
        let radio = unsafe { read_radio_status(status) }?;
        if count == 0 {
            return core.set_wifi_networks(radio, &[]);
        }
        if records.is_null() {
            return Err(Error::InvalidArgument { what: "records" });
        }
        if record_size < WIFI_RECORD_SIZE {
            return Err(Error::InvalidArgument {
                what: "record_size",
            });
        }
        if count > MAX_WIFI_RECORDS {
            return Err(Error::InvalidArgument { what: "count" });
        }
        let base = records.cast::<u8>();
        let mut parsed = Vec::with_capacity(count);
        for i in 0..count {
            let offset = i.checked_mul(record_size).ok_or(Error::InvalidArgument {
                what: "record_size",
            })?;
            // SAFETY: caller guarantees `count * record_size` readable bytes at `records`.
            let raw = unsafe {
                base.add(offset)
                    .cast::<FlashWifiNetworkRecord>()
                    .read_unaligned()
            };
            // SAFETY: caller guarantees `ssid` is readable for its length.
            let ssid = unsafe { str_arg(raw.ssid.ptr, raw.ssid.len, "ssid") }?.to_owned();
            parsed.push(WifiNetworkRecord {
                ssid,
                rssi_dbm: raw.rssi_dbm,
                bands: raw.bands,
                flags: raw.flags,
                transmit_rate_mbps: raw.transmit_rate_mbps,
            });
        }
        core.set_wifi_networks(radio, &parsed)
    };
    // SAFETY: caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}
