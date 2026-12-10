//! Bridge-level tests for `FlashHostServices`, `flash_account_*`, and secret isolation.

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;
use std::sync::Mutex;

use flash_ffi::{
    FLASH_ACCOUNT_FLAG_DEVELOPMENT_SERVER, FLASH_ACCOUNT_FLAG_SERVER, FLASH_CONFIG_FLAG_SYNC,
    FLASH_HOST_FAILED, FLASH_HOST_NOT_FOUND, FLASH_HOST_OK, FLASH_HOST_TOO_LARGE,
    FlashAccountRecord, FlashAccountState, FlashConfig, FlashCore, FlashError, FlashHostServices,
    FlashListHeader, FlashListKind, FlashStatus, FlashStr, FlashSyncConflictAction,
    FlashSyncRecord, FlashSyncRequest, FlashSyncState, FlashTextRef, flash_account_get,
    flash_account_refresh, flash_account_sign_in, flash_account_sign_out, flash_core_free,
    flash_core_new, flash_error_free, flash_list_free, flash_setting_set, flash_sync_conflicts,
    flash_sync_get, flash_sync_request, flash_sync_resolve_conflict,
    flash_test_host_services_roundtrip,
};
use flash_testkit::Scratch;

#[derive(Default)]
struct FakeHostCtx {
    secrets: Mutex<HashMap<String, Vec<u8>>>,
    proxy_text: Mutex<String>,
}

unsafe extern "C" fn cb_secret_read(
    ctx: *mut c_void,
    key: *const u8,
    key_len: usize,
    buf: *mut u8,
    buf_cap: usize,
    out_len: *mut usize,
    out_os_status: *mut i32,
) -> u32 {
    // SAFETY: test passes a valid Box<FakeHostCtx> pointer alive until flash_core_free.
    let state = unsafe { &*(ctx.cast::<FakeHostCtx>()) };
    // SAFETY: core passes valid UTF-8 key bytes and a valid out_os_status pointer.
    let Ok(key_s) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(key, key_len) }) else {
        return FLASH_HOST_FAILED;
    };
    // SAFETY: core passes a valid writable out_os_status pointer.
    unsafe { *out_os_status = 0 };
    let Ok(map) = state.secrets.lock() else {
        return FLASH_HOST_FAILED;
    };
    let Some(val) = map.get(key_s) else {
        return FLASH_HOST_NOT_FOUND;
    };
    if val.len() > buf_cap {
        return FLASH_HOST_TOO_LARGE;
    }
    // SAFETY: `val.len() <= buf_cap` and `buf` and `out_len` are writable.
    unsafe {
        ptr::copy_nonoverlapping(val.as_ptr(), buf, val.len());
        *out_len = val.len();
    }
    FLASH_HOST_OK
}

unsafe extern "C" fn cb_secret_write(
    ctx: *mut c_void,
    key: *const u8,
    key_len: usize,
    value: *const u8,
    value_len: usize,
    out_os_status: *mut i32,
) -> u32 {
    // SAFETY: valid test context pointer.
    let state = unsafe { &*(ctx.cast::<FakeHostCtx>()) };
    // SAFETY: core passes valid key bytes.
    let Ok(key_s) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(key, key_len) }) else {
        return FLASH_HOST_FAILED;
    };
    // SAFETY: core passes valid value bytes.
    let val = unsafe { std::slice::from_raw_parts(value, value_len) }.to_vec();
    let Ok(mut map) = state.secrets.lock() else {
        return FLASH_HOST_FAILED;
    };
    map.insert(key_s.to_owned(), val);
    // SAFETY: valid out pointer.
    unsafe { *out_os_status = 0 };
    FLASH_HOST_OK
}

unsafe extern "C" fn cb_secret_delete(
    ctx: *mut c_void,
    key: *const u8,
    key_len: usize,
    out_os_status: *mut i32,
) -> u32 {
    // SAFETY: valid test context pointer.
    let state = unsafe { &*(ctx.cast::<FakeHostCtx>()) };
    // SAFETY: valid key slice.
    let Ok(key_s) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(key, key_len) }) else {
        return FLASH_HOST_FAILED;
    };
    let Ok(mut map) = state.secrets.lock() else {
        return FLASH_HOST_FAILED;
    };
    map.remove(key_s);
    // SAFETY: valid out pointer.
    unsafe { *out_os_status = 0 };
    FLASH_HOST_OK
}

