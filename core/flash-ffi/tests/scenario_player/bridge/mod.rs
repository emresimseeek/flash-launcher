//! The bridge as an app calls it, one wrapper per export: every out is prefilled
//! with `0xAA` bytes, every failed call must leave its documented failure value and a matching
//! error object, every success a NULL `*out_err`, and every allocation is counted and freed once.
#![expect(
    clippy::unwrap_used,
    reason = "player helpers fail the scenario loudly on bad library output"
)]

mod lists;

pub use lists::*;

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicI64, Ordering};

use flash_ffi::{
    FlashAction, FlashAppRecord, FlashAppRecordV2, FlashClipItem, FlashConfig, FlashCore,
    FlashError, FlashEventCallback, FlashFileBatch, FlashIndexStatus, FlashKeyDecision,
    FlashSearchRequest, FlashSettingInfo, FlashStatus, FlashStr,
};

/// Outstanding library allocations of the running scenario; each must be 0 at its end.
pub static BLOCKS: AtomicI64 = AtomicI64::new(0);
pub static LISTS: AtomicI64 = AtomicI64::new(0);
pub static STRINGS: AtomicI64 = AtomicI64::new(0);
pub static ERRORS: AtomicI64 = AtomicI64::new(0);

pub const STATUS_NAMES: [&str; 12] = [
    "ok",
    "invalid_argument",
    "not_found",
    "permission_denied",
    "database_busy",
    "database_corrupt",
    "io",
    "config_invalid",
    "cancelled",
    "timeout",
    "internal",
    "database_too_new",
];

pub fn status_name(s: FlashStatus) -> &'static str {
    STATUS_NAMES.get(s as usize).copied().unwrap_or("unknown")
}

pub fn status_of(name: &str) -> Result<u32, String> {
    STATUS_NAMES
        .iter()
        .position(|n| *n == name)
        .map(|p| u32::try_from(p).unwrap())
        .ok_or_else(|| format!("unknown status name {name:?}"))
}

/// What a call returned and its error texts.
#[derive(Debug, Clone)]
pub struct Called {
    pub status: FlashStatus,
    pub message: String,
    pub details: String,
}

pub type Res<T> = Result<(Called, T), String>;

pub fn fs(bytes: &[u8]) -> FlashStr {
    FlashStr {
        ptr: if bytes.is_empty() {
            ptr::null()
        } else {
            bytes.as_ptr()
        },
        len: bytes.len(),
    }
}

/// Copies a library string, insisting on valid UTF-8.
pub fn read_str(s: FlashStr) -> Result<String, String> {
    if s.len == 0 {
        return Ok(String::new());
    }
    // SAFETY: the library hands out `len` readable bytes at `ptr`.
    let bytes = unsafe { std::slice::from_raw_parts(s.ptr, s.len) };
    String::from_utf8(bytes.to_vec()).map_err(|_| "an out-string is not UTF-8".to_owned())
}

fn sentinel<T>() -> T {
    // SAFETY: every out type here is plain data; 0xAA bytes are a valid, if meaningless, value
    // whose only purpose is to be overwritten.
    unsafe {
        let mut v = std::mem::MaybeUninit::<T>::uninit();
        ptr::write_bytes(v.as_mut_ptr().cast::<u8>(), 0xAA, size_of::<T>());
        v.assume_init()
    }
}

/// Checks the status/error contract and frees the error object.
fn finish(status: FlashStatus, err: *mut FlashError, what: &str) -> Result<Called, String> {
    if status == FlashStatus::Ok {
        if !err.is_null() {
            return Err(format!("{what}: ok but *out_err is not NULL"));
        }
        return Ok(Called {
            status,
            message: String::new(),
            details: String::new(),
        });
    }
    if err.is_null() {
        return Err(format!(
            "{what}: {} without an error object",
            status_name(status)
        ));
    }
    ERRORS.fetch_add(1, Ordering::Relaxed);
    // SAFETY: a non-NULL error from the library is valid until freed below.
    let (kind, message, details) = unsafe {
        let e = &*err;
        (e.kind, read_str(e.message)?, read_str(e.details)?)
    };
    // SAFETY: freed exactly once, here.
    unsafe { flash_ffi::flash_error_free(err) };
    ERRORS.fetch_sub(1, Ordering::Relaxed);
    if kind != status as u32 {
        return Err(format!(
            "{what}: error kind {kind} does not match status {status:?}"
        ));
    }
    Ok(Called {
        status,
        message,
        details,
    })
}

