//! Aliases and hotkeys across the bridge. Both live in the
//! `[commands]` section of config.toml; every write edits the file in place and is followed by a
//! `FLASH_EVENT_KIND_SETTINGS_CHANGED` event for `commands`.

use flash_core::Error;
use flash_core::lists::{ListKind, pairs_block};

use crate::boundary::{boundary, boundary_with_reset, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::string::{NO_ACTION, owned_action};
use crate::types::{FlashAction, FlashCore, FlashError, FlashListHeader, FlashStatus};

/// Adds `alias` for the item `item_key` (`plugin:stable-id`, for example
/// `apps:com.tinyspeck.slackmacgap`). Typing the alias puts the item first; typing the start of
/// it finds the item too.
///
/// The alias is 1-64 bytes without whitespace and is compared folded (case and accents ignored),
/// so it is unique across all items; an item may have many. An alias already on another item, an
/// item key whose plugin is unknown or keeps no aliases (the calculator), bad UTF-8 or a NULL
/// `core` are `FLASH_STATUS_INVALID_ARGUMENT`; the same alias on the same item is OK and writes
/// nothing. The item itself need not exist now. A config.toml that does not parse is
/// `FLASH_STATUS_CONFIG_INVALID` and stays untouched. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` and `alias` must each be NULL or readable for
/// their length; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_alias_add(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    alias: *const u8,
    alias_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `item_key_len` readable bytes during this call.
        let item_key = unsafe { str_arg(item_key, item_key_len, "item_key") }?;
        // SAFETY: the caller guarantees `alias_len` readable bytes during this call.
        let alias = unsafe { str_arg(alias, alias_len, "alias") }?;
        core.alias_add(item_key, alias)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Removes an alias, matched folded; an unknown alias is `FLASH_STATUS_NOT_FOUND`. Bad UTF-8 or a
/// NULL `core` is `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `alias` must be NULL or readable for `alias_len` bytes;
/// `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_alias_remove(
    core: *const FlashCore,
    alias: *const u8,
    alias_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `alias_len` readable bytes during this call.
        let alias = unsafe { str_arg(alias, alias_len, "alias") }?;
        core.alias_remove(alias)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Writes every alias, in folded-alias order and as written, as a `FLASH_LIST_KIND_ALIASES` list
/// block of `FlashAliasRecord`s to `*out_list`; freed with `flash_list_free`. `*out_list` is NULL
/// on any failure. Thread-safe and lock-free.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must each be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_alias_list(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe {
        list_export(core, out_list, out_err, |core| {
            pairs_block(ListKind::Aliases, &core.aliases()?)
        })
    }
}

/// Sets the hotkey of `item_key` to `combo`, replacing the item's old one.
///
/// `combo` is modifiers then one W3C `KeyboardEvent.code`, joined by `+`: `ctrl`, `alt`, `shift`,
/// `cmd` (Command on macOS, the Windows key on Windows), each at most once and in any order, then
/// a code such as `KeyK`, `Digit1`, `F5` or `Space`; at least one modifier unless the key is
/// F1-F24. It is stored canonically (`shift+cmd+KeyK`). A combo that does not parse, the launcher
/// combo, a combo another item has, an item key whose plugin is unknown or keeps no hotkeys, bad
/// UTF-8 or a NULL `core` are `FLASH_STATUS_INVALID_ARGUMENT`. A broken config.toml is
/// `FLASH_STATUS_CONFIG_INVALID`. The app registers the combo with the OS itself. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` and `combo` must each be NULL or readable for
/// their length; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_hotkey_set(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    combo: *const u8,
    combo_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `item_key_len` readable bytes during this call.
        let item_key = unsafe { str_arg(item_key, item_key_len, "item_key") }?;
        // SAFETY: the caller guarantees `combo_len` readable bytes during this call.
        let combo = unsafe { str_arg(combo, combo_len, "combo") }?;
        core.hotkey_set(item_key, combo)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Removes the hotkey of `item_key`; an item without one is `FLASH_STATUS_NOT_FOUND`. Bad UTF-8 or
/// a NULL `core` is `FLASH_STATUS_INVALID_ARGUMENT`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` must be NULL or readable for `item_key_len`
/// bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_hotkey_remove(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `item_key_len` readable bytes during this call.
        let item_key = unsafe { str_arg(item_key, item_key_len, "item_key") }?;
        core.hotkey_remove(item_key)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}