unsafe extern "C" fn cb_proxy_read(
    ctx: *mut c_void,
    buf: *mut u8,
    buf_cap: usize,
    out_len: *mut usize,
    out_os_status: *mut i32,
) -> u32 {
    // SAFETY: valid test context pointer.
    let state = unsafe { &*(ctx.cast::<FakeHostCtx>()) };
    let Ok(guard) = state.proxy_text.lock() else {
        return FLASH_HOST_FAILED;
    };
    let bytes = guard.as_bytes();
    // SAFETY: valid out pointer.
    unsafe { *out_os_status = 0 };
    if bytes.len() > buf_cap {
        return FLASH_HOST_TOO_LARGE;
    }
    // SAFETY: `bytes.len() <= buf_cap` and `buf` and `out_len` are writable.
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr(), buf, bytes.len());
        *out_len = bytes.len();
    }
    FLASH_HOST_OK
}

fn flash_str(s: &str) -> FlashStr {
    FlashStr {
        ptr: s.as_ptr(),
        len: s.len(),
    }
}

fn size_u32<T>() -> u32 {
    u32::try_from(std::mem::size_of::<T>()).unwrap_or(0)
}

fn make_config(dir: &str, host_services: *const FlashHostServices) -> FlashConfig {
    FlashConfig {
        struct_size: size_u32::<FlashConfig>(),
        data_dir: flash_str(dir),
        callback: None,
        ctx: ptr::null_mut(),
        decimal_separator: 0,
        flags: 0,
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        random_key: [0; 32],
        host_services,
        flags2: 0,
    }
}

fn make_services(ctx: *mut FakeHostCtx) -> FlashHostServices {
    FlashHostServices {
        struct_size: size_u32::<FlashHostServices>(),
        ctx: ctx.cast::<c_void>(),
        secret_read: Some(cb_secret_read),
        secret_write: Some(cb_secret_write),
        secret_delete: Some(cb_secret_delete),
        proxy_read: Some(cb_proxy_read),
    }
}

fn read_text(base: *const u8, text_offset: u32, r: FlashTextRef) -> String {
    if r.len == 0 {
        return String::new();
    }
    // SAFETY: `base` points to a validated list block from `flash_account_get`.
    let slice = unsafe {
        std::slice::from_raw_parts(
            base.add(text_offset as usize + r.offset as usize),
            r.len as usize,
        )
    };
    String::from_utf8_lossy(slice).into_owned()
}

fn free_err(err: *mut FlashError) {
    // SAFETY: freeing non-null error allocated by a failed FFI call.
    unsafe { flash_error_free(err) };
}

#[test]
fn account_without_host_services_is_not_found() {
    let scratch = Scratch::new("ffi-account", "no-host");
    let dir = scratch.path().to_string_lossy();
    let cfg = make_config(&dir, ptr::null());
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid config and out pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);

    let mut list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: valid core and out pointers.
    let status = unsafe { flash_account_get(core, &raw mut list, &raw mut err) };
    assert_eq!(status, FlashStatus::NotFound);
    assert!(list.is_null());
    free_err(err);
    err = ptr::null_mut();

    // SAFETY: valid core and out_err.
    let status = unsafe { flash_account_sign_in(core, &raw mut err) };
    assert_eq!(status, FlashStatus::NotFound);
    free_err(err);
    err = ptr::null_mut();

    // SAFETY: valid core and out_err.
    let status = unsafe { flash_account_sign_out(core, &raw mut err) };
    assert_eq!(status, FlashStatus::NotFound);
    free_err(err);
    err = ptr::null_mut();

    // SAFETY: valid core and out_err.
    let status = unsafe { flash_account_refresh(core, &raw mut err) };
    assert_eq!(status, FlashStatus::NotFound);
    free_err(err);

    // SAFETY: live handle.
    unsafe { flash_core_free(core) };
}