fn failed_value<T: PartialEq + std::fmt::Debug>(
    c: &Called,
    got: &T,
    want: &T,
    what: &str,
) -> Result<(), String> {
    if c.status != FlashStatus::Ok && got != want {
        return Err(format!(
            "{what}: failed with {} but left {got:?}, not {want:?}",
            status_name(c.status)
        ));
    }
    Ok(())
}

fn str_pair(s: FlashStr) -> (usize, usize) {
    (s.ptr as usize, s.len)
}

/// Takes an owned out-string: copies and frees it.
fn take_string(s: FlashStr) -> Result<String, String> {
    if s.ptr.is_null() {
        return Ok(String::new());
    }
    STRINGS.fetch_add(1, Ordering::Relaxed);
    let text = read_str(s);
    // SAFETY: an owned string from the library, freed exactly once here.
    unsafe { flash_ffi::flash_string_free(s) };
    STRINGS.fetch_sub(1, Ordering::Relaxed);
    text
}

/// What one `flash_core_new` call of the players passes.
pub struct CoreStart<'a> {
    pub size: u32,
    pub dir: &'a [u8],
    pub callback: FlashEventCallback,
    pub ctx: *mut c_void,
    pub separator: u32,
    pub flags: u64,
    pub flags2: u64,
    pub random_key: [u8; 32],
    pub host_services: *const flash_ffi::FlashHostServices,
}

impl<'a> CoreStart<'a> {
    /// A `size`-byte config over `dir` with no callback, no separator and no flags.
    pub fn new(size: u32, dir: &'a [u8]) -> Self {
        Self {
            size,
            dir,
            callback: None,
            ctx: ptr::null_mut(),
            separator: 0,
            flags: 0,
            flags2: 0,
            random_key: [0u8; 32],
            host_services: ptr::null(),
        }
    }
}

pub fn core_new(start: &CoreStart<'_>) -> Res<*mut FlashCore> {
    let &CoreStart {
        size,
        dir,
        callback,
        ctx,
        separator,
        flags,
        flags2,
        random_key,
        host_services,
    } = start;
    let cfg = FlashConfig {
        struct_size: size,
        data_dir: fs(dir),
        callback,
        ctx,
        decimal_separator: separator,
        flags,
        box_helper: FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
        random_key,
        host_services,
        flags2,
    };
    let mut out: *mut FlashCore = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: `cfg` and `dir` outlive the call; the outs are valid locals.
    let status = unsafe { flash_ffi::flash_core_new(&raw const cfg, &raw mut out, &raw mut err) };
    let c = finish(status, err, "flash_core_new")?;
    failed_value(&c, &(out as usize), &0, "flash_core_new *out_core")?;
    Ok((c, out))
}

pub fn core_free(core: *mut FlashCore) {
    // SAFETY: a live core the player owns, freed once, from no callback.
    unsafe { flash_ffi::flash_core_free(core) };
}

pub fn search(
    core: *const FlashCore,
    text: &[u8],
    scope: u32,
    limit: u32,
    offset: u32,
) -> Res<u64> {
    search_in(core, text, (scope, b""), limit, offset)
}

/// A search whose scope may name an installed plugin and/or clip kind mask.
pub fn search_in(
    core: *const FlashCore,
    text: &[u8],
    (scope, plugin): (u32, &[u8]),
    limit: u32,
    offset: u32,
) -> Res<u64> {
    search_with_kinds(core, text, (scope, plugin), limit, offset, 0)
}

