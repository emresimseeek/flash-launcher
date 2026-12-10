//! End-to-end FFI tests for currency rates, local-currency bare amounts, status, key storage,
//! and live public IP command entry. Never touches the internet.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test assertions"
)]

use crate::common;

use std::ffi::c_void;
use std::ptr;
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use flash_ffi::{
    FLASH_CONFIG_FLAG_RATES, FLASH_HOST_DENIED, FLASH_HOST_FAILED, FLASH_HOST_NOT_FOUND,
    FLASH_HOST_OK, FLASH_HOST_SERVICES_V1_SIZE, FLASH_HOST_TOO_LARGE, FLASH_HOUR_CYCLE_24,
    FLASH_LOCALE_V2_SIZE, FLASH_RATES_FLAG_HOST_SERVICES, FLASH_RATES_FLAG_KEY_STORED,
    FLASH_RATES_FLAG_ONLINE, FLASH_RATES_STATUS_V1_SIZE, FlashAction, FlashActionKind, FlashCore,
    FlashError, FlashEventKind, FlashHostServices, FlashLocale, FlashPick, FlashRatesStatus,
    FlashRecordKind, FlashResultHeader, FlashScope, FlashSearchRequest, FlashStatus, FlashStr,
    flash_activate, flash_core_free, flash_core_new, flash_error_free, flash_locale_set,
    flash_rates_key_set, flash_rates_status, flash_results_free, flash_search, flash_setting_set,
    flash_string_free, flash_test_rates_seed, flash_test_set_clock,
};

const SAMPLE_ECB_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<gesmes:Envelope xmlns="http://www.ecb.int/vocabulary/2002-08-01/eurofxref">
  <Cube>
    <Cube time='2026-11-27'>
      <Cube currency='USD' rate='1.0957'/>
      <Cube currency='JPY' rate='174.81'/>
      <Cube currency='BGN' rate='1.9558'/>
      <Cube currency='CZK' rate='25.312'/>
      <Cube currency='DKK' rate='7.4581'/>
      <Cube currency='GBP' rate='0.8342'/>
      <Cube currency='HUF' rate='411.50'/>
      <Cube currency='PLN' rate='4.3012'/>
      <Cube currency='RON' rate='4.9765'/>
      <Cube currency='SEK' rate='11.5420'/>
      <Cube currency='CHF' rate='0.9315'/>
      <Cube currency='ISK' rate='145.9'/>
      <Cube currency='NOK' rate='11.685'/>
      <Cube currency='TRY' rate='55.6474'/>
      <Cube currency='AUD' rate='1.6210'/>
      <Cube currency='BRL' rate='6.3510'/>
      <Cube currency='CAD' rate='1.5190'/>
      <Cube currency='CNY' rate='7.9120'/>
      <Cube currency='HKD' rate='8.5180'/>
      <Cube currency='IDR' rate='17320.5'/>
      <Cube currency='ILS' rate='4.0510'/>
      <Cube currency='INR' rate='92.410'/>
      <Cube currency='KRW' rate='1521.4'/>
      <Cube currency='MXN' rate='22.140'/>
      <Cube currency='MYR' rate='4.8520'/>
      <Cube currency='NZD' rate='1.8420'/>
      <Cube currency='PHP' rate='64.310'/>
      <Cube currency='SGD' rate='1.4620'/>
      <Cube currency='THB' rate='37.540'/>
      <Cube currency='ZAR' rate='19.820'/>
    </Cube>
  </Cube>
</gesmes:Envelope>"#;

struct FakeHost {
    secrets: Mutex<std::collections::HashMap<String, Vec<u8>>>,
    fail_write: Mutex<Option<(u32, i32)>>,
}

