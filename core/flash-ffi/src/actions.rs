//! What the apps list for a row and which built-in commands exist, across the bridge. Both apps
//! read these instead of keeping their own tables, so the two platforms offer the same actions in
//! the same order.

use flash_core::lists::row_actions_block;
use flash_core::{Error, FallbackEdit};

use crate::boundary::{boundary, str_arg};
use crate::core::core_ref;
use crate::lists::list_export;
use crate::types::{FlashCore, FlashError, FlashFallbackEdit, FlashListHeader, FlashStatus};

/// Writes every built-in command of this OS, in the core's table order, as a
/// `FLASH_LIST_KIND_COMMANDS` block of `FlashCommandRecord`s to `*out_list`; the app frees it with
/// `flash_list_free`. Each record's title is the one a list of commands shows (the release-notes
/// command without the version its search row carries). On a core with `FLASH_CONFIG_FLAG_LOOKUPS`,
/// the Translate and Define Word entries follow `[translate] enabled`, so the app re-reads this list
/// on `FLASH_EVENT_KIND_SETTINGS_CHANGED("translate")`. The call works before
/// any search, changes no search state (the block `flash_activate` resolves stays the same) and
/// records nothing. A NULL `core` or `out_list` is `FLASH_STATUS_INVALID_ARGUMENT`; once
/// `flash_core_free` has started it is `FLASH_STATUS_CANCELLED`. `*out_list` is set to NULL first
/// and stays NULL on any failure. Thread-safe, and allowed from inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must each be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_command_list(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe { list_export(core, out_list, out_err, flash_core::Core::command_list) }
}

/// Writes every eligible fallback entry once, as a `FLASH_LIST_KIND_FALLBACKS` block of
/// `FlashFallbackRecord`s, to `*out_list`; the app frees it with `flash_list_free`. Eligible are
/// Search Files, Clipboard History and every quicklink whose template holds `{query}`. The shown
/// entries come first in shown order (every one, not only the 12 a root block shows): those
/// `[fallbacks] order` names, in that order, then the others in the default order (Search Files,
/// Clipboard History, then quicklinks by id) unless `[fallbacks] hidden` names them. The hidden
/// ones follow in the default order with `FLASH_FALLBACK_FLAG_HIDDEN`. The list works whether or
/// not the core was created with `FLASH_CONFIG_FLAG_FALLBACKS`, and it holds every quicklink edit
/// that has returned. It reads RAM only and records nothing. A NULL `core` or `out_list` is
/// `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free` has started it is
/// `FLASH_STATUS_CANCELLED`. `*out_list` is set to NULL first and stays NULL on any failure.
/// Thread-safe, and allowed from inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must each be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_fallback_list(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe { list_export(core, out_list, out_err, flash_core::Core::fallback_list) }
}

/// Writes the action list of row `row` of block `block_no` of query `query_no`, in display order,
/// as a `FLASH_LIST_KIND_ROW_ACTIONS` block of `FlashRowActionRecordV2`s (`record_size` 52; read
/// the first 36 bytes as a `FlashRowActionRecord`) to `*out_list`; the app frees it with
/// `flash_list_free`. An app row lists "Show in Finder" (macOS) or "Show in File Explorer"
/// (Windows) as `ACTIVATE` with the alternate pick only when the app has a `reveal_path`; an app
/// without one has no alternate entry, and the footer names none. The first `ACTIVATE` entry of each pick that has footer words
/// is what the footer names for Enter and for the alternate pick. Pin or Unpin follows the pin list
/// at call time, whatever block the row came from. With `FLASH_CONFIG_FLAG_TERTIARY_KEY`, at most
/// one entry carries `FLASH_ROW_ACTION_FLAG_TERTIARY`. With `FLASH_CONFIG_FLAG_LINK_ENTRIES`,
/// linkable rows list Copy Link (`FLASH_ROW_ACTION_KIND_COPY_LINK`).
///
/// It resolves exactly as `flash_row_item_key` does, for search blocks and home blocks alike: a
/// query other than the last delivered one, or a block it did not deliver (0 never resolves), is
/// `FLASH_STATUS_NOT_FOUND`; a row past the block is `FLASH_STATUS_INVALID_ARGUMENT`; once
/// `flash_core_free` has started it is `FLASH_STATUS_CANCELLED`. It does not check that the item
/// still exists, which a later `flash_activate` reports. It records nothing (no ranking, no
/// write, no event), reads RAM only, never the disk, and leaves the resolvable block as it was. A
/// NULL `core` or `out_list` is `FLASH_STATUS_INVALID_ARGUMENT`. `*out_list` is set to NULL first
/// and stays NULL on any failure. Thread-safe, and allowed from inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must each be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_row_actions(
    core: *const FlashCore,
    query_no: u64,
    block_no: u64,
    row: u32,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe {
        list_export(core, out_list, out_err, |core| {
            row_actions_block(&core.row_actions(query_no, block_no, row)?)
        })
    }
}

