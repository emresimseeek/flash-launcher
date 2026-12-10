//! Window management across the bridge: placement, built-in and custom command lists, custom
//! command CRUD and window layout CRUD.

use flash_core::lists::{window_commands_block, window_layouts_block};
use flash_core::plugins::windows::{
    MAX_LAYOUT_DRAFT_WINDOWS, MAX_SCREENS, PlaceTarget, WindowAnchor, WindowCommandSpec,
    WindowLayoutDraft, WindowLayoutDraftWindow, WindowLength, WindowPlaceRequest, WindowRect,
    WindowScreen, WindowUnit,
};
use flash_core::{Error, MAX_ITEM_KEY_BYTES};

use crate::boundary::{boundary, boundary_with_reset, check_len, flash_str_arg, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::types::{
    FLASH_WINDOW_COMMAND_SPEC_SIZE, FLASH_WINDOW_LAYOUT_DRAFT_SIZE, FLASH_WINDOW_PLACEMENT_SIZE,
    FLASH_WINDOW_REQUEST_V1_SIZE, FLASH_WINDOW_REQUEST_V2_SIZE, FlashCore, FlashError,
    FlashListHeader, FlashStatus, FlashWindowCommandSpec, FlashWindowLayoutDraft,
    FlashWindowLayoutDraftWindow, FlashWindowLength, FlashWindowPlacement, FlashWindowRect,
    FlashWindowRequest, FlashWindowScreen,
};

fn rect_from_ffi(r: FlashWindowRect) -> WindowRect {
    WindowRect {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
    }
}

fn rect_to_ffi(r: WindowRect) -> FlashWindowRect {
    FlashWindowRect {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
    }
}

fn screen_from_ffi(s: FlashWindowScreen) -> WindowScreen {
    WindowScreen {
        frame: rect_from_ffi(s.frame),
        visible: rect_from_ffi(s.visible),
        scale: s.scale,
    }
}

fn length_from_ffi(l: FlashWindowLength, what: &'static str) -> Result<WindowLength, Error> {
    if l.reserved != 0 {
        return Err(Error::InvalidArgument { what });
    }
    let unit = WindowUnit::from_u32(l.unit).ok_or(Error::InvalidArgument { what })?;
    Ok(WindowLength {
        value: l.value,
        unit,
    })
}

/// # Safety
/// `ptr` must be NULL or point to `count` readable `FlashWindowScreen` values.
unsafe fn read_screens(
    ptr: *const FlashWindowScreen,
    count: u32,
) -> Result<([WindowScreen; MAX_SCREENS], usize), Error> {
    let n = usize::try_from(count).unwrap_or(usize::MAX);
    if n == 0 || n > MAX_SCREENS || ptr.is_null() {
        return Err(Error::InvalidArgument { what: "screens" });
    }
    // SAFETY: `ptr` is non-NULL and `n` is within `1..=MAX_SCREENS`, guaranteed readable by caller.
    let raw = unsafe { std::slice::from_raw_parts(ptr, n) };
    let zero = WindowScreen {
        frame: WindowRect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
        visible: WindowRect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
        scale: 0.0,
    };
    let mut buf = [zero; MAX_SCREENS];
    for (dst, &src) in buf.iter_mut().zip(raw.iter()) {
        *dst = screen_from_ffi(src);
    }
    Ok((buf, n))
}

/// # Safety
/// `spec` must be NULL or readable for `spec->struct_size` bytes.
unsafe fn read_command_spec(
    spec: *const FlashWindowCommandSpec,
) -> Result<WindowCommandSpec, Error> {
    if spec.is_null() {
        return Err(Error::InvalidArgument { what: "spec" });
    }
    // SAFETY: `spec` is non-NULL; reading `struct_size` first ensures the prefix is present.
    let size = unsafe { (*spec).struct_size } as usize;
    if size < FLASH_WINDOW_COMMAND_SPEC_SIZE {
        return Err(Error::InvalidArgument {
            what: "struct_size",
        });
    }
    // SAFETY: `size >= sizeof(FlashWindowCommandSpec)` so reading the full struct is in bounds.
    let raw = unsafe { *spec };
    let anchor =
        WindowAnchor::from_u32(raw.anchor).ok_or(Error::InvalidArgument { what: "anchor" })?;
    // SAFETY: caller guarantees `raw.name` bytes are readable for this call.
    let name = unsafe { flash_str_arg(raw.name, "name") }?;
    Ok(WindowCommandSpec {
        name: name.to_owned(),
        anchor,
        width: length_from_ffi(raw.width, "width")?,
        height: length_from_ffi(raw.height, "height")?,
        offset_x: length_from_ffi(raw.offset_x, "offset_x")?,
        offset_y: length_from_ffi(raw.offset_y, "offset_y")?,
    })
}

/// Computes the target screen and frame for a window command or layout entry.
///
/// Zeroes `out` for `out_size` bytes first and on any failure. `out_size` must be at least 48.
/// Thread-safe, allocates nothing once warm, and works whether or not `FLASH_CONFIG_FLAG_WINDOWS`
/// is set.
///
/// # Safety
/// `core`, `request`, `out` and `out_err` must be NULL or valid for their respective reads/writes;
/// `request->screens` must be readable for `request->screen_count` entries and `request->command`
/// for its length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_window_place(
    core: *const FlashCore,
    request: *const FlashWindowRequest,
    out: *mut FlashWindowPlacement,
    out_size: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out.is_null() && out_size > 0 {
            // SAFETY: non-NULL `out` is guaranteed writable for `out_size` bytes.
            unsafe { std::ptr::write_bytes(out.cast::<u8>(), 0, out_size as usize) };
        }
    };
    let body = || {
        // SAFETY: caller guarantees NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if request.is_null() {
            return Err(Error::InvalidArgument { what: "request" });
        }
        if out.is_null() || (out_size as usize) < FLASH_WINDOW_PLACEMENT_SIZE {
            return Err(Error::InvalidArgument { what: "out" });
        }
        // SAFETY: non-NULL `request`; reading leading `struct_size` is valid.
        let req_size = unsafe { (*request).struct_size } as usize;
        if req_size < FLASH_WINDOW_REQUEST_V1_SIZE {
            return Err(Error::InvalidArgument {
                what: "struct_size",
            });
        }
        // SAFETY: `req_size >= FLASH_WINDOW_REQUEST_V1_SIZE` covers all V1 fields.
        let screen_count = unsafe { (*request).screen_count };
        // SAFETY: within V1 prefix.
        let screens_ptr = unsafe { (*request).screens };
        // SAFETY: within V1 prefix.
        let window = rect_from_ffi(unsafe { (*request).window });
        // SAFETY: within V1 prefix.
        let window_token = unsafe { (*request).window_token };
        // SAFETY: within V1 prefix.
        let command_raw = unsafe { (*request).command };
        // SAFETY: caller guarantees `screens_ptr` is readable for `screen_count` elements.
        let (screens_buf, screen_len) = unsafe { read_screens(screens_ptr, screen_count) }?;

        let target = if req_size >= FLASH_WINDOW_REQUEST_V2_SIZE {
            // SAFETY: `req_size >= FLASH_WINDOW_REQUEST_V2_SIZE` covers `layout_id`, `entry`, `reserved`.
            let layout_id = unsafe { (*request).layout_id };
            // SAFETY: within V2 struct.
            let entry = unsafe { (*request).entry };
            // SAFETY: within V2 struct.
            let reserved = unsafe { (*request).reserved };
            if reserved != 0 {
                return Err(Error::InvalidArgument { what: "reserved" });
            }
            if layout_id < 0 {
                return Err(Error::InvalidArgument { what: "layout_id" });
            }
            if layout_id > 0 {
                PlaceTarget::LayoutEntry { layout_id, entry }
            } else {
                check_len(command_raw.len, MAX_ITEM_KEY_BYTES, "command")?;
                // SAFETY: caller guarantees `command_raw` is readable for its bounded length.
                let cmd = unsafe { flash_str_arg(command_raw, "command") }?;
                PlaceTarget::Command(cmd)
            }
        } else {
            check_len(command_raw.len, MAX_ITEM_KEY_BYTES, "command")?;
            // SAFETY: caller guarantees `command_raw` is readable for its bounded length.
            let cmd = unsafe { flash_str_arg(command_raw, "command") }?;
            PlaceTarget::Command(cmd)
        };

        let placement = core.window_place(&WindowPlaceRequest {
            screens: &screens_buf[..screen_len],
            window,
            window_token,
            target,
        })?;
        let written = FlashWindowPlacement {
            struct_size: u32::try_from(FLASH_WINDOW_PLACEMENT_SIZE).unwrap_or(48),
            screen: placement.screen,
            frame: rect_to_ffi(placement.frame),
            flags: placement.flags,
            reserved: 0,
        };
        // SAFETY: `out` is non-NULL and `out_size >= FLASH_WINDOW_PLACEMENT_SIZE`.
        unsafe { out.write(written) };
        Ok(())
    };
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Returns every window command (built-ins in table order, then custom commands by id) as a
/// `FLASH_LIST_KIND_WINDOW_COMMANDS` block with `FlashWindowCommandRecordV2` stride, freed with
/// `flash_list_free`. Works whether or not `FLASH_CONFIG_FLAG_WINDOWS` is set. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must be NULL or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_window_command_list(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `core`, `out_list` and `out_err` per contract.
    unsafe {
        list_export(core, out_list, out_err, |c| {
            let entries = c.window_commands()?;
            window_commands_block(&entries)
        })
    }
}

