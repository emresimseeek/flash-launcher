//! C ABI integration tests for System Monitor, IP Addresses, Speed Test, Bluetooth, and Wi-Fi.

use std::ffi::c_void;
use std::ptr;
use std::sync::{Arc, Condvar, Mutex};

use flash_ffi::{
    FLASH_BLUETOOTH_DEVICE_FLAG_CONNECTED, FLASH_CONFIG_FLAG_BLUETOOTH,
    FLASH_CONFIG_FLAG_IP_ADDRESSES, FLASH_CONFIG_FLAG_MONITOR, FLASH_CONFIG_FLAG_SPEED_TEST,
    FLASH_CONFIG_FLAG_WIFI, FLASH_IP_ADDRESS_FLAG_PRIMARY, FLASH_IP_ADDRESS_FLAG_ROUTER,
    FLASH_MONITOR_FLAG_HAS_BATTERY, FLASH_MONITOR_FLAG_HAS_DISK, FLASH_WIFI_BAND_5GHZ,
    FLASH_WIFI_NETWORK_FLAG_CURRENT, FLASH_WIFI_NETWORK_FLAG_KNOWN,
    FLASH_WIFI_NETWORK_FLAG_SECURED, FlashBluetoothDeviceRecord, FlashConfig, FlashCore,
    FlashError, FlashEventKind, FlashIpAddressRecord, FlashMonitorSample, FlashProgramDone,
    FlashRadioAccess, FlashRadioPower, FlashRadioStatus, FlashResultHeader, FlashScope,
    FlashSearchRequest, FlashStatus, FlashStr, FlashWifiNetworkRecord, flash_bluetooth_devices_set,
    flash_core_free, flash_core_new, flash_error_free, flash_ip_addresses_set, flash_monitor_clear,
    flash_monitor_sample_set, flash_program_run, flash_results_free, flash_scope_left,
    flash_search, flash_test_set_speed_test_fake, flash_wifi_networks_set,
};

fn fstr(s: &str) -> FlashStr {
    FlashStr {
        ptr: if s.is_empty() {
            ptr::null()
        } else {
            s.as_ptr()
        },
        len: s.len(),
    }
}

fn size_u32<T>() -> u32 {
    u32::try_from(std::mem::size_of::<T>()).unwrap_or(0)
}

#[derive(Default)]
struct Events {
    results: Vec<u32>,
    stale: usize,
    program_done: usize,
}

struct EventBox {
    state: Mutex<Events>,
    cv: Condvar,
}