/// Writes every shortcut that this OS's row-action lists use and that carries at least one
/// modifier, each once, sorted by `combo`, as a `FLASH_LIST_KIND_SHORTCUTS` block of
/// `FlashShortcutRecord`s to `*out_list`; the app frees it with `flash_list_free`. A hotkey
/// recorder refuses these combos, since Flash's own lists answer them first. Bare keys are left
/// out: the lists' only bare key is Enter, and a hotkey needs a modifier anyway. The lists are
/// fixed: the call works before any search, changes no search state and records nothing. A NULL
/// `core` or `out_list` is `FLASH_STATUS_INVALID_ARGUMENT`; once `flash_core_free` has started it
/// is `FLASH_STATUS_CANCELLED`. `*out_list` is set to NULL first and stays NULL on any failure.
/// Thread-safe, lock-free, and allowed from inside the event callback.
///
/// # Safety
/// `core` must be NULL or a live handle; `out_list` and `out_err` must each be NULL or valid for
/// writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_row_action_shortcuts(
    core: *const FlashCore,
    out_list: *mut *mut FlashListHeader,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    // SAFETY: forwarded under this function's own contract.
    unsafe {
        list_export(
            core,
            out_list,
            out_err,
            flash_core::Core::row_action_shortcuts,
        )
    }
}

/// Moves, removes or adds back the fallback entry `item_key` (`commands:files.search`,
/// `commands:clipboard.history` or `quicklinks:<id>`), writing `[fallbacks]` in config.toml in one
/// write, so both apps follow one set of rules. `edit` is a `FlashFallbackEdit`:
/// - `MOVE` puts a shown entry at `position` in the shown list, counted without the entry itself
///   (so one up is its index minus one); `UINT32_MAX` or any value at or past the end appends. The
///   core then writes the shortest `order` that shows the new list: the longest tail that already
///   follows the default order (Search Files, Clipboard History, then quicklinks by id) and holds
///   no entry `hidden` names is left out. An entry that is not shown is `FLASH_STATUS_NOT_FOUND`.
/// - `REMOVE` takes the entry out of `order` and puts it into `hidden`; at 500 hidden entries the
///   ones that name no entry leave first, still full is `FLASH_STATUS_INVALID_ARGUMENT`.
/// - `ADD` takes it out of `hidden`, so it is shown at its default place again.
///
/// `position` is read only for `MOVE`. An edit that changes nothing writes and sends nothing. A
/// key that is not a fallback item key, bad UTF-8, an unknown `edit` or a NULL `core` is
/// `FLASH_STATUS_INVALID_ARGUMENT`; a key no eligible entry has now is `FLASH_STATUS_NOT_FOUND`;
/// once `flash_core_free` has started it is `FLASH_STATUS_CANCELLED`. A config.toml that does not
/// parse is `FLASH_STATUS_CONFIG_INVALID` and stays untouched, a file error is `FLASH_STATUS_IO`.
/// A change is followed by `FLASH_EVENT_KIND_SETTINGS_CHANGED` for `fallbacks`. Thread-safe.
///
/// # Safety
/// `core` must be NULL or a live handle; `item_key` must be NULL or readable for `item_key_len`
/// bytes; `out_err` must be NULL or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flash_fallback_edit(
    core: *const FlashCore,
    item_key: *const u8,
    item_key_len: usize,
    edit: u32,
    position: u32,
    out_err: *mut *mut FlashError,
) -> FlashStatus {
    let body = || {
        // SAFETY: the caller guarantees a NULL or live handle.
        let core = unsafe { core_ref(core) }?;
        // SAFETY: the caller guarantees `item_key_len` readable bytes during this call.
        let item_key = unsafe { str_arg(item_key, item_key_len, "item_key") }?;
        let edit = match FlashFallbackEdit::from_u32(edit)
            .ok_or(Error::InvalidArgument { what: "edit" })?
        {
            FlashFallbackEdit::Move => FallbackEdit::Move(position),
            FlashFallbackEdit::Remove => FallbackEdit::Remove,
            FlashFallbackEdit::Add => FallbackEdit::Add,
        };
        core.fallback_edit(item_key, edit)
    };
    // SAFETY: the caller guarantees `out_err` per this function's contract.
    unsafe { boundary(out_err, body) }
}