pub fn search_with_kinds(
    core: *const FlashCore,
    text: &[u8],
    (scope, plugin): (u32, &[u8]),
    limit: u32,
    offset: u32,
    clip_kinds: u32,
) -> Res<u64> {
    let req = FlashSearchRequest {
        struct_size: u32::try_from(size_of::<FlashSearchRequest>()).unwrap(),
        text: fs(text),
        scope,
        limit,
        offset,
        plugin: fs(plugin),
        clip_kinds,
        reserved: 0,
        tag: FlashStr {
            ptr: std::ptr::null(),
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
    let mut out: u64 = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: valid request and outs for the call.
    let status =
        unsafe { flash_ffi::flash_search(core, &raw const req, &raw mut out, &raw mut err) };
    let c = finish(status, err, "flash_search")?;
    failed_value(&c, &out, &0, "flash_search *out_query_no")?;
    Ok((c, out))
}

/// The action's kind and its (copied, freed) argument.
pub fn activate(
    core: *const FlashCore,
    query_no: u64,
    block_no: u64,
    row: u32,
    pick: u32,
) -> Res<(u32, String)> {
    let mut out: FlashAction = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe {
        flash_ffi::flash_activate(
            core,
            query_no,
            block_no,
            row,
            pick,
            &raw mut out,
            &raw mut err,
        )
    };
    let c = finish(status, err, "flash_activate")?;
    action_out(c, out, "flash_activate")
}

fn action_out(c: Called, out: FlashAction, what: &str) -> Res<(u32, String)> {
    failed_value(&c, &(out.kind, str_pair(out.arg)), &(0, (0, 0)), what)?;
    let arg = if c.status == FlashStatus::Ok {
        take_string(out.arg)?
    } else {
        String::new()
    };
    Ok((c, (out.kind, arg)))
}

pub fn color_picked(core: *const FlashCore, rgba: u32) -> Res<(u32, String)> {
    let mut out: FlashAction = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe { flash_ffi::flash_color_picked(core, rgba, &raw mut out, &raw mut err) };
    let c = finish(status, err, "flash_color_picked")?;
    action_out(c, out, "flash_color_picked")
}

pub fn hotkey_fired(core: *const FlashCore, combo: &[u8]) -> Res<(u32, String)> {
    let mut out: FlashAction = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: valid outs; `combo` outlives the call.
    let status = unsafe {
        flash_ffi::flash_hotkey_fired(
            core,
            combo.as_ptr(),
            combo.len(),
            &raw mut out,
            &raw mut err,
        )
    };
    let c = finish(status, err, "flash_hotkey_fired")?;
    action_out(c, out, "flash_hotkey_fired")
}

pub fn flush(core: *const FlashCore, timeout_ms: u32) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe { flash_ffi::flash_core_flush(core, timeout_ms, &raw mut err) };
    Ok((finish(status, err, "flash_core_flush")?, ()))
}

pub fn set_clock(core: *const FlashCore, ms: i64) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe { flash_ffi::flash_test_set_clock(core, ms, &raw mut err) };
    Ok((finish(status, err, "flash_test_set_clock")?, ()))
}

pub fn mirror_cap(core: *const FlashCore, items: u32) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe { flash_ffi::flash_test_set_clip_mirror_cap(core, items, &raw mut err) };
    Ok((finish(status, err, "flash_test_set_clip_mirror_cap")?, ()))
}

pub fn versions() -> Res<(u32, String)> {
    let mut abi: u32 = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe { flash_ffi::flash_version(&raw mut abi, &raw mut err) };
    let c = finish(status, err, "flash_version")?;
    failed_value(&c, &abi, &0, "flash_version *out_abi")?;
    if c.status != FlashStatus::Ok {
        return Ok((c, (abi, String::new())));
    }
    let mut out: FlashStr = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe { flash_ffi::flash_build_version(&raw mut out, &raw mut err) };
    let c = finish(status, err, "flash_build_version")?;
    failed_value(&c, &str_pair(out), &(0, 0), "flash_build_version *out")?;
    // A static string: never freed.
    let build = read_str(out)?;
    Ok((c, (abi, build)))
}

pub fn setting_get(core: *const FlashCore, key: &[u8]) -> Res<String> {
    let mut out: FlashStr = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: valid outs; `key` outlives the call.
    let status = unsafe {
        flash_ffi::flash_setting_get(core, key.as_ptr(), key.len(), &raw mut out, &raw mut err)
    };
    let c = finish(status, err, "flash_setting_get")?;
    failed_value(&c, &str_pair(out), &(0, 0), "flash_setting_get *out_value")?;
    let value = if c.status == FlashStatus::Ok {
        take_string(out)?
    } else {
        String::new()
    };
    Ok((c, value))
}

pub fn setting_set(core: *const FlashCore, key: &[u8], value: &[u8]) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: both texts outlive the call.
    let status = unsafe {
        flash_ffi::flash_setting_set(
            core,
            key.as_ptr(),
            key.len(),
            value.as_ptr(),
            value.len(),
            &raw mut err,
        )
    };
    Ok((finish(status, err, "flash_setting_set")?, ()))
}

