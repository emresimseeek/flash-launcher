//! Test hooks: always exported, unstable, test only, excluded from the v1 freeze.

use flash_core::{Error, ErrorKind};

use crate::boundary::{boundary, str_arg};
use crate::core::core_ref;
use crate::results::into_raw_block;
use crate::types::{FlashCore, FlashError, FlashResultHeader, FlashStatus, FlashStr};

/// Unstable, test only, excluded from the v1 freeze. Fails with status `kind` and an error object
/// of that kind whose message is "forced error". `kind` 0 or above 11 is
/// `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe.
///
/// # Safety
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_force_error(
    kind: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe {
        boundary(out_err, || match ErrorKind::from_u32(kind) {
            Some(kind) => Err(Error::Forced { kind }),
            None => Err(Error::InvalidArgument { what: "kind" }),
        })
    }
}

/// Unstable, test only, excluded from the v1 freeze. Panics inside the bridge with the message
/// "forced panic"; returns `FLASH_STATUS_INTERNAL` with the panic text in `details`. Thread-safe.
///
/// # Safety
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_force_panic(out_err: *mut *mut FlashError) -> FlashStatus {
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, || panic!("forced panic")) }
}

/// Unstable, test only, excluded from the v1 freeze. Writes the fixed test block (query 42,
/// three rows) to `*out_block`; the caller owns it and frees it with `flash_results_free`.
/// A NULL `core` or `out_block` is `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_block` and `out_err` must each be NULL or valid
/// for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_dummy_results(
    core: *const FlashCore,
    out_block: *mut *mut FlashResultHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_block.is_null() {
            return Err(Error::InvalidArgument { what: "out_block" });
        }
        let block = into_raw_block(core.test_dummy_block()?)?;
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_block.write(block) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Unstable, test only, excluded from the v1 freeze. Returns at once; later the event callback
/// fires from the core thread "flash-test-event" with `FLASH_EVENT_KIND_RESULTS` and an owned
/// copy of the test block. A NULL `core` is `FLASH_STATUS_INVALID_ARGUMENT`. Once
/// `flash_core_free` has started (a callback re-entering while free waits for it) the call is
/// refused with `FLASH_STATUS_CANCELLED` and no event fires. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_fire_event(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        unsafe { core_ref(core) }?.test_fire_event()
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Unstable, test only, excluded from the v1 freeze. Fixes the core's clock at
/// `now_ms` (Unix milliseconds) when it is above 0, or returns it to the system clock for 0;
/// below 0 is `FLASH_STATUS_INVALID_ARGUMENT`, as is a NULL `core`. Picks recorded afterwards use
/// this time. Bridge tests only set times at or after the real current time, because the prune at
/// the next start runs on the real clock. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_set_clock(
    core: *const FlashCore,
    now_ms: i64,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        unsafe { core_ref(core) }?.test_set_clock(now_ms)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Unstable, test only, excluded from the v1 freeze. Caps the clipboard's RAM mirror
/// at `items` (1-2000; 0 restores the default 2000) and evicts the oldest at once, so tests can
/// reach the disk search without thousands of copies. Above 2000 is
/// `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_set_clip_mirror_cap(
    core: *const FlashCore,
    items: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        core.test_set_clip_mirror_cap(usize::try_from(items).unwrap_or(usize::MAX))
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Unstable, test only, excluded from the v1 freeze. Replaces the Apple Shortcuts runner with a
/// canned in-memory runner serving `list` (`list_len` bytes) without starting any process: the
/// first parsed identifier runs with exit 0 and every other identifier runs with exit 1. Must be
/// called before the first refresh. A NULL `core`, NULL `list` when `list_len > 0`, or a call
/// after a refresh has started is `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `list` must be readable for `list_len` bytes when
/// `list_len > 0`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_set_apple_shortcuts_fake(
    core: *const FlashCore,
    list: *const u8,
    list_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        let bytes = if list_len == 0 {
            &[]
        } else if list.is_null() {
            return Err(Error::InvalidArgument { what: "list" });
        } else {
            // SAFETY: non-NULL, and the caller guarantees `list` is readable for `list_len` bytes.
            unsafe { std::slice::from_raw_parts(list, list_len) }
        };
        core.test_set_apple_shortcuts_fake(bytes)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Unstable, test only, excluded from the v1 freeze. Overrides the home directory that the
