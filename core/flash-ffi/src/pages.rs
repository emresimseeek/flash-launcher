//! C exports for plugin layouts, images, pushed pages, forms, and `help.md`.

use std::collections::BTreeMap;
use std::ptr;

use flash_core::Error;

use crate::boundary::{boundary, str_arg};
use crate::core::core_ref;
use crate::lists::into_raw_list;
use crate::string::{EMPTY_STR, NO_ACTION, into_owned_str, owned_action};
use crate::types::{
    FlashAction, FlashBlockLayout, FlashCore, FlashError, FlashFormValue, FlashImageInfo,
    FlashListHeader, FlashPageInfo, FlashStatus, FlashStr,
};

/// Reads the layout metadata and optional `FLASH_LIST_KIND_BLOCK_LAYOUT` list for
/// `(query_no, block_no)`. Allowed inside the event callback.
///
/// # Safety
/// `core`, `out`, and `out_list` must be valid pointers; `out_err` may be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_block_layout(
    core: *const FlashCore,
    query_no: u64,
    block_no: u64,
    out: *mut FlashBlockLayout,
    out_size: u32,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller guarantees out pointers are valid or NULL.
    unsafe {
        if !out.is_null() && (out_size as usize) >= std::mem::size_of::<FlashBlockLayout>() {
            ptr::write(
                out,
                FlashBlockLayout {
                    struct_size: 0,
                    kind: 0,
                    columns: 0,
                    aspect_w: 0,
                    aspect_h: 0,
                    flags: 0,
                },
            );
        }
        if !out_list.is_null() {
            *out_list = ptr::null_mut();
        }
    }
    // SAFETY: boundary resets `out_err` and catches any panic.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            if out.is_null()
                || out_list.is_null()
                || (out_size as usize) < std::mem::size_of::<FlashBlockLayout>()
            {
                return Err(Error::InvalidArgument {
                    what: "block_layout output buffer",
                });
            }
            let (info, list) = core.block_layout(query_no, block_no)?;
            ptr::write(
                out,
                FlashBlockLayout {
                    struct_size: u32::try_from(std::mem::size_of::<FlashBlockLayout>())
                        .unwrap_or(24),
                    kind: info.kind as u32,
                    columns: info.columns,
                    aspect_w: info.aspect_w,
                    aspect_h: info.aspect_h,
                    flags: info.flags,
                },
            );
            if let Some(bytes) = list {
                *out_list = into_raw_list(bytes)?;
            }
            Ok(())
        })
    }
}

/// Resolves and verifies an image reference for `plugin`. May read up to 16 bytes from disk;
/// call off the UI thread. On `FLASH_IMAGE_READY`, `*out_path` is an owned string freed with
/// `flash_string_free`.
///
/// # Safety
/// Pointers must be valid for their declared lengths; `out_err` may be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_image_open(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    image_ref: *const u8,
    image_ref_len: usize,
    out: *mut FlashImageInfo,
    out_size: u32,
    out_path: *mut FlashStr,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller guarantees out pointers are valid or NULL.
    unsafe {
        if !out.is_null() && (out_size as usize) >= std::mem::size_of::<FlashImageInfo>() {
            ptr::write(
                out,
                FlashImageInfo {
                    struct_size: 0,
                    state: 0,
                    image_type: 0,
                    size_bytes: 0,
                },
            );
        }
        if !out_path.is_null() {
            *out_path = EMPTY_STR;
        }
    }
    // SAFETY: boundary resets `out_err` and catches any panic.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            if out.is_null()
                || out_path.is_null()
                || (out_size as usize) < std::mem::size_of::<FlashImageInfo>()
            {
                return Err(Error::InvalidArgument {
                    what: "image_open output buffer",
                });
            }
            let plugin = str_arg(plugin, plugin_len, "plugin")?;
            let image_ref = str_arg(image_ref, image_ref_len, "image_ref")?;
            let res = core.plugin_image_open(plugin, image_ref)?;
            ptr::write(
                out,
                FlashImageInfo {
                    struct_size: u32::try_from(std::mem::size_of::<FlashImageInfo>()).unwrap_or(16),
                    state: res.state as u32,
                    image_type: res.image_type as u32,
                    size_bytes: res.size_bytes,
                },
            );
            if !res.path.is_empty() {
                *out_path = into_owned_str(res.path);
            }
            Ok(())
        })
    }
}