/// Adds a custom window command and writes its id (1 or more) to `*out_id`. `*out_id` is reset to
/// 0 first and on any failure. Thread-safe.
///
/// # Safety
/// `core`, `spec`, `out_id` and `out_err` must be NULL or valid for their respective reads/writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_window_command_add(
    core: *const FlashCore,
    spec: *const FlashWindowCommandSpec,
    out_id: *mut i64,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_id.is_null() {
            // SAFETY: non-NULL, guaranteed writable by caller.
            unsafe { out_id.write(0) };
        }
    };
    let body = || {
        // SAFETY: caller guarantees NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_id.is_null() {
            return Err(Error::InvalidArgument { what: "out_id" });
        }
        // SAFETY: caller guarantees `spec` is readable per contract.
        let parsed = unsafe { read_command_spec(spec) }?;
        let id = core.window_command_add(&parsed)?;
        // SAFETY: non-NULL, guaranteed writable by caller.
        unsafe { out_id.write(id) };
        Ok(())
    };
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Updates an existing custom window command. Unknown `id` is `FLASH_STATUS_NOT_FOUND`.
/// Thread-safe.
///
/// # Safety
/// `core`, `spec` and `out_err` must be NULL or valid for their respective reads/writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_window_command_update(
    core: *const FlashCore,
    id: i64,
    spec: *const FlashWindowCommandSpec,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: caller guarantees NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: caller guarantees `spec` is readable per contract.
        let parsed = unsafe { read_command_spec(spec) }?;
        core.window_command_update(id, &parsed)
    };
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe { boundary(out_err, body) }
}