/// Projects and Obsidian integration readers treat as `<home>`, so tests never read real user
/// folders. Call before the first `flash_apps_sync`. A NULL `core`, empty or invalid UTF-8
/// `home` is `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `home.ptr` must be readable for `home.len` bytes;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_set_integration_home(
    core: *const FlashCore,
    home: FlashStr,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `home.ptr` is readable for `home.len` bytes.
        let path = unsafe { str_arg(home.ptr, home.len, "home") }?;
        core.set_integration_home(path)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Unstable, test only, excluded from the v1 freeze. Replaces the shell runner with an in-memory
/// canned runner streaming `output` (`output_len` bytes) and exiting with `exit_code` without
/// starting any process. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `output` must be readable for `output_len` bytes when
/// `output_len > 0`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_set_shell_fake(
    core: *const FlashCore,
    output: *const u8,
    output_len: usize,
    exit_code: i32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        let bytes = if output_len == 0 {
            &[]
        } else if output.is_null() {
            return Err(Error::InvalidArgument { what: "output" });
        } else {
            // SAFETY: non-NULL, and the caller guarantees `output` is readable for `output_len` bytes.
            unsafe { std::slice::from_raw_parts(output, output_len) }
        };
        core.test_set_shell_fake(bytes, exit_code)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Unstable, test only, excluded from the v1 freeze. Replaces the Homebrew runner with an
/// in-memory canned runner configured from JSON `payload` (`payload_len` bytes) without starting
/// any process. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `payload` must be readable for `payload_len` bytes when
/// `payload_len > 0`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_set_packages_fake(
    core: *const FlashCore,
    payload: *const u8,
    payload_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        let bytes = if payload_len == 0 || payload.is_null() {
            return Err(Error::InvalidArgument { what: "payload" });
        } else {
            // SAFETY: non-NULL, and the caller guarantees `payload` is readable for `payload_len` bytes.
            unsafe { std::slice::from_raw_parts(payload, payload_len) }
        };
        core.test_set_packages_fake_json(bytes)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Unstable, test only, excluded from the v1 freeze. Overrides the executable path for a named
/// program purpose (`"onepassword"` or `"bitwarden"`). Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `purpose` and `path` must be readable for their `len`
/// bytes when non-empty; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_set_program(
    core: *const FlashCore,
    purpose: FlashStr,
    path: FlashStr,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `purpose.ptr` is readable for `purpose.len` bytes.
        let purpose = unsafe { str_arg(purpose.ptr, purpose.len, "purpose") }?;
        // SAFETY: the caller guarantees `path.ptr` is readable for `path.len` bytes.
        let path = unsafe { str_arg(path.ptr, path.len, "path") }?;
        core.test_set_program(purpose, std::path::Path::new(path))
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Unstable, test only, excluded from the v1 freeze. Replaces the speed test runner with an
/// in-memory canned runner returning `output` (`output_len` bytes) and `exit_code` without
/// starting `/usr/bin/networkQuality`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `output` must be readable for `output_len` bytes when
/// `output_len > 0`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_set_speed_test_fake(
    core: *const FlashCore,
    output: *const u8,
    output_len: usize,
    exit_code: i32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        let bytes = if output_len == 0 {
            Vec::new()
        } else if output.is_null() {
            return Err(Error::InvalidArgument { what: "output" });
        } else {
            // SAFETY: non-NULL, and the caller guarantees `output` is readable for `output_len` bytes.
            unsafe { std::slice::from_raw_parts(output, output_len) }.to_vec()
        };
        core.test_set_speed_test_fake(bytes, exit_code)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Unstable, test only, excluded from the v1 freeze. Runs a secret write, read, equality check,