impl EventBox {
    fn lock(&self) -> std::sync::MutexGuard<'_, Events> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

unsafe extern "C" fn on_event(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    // SAFETY: `ctx` is an `Arc<EventBox>` kept alive past `flash_core_free`.
    let eb = unsafe { &*(ctx.cast::<EventBox>()) };
    let mut guard = eb.lock();
    if kind == FlashEventKind::Results as u32 && !payload.is_null() {
        let hdr = payload.cast::<FlashResultHeader>().cast_mut();
        // SAFETY: owned result header delivered by the core.
        let count = unsafe { (*hdr).item_count };
        // SAFETY: freeing the owned result header once.
        unsafe { flash_results_free(hdr) };
        guard.results.push(count);
    } else if kind == FlashEventKind::ResultsStale as u32 {
        guard.stale += 1;
    } else if kind == FlashEventKind::ProgramDone as u32 && !payload.is_null() {
        // SAFETY: borrowed `FlashProgramDone` valid for this callback only.
        let _done = unsafe { *(payload.cast::<FlashProgramDone>()) };
        guard.program_done += 1;
    }
    eb.cv.notify_all();
}

fn new_core(dir: &std::path::Path, flags: u64, eb: &Arc<EventBox>) -> *mut FlashCore {
    let path_str = dir.to_str().unwrap_or("");
    let cfg = FlashConfig {
        struct_size: size_u32::<FlashConfig>(),
        data_dir: fstr(path_str),
        callback: Some(on_event),
        ctx: Arc::as_ptr(eb).cast::<c_void>().cast_mut(),
        decimal_separator: 0,
        flags,
        box_helper: fstr(""),
        random_key: [0; 32],
        host_services: ptr::null(),
        flags2: 0,
    };
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid pointers for the duration of the call.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    assert!(err.is_null());
    core
}

fn search_count(core: *mut FlashCore, eb: &Arc<EventBox>, scope: FlashScope) -> u32 {
    let before = eb.lock().results.len();
    let req = FlashSearchRequest {
        struct_size: size_u32::<FlashSearchRequest>(),
        text: fstr(""),
        scope: scope as u32,
        limit: 50,
        offset: 0,
        plugin: fstr(""),
        clip_kinds: 0,
        reserved: 0,
        tag: fstr(""),
        filter: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        cursor: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
    };
    let mut qno = 0_u64;
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid live core and output pointers.
    let status = unsafe { flash_search(core, &raw const req, &raw mut qno, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);
    let mut guard = eb.lock();
    while guard.results.len() == before {
        guard = eb
            .cv
            .wait(guard)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }
    guard.results.last().copied().unwrap_or(0)
}

fn assert_monitor_and_ip(core: *mut FlashCore, eb: &Arc<EventBox>) {
    let sample = FlashMonitorSample {
        struct_size: size_u32::<FlashMonitorSample>(),
        flags: FLASH_MONITOR_FLAG_HAS_DISK | FLASH_MONITOR_FLAG_HAS_BATTERY,
        taken_at_ns: 1_000_000_000,
        cpu_busy_ticks: 100,
        cpu_total_ticks: 1000,
        memory_total_bytes: 16 * 1024 * 1024 * 1024,
        memory_used_bytes: 8 * 1024 * 1024 * 1024,
        disk_total_bytes: 500_000_000_000,
        disk_available_bytes: 200_000_000_000,
        net_received_bytes: 1000,
        net_sent_bytes: 500,
        cpu_count: 8,
        battery_percent: 80,
        battery_minutes: 120,
        reserved_zero: 0,
        disk_name: fstr("Macintosh HD"),
    };
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid live core and sample pointer.
    let st = unsafe { flash_monitor_sample_set(core, &raw const sample, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(search_count(core, eb, FlashScope::Monitor), 5);

    // SAFETY: valid live core.
    let st = unsafe { flash_monitor_clear(core, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(search_count(core, eb, FlashScope::Monitor), 0);

    let mut ip_bytes = [0_u8; 16];
    ip_bytes[..4].copy_from_slice(&[192, 168, 1, 23]);
    let mut router_bytes = [0_u8; 16];
    router_bytes[..4].copy_from_slice(&[192, 168, 1, 1]);
    let ip_recs = [
        FlashIpAddressRecord {
            address: ip_bytes,
            family: 4,
            flags: FLASH_IP_ADDRESS_FLAG_PRIMARY,
            label: fstr("Wi-Fi"),
            interface_id: fstr("en0"),
        },
        FlashIpAddressRecord {
            address: router_bytes,
            family: 4,
            flags: FLASH_IP_ADDRESS_FLAG_ROUTER,
            label: fstr(""),
            interface_id: fstr(""),
        },
    ];
    // SAFETY: valid live core and record slice.
    let st = unsafe {
        flash_ip_addresses_set(
            core,
            ip_recs.as_ptr(),
            ip_recs.len(),
            std::mem::size_of::<FlashIpAddressRecord>(),
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(search_count(core, eb, FlashScope::IpAddresses), 2);
}

fn assert_bluetooth_wifi_and_speed_test(core: *mut FlashCore, eb: &Arc<EventBox>) {
    let mut err: *mut FlashError = ptr::null_mut();
    let radio_on = FlashRadioStatus {
        struct_size: size_u32::<FlashRadioStatus>(),
        power: FlashRadioPower::On as u32,
        access: FlashRadioAccess::Allowed as u32,
    };
    let bt_recs = [FlashBluetoothDeviceRecord {
        address: fstr("aa-bb-cc-dd-ee-ff"),
        name: fstr("AirPods Pro"),
        last_used_s: 1_700_000_000,
        class_major: 0x04,
        class_minor: 0x06,
        flags: FLASH_BLUETOOTH_DEVICE_FLAG_CONNECTED,
        reserved_zero: 0,
    }];
    // SAFETY: valid live core, status, and record slice.
    let st = unsafe {
        flash_bluetooth_devices_set(
            core,
            &raw const radio_on,
            bt_recs.as_ptr(),
            bt_recs.len(),
            std::mem::size_of::<FlashBluetoothDeviceRecord>(),
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(search_count(core, eb, FlashScope::Bluetooth), 1);

    let wifi_recs = [
        FlashWifiNetworkRecord {
            ssid: fstr("Home"),
            rssi_dbm: -55,
            bands: FLASH_WIFI_BAND_5GHZ,
            flags: FLASH_WIFI_NETWORK_FLAG_CURRENT,
            transmit_rate_mbps: 866,
        },
        FlashWifiNetworkRecord {
            ssid: fstr("Office"),
            rssi_dbm: -64,
            bands: FLASH_WIFI_BAND_5GHZ,
            flags: FLASH_WIFI_NETWORK_FLAG_KNOWN | FLASH_WIFI_NETWORK_FLAG_SECURED,
            transmit_rate_mbps: 0,
        },
    ];
    // SAFETY: valid live core, status, and record slice.
    let st = unsafe {
        flash_wifi_networks_set(
            core,
            &raw const radio_on,
            wifi_recs.as_ptr(),
            wifi_recs.len(),
            std::mem::size_of::<FlashWifiNetworkRecord>(),
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(search_count(core, eb, FlashScope::Wifi), 3);

    // Retired built-in Speed Test: test hook stays a safe no-op, scope and program key are refused.
    let payload = br#"{"dl_throughput":312000000,"ul_throughput":41000000,"responsiveness":820,"base_rtt":18}"#;
    // SAFETY: valid live core and payload slice.
    let st = unsafe {
        flash_test_set_speed_test_fake(core, payload.as_ptr(), payload.len(), 0, &raw mut err)
    };
    assert_eq!(st, FlashStatus::Ok);
    let mut run_id = 0xAA_u64;
    let key = b"speed_test:start";
    // SAFETY: valid live core and key slice.
    let st =
        unsafe { flash_program_run(core, key.as_ptr(), key.len(), &raw mut run_id, &raw mut err) };
    assert_eq!(st, FlashStatus::NotFound);
    assert_eq!(run_id, 0);
    // SAFETY: freeing error returned by failed call.
    unsafe { flash_error_free(err) };
}

#[test]
fn monitor_ip_bluetooth_and_wifi_feeds_and_scope_gating() {
    let scratch = flash_testkit::Scratch::new("ffi", "monitor");
    let eb = Arc::new(EventBox {
        state: Mutex::new(Events::default()),
        cv: Condvar::new(),
    });

    let gated = new_core(&scratch.path().join("off"), 0, &eb);
    let req = FlashSearchRequest {
        struct_size: size_u32::<FlashSearchRequest>(),
        text: fstr(""),
        scope: FlashScope::Monitor as u32,
        limit: 10,
        offset: 0,
        plugin: fstr(""),
        clip_kinds: 0,
        reserved: 0,
        tag: fstr(""),
        filter: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        cursor: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
    };
    let mut qno = 0xAA_u64;
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid live core and output pointers.
    let st = unsafe { flash_search(gated, &raw const req, &raw mut qno, &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    assert_eq!(qno, 0);
    // SAFETY: freeing error returned by failed call.
    unsafe { flash_error_free(err) };

    for key in [b"speed_test:start".as_slice(), b"speed_test:run".as_slice()] {
        let mut run_id = 0xAA_u64;
        // SAFETY: valid live core and key slice.
        let st = unsafe {
            flash_program_run(
                gated,
                key.as_ptr(),
                key.len(),
                &raw mut run_id,
                &raw mut err,
            )
        };
        assert_eq!(st, FlashStatus::NotFound);
        assert_eq!(run_id, 0);
        // SAFETY: freeing error returned by failed call.
        unsafe { flash_error_free(err) };
    }

    // SAFETY: freeing live core handle once.
    unsafe { flash_core_free(gated) };

    let mut flags = FLASH_CONFIG_FLAG_MONITOR
        | FLASH_CONFIG_FLAG_IP_ADDRESSES
        | FLASH_CONFIG_FLAG_BLUETOOTH
        | FLASH_CONFIG_FLAG_WIFI;
    if cfg!(target_os = "macos") {
        flags |= FLASH_CONFIG_FLAG_SPEED_TEST;
    }
    let core = new_core(&scratch.path().join("on"), flags, &eb);
    assert_monitor_and_ip(core, &eb);
    // An empty IP feed publishes the "No network connection" placeholder row.
    // SAFETY: valid live core and null pointer with count 0.
    let st = unsafe {
        flash_ip_addresses_set(
            core,
            ptr::null(),
            0,
            std::mem::size_of::<FlashIpAddressRecord>(),
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(search_count(core, &eb, FlashScope::IpAddresses), 1);

    // Leaving IP Address scope empties the held view without posting ResultsStale.
    let stale_before = eb.lock().stale;
    // SAFETY: valid live core and error pointer.
    let st = unsafe { flash_scope_left(core, FlashScope::IpAddresses as u32, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(search_count(core, &eb, FlashScope::IpAddresses), 0);
    assert_eq!(eb.lock().stale, stale_before);

    assert_bluetooth_wifi_and_speed_test(core, &eb);
    // SAFETY: freeing live core handle once.
    unsafe { flash_core_free(core) };
}