/// `(key, kind, default)` of descriptor `index`; the strings are borrowed from the core.
pub fn setting_describe(core: *const FlashCore, index: u32) -> Res<(String, u32, String)> {
    let mut out: FlashSettingInfo = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: valid outs of the full struct size.
    let status = unsafe {
        flash_ffi::flash_setting_describe(
            core,
            index,
            &raw mut out,
            size_of::<FlashSettingInfo>(),
            &raw mut err,
        )
    };
    let c = finish(status, err, "flash_setting_describe")?;
    if c.status != FlashStatus::Ok {
        failed_value(
            &c,
            &(
                str_pair(out.key),
                out.kind,
                str_pair(out.default_value),
                str_pair(out.doc),
            ),
            &((0, 0), 0, (0, 0), (0, 0)),
            "flash_setting_describe *out_info",
        )?;
        return Ok((c, (String::new(), 0, String::new())));
    }
    Ok((
        c,
        (read_str(out.key)?, out.kind, read_str(out.default_value)?),
    ))
}

macro_rules! text_call {
    ($name:ident, $export:ident, [$($arg:ident),*]) => {
        pub fn $name(core: *const FlashCore, $($arg: &[u8]),*) -> Res<()> {
            let mut err = ptr::null_mut();
            // SAFETY: every text outlives the call.
            let status = unsafe { flash_ffi::$export(core, $($arg.as_ptr(), $arg.len(),)* &raw mut err) };
            Ok((finish(status, err, stringify!($export))?, ()))
        }
    };
}

text_call!(alias_add, flash_alias_add, [item_key, alias]);
text_call!(alias_remove, flash_alias_remove, [alias]);
text_call!(hotkey_set, flash_hotkey_set, [item_key, combo]);
text_call!(hotkey_remove, flash_hotkey_remove, [item_key]);
text_call!(clip_delete, flash_clip_delete, [id]);
text_call!(pin_remove, flash_pin_remove, [item_key]);
text_call!(suggestion_hide, flash_suggestion_hide, [item_key]);
text_call!(item_disable, flash_item_disable, [item_key]);
text_call!(item_enable, flash_item_enable, [item_key]);
text_call!(ranking_forget, flash_ranking_forget, [item_key]);

pub fn quicklink_add(core: *const FlashCore, name: &[u8], url: &[u8]) -> Res<i64> {
    let mut out: i64 = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: both texts outlive the call; valid outs.
    let status = unsafe {
        flash_ffi::flash_quicklink_add(
            core,
            name.as_ptr(),
            name.len(),
            url.as_ptr(),
            url.len(),
            &raw mut out,
            &raw mut err,
        )
    };
    let c = finish(status, err, "flash_quicklink_add")?;
    failed_value(&c, &out, &0, "flash_quicklink_add *out_id")?;
    Ok((c, out))
}

pub fn quicklink_update(core: *const FlashCore, id: i64, name: &[u8], url: &[u8]) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: both texts outlive the call.
    let status = unsafe {
        flash_ffi::flash_quicklink_update(
            core,
            id,
            name.as_ptr(),
            name.len(),
            url.as_ptr(),
            url.len(),
            &raw mut err,
        )
    };
    Ok((finish(status, err, "flash_quicklink_update")?, ()))
}

pub fn quicklink_remove(core: *const FlashCore, id: i64) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe { flash_ffi::flash_quicklink_remove(core, id, &raw mut err) };
    Ok((finish(status, err, "flash_quicklink_remove")?, ()))
}

pub fn snippet_add(core: *const FlashCore, name: &[u8], keyword: &[u8], text: &[u8]) -> Res<i64> {
    let mut out: i64 = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: every text outlives the call; valid outs.
    let status = unsafe {
        flash_ffi::flash_snippet_add(
            core,
            name.as_ptr(),
            name.len(),
            keyword.as_ptr(),
            keyword.len(),
            text.as_ptr(),
            text.len(),
            &raw mut out,
            &raw mut err,
        )
    };
    let c = finish(status, err, "flash_snippet_add")?;
    failed_value(&c, &out, &0, "flash_snippet_add *out_id")?;
    Ok((c, out))
}

pub fn snippet_update(
    core: *const FlashCore,
    id: i64,
    name: &[u8],
    keyword: &[u8],
    text: &[u8],
) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: every text outlives the call.
    let status = unsafe {
        flash_ffi::flash_snippet_update(
            core,
            id,
            name.as_ptr(),
            name.len(),
            keyword.as_ptr(),
            keyword.len(),
            text.as_ptr(),
            text.len(),
            &raw mut err,
        )
    };
    Ok((finish(status, err, "flash_snippet_update")?, ()))
}

pub fn snippet_remove(core: *const FlashCore, id: i64) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe { flash_ffi::flash_snippet_remove(core, id, &raw mut err) };
    Ok((finish(status, err, "flash_snippet_remove")?, ()))
}