unsafe extern "C" fn host_secret_read(
    ctx: *mut c_void,
    key: *const u8,
    key_len: usize,
    out_buf: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
    out_os_status: *mut i32,
) -> u32 {
    // SAFETY: ctx points to FakeHost alive for the core's lifetime.
    let host = unsafe { &*ctx.cast::<FakeHost>() };
    // SAFETY: key is valid UTF-8 for key_len bytes.
    let key = unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(key, key_len)) };
    // SAFETY: out_len and out_os_status are valid writable pointers.
    unsafe {
        *out_len = 0;
        *out_os_status = 0;
    }
    let map = host.secrets.lock().unwrap();
    let Some(val) = map.get(key) else {
        return FLASH_HOST_NOT_FOUND;
    };
    if val.len() > out_cap {
        return FLASH_HOST_TOO_LARGE;
    }
    // SAFETY: out_buf has capacity out_cap >= val.len().
    unsafe {
        ptr::copy_nonoverlapping(val.as_ptr(), out_buf, val.len());
        *out_len = val.len();
    }
    FLASH_HOST_OK
}

unsafe extern "C" fn host_secret_write(
    ctx: *mut c_void,
    key: *const u8,
    key_len: usize,
    value: *const u8,
    value_len: usize,
    out_os_status: *mut i32,
) -> u32 {
    // SAFETY: ctx points to FakeHost alive for the core's lifetime.
    let host = unsafe { &*ctx.cast::<FakeHost>() };
    // SAFETY: key is valid UTF-8 for key_len bytes.
    let key = unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(key, key_len)) };
    // SAFETY: value is readable for value_len bytes.
    let val = unsafe { std::slice::from_raw_parts(value, value_len) };
    // SAFETY: out_os_status is valid writable storage.
    unsafe { *out_os_status = 0 };
    if let Some((status, os_code)) = *host.fail_write.lock().unwrap() {
        // SAFETY: out_os_status is valid writable storage.
        unsafe { *out_os_status = os_code };
        return status;
    }
    host.secrets
        .lock()
        .unwrap()
        .insert(key.to_owned(), val.to_vec());
    FLASH_HOST_OK
}

unsafe extern "C" fn host_secret_delete(
    ctx: *mut c_void,
    key: *const u8,
    key_len: usize,
    out_os_status: *mut i32,
) -> u32 {
    // SAFETY: ctx points to FakeHost alive for the core's lifetime.
    let host = unsafe { &*ctx.cast::<FakeHost>() };
    // SAFETY: key is readable for key_len bytes.
    let key = unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(key, key_len)) };
    // SAFETY: out_os_status is valid writable storage.
    unsafe { *out_os_status = 0 };
    host.secrets.lock().unwrap().remove(key);
    FLASH_HOST_OK
}

unsafe extern "C" fn host_proxy_read(
    _ctx: *mut c_void,
    _out_buf: *mut u8,
    _out_cap: usize,
    out_len: *mut usize,
    out_os_status: *mut i32,
) -> u32 {
    // SAFETY: out pointers are valid writable storage.
    unsafe {
        *out_len = 0;
        *out_os_status = 0;
    }
    FLASH_HOST_OK
}

struct BlockPtr(*mut FlashResultHeader);
// SAFETY: owned result block pointer transferred across channel to test thread.
unsafe impl Send for BlockPtr {}

unsafe extern "C" fn on_event(ctx: *mut c_void, kind: u32, payload: *const c_void) {
    if kind == FlashEventKind::Results as u32 {
        // SAFETY: ctx is an mpsc::Sender<BlockPtr> alive until after flash_core_free.
        let tx = unsafe { &*ctx.cast::<mpsc::Sender<BlockPtr>>() };
        let _ = tx.send(BlockPtr(payload.cast_mut().cast::<FlashResultHeader>()));
    }
}

struct SearchRow {
    kind: u16,
    title: String,
    subtitle: String,
    accessory: String,
}

