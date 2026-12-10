//! C exports for plugin menu-bar / tray items, invoke-time input, and Create Plugin.

use flash_core::Error;

use crate::boundary::{boundary, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::string::{NO_ACTION, owned_action};
use crate::types::{
    FlashAction, FlashCore, FlashError, FlashListHeader, FlashStatus, FlashTextRef,
};

/// Kind of one record in a `FLASH_LIST_KIND_PLUGIN_MENU` list block (`uint32_t` on the wire).
/// Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashPluginMenuItemKind {
    /// Record 0 only: status title, tooltip, and optional template icon path.
    Head = 1,
    /// Interactive or disabled menu item.
    Item = 2,
    /// Non-interactive section header.
    Section = 3,
    /// Visual separator line.
    Separator = 4,
    /// Submenu item; its child items follow with `depth = 1`.
    Submenu = 5,
}

/// `FlashPluginMenuItemRecord.flags` bit: item is disabled.
pub const FLASH_PLUGIN_MENU_ITEM_FLAG_DISABLED: u32 = 1;
/// `FlashPluginMenuItemRecord.flags` bit: item displays a checkmark.
pub const FLASH_PLUGIN_MENU_ITEM_FLAG_CHECKED: u32 = 2;

/// One record in a `FLASH_LIST_KIND_PLUGIN_MENU` list block (40 bytes, align 4).
/// Readers stride by `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashPluginMenuItemRecord {
    /// A `FlashPluginMenuItemKind`.
    pub kind: u32,
    /// Nesting depth: 0 for top-level (and head), 1 inside a submenu.
    pub depth: u32,
    /// `FLASH_PLUGIN_MENU_ITEM_FLAG_*` bits.
    pub flags: u32,
    /// Snapshot number this menu block was built from.
    pub snapshot: u32,
    /// Item title (or status title for `Head`).
    pub title: FlashTextRef,
    /// Optional subtitle (or tooltip for `Head`).
    pub subtitle: FlashTextRef,
    /// Optional absolute template icon path (`Head` only).
    pub icon_path: FlashTextRef,
}

const _: () = assert!(
    std::mem::size_of::<FlashPluginMenuItemRecord>()
        == flash_core::lists_plugin::PLUGIN_MENU_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashPluginMenuItemRecord>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashPluginMenuItemRecord, kind) == 0);
const _: () = assert!(std::mem::offset_of!(FlashPluginMenuItemRecord, depth) == 4);
const _: () = assert!(std::mem::offset_of!(FlashPluginMenuItemRecord, flags) == 8);
const _: () = assert!(std::mem::offset_of!(FlashPluginMenuItemRecord, snapshot) == 12);
const _: () = assert!(std::mem::offset_of!(FlashPluginMenuItemRecord, title) == 16);
const _: () = assert!(std::mem::offset_of!(FlashPluginMenuItemRecord, subtitle) == 24);
const _: () = assert!(std::mem::offset_of!(FlashPluginMenuItemRecord, icon_path) == 32);
const _: () = assert!(
    FLASH_PLUGIN_MENU_ITEM_FLAG_DISABLED == flash_core::abi::PLUGIN_MENU_ITEM_FLAG_DISABLED
);
const _: () =
    assert!(FLASH_PLUGIN_MENU_ITEM_FLAG_CHECKED == flash_core::abi::PLUGIN_MENU_ITEM_FLAG_CHECKED);
const _: () =
    assert!(FlashPluginMenuItemKind::Head as u32 == flash_core::abi::MenuItemKind::Head as u32);
const _: () = assert!(
    FlashPluginMenuItemKind::Submenu as u32 == flash_core::abi::MenuItemKind::Submenu as u32
);
const _: () = assert!(
    crate::types::FlashListKind::PluginMenu as u32
        == flash_core::lists::ListKind::PluginMenu as u32
);

/// Reads the current menu-bar / tray block for `plugin` as a `FLASH_LIST_KIND_PLUGIN_MENU` block
/// of `FlashPluginMenuItemRecord`s (freed with `flash_list_free`).
///
/// An unknown `plugin` returns `FLASH_STATUS_NOT_FOUND`; a plugin whose menu item is off or hidden
/// returns an empty list block; a core without `FLASH_CONFIG_FLAG_PLUGIN_MENU_BAR` returns
/// `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe and allowed inside the event callback.
///
/// # Safety
///
/// `core`, `out_list`, and `out_err` must be valid pointers (or NULL). `plugin` must be readable
/// for `plugin_len` bytes when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_menu(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees pointer validity; `list_export` resets outputs first and on error.
    unsafe {
        list_export(core, out_list, out_err, |c| {
            let id = str_arg(plugin, plugin_len, "plugin")?;
            c.plugin_menu(id)
        })
    }
}