/// Reads metadata and the compiled list block (`PAGE_DOCUMENT` or `PAGE_FORM`) for a pushed page.
/// RAM only; allowed inside the event callback.
///
/// # Safety
/// Pointers must be valid; `out_err` may be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_page_get(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    page_no: u32,
    out_info: *mut FlashPageInfo,
    info_size: u32,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller guarantees out pointers are valid or NULL.
    unsafe {
        if !out_info.is_null() && (info_size as usize) >= std::mem::size_of::<FlashPageInfo>() {
            ptr::write(
                out_info,
                FlashPageInfo {
                    struct_size: 0,
                    kind: 0,
                    page_no: 0,
                    depth: 0,
                    flags: 0,
                    keep_ms: 0,
                },
            );
        }
        if !out_list.is_null() {
            *out_list = ptr::null_mut();
        }
    }
    // SAFETY: boundary resets `out_err` and catches any panic.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            if out_info.is_null()
                || out_list.is_null()
                || (info_size as usize) < std::mem::size_of::<FlashPageInfo>()
            {
                return Err(Error::InvalidArgument {
                    what: "page_get output buffer",
                });
            }
            let plugin = str_arg(plugin, plugin_len, "plugin")?;
            let (info, bytes) = core.page_get(plugin, page_no)?;
            ptr::write(
                out_info,
                FlashPageInfo {
                    struct_size: u32::try_from(std::mem::size_of::<FlashPageInfo>()).unwrap_or(24),
                    kind: info.kind as u32,
                    page_no: info.page_no,
                    depth: info.depth,
                    flags: info.flags,
                    keep_ms: info.keep_ms,
                },
            );
            *out_list = into_raw_list(bytes)?;
            Ok(())
        })
    }
}

/// Lists the page-level actions of `(plugin, page_no)` as a `FLASH_LIST_KIND_ROW_ACTIONS` block.
///
/// # Safety
/// Pointers must be valid; `out_err` may be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_page_actions(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    page_no: u32,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller guarantees `out_list` is valid or NULL.
    unsafe {
        if !out_list.is_null() {
            *out_list = ptr::null_mut();
        }
    }
    // SAFETY: boundary resets `out_err` and catches any panic.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            if out_list.is_null() {
                return Err(Error::InvalidArgument { what: "out_list" });
            }
            let plugin = str_arg(plugin, plugin_len, "plugin")?;
            let bytes = core.page_actions(plugin, page_no)?;
            *out_list = into_raw_list(bytes)?;
            Ok(())
        })
    }
}

/// Activates page action `pick` on `(plugin, page_no)`.
///
/// # Safety
/// Pointers must be valid; `out_err` may be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_page_activate(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    page_no: u32,
    pick: u32,
    out_action: *mut FlashAction,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller guarantees `out_action` is valid or NULL.
    unsafe {
        if !out_action.is_null() {
            *out_action = NO_ACTION;
        }
    }
    // SAFETY: boundary resets `out_err` and catches any panic.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            if out_action.is_null() {
                return Err(Error::InvalidArgument { what: "out_action" });
            }
            let plugin = str_arg(plugin, plugin_len, "plugin")?;
            let action = core.page_activate(plugin, page_no, pick)?;
            *out_action = owned_action(action);
            Ok(())
        })
    }
}

/// Closes `page_no` and every page above it (0 closes every page), writing the new top page
/// number (0 = scope rows) to `*out_top`.
///
/// # Safety
/// Pointers must be valid; `out_err` may be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_page_close(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    page_no: u32,
    out_top: *mut u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller guarantees `out_top` is valid or NULL.
    unsafe {
        if !out_top.is_null() {
            *out_top = 0;
        }
    }
    // SAFETY: boundary resets `out_err` and catches any panic.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            if out_top.is_null() {
                return Err(Error::InvalidArgument { what: "out_top" });
            }
            let plugin = str_arg(plugin, plugin_len, "plugin")?;
            *out_top = core.page_close(plugin, page_no)?;
            Ok(())
        })
    }
}

/// Reads and compiles `<plugin folder>/help.md` into a `FLASH_LIST_KIND_PAGE_DOCUMENT` list.
/// Reads from disk; call off the UI thread.
///
/// # Safety
/// Pointers must be valid; `out_err` may be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_help(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller guarantees `out_list` is valid or NULL.
    unsafe {
        if !out_list.is_null() {
            *out_list = ptr::null_mut();
        }
    }
    // SAFETY: boundary resets `out_err` and catches any panic.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            if out_list.is_null() {
                return Err(Error::InvalidArgument { what: "out_list" });
            }
            let plugin = str_arg(plugin, plugin_len, "plugin")?;
            let bytes = core.plugin_help(plugin)?;
            *out_list = into_raw_list(bytes)?;
            Ok(())
        })
    }
}