/// Writes every hotkey, in item-key order with canonical combos, as a `FLASH_LIST_KIND_HOTKEYS`
/// list block of `FlashHotkeyRecord`s to `*out_list`; freed with `flash_list_free`. The launcher
/// hotkey is never in it: the app reads it with `flash_setting_get("commands.launcher_hotkey")`.
/// The app re-reads the list on `FLASH_EVENT_KIND_SETTINGS_CHANGED` for `commands`. `*out_list` is
/// NULL on any failure. Thread-safe and lock-free.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must each be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_hotkey_list(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe {
        list_export(core, out_list, out_err, |core| {
            pairs_block(ListKind::Hotkeys, &core.hotkeys()?)
        })
    }
}

/// The app's registered `combo` was pressed: writes the action of its item to `*out_action`.
///
/// `*out_action` is first set to `{FLASH_ACTION_KIND_NONE, {NULL, 0}}` and stays so on any error;
/// its `arg` is owned by the app and freed with `flash_string_free`. The combo is canonicalised
/// first. An unknown combo, the launcher combo (the app shows flash itself) and an item that is
/// gone are `FLASH_STATUS_NOT_FOUND`; a combo that does not parse, bad UTF-8, a NULL `core` or
/// `out_action` are `FLASH_STATUS_INVALID_ARGUMENT`. A launch counts as a use of the item for
/// ranking. Thread-safe and lock-free apart from that ranking write.
///
/// # Safety
/// `core` must be NULL or a live handle; `combo` must be NULL or readable for `combo_len` bytes;
/// `out_action` must be NULL or valid for writing one `FlashAction`; `out_err` must be NULL or
/// valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_hotkey_fired(
    core: *const FlashCore,
    combo: *const u8,
    combo_len: usize,
    out_action: *mut FlashAction,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        if !out_action.is_null() {
            // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
            unsafe { out_action.write(NO_ACTION) };
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_action.is_null() {
            return Err(Error::InvalidArgument { what: "out_action" });
        }
        // SAFETY: the caller guarantees `combo_len` readable bytes during this call.
        let combo = unsafe { str_arg(combo, combo_len, "combo") }?;
        let action = owned_action(core.hotkey_fired(combo)?);
        // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
        unsafe { out_action.write(action) };
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}

/// Writes how many alias names (`*out_aliases`) and hotkey entries (`*out_hotkeys`) in
/// config.toml name items that do not exist now: an unknown plugin, a plugin that learns nothing,
/// or a stable id its current items lack. No keys are returned or logged.
///
/// The settings screen reads it once when it opens; after the first successful `flash_apps_sync`
/// the core pushes every change as `FLASH_EVENT_KIND_SHORTCUTS_DANGLING_CHANGED` with the same two
/// counts. Both counts saturate at `UINT32_MAX`.
/// A NULL `core`, `out_aliases` or `out_hotkeys` is `FLASH_STATUS_INVALID_ARGUMENT`; once
/// `flash_core_free` has started it is `FLASH_STATUS_CANCELLED`. Both outs are 0 on any failure.
/// Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_aliases` and `out_hotkeys` must each be NULL or
/// valid for writing a `uint32_t`; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_shortcuts_dangling(
    core: *const FlashCore,
    out_aliases: *mut u32,
    out_hotkeys: *mut u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let reset = || {
        for out in [out_aliases, out_hotkeys] {
            if !out.is_null() {
                // SAFETY: non-NULL, and the caller guarantees it is valid for writes.
                unsafe { out.write(0) };
            }
        }
    };
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        if out_aliases.is_null() {
            return Err(Error::InvalidArgument {
                what: "out_aliases",
            });
        }
        if out_hotkeys.is_null() {
            return Err(Error::InvalidArgument {
                what: "out_hotkeys",
            });
        }
        let counts = core.dangling_shortcuts()?;
        // SAFETY: both non-NULL, and the caller guarantees they are valid for writes.
        unsafe {
            out_aliases.write(counts.aliases);
            out_hotkeys.write(counts.hotkeys);
        }
        Ok(())
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary_with_reset(out_err, reset, body) }
}