/// Removes custom window command `id` and cleans its aliases and hotkey from config.toml.
/// Unknown `id` is `FLASH_STATUS_NOT_FOUND`. Thread-safe.
///
/// # Safety
/// `core` and `out_err` must be NULL or valid per contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_window_command_remove(
    core: *const FlashCore,
    id: i64,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: caller guarantees NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        core.window_command_remove(id)
    };
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe { boundary(out_err, body) }
}

/// Saves a new window layout (`draft->layout_id == 0`) or replaces an existing layout's entries.
/// Writes the saved id to `*out_id` and the count of windows dropped past the per-display or
/// per-layout caps to `*out_dropped`. Outs are reset to 0 first and on failure. Thread-safe.
///
/// # Safety
/// `core`, `draft`, `out_id`, `out_dropped` and `out_err` must be NULL or valid per contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_window_layout_save(
    core: *const FlashCore,
    draft: *const FlashWindowLayoutDraft,
    out_id: *mut i64,
    out_dropped: *mut u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_id.is_null() {
            // SAFETY: non-NULL, guaranteed writable.
            unsafe { out_id.write(0) };
        }
        if !out_dropped.is_null() {
            // SAFETY: non-NULL, guaranteed writable.
            unsafe { out_dropped.write(0) };
        }
    };
    let body = || {
        // SAFETY: caller guarantees NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if draft.is_null() {
            return Err(Error::InvalidArgument { what: "draft" });
        }
        if out_id.is_null() {
            return Err(Error::InvalidArgument { what: "out_id" });
        }
        if out_dropped.is_null() {
            return Err(Error::InvalidArgument {
                what: "out_dropped",
            });
        }
        // SAFETY: non-NULL `draft`; reading leading `struct_size` is valid.
        let size = unsafe { (*draft).struct_size } as usize;
        if size < FLASH_WINDOW_LAYOUT_DRAFT_SIZE {
            return Err(Error::InvalidArgument {
                what: "struct_size",
            });
        }
        // SAFETY: `size >= FLASH_WINDOW_LAYOUT_DRAFT_SIZE`.
        let raw = unsafe { *draft };
        // SAFETY: caller guarantees `raw.name` bytes are readable.
        let name = unsafe { flash_str_arg(raw.name, "name") }?;
        // SAFETY: caller guarantees `raw.screens` readable for `raw.screen_count`.
        let (screens_buf, screen_len) = unsafe { read_screens(raw.screens, raw.screen_count) }?;
        let win_count = usize::try_from(raw.window_count).unwrap_or(usize::MAX);
        if win_count > MAX_LAYOUT_DRAFT_WINDOWS {
            return Err(Error::InvalidArgument { what: "windows" });
        }
        let mut windows = Vec::with_capacity(win_count);
        if win_count > 0 {
            if raw.windows.is_null() {
                return Err(Error::InvalidArgument { what: "windows" });
            }
            // SAFETY: non-NULL and `win_count <= MAX_LAYOUT_DRAFT_WINDOWS`.
            let slice: &[FlashWindowLayoutDraftWindow] =
                unsafe { std::slice::from_raw_parts(raw.windows, win_count) };
            for item in slice {
                // SAFETY: caller guarantees each `item.app` is readable for its length.
                let app = unsafe { flash_str_arg(item.app, "app") }?;
                windows.push(WindowLayoutDraftWindow {
                    app: app.to_owned(),
                    frame: rect_from_ffi(item.frame),
                });
            }
        }
        let parsed = WindowLayoutDraft {
            layout_id: raw.layout_id,
            name: name.to_owned(),
            others: raw.others,
            screens: screens_buf[..screen_len].to_vec(),
            windows,
        };
        let (id, dropped) = core.window_layout_save(&parsed)?;
        // SAFETY: non-NULL, guaranteed writable.
        unsafe { out_id.write(id) };
        if !out_dropped.is_null() {
            // SAFETY: non-NULL, guaranteed writable.
            unsafe { out_dropped.write(dropped) };
        }
        Ok(())
    };
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Renames saved window layout `id`. Unknown `id` is `FLASH_STATUS_NOT_FOUND`. Thread-safe.
///
/// # Safety
/// `core`, `name` and `out_err` must be NULL or valid per contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_window_layout_rename(
    core: *const FlashCore,
    id: i64,
    name: *const u8,
    name_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: caller guarantees NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: caller guarantees `name_len` readable bytes.
        let name = unsafe { str_arg(name, name_len, "name") }?;
        core.window_layout_rename(id, name)
    };
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe { boundary(out_err, body) }
}

/// Removes saved window layout `id` and cleans its aliases and hotkey from config.toml.
/// Unknown `id` is `FLASH_STATUS_NOT_FOUND`. Thread-safe.
///
/// # Safety
/// `core` and `out_err` must be NULL or valid per contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_window_layout_remove(
    core: *const FlashCore,
    id: i64,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: caller guarantees NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        core.window_layout_remove(id)
    };
    // SAFETY: caller guarantees `out_err` per contract.
    unsafe { boundary(out_err, body) }
}

/// Returns every saved window layout in id order as a `FLASH_LIST_KIND_WINDOW_LAYOUTS` block
/// (layout records followed by entry records before `text_offset`), freed with `flash_list_free`.
/// Thread-safe.
///
/// # Safety
/// `core`, `out_list` and `out_err` must be NULL or valid per contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_window_layout_list(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `core`, `out_list` and `out_err` per contract.
    unsafe {
        list_export(core, out_list, out_err, |c| {
            let layouts = c.window_layouts()?;
            window_layouts_block(&layouts)
        })
    }
}