/// Reads the current `FLASH_LIST_KIND_PAGE_STATE` block for `(plugin, page_no)`. RAM only;
/// allowed inside the event callback.
///
/// # Safety
/// Pointers must be valid; `out_err` may be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_page_state(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    page_no: u32,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller guarantees `out_list` is valid or NULL.
    unsafe {
        if !out_list.is_null() {
            *out_list = ptr::null_mut();
        }
    }
    // SAFETY: boundary resets `out_err` and catches any panic.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            if out_list.is_null() {
                return Err(Error::InvalidArgument { what: "out_list" });
            }
            let plugin = str_arg(plugin, plugin_len, "plugin")?;
            let bytes = core.page_state(plugin, page_no)?;
            *out_list = into_raw_list(bytes)?;
            Ok(())
        })
    }
}

/// Validates and submits a form page's values.
///
/// # Safety
/// `values` must point to `value_count` valid `FlashFormValue` entries (or be NULL when
/// `value_count == 0`); `out_err` may be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_form_submit(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    page_no: u32,
    values: *const FlashFormValue,
    value_count: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: boundary resets `out_err` and catches any panic.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            let plugin = str_arg(plugin, plugin_len, "plugin")?;
            if value_count > 0 && values.is_null() {
                return Err(Error::InvalidArgument { what: "values" });
            }
            let slice = if value_count == 0 {
                &[]
            } else {
                std::slice::from_raw_parts(values, value_count)
            };
            let mut map = BTreeMap::new();
            for item in slice {
                let field = str_arg(item.field.ptr, item.field.len, "field")?.to_owned();
                let value = str_arg(item.value.ptr, item.value.len, "value")?.to_owned();
                if map.insert(field, value).is_some() {
                    return Err(Error::InvalidArgument {
                        what: "duplicate form field",
                    });
                }
            }
            core.form_submit(plugin, page_no, &map)
        })
    }
}

/// Requests live recipient suggestions for `(plugin, page_no, field_no, text)`.
///
/// # Safety
/// Pointers must be valid; `out_err` may be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_form_suggest(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    page_no: u32,
    field_no: u32,
    text: *const u8,
    text_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: boundary resets `out_err` and catches any panic.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            let plugin = str_arg(plugin, plugin_len, "plugin")?;
            let text = str_arg(text, text_len, "text")?;
            core.form_suggest(plugin, page_no, field_no, text)
        })
    }
}

/// Compiles and returns the split-view detail document (`FLASH_LIST_KIND_PAGE_DOCUMENT`) for row
/// `row` of `(query_no, block_no)`.
///
/// Writes `NULL` to `*out_list` when the row has no detail document or on any error.
/// RAM only; allowed inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` must be NULL or valid for writing one pointer;
/// `out_err` may be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_row_detail(
    core: *const FlashCore,
    query_no: u64,
    block_no: u64,
    row: u32,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller guarantees `out_list` is valid or NULL.
    unsafe {
        if !out_list.is_null() {
            *out_list = ptr::null_mut();
        }
    }
    // SAFETY: boundary resets `out_err` and catches any panic.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            if out_list.is_null() {
                return Err(Error::InvalidArgument { what: "out_list" });
            }
            let bytes = core.plugin_row_detail(query_no, block_no, row)?;
            *out_list = into_raw_list(bytes)?;
            Ok(())
        })
    }
}

/// Activates a plugin row action by 0-based `action_index` (supports all 20 actions in `api >= 1.12`).
///
/// `*out_action` is initialized to `{FLASH_ACTION_KIND_NONE, {NULL, 0}}` and stays so on error.
/// Its `arg` is owned by the caller and freed with `flash_string_free`.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_action` must be NULL or valid for writing one
/// `FlashAction`; `out_err` may be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_activate_plugin_action(
    core: *const FlashCore,
    query_no: u64,
    block_no: u64,
    row: u32,
    action_index: u32,
    out_action: *mut FlashAction,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: Caller guarantees `out_action` is valid or NULL.
    unsafe {
        if !out_action.is_null() {
            *out_action = NO_ACTION;
        }
    }
    // SAFETY: boundary resets `out_err` and catches any panic.
    unsafe {
        boundary(out_err, || {
            let core = core_ref(core)?;
            if out_action.is_null() {
                return Err(Error::InvalidArgument { what: "out_action" });
            }
            let action = core.activate_plugin_action(query_no, block_no, row, action_index)?;
            *out_action = owned_action(action);
            Ok(())
        })
    }
}