#[test]
fn host_services_rejects_short_struct_size() {
    let scratch = Scratch::new("ffi-account", "short-size");
    let dir = scratch.path().to_string_lossy();
    let host_ptr = Box::into_raw(Box::new(FakeHostCtx::default()));
    let mut bad_services = make_services(host_ptr);
    bad_services.struct_size = 16;
    let bad_cfg = make_config(&dir, &raw const bad_services);
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid pointers.
    let status = unsafe { flash_core_new(&raw const bad_cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    free_err(err);
    // SAFETY: `host_ptr` was allocated with `Box::into_raw` and never handed to a live core.
    unsafe { drop(Box::from_raw(host_ptr)) };
}

#[test]
fn host_services_roundtrip_and_no_token_on_record() {
    let scratch = Scratch::new("ffi-account", "roundtrip");
    let dir = scratch.path().to_string_lossy();
    let host_ptr = Box::into_raw(Box::new(FakeHostCtx::default()));

    let origin = "http://localhost:8080";
    let canary_access = "CANARY_ACCESS_TOKEN_FFI";
    let canary_refresh = "CANARY_REFRESH_TOKEN_FFI";
    let secret_json = format!(
        r#"{{"v":1,"refresh_token":"{canary_refresh}","access_token":"{canary_access}","access_expires_at":9999999999,"email":"ada@example.com"}}"#
    );
    // SAFETY: `host_ptr` is uniquely owned here before core creation.
    if let Ok(mut map) = unsafe { &*host_ptr }.secrets.lock() {
        map.insert(format!("cloud-session {origin}"), secret_json.into_bytes());
    }
    assert!(std::fs::create_dir_all(scratch.path().join("cloud")).is_ok());
    assert!(
        std::fs::write(
            scratch.path().join("cloud").join("session.json"),
            format!(
                r#"{{"v":1,"api_origin":"{origin}","notified_recovery_at":0,"notified_recovery_due_at":0}}"#
            ),
        )
        .is_ok()
    );

    let services = make_services(host_ptr);
    let cfg = make_config(&dir, &raw const services);
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid pointers.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);

    // SAFETY: live core with host services; called off any UI thread.
    let rt = unsafe { flash_test_host_services_roundtrip(core, &raw mut err) };
    assert_eq!(rt, FlashStatus::Ok);

    let dev_key = "core.developer_mode";
    let dev_val = "true";
    // SAFETY: live core and valid UTF-8 slices.
    let set_dev = unsafe {
        flash_setting_set(
            core,
            dev_key.as_ptr(),
            dev_key.len(),
            dev_val.as_ptr(),
            dev_val.len(),
            &raw mut err,
        )
    };
    assert_eq!(set_dev, FlashStatus::Ok);

    let orig_key = "cloud.origin";
    let orig_val = format!("\"{origin}\"");
    // SAFETY: live core and valid UTF-8 slices.
    let set_orig = unsafe {
        flash_setting_set(
            core,
            orig_key.as_ptr(),
            orig_key.len(),
            orig_val.as_ptr(),
            orig_val.len(),
            &raw mut err,
        )
    };
    assert_eq!(set_orig, FlashStatus::Ok);

    let mut list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: live core and valid out pointers.
    let get_status = unsafe { flash_account_get(core, &raw mut list, &raw mut err) };
    assert_eq!(get_status, FlashStatus::Ok);
    assert!(!list.is_null());

    // SAFETY: valid list header returned by `flash_account_get`.
    let hdr = unsafe { *list };
    assert_eq!(hdr.list_kind, FlashListKind::Account as u32);
    assert_eq!(hdr.item_count, 1);
    assert_eq!(
        hdr.record_size as usize,
        std::mem::size_of::<FlashAccountRecord>()
    );
    // SAFETY: `item_count == 1` and record follows the 24-byte header.
    let rec = unsafe {
        list.cast::<u8>()
            .add(std::mem::size_of::<FlashListHeader>())
            .cast::<FlashAccountRecord>()
            .read_unaligned()
    };
    assert_eq!(rec.state, FlashAccountState::SignedIn as u32);
    assert_ne!(rec.flags & FLASH_ACCOUNT_FLAG_SERVER, 0);
    assert_ne!(rec.flags & FLASH_ACCOUNT_FLAG_DEVELOPMENT_SERVER, 0);

    let base = list.cast::<u8>();
    let all_texts = [
        read_text(base, hdr.text_offset, rec.email),
        read_text(base, hdr.text_offset, rec.user_code),
        read_text(base, hdr.text_offset, rec.verification_uri),
        read_text(base, hdr.text_offset, rec.verification_uri_complete),
        read_text(base, hdr.text_offset, rec.manage_url),
        read_text(base, hdr.text_offset, rec.server_origin),
    ]
    .join(" ");
    assert!(!all_texts.contains(canary_access));
    assert!(!all_texts.contains(canary_refresh));

    // SAFETY: owned list, core, and host context handles freed in reverse order.
    unsafe {
        flash_list_free(list);
        flash_core_free(core);
        drop(Box::from_raw(host_ptr));
    }
}

#[test]
fn sync_exports_and_random_key_gate() {
    let dir = Scratch::new("ffi", "sync");
    let dir_s = dir.path().to_str().unwrap();
    let host_ptr = Box::into_raw(Box::new(FakeHostCtx::default()));
    let services = make_services(host_ptr);
    let mut cfg_no_key = make_config(dir_s, &raw const services);
    cfg_no_key.flags = FLASH_CONFIG_FLAG_SYNC;
    let mut core: *mut FlashCore = ptr::null_mut();
    let mut err: *mut FlashError = ptr::null_mut();
    // SAFETY: valid config with sync flag and all-zero random_key.
    let status = unsafe { flash_core_new(&raw const cfg_no_key, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::InvalidArgument);
    assert!(core.is_null());
    // SAFETY: error pointer returned by `flash_core_new`.
    unsafe { flash_error_free(err) };
    err = ptr::null_mut();

    let cfg = FlashConfig {
        random_key: [0x2Au8; 32],
        ..cfg_no_key
    };
    // SAFETY: valid config with non-zero random_key.
    let status = unsafe { flash_core_new(&raw const cfg, &raw mut core, &raw mut err) };
    assert_eq!(status, FlashStatus::Ok);

    let mut list: *mut FlashListHeader = ptr::null_mut();
    // SAFETY: live core and valid out pointers.
    let st = unsafe { flash_sync_get(core, &raw mut list, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    // SAFETY: valid list header returned by `flash_sync_get`.
    let hdr = unsafe { *list };
    assert_eq!(hdr.list_kind, FlashListKind::Sync as u32);
    assert_eq!(hdr.item_count, 1);
    assert_eq!(
        hdr.record_size as usize,
        std::mem::size_of::<FlashSyncRecord>()
    );
    // SAFETY: `item_count == 1` and record follows header.
    let rec = unsafe {
        list.cast::<u8>()
            .add(std::mem::size_of::<FlashListHeader>())
            .cast::<FlashSyncRecord>()
            .read_unaligned()
    };
    assert_eq!(rec.state, FlashSyncState::Off as u32);
    // SAFETY: owned list returned by `flash_sync_get`.
    unsafe { flash_list_free(list) };

    list = ptr::null_mut();
    // SAFETY: live core and valid out pointers.
    let st = unsafe { flash_sync_conflicts(core, &raw mut list, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);
    // SAFETY: valid list header returned by `flash_sync_conflicts`.
    let hdr = unsafe { *list };
    assert_eq!(hdr.list_kind, FlashListKind::SyncConflicts as u32);
    assert_eq!(hdr.item_count, 0);
    // SAFETY: owned list returned by `flash_sync_conflicts`.
    unsafe { flash_list_free(list) };

    // SAFETY: valid request kind on live core.
    let st = unsafe { flash_sync_request(core, FlashSyncRequest::Shown as u32, &raw mut err) };
    assert_eq!(st, FlashStatus::Ok);

    // SAFETY: invalid request kind.
    let st = unsafe { flash_sync_request(core, 99, &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    // SAFETY: error pointer returned by `flash_sync_request`.
    unsafe { flash_error_free(err) };
    err = ptr::null_mut();

    // SAFETY: valid conflict id with invalid action.
    let st = unsafe { flash_sync_resolve_conflict(core, 1, 99, &raw mut err) };
    assert_eq!(st, FlashStatus::InvalidArgument);
    // SAFETY: error pointer returned by `flash_sync_resolve_conflict`.
    unsafe { flash_error_free(err) };
    err = ptr::null_mut();

    // SAFETY: valid args; conflict 1 does not exist when signed out.
    let st = unsafe {
        flash_sync_resolve_conflict(
            core,
            1,
            FlashSyncConflictAction::Delete as u32,
            &raw mut err,
        )
    };
    assert_eq!(st, FlashStatus::Ok);

    // SAFETY: owned core and host context handles freed in reverse order.
    unsafe {
        flash_core_free(core);
        drop(Box::from_raw(host_ptr));
    }
}