/// delete, not-found check, and proxy read through the app's `FlashHostServices` callbacks on the
/// calling thread. Never call it on the UI thread.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_host_services_roundtrip(
    core: *const FlashCore,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        unsafe { core_ref(core) }?.test_host_services_roundtrip()
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Unstable, test only, excluded from the v1 freeze. Feeds a JSON reply line into an installed
/// plugin as if its process had answered it (`kind`: `"query"`, `"action"`, or `"submit"`).
///
/// # Safety
/// Pointers must be valid for their declared lengths; `out_err` may be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_plugin_feed(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    kind: *const u8,
    kind_len: usize,
    json: *const u8,
    json_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees `core` is a live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `plugin` / `plugin_len` is valid UTF-8 for the call.
        let plugin = unsafe { crate::boundary::str_arg(plugin, plugin_len, "plugin") }?;
        // SAFETY: the caller guarantees `kind` / `kind_len` is valid UTF-8 for the call.
        let kind = unsafe { crate::boundary::str_arg(kind, kind_len, "kind") }?;
        // SAFETY: the caller guarantees `json` / `json_len` is valid UTF-8 for the call.
        let json = unsafe { crate::boundary::str_arg(json, json_len, "json") }?;
        core.test_plugin_feed(plugin, kind, json)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Unstable, test only, excluded from the v1 freeze. Parses ECB XML bytes, stamps them as the
/// latest expected publication for the core clock (`unchanged = true`), writes `<data>/rates/cache.json`,
/// and publishes them. Blocking; never call on the UI thread.
///
/// # Safety
/// `core` must be NULL or a live handle; `ecb_xml` must be NULL (only when `len == 0`) or readable
/// for `len` bytes during this call; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_rates_seed(
    core: *const FlashCore,
    ecb_xml: *const u8,
    len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees `core` is a live handle.
        let core = unsafe { core_ref(core) }?;
        if len == 0 || ecb_xml.is_null() {
            return Err(flash_core::Error::InvalidArgument { what: "ecb_xml" });
        }
        // SAFETY: non-NULL and caller guarantees `len` readable bytes during this call.
        let bytes = unsafe { std::slice::from_raw_parts(ecb_xml, len) };
        core.test_rates_seed(bytes)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Unstable, test only, excluded from the v1 freeze. Points all OAuth registrations at a local
/// test server base URL (`http://127.0.0.1:<port>`) and activates Flash registrations; an empty
/// `base` restores the real table.
///
/// # Safety
/// `core` must be NULL or a live handle; `base` must be NULL (only when `base_len == 0`) or
/// readable for `base_len` bytes during this call; `out_err` must be NULL or valid for writing
/// one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_set_oauth_source(
    core: *const FlashCore,
    base: *const u8,
    base_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees `core` is a live handle.
        let core = unsafe { core_ref(core) }?;
        let base_str = if base_len == 0 {
            ""
        } else {
            // SAFETY: non-zero `base_len` with caller-guaranteed UTF-8 bytes.
            unsafe { crate::boundary::str_arg(base, base_len, "base") }?
        };
        core.test_set_oauth_source(base_str);
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Unstable, test only, excluded from the v1 freeze. Replaces the capture plugin's runner with a
/// bytes-only canned double that writes `png` on `capture:text` (exiting 0) or exits 1 on 0 bytes
/// without starting any OS process. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `png` must be NULL (only when `png_len == 0`) or
/// readable for `png_len` bytes during this call; `out_err` must be NULL or valid for writing
/// one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_test_set_capture_fake(
    core: *const FlashCore,
    png: *const u8,
    png_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        crate::boundary::check_len(
            png_len,
            usize::try_from(flash_core::MAX_SCREENSHOT_BYTES).unwrap_or(usize::MAX),
            "png",
        )?;
        // SAFETY: caller guarantees `png` is readable for `png_len` bytes during this call.
        let bytes = unsafe { crate::boundary::bytes_arg(png, png_len, "png") }?;
        core.test_set_capture_fake(bytes)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}