fn search_rows(
    core: *const FlashCore,
    rx: &mpsc::Receiver<BlockPtr>,
    query: &str,
) -> (u64, u64, Vec<SearchRow>) {
    let req = FlashSearchRequest {
        struct_size: u32::try_from(std::mem::size_of::<FlashSearchRequest>()).unwrap(),
        scope: FlashScope::Root as u32,
        text: FlashStr {
            ptr: query.as_ptr(),
            len: query.len(),
        },
        limit: 20,
        offset: 0,
        clip_kinds: 0,
        reserved: 0,
        plugin: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        tag: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        filter: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
        cursor: FlashStr {
            ptr: std::ptr::null(),
            len: 0,
        },
    };
    let mut query_no = 0_u64;
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: core and req are valid for the call.
    let st = unsafe { flash_search(core, &raw const req, &raw mut query_no, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert!(err.is_null());

    let block = loop {
        let b = rx
            .recv_timeout(Duration::from_secs(3))
            .expect("results block");
        // SAFETY: b.0 is a valid result block header.
        let hdr = unsafe { &*b.0 };
        if hdr.query_no == query_no {
            break b;
        }
        // SAFETY: freeing stale block.
        unsafe { flash_results_free(b.0) };
    };

    // SAFETY: block.0 is a valid layout-v2 result block.
    unsafe {
        let hdr = &*block.0;
        let base = block.0.cast::<u8>();
        let bytes = std::slice::from_raw_parts(base, hdr.total_len as usize);
        let mut out = Vec::new();
        for i in 0..(hdr.item_count as usize) {
            let rec = base
                .add(32 + i * std::mem::size_of::<flash_ffi::FlashResultRecord>())
                .cast::<flash_ffi::FlashResultRecord>()
                .read_unaligned();
            let s = |off: u32, len: u32| {
                let start = hdr.text_offset as usize + off as usize;
                String::from_utf8_lossy(&bytes[start..start + len as usize]).into_owned()
            };
            out.push(SearchRow {
                kind: rec.kind,
                title: s(rec.title.offset, rec.title.len),
                subtitle: s(rec.subtitle.offset, rec.subtitle.len),
                accessory: s(rec.accessory.offset, rec.accessory.len),
            });
        }
        let block_no = hdr.block_no;
        flash_results_free(block.0);
        (query_no, block_no, out)
    }
}

#[test]
fn rates_seed_conversion_bare_local_currency_and_online_toggle() {
    let dir = flash_testkit::Scratch::new("ffi-rates", "seed-and-search");
    let dir_str = dir.path().to_str().unwrap();
    let (tx, rx) = mpsc::channel::<BlockPtr>();
    let mut cfg = common::config(dir_str, Some(on_event), (&raw const tx).cast_mut().cast());
    cfg.flags = FLASH_CONFIG_FLAG_RATES;

    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let st = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);

    // Fix clock to 2026-11-28 12:00:00 UTC (Saturday -> last expected ECB date is Friday 2026-11-27).
    let nov_28_2026_ms: i64 = 1_795_867_200_000;
    // SAFETY: live core.
    let st = unsafe { flash_test_set_clock(core, nov_28_2026_ms, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);

    // SAFETY: live core and valid UTF-8 XML bytes.
    let st = unsafe {
        flash_test_rates_seed(
            core,
            SAMPLE_ECB_XML.as_ptr(),
            SAMPLE_ECB_XML.len(),
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::Ok);

    let mut st_out = FlashRatesStatus {
        struct_size: FLASH_RATES_STATUS_V1_SIZE,
        flags: 0xAAAA_AAAA,
        fiat_date: -1,
    };
    // SAFETY: live core and writable status struct.
    let st = unsafe { flash_rates_status(core, &raw mut st_out, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(st_out.flags, FLASH_RATES_FLAG_ONLINE);
    assert!(st_out.fiat_date > 0);

    // Explicit fiat cross conversion: 100 usd in try.
    let (_, _, rows) = search_rows(core, &rx, "100 usd in try");
    assert_eq!(rows[0].kind, FlashRecordKind::Calc as u16);
    assert_eq!(rows[0].title, "5,078.71 TRY");
    assert_eq!(
        rows[0].subtitle,
        "100 usd in try \u{00b7} ECB reference rate via EUR"
    );
    assert_eq!(rows[0].accessory, "27 Nov");

    // Explicit EUR direct conversion: 300 eur to jpy.
    let (_, _, rows) = search_rows(core, &rx, "300 eur to jpy");
    assert_eq!(rows[0].title, "52,443 JPY");
    assert_eq!(
        rows[0].subtitle,
        "300 eur to jpy \u{00b7} ECB reference rate"
    );

    // Bare amount `100 usd` converts automatically to local currency from FlashLocale V2 (`TRY`).
    let (tz, ccy) = ("Europe/Istanbul", "TRY");
    let loc = FlashLocale {
        struct_size: FLASH_LOCALE_V2_SIZE,
        hour_cycle: FLASH_HOUR_CYCLE_24,
        time_zone: FlashStr {
            ptr: tz.as_ptr(),
            len: tz.len(),
        },
        currency: FlashStr {
            ptr: ccy.as_ptr(),
            len: ccy.len(),
        },
    };
    // SAFETY: live core and valid v2 locale struct.
    let st = unsafe { flash_locale_set(core, &raw const loc, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    let (_, _, rows) = search_rows(core, &rx, "100 usd");
    assert_eq!(rows[0].kind, FlashRecordKind::Calc as u16);
    assert_eq!(rows[0].title, "5,078.71 TRY");

    // Bare amount already in local currency (`100 try`) produces no calc row.
    let (_, _, rows) = search_rows(core, &rx, "100 try");
    assert!(!rows.iter().any(|r| r.kind == FlashRecordKind::Calc as u16));

    // Command `network.public_ip` activates with SET_QUERY "my ip".
    assert_public_ip_command(core, &rx);

    // Turn off `calculator.online_rates` -> hides currency rows and command.
    let (k, v) = ("calculator.online_rates", "false");
    // SAFETY: live core.
    let st =
        unsafe { flash_setting_set(core, k.as_ptr(), k.len(), v.as_ptr(), v.len(), &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    let (_, _, rows) = search_rows(core, &rx, "100 usd in try");
    assert!(!rows.iter().any(|r| r.kind == FlashRecordKind::Calc as u16));

    // SAFETY: live core freed once.
    unsafe { flash_core_free(core) };
}

fn assert_public_ip_command(core: *const FlashCore, rx: &mpsc::Receiver<BlockPtr>) {
    let mut err: *mut FlashError = ptr::null_mut();
    let (query_no, block_no, rows) = search_rows(core, rx, "public ip address");
    let cmd_idx = rows
        .iter()
        .position(|r| r.kind == FlashRecordKind::Command as u16 && r.title == "Public IP Address")
        .expect("Public IP Address command row");
    let mut act = FlashAction {
        kind: 0,
        arg: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    let row_idx = u32::try_from(cmd_idx).unwrap();
    // SAFETY: live core and valid block_no/row index.
    let st = unsafe {
        flash_activate(
            core,
            query_no,
            block_no,
            row_idx,
            FlashPick::Primary as u32,
            &raw mut act,
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(act.kind, FlashActionKind::SetQuery as u32);
    // SAFETY: act.arg is owned by caller.
    let arg_str = unsafe {
        let s = std::str::from_utf8(std::slice::from_raw_parts(act.arg.ptr, act.arg.len))
            .unwrap()
            .to_owned();
        flash_string_free(act.arg);
        s
    };
    assert_eq!(arg_str, "my ip");
}

#[test]
fn rates_key_set_validates_and_roundtrips_with_host_services() {
    let dir = flash_testkit::Scratch::new("ffi-rates", "key-roundtrip");
    let dir_str = dir.path().to_str().unwrap();
    let host = Box::new(FakeHost {
        secrets: Mutex::new(std::collections::HashMap::new()),
        fail_write: Mutex::new(None),
    });
    let host_raw = Box::into_raw(host);
    let services = FlashHostServices {
        struct_size: u32::try_from(FLASH_HOST_SERVICES_V1_SIZE).unwrap(),
        ctx: host_raw.cast(),
        secret_read: Some(host_secret_read),
        secret_write: Some(host_secret_write),
        secret_delete: Some(host_secret_delete),
        proxy_read: Some(host_proxy_read),
    };
    let mut cfg = common::config(dir_str, None, ptr::null_mut());
    cfg.flags = FLASH_CONFIG_FLAG_RATES;
    cfg.host_services = &raw const services;

    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let st = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);

    // Invalid key with space -> INVALID_ARGUMENT.
    let bad = "bad key";
    let mut os = 99_i32;
    // SAFETY: live core.
    let st =
        unsafe { flash_rates_key_set(core, bad.as_ptr(), bad.len(), &raw mut os, &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    assert_eq!(os, 0);
    // SAFETY: error came from library.
    unsafe { flash_error_free(err) };
    err = ptr::null_mut();

    // Valid key -> stored.
    let good = "CG-demo-test-1234";
    // SAFETY: live core.
    let st =
        unsafe { flash_rates_key_set(core, good.as_ptr(), good.len(), &raw mut os, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    let mut st_out = FlashRatesStatus {
        struct_size: FLASH_RATES_STATUS_V1_SIZE,
        flags: 0,
        fiat_date: 0,
    };
    // SAFETY: live core.
    let st = unsafe { flash_rates_status(core, &raw mut st_out, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(
        st_out.flags,
        FLASH_RATES_FLAG_ONLINE | FLASH_RATES_FLAG_HOST_SERVICES | FLASH_RATES_FLAG_KEY_STORED
    );

    // Empty key -> deleted.
    // SAFETY: live core.
    let st = unsafe { flash_rates_key_set(core, ptr::null(), 0, &raw mut os, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    // SAFETY: live core.
    let st = unsafe { flash_rates_status(core, &raw mut st_out, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    assert_eq!(
        st_out.flags,
        FLASH_RATES_FLAG_ONLINE | FLASH_RATES_FLAG_HOST_SERVICES
    );

    // Keychain denial and IO failure must preserve the OS status code in *out_os_status.
    // SAFETY: host_raw is alive until after flash_core_free.
    unsafe { *(*host_raw).fail_write.lock().unwrap() = Some((FLASH_HOST_DENIED, -25293)) };
    os = 0;
    // SAFETY: live core.
    let st =
        unsafe { flash_rates_key_set(core, good.as_ptr(), good.len(), &raw mut os, &raw mut err) };
    assert_eq!(st, FlashStatus::PermissionDenied);
    assert_eq!(os, -25293);
    // SAFETY: error came from library.
    unsafe { flash_error_free(err) };
    err = ptr::null_mut();

    // SAFETY: host_raw is alive until after flash_core_free.
    unsafe { *(*host_raw).fail_write.lock().unwrap() = Some((FLASH_HOST_FAILED, -25308)) };
    os = 0;
    // SAFETY: live core.
    let st =
        unsafe { flash_rates_key_set(core, good.as_ptr(), good.len(), &raw mut os, &raw mut err) };
    assert_eq!(st, FlashStatus::Io);
    assert_eq!(os, -25308);
    // SAFETY: error came from library.
    unsafe { flash_error_free(err) };

    // SAFETY: host_raw is alive until after flash_core_free.
    unsafe { *(*host_raw).fail_write.lock().unwrap() = None };

    // SAFETY: live core freed before FakeHost is dropped.
    unsafe {
        flash_core_free(core);
        drop(Box::from_raw(host_raw));
    }
}