/// Activates record `index` of `plugin`'s menu `snapshot` and writes the resulting action to
/// `*out_action` (whose `arg` is owned and freed with `flash_string_free`).
///
/// Not allowed inside the event callback.
///
/// # Safety
///
/// `core`, `out_action`, and `out_err` must be valid pointers (or NULL). `plugin` must be readable
/// for `plugin_len` bytes when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_menu_activate(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    snapshot: u32,
    index: u32,
    out_action: *mut FlashAction,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `out_action` and `out_err` are valid or NULL.
    unsafe {
        if !out_action.is_null() {
            *out_action = NO_ACTION;
        }
        boundary(out_err, || {
            let c = core_ref(core)?;
            if out_action.is_null() {
                return Err(Error::InvalidArgument { what: "out_action" });
            }
            let id = str_arg(plugin, plugin_len, "plugin")?;
            let action = c.plugin_menu_activate(id, snapshot, index)?;
            *out_action = owned_action(action);
            Ok(())
        })
    }
}

/// Notes that the user opened `plugin`'s menu; requests a background refresh at most once every
/// 10 seconds. Never blocks and is safe to call on the UI thread.
///
/// # Safety
///
/// `core` and `out_err` must be valid pointers (or NULL). `plugin` must be readable for
/// `plugin_len` bytes when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_menu_opened(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees pointer validity; `boundary` resets `*out_err`.
    unsafe {
        boundary(out_err, || {
            let c = core_ref(core)?;
            let id = str_arg(plugin, plugin_len, "plugin")?;
            c.plugin_menu_opened(id)
        })
    }
}

/// Turns `plugin`'s menu-bar / tray item on (`enabled = 1`) or off (`enabled = 0`) in
/// `[plugins] menu_bar`. Writes `config.toml`, so never call on the UI thread.
///
/// # Safety
///
/// `core` and `out_err` must be valid pointers (or NULL). `plugin` must be readable for
/// `plugin_len` bytes when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_menu_set_enabled(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    enabled: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees pointer validity; `boundary` resets `*out_err`.
    unsafe {
        boundary(out_err, || {
            let c = core_ref(core)?;
            let id = str_arg(plugin, plugin_len, "plugin")?;
            let on = match enabled {
                0 => false,
                1 => true,
                _ => return Err(Error::InvalidArgument { what: "enabled" }),
            };
            c.plugin_menu_set_enabled(id, on)
        })
    }
}

/// Sets RAM-only invoke-time input for `plugin` after verifying its manifest and `[plugins] input`
/// grant. With `FLASH_TEXT_SOURCE_CLIPBOARD_HISTORY`, `text` must be empty and the call may wait
/// up to 5 seconds for the store writer (never call on the UI thread).
///
/// # Safety
///
/// `core` and `out_err` must be valid pointers (or NULL). `plugin` and `text` must be readable
/// for their respective lengths when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_input_set(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    text: *const u8,
    text_len: usize,
    source: u32,
    flags: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees pointer validity; `boundary` resets `*out_err`.
    unsafe {
        boundary(out_err, || {
            let c = core_ref(core)?;
            let id = str_arg(plugin, plugin_len, "plugin")?;
            let input = str_arg(text, text_len, "text")?;
            let src = flash_core::TextSource::from_u32(source)
                .ok_or(Error::InvalidArgument { what: "source" })?;
            c.plugin_input_set(id, input, src, flags)
        })
    }
}

/// Grants (`allowed = 1`) or revokes (`allowed = 0`) `[plugins] input` for `plugin`. Writes
/// `config.toml`, so never call on the UI thread.
///
/// # Safety
///
/// `core` and `out_err` must be valid pointers (or NULL). `plugin` must be readable for
/// `plugin_len` bytes when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_input_allow(
    core: *const FlashCore,
    plugin: *const u8,
    plugin_len: usize,
    allowed: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees pointer validity; `boundary` resets `*out_err`.
    unsafe {
        boundary(out_err, || {
            let c = core_ref(core)?;
            let id = str_arg(plugin, plugin_len, "plugin")?;
            let on = match allowed {
                0 => false,
                1 => true,
                _ => return Err(Error::InvalidArgument { what: "allowed" }),
            };
            c.plugin_input_allow(id, on)
        })
    }
}

/// Scaffolds a new plugin from `template_id` and `name`, pins and approves it, adds it to
/// `[plugins] dev`, and writes the editor open action (`OPEN_IN_APP` or `REVEAL_FILE`) to
/// `*out_action` (whose `arg` is owned and freed with `flash_string_free`).
///
/// Writes files and hashes the folder, so never call on the UI thread.
///
/// # Safety
///
/// `core`, `out_action`, and `out_err` must be valid pointers (or NULL). `template_id` and `name`
/// must be readable for their respective lengths when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_plugin_create(
    core: *const FlashCore,
    template_id: *const u8,
    template_len: usize,
    name: *const u8,
    name_len: usize,
    out_action: *mut FlashAction,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: caller guarantees `out_action` and `out_err` are valid or NULL.
    unsafe {
        if !out_action.is_null() {
            *out_action = NO_ACTION;
        }
        boundary(out_err, || {
            let c = core_ref(core)?;
            if out_action.is_null() {
                return Err(Error::InvalidArgument { what: "out_action" });
            }
            let tmpl = str_arg(template_id, template_len, "template_id")?;
            let nm = str_arg(name, name_len, "name")?;
            let action = c.plugin_create(tmpl, nm)?;
            *out_action = owned_action(action);
            Ok(())
        })
    }
}