pub fn ranking_clear(core: *const FlashCore) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe { flash_ffi::flash_ranking_clear(core, &raw mut err) };
    Ok((finish(status, err, "flash_ranking_clear")?, ()))
}

pub fn index_scan(core: *const FlashCore) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe { flash_ffi::flash_index_scan(core, &raw mut err) };
    Ok((finish(status, err, "flash_index_scan")?, ()))
}

pub fn shortcuts_dangling(core: *const FlashCore) -> Res<(u32, u32)> {
    let mut a: u32 = sentinel();
    let mut h: u32 = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status =
        unsafe { flash_ffi::flash_shortcuts_dangling(core, &raw mut a, &raw mut h, &raw mut err) };
    let c = finish(status, err, "flash_shortcuts_dangling")?;
    failed_value(&c, &(a, h), &(0, 0), "flash_shortcuts_dangling outs")?;
    Ok((c, (a, h)))
}

pub fn index_status(core: *const FlashCore) -> Res<FlashIndexStatus> {
    let mut out: FlashIndexStatus = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: valid outs of the full size.
    let status = unsafe {
        flash_ffi::flash_index_status(
            core,
            &raw mut out,
            u32::try_from(size_of::<FlashIndexStatus>()).unwrap(),
            &raw mut err,
        )
    };
    let c = finish(status, err, "flash_index_status")?;
    failed_value(
        &c,
        &(
            out.struct_size,
            out.state,
            out.cursor,
            out.entries,
            out.flags,
        ),
        &(0, 0, 0, 0, 0),
        "flash_index_status *out_status",
    )?;
    Ok((c, out))
}

pub fn key_typed(core: *const FlashCore, kind: u32, ch: u32) -> Res<(u32, u32, u32, u32, String)> {
    let mut out: FlashKeyDecision = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe { flash_ffi::flash_key_typed(core, kind, ch, &raw mut out, &raw mut err) };
    let c = finish(status, err, "flash_key_typed")?;
    failed_value(
        &c,
        &(
            out.kind,
            out.erase,
            out.cursor_back,
            out.mode,
            str_pair(out.text),
        ),
        &(0, 0, 0, 0, (0, 0)),
        "flash_key_typed *out_decision",
    )?;
    if c.status != FlashStatus::Ok {
        return Ok((c, (0, 0, 0, 0, String::new())));
    }
    // The expansion text is borrowed until the next key: copied, never freed.
    let text = read_str(out.text)?;
    Ok((c, (out.kind, out.erase, out.cursor_back, out.mode, text)))
}

pub fn clip_set_pinned(core: *const FlashCore, id: &[u8], pinned: bool) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: `id` is valid for the call.
    let status = unsafe {
        flash_ffi::flash_clip_set_pinned(
            core,
            id.as_ptr(),
            id.len(),
            u32::from(pinned),
            &raw mut err,
        )
    };
    Ok((finish(status, err, "flash_clip_set_pinned")?, ()))
}

pub fn text_input_set(core: *const FlashCore, text: &[u8], source: u32, flags: u32) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: `text` is readable for `text.len()` bytes for the call.
    let status = unsafe {
        flash_ffi::flash_text_input_set(
            core,
            text.as_ptr(),
            text.len(),
            source,
            flags,
            &raw mut err,
        )
    };
    Ok((finish(status, err, "flash_text_input_set")?, ()))
}

pub fn text_input_clear(core: *const FlashCore) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: `core` is valid for the call.
    let status = unsafe { flash_ffi::flash_text_input_clear(core, &raw mut err) };
    Ok((finish(status, err, "flash_text_input_clear")?, ()))
}

pub fn locale_set(core: *const FlashCore, time_zone: &[u8], hour_cycle: u32) -> Res<()> {
    let mut err = ptr::null_mut();
    let raw = flash_ffi::FlashLocale {
        struct_size: flash_ffi::FLASH_LOCALE_V1_SIZE,
        hour_cycle,
        time_zone: flash_ffi::FlashStr {
            ptr: time_zone.as_ptr(),
            len: time_zone.len(),
        },
        currency: flash_ffi::FlashStr {
            ptr: ptr::null(),
            len: 0,
        },
    };
    // SAFETY: `core` and `raw` are valid for the call.
    let status = unsafe { flash_ffi::flash_locale_set(core, &raw const raw, &raw mut err) };
    Ok((finish(status, err, "flash_locale_set")?, ()))
}

pub fn clip_clear(core: *const FlashCore, mode: u32, before_ms: i64) -> Res<u64> {
    let mut out: u64 = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status =
        unsafe { flash_ffi::flash_clip_clear(core, mode, before_ms, &raw mut out, &raw mut err) };
    let c = finish(status, err, "flash_clip_clear")?;
    failed_value(&c, &out, &0, "flash_clip_clear *out_removed")?;
    Ok((c, out))
}

pub fn clipboard_changed(core: *const FlashCore, item: &FlashClipItem) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: the item and everything it points to outlive the call.
    let status = unsafe { flash_ffi::flash_clipboard_changed(core, item, &raw mut err) };
    Ok((finish(status, err, "flash_clipboard_changed")?, ()))
}

/// `flash_apps_sync` with first-version records at `size`, as an older app or a misuse passes.
pub fn apps_sync_at(core: *const FlashCore, records: &[FlashAppRecord], size: usize) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: the records and their strings outlive the call.
    let status = unsafe {
        flash_ffi::flash_apps_sync(core, records.as_ptr(), records.len(), size, &raw mut err)
    };
    Ok((finish(status, err, "flash_apps_sync")?, ()))
}

/// `flash_apps_sync` with second-version records, the stride an app of this version passes.
pub fn apps_sync(core: *const FlashCore, records: &[FlashAppRecordV2]) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: the records and their strings outlive the call; each starts with the record the
    // signature names.
    let status = unsafe {
        flash_ffi::flash_apps_sync(
            core,
            records.as_ptr().cast(),
            records.len(),
            size_of::<FlashAppRecordV2>(),
            &raw mut err,
        )
    };
    Ok((finish(status, err, "flash_apps_sync")?, ()))
}

pub fn apps_changed(
    core: *const FlashCore,
    added: &[FlashAppRecordV2],
    removed: &[FlashStr],
) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: the records and strings outlive the call.
    let status = unsafe {
        flash_ffi::flash_apps_changed(
            core,
            added.as_ptr().cast(),
            added.len(),
            size_of::<FlashAppRecordV2>(),
            removed.as_ptr(),
            removed.len(),
            &raw mut err,
        )
    };
    Ok((finish(status, err, "flash_apps_changed")?, ()))
}

pub fn files_changed(core: *const FlashCore, batch: &FlashFileBatch) -> Res<u32> {
    let mut out: u32 = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: the batch, its records and its text outlive the call.
    let status = unsafe { flash_ffi::flash_files_changed(core, batch, &raw mut out, &raw mut err) };
    let c = finish(status, err, "flash_files_changed")?;
    failed_value(&c, &out, &0, "flash_files_changed *out_skipped")?;
    Ok((c, out))
}

pub fn files_set_blocked(core: *const FlashCore, list: &flash_ffi::FlashPathList) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: the list, its refs and its text outlive the call.
    let status = unsafe { flash_ffi::flash_files_set_blocked(core, list, &raw mut err) };
    Ok((finish(status, err, "flash_files_set_blocked")?, ()))
}

pub fn index_set_priority(core: *const FlashCore, priority: u32) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: valid outs.
    let status = unsafe { flash_ffi::flash_index_set_priority(core, priority, &raw mut err) };
    Ok((finish(status, err, "flash_index_set_priority")?, ()))
}

pub fn account_get(core: *const FlashCore) -> Res<*mut flash_ffi::FlashListHeader> {
    let mut out: *mut flash_ffi::FlashListHeader = sentinel();
    let mut err = ptr::null_mut();
    // SAFETY: valid core and out pointers.
    let status = unsafe { flash_ffi::flash_account_get(core, &raw mut out, &raw mut err) };
    let c = finish(status, err, "flash_account_get")?;
    failed_value(&c, &(out as usize), &0, "flash_account_get *out_list")?;
    if c.status == FlashStatus::Ok {
        LISTS.fetch_add(1, Ordering::Relaxed);
    }
    Ok((c, out))
}

pub fn account_sign_in(core: *const FlashCore) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: valid core and out_err.
    let status = unsafe { flash_ffi::flash_account_sign_in(core, &raw mut err) };
    Ok((finish(status, err, "flash_account_sign_in")?, ()))
}

pub fn account_sign_out(core: *const FlashCore) -> Res<()> {
    let mut err = ptr::null_mut();
    // SAFETY: valid core and out_err.
    let status = unsafe { flash_ffi::flash_account_sign_out(core, &raw mut err) };
    Ok((finish(status, err, "flash_account_sign_out")?, ()))
}
