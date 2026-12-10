//! Settings, list block header/kinds, snippets, key typing and shortcut records.

use super::core::FlashTextRef;
use super::search::FlashClipRecord;
use super::status::FlashStr;

/// The value type of a setting. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashSettingKind {
    /// `true` or `false`.
    Bool = 0,
    /// A 64-bit integer.
    Integer = 1,
    /// A 64-bit float; an integer value is accepted.
    Float = 2,
    /// A string.
    String = 3,
    /// An array of strings.
    StringList = 4,
    /// A table of string to string (item key = shortcut).
    StringMap = 5,
    /// A table of string to array of strings (item key = aliases).
    StringListMap = 6,
}

/// One setting as `flash_setting_describe` reports it. The app never frees the
/// strings: `default_value` and `doc` are static, and `key` lives until `flash_core_free` returns.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashSettingInfo {
    /// `section.key`, UTF-8.
    pub key: FlashStr,
    /// A `FlashSettingKind` value.
    pub kind: u32,
    /// The default as a TOML value fragment, UTF-8.
    pub default_value: FlashStr,
    /// One sentence for the settings form, UTF-8.
    pub doc: FlashStr,
}

/// Size of `FlashSettingInfo` in this version; a smaller `info_size` is rejected.
pub(crate) const FLASH_SETTING_INFO_V1_SIZE: usize = std::mem::size_of::<FlashSettingInfo>();

/// Header of a list block: the typed list functions return one block the app reads in
/// place and frees with `flash_list_free`. The block is 8-byte aligned; an empty list is just
/// this header, never NULL.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashListHeader {
    /// Layout version; this header describes version 1.
    pub layout_version: u32,
    /// Number of records that follow the header.
    pub item_count: u32,
    /// Bytes per record; readers stride by it, so fields can be appended.
    pub record_size: u32,
    /// A `FlashListKind` value: what the records are.
    pub list_kind: u32,
    /// Byte offset of the text area from the start of the block (`24 + record_size * item_count`).
    pub text_offset: u32,
    /// Size of the whole block in bytes; every text ref must end within it.
    pub total_len: u32,
}

/// What a list block holds. 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashListKind {
    /// `FlashQuicklinkRecord`s, in id order.
    Quicklinks = 1,
    /// `FlashAliasRecord`s, in folded-alias order.
    Aliases = 2,
    /// `FlashHotkeyRecord`s, in item-key order.
    Hotkeys = 3,
    /// One `FlashClipRecord` (`flash_clip_get`).
    Clip = 4,
    /// `FlashSnippetRecord`s, in id order (`flash_snippet_list`).
    Snippets = 5,
    /// `FlashPinRecord`s, in pin order (`flash_pin_list`).
    Pins = 6,
    /// `FlashCommandRecord`s, in the core's table order (`flash_command_list`).
    Commands = 7,
    /// `FlashRowActionRecord`s, in display order (`flash_row_actions`); written as
    /// `FlashRowActionRecordV2`s.
    RowActions = 8,
    /// `FlashShortcutRecord`s, sorted by combo (`flash_row_action_shortcuts`).
    Shortcuts = 9,
    /// `FlashIndexRootRecord`s, in `[files] roots` order (`flash_index_roots`).
    Roots = 10,
    /// `FlashFallbackRecord`s: the shown fallback entries in shown order, then the hidden ones
    /// (`flash_fallback_list`).
    Fallbacks = 11,
    /// `FlashPluginRecord`s, in `[plugins] local` order (`flash_plugin_list`).
    Plugins = 12,
    /// `FlashTimerRecord`s, in end order (`flash_timer_list`).
    Timers = 13,
    /// `FlashWindowCommandRecordV2`s: built-ins in table order, then custom commands by id
    /// (`flash_window_command_list`).
    WindowCommands = 14,
    /// `FlashWindowLayoutRecord`s followed by `FlashWindowLayoutEntryRecord`s before `text_offset`
    /// (`flash_window_layout_list`).
    WindowLayouts = 15,
    /// `FlashDisabledRecord`s, in `[root] disabled` order (`flash_disabled_list`).
    Disabled = 16,
    /// `FlashRootSourceRecord`s, in registry order (`flash_root_sources`).
    RootSources = 17,
    /// `FlashQueryRecord`s of recent root searches, newest first (`flash_query_history`).
    QueryHistory = 18,
    /// One `FlashSnippetRenderRecord` (`flash_snippet_render`).
    SnippetRender = 19,
    /// One `FlashLinkRecord` (`flash_link_parse`).
    Link = 20,
    /// `FlashArgumentRecord`s in first-appearance order (`flash_item_arguments`).
    Arguments = 21,
    /// One `FlashQuicklinkRenderRecord` (`flash_quicklink_render`).
    QuicklinkRender = 22,
    /// `FlashClipWindowRecord`s (`flash_clip_recent_windows`).
    ClipWindows = 23,
    /// One `FlashQrRecord` (`flash_qr_encode`).
    QrCode = 24,
    /// `FlashImportItemRecord`s (`flash_import_preview` / `flash_import_apply`).
    ImportPreview = 25,
    /// One `FlashExportRecord` (`flash_export`).
    Export = 26,
    /// One `FlashAccountRecord` (`flash_account_get`).
    Account = 27,
    /// `FlashPluginReviewRecord`s (`flash_plugin_review`).
    PluginReview = 28,
    /// `FlashPluginSettingRecord`s (`flash_plugin_settings`).
    PluginSettings = 29,
    /// `FlashPluginEntryRecord`s (`flash_plugin_entries`).
    PluginEntries = 30,
    /// One `FlashSyncRecord` (`flash_sync_get`).
    Sync = 31,
    /// `FlashSyncConflictRecord`s (`flash_sync_conflicts`).
    SyncConflicts = 32,
    /// `FlashStoreDetailLine`s (`flash_store_detail`).
    StoreDetail = 33,
    /// `FlashLayoutRecord`s (`flash_block_layout`).
    BlockLayout = 34,
    /// `FlashDocRecord`s (`flash_page_get` for list/detail/reading pages, `flash_plugin_help`).
    PageDocument = 35,
    /// `FlashFormRecord`s (`flash_page_get` for form pages).
    PageForm = 36,
    /// `FlashPageStateRecord`s (`flash_page_state`).
    PageState = 37,
    /// `FlashPluginMenuItemRecord`s (`flash_plugin_menu`).
    PluginMenu = 38,
    /// One `FlashOAuthGrantRecord` (`flash_plugin_oauth_get`).
    PluginOauth = 39,
    /// `FlashCalendarAccountRecord`s (`flash_calendar_accounts`).
    CalendarAccounts = 40,
    /// `FlashCalendarRecord`s (`flash_calendar_list`).
    Calendars = 41,
    /// `FlashCalendarEventRecord`s (`flash_calendar_events`).
    CalendarEvents = 42,
    /// `FlashNoteRecord`s (`flash_notes_list`).
    FlashNotes = 43,
    /// `FlashTaskRecord`s (`flash_tasks_list`).
    FlashTasks = 44,
}

/// `FlashLinkRecord.kind` value for an item confirmation link (`flash://item/<key>`).
pub const FLASH_LINK_KIND_ITEM: u32 = 1;
/// `FlashLinkRecord.kind` value for a search link (`flash://search?...`).
pub const FLASH_LINK_KIND_SEARCH: u32 = 2;

/// One parsed `flash://` link in a `FLASH_LIST_KIND_LINK` block (24 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashLinkRecord {
    /// `FLASH_LINK_KIND_ITEM` or `FLASH_LINK_KIND_SEARCH`.
    pub kind: u32,
    /// `FlashScope` of a search link (`FLASH_SCOPE_ROOT` or `FLASH_SCOPE_FILES`);
    /// `FLASH_SCOPE_ROOT` for an item link.
    pub scope: u32,
    /// Decoded `text` parameter, UTF-8; may be empty.
    pub text: FlashTextRef,
    /// Decoded item key (`plugin:stable-id`) for item links; empty for search links.
    pub item_key: FlashTextRef,
}

/// Flag of a disabled item that does not exist now (`FlashDisabledRecord.flags`).
pub const FLASH_DISABLED_FLAG_MISSING: u32 = 1;
/// Flag of a root source turned off in `[root] sources_off` (`FlashRootSourceRecord.flags`).
pub const FLASH_ROOT_SOURCE_FLAG_OFF: u32 = 1;

/// One disabled item in a `FLASH_LIST_KIND_DISABLED` block (24 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashDisabledRecord {
    /// The item key as `config.toml` lists it, UTF-8.
    pub item_key: FlashTextRef,
    /// The item's title, UTF-8; empty when `FLASH_DISABLED_FLAG_MISSING` is set.
    pub title: FlashTextRef,
    /// A `FlashRecordKind` value; 0 when `FLASH_DISABLED_FLAG_MISSING` is set.
    pub kind: u32,
    /// `FLASH_DISABLED_FLAG_*` bits.
    pub flags: u32,
}

/// One toggleable root source in a `FLASH_LIST_KIND_ROOT_SOURCES` block (24 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashRootSourceRecord {
    /// The source's plugin name (item-key prefix, e.g. `"files"`), UTF-8.
    pub name: FlashTextRef,
    /// The display title for Settings (e.g. `"Files"`), UTF-8.
    pub title: FlashTextRef,
    /// `FLASH_ROOT_SOURCE_FLAG_*` bits.
    pub flags: u32,
    /// Always 0.
    pub reserved: u32,
}

/// One recent root search in a `FLASH_LIST_KIND_QUERY_HISTORY` block (8 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashQueryRecord {
    /// A recent root search, as typed and trimmed, UTF-8.
    pub text: FlashTextRef,
}

/// Flag of a snippet whose keyword conflicts with an older snippet's (`FlashSnippetRecord.flags`):
/// it is listed and searchable, but never expands.
pub const FLASH_SNIPPET_FLAG_DISABLED: u32 = 1;

/// One snippet in a `FLASH_LIST_KIND_SNIPPETS` block.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashSnippetRecord {
    /// Never reused, even after the snippet is removed.
    pub id: i64,
    /// `FLASH_SNIPPET_FLAG_*` bits.
    pub flags: u32,
    /// Always 0; keeps the text refs 8-aligned for a later field.
    pub reserved: u32,
    /// What the user calls it, UTF-8.
    pub name: FlashTextRef,
    /// The typed trigger, UTF-8.
    pub keyword: FlashTextRef,
    /// The expansion text, UTF-8.
    pub text: FlashTextRef,
}

/// The kind of one typed key (`flash_key_typed`). 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashKeyKind {
    /// A Unicode scalar, passed in `ch`.
    Char = 1,
    /// Backspace.
    Backspace = 2,
    /// Return or Enter.
    Enter = 3,
    /// A caret move, a click, IME marked text or any other key that ends a word.
    Other = 4,
}

/// `FlashSnippetRenderRequest.flags` bit: the user's current clipboard is not in history
/// (concealed or transient copy, ignored app, unrecorded kind, recording stopped, no copy since
/// Flash started, or capture still pending at the render deadline). Offset 0 renders empty and
/// `offset=N` reads history entry `N - 1`. Flash's own temporary writes that a restore undoes
/// never change this state; an own write that stays on the clipboard sets it.
pub const FLASH_SNIPPET_RENDER_FLAG_CLIPBOARD_UNRECORDED: u32 = 1;

/// Per-call OS facts for `flash_snippet_render` and `flash_quicklink_render` (48 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashSnippetRenderRequest {
    /// `sizeof(FlashSnippetRenderRequest)` as the caller sees it; must be at least 32.
    pub struct_size: u32,
    /// `FLASH_SNIPPET_RENDER_FLAG_*` bits; unknown bits are `FLASH_STATUS_INVALID_ARGUMENT`.
    pub flags: u32,
    /// Local time minus UTC now, in seconds (`-86399..=86399`).
    pub utc_offset_s: i32,
    /// Must be 0; keeps `date_words` 8-byte aligned.
    pub reserved: u32,
    /// 67 LF-separated locale lines (3 default patterns, 12 wide + 12 abbrev format months,
    /// 12 wide + 12 abbrev standalone months, 7 wide + 7 abbrev weekdays Sunday first, AM, PM);
    /// empty selects built-in English words (`d MMM y`, `HH:mm`, `d MMM y HH:mm`).
    pub date_words: FlashStr,
    /// Optional array of `{argument}` values in `flash_item_arguments` order; read only when
    /// `struct_size >= 48`. May be NULL when `argument_count` is 0.
    pub argument_values: *const FlashStr,
    /// Number of entries in `argument_values` (at most 3). Read only when `struct_size >= 48`.
    pub argument_count: u32,
    /// Must be 0 when `struct_size >= 48`.
    pub reserved2: u32,
}

/// Minimum valid `struct_size` of `FlashSnippetRenderRequest` (V1, without `argument_values`).
pub(crate) const FLASH_SNIPPET_RENDER_REQUEST_V1_SIZE: usize = 32;
/// `struct_size` of `FlashSnippetRenderRequest` with `argument_values`.
pub(crate) const FLASH_SNIPPET_RENDER_REQUEST_V2_SIZE: usize =
    std::mem::size_of::<FlashSnippetRenderRequest>();

/// One rendered snippet in a `FLASH_LIST_KIND_SNIPPET_RENDER` block (16 bytes, align 4).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashSnippetRenderRecord {
    /// The rendered text to insert or copy, UTF-8.
    pub text: FlashTextRef,
    /// Byte offset into `text` where the caret ends; equals `text.len` when no `{cursor}` applies.
    pub cursor_at: u32,
    /// A `FlashExpandMode` value (`TYPE` or `PASTE`) decided from the rendered `text`.
    pub mode: u32,
}

/// What a typed key means for the app. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashDecisionKind {
    /// Nothing to do: almost every key.
    None = 0,
    /// Erase and insert the expansion.
    Expand = 1,
    /// Erase `erase` chars, render `text` off the key thread with `flash_snippet_render`, and
    /// insert the result; `mode` is `FLASH_EXPAND_MODE_NONE` and `cursor_back` is 0.
    ExpandTemplate = 2,
    /// Like `Expand`, then re-insert the kept delimiter character that triggered it.
    ExpandThenKey = 3,
    /// Like `ExpandTemplate`, then re-insert the kept delimiter character that triggered it.
    ExpandTemplateThenKey = 4,
    /// Open the arguments prompt for the snippet whose decimal id is in `text`; on confirm, erase
    /// `erase` chars, render, and insert.
    ExpandArguments = 5,
    /// Like `ExpandArguments`, then re-insert the kept delimiter character that triggered it.
    ExpandArgumentsThenKey = 6,
}

/// How the app inserts an expansion. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashExpandMode {
    /// Only with `FLASH_DECISION_KIND_NONE` and `FLASH_DECISION_KIND_EXPAND_TEMPLATE`.
    None = 0,
    /// By synthetic key presses.
    Type = 1,
    /// By a clipboard paste (the app saves and restores the clipboard).
    Paste = 2,
}

/// The decision `flash_key_typed` writes, whole, for every call. It has no
/// `struct_size`: the core writes it and `cursor_back` is its reserved growth slot.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashKeyDecision {
    /// A `FlashDecisionKind` value.
    pub kind: u32,
    /// Characters (Unicode scalars) to delete before the caret; 0 for NONE.
    pub erase: u32,
    /// Reserved; always 0.
    pub cursor_back: u32,
    /// A `FlashExpandMode` value; NONE for NONE and for `FLASH_DECISION_KIND_EXPAND_TEMPLATE`.
    pub mode: u32,
    /// The text to insert (for `EXPAND`) or the unrendered template (for `EXPAND_TEMPLATE`),
    /// UTF-8, borrowed: valid until the next `flash_key_typed` on this core or `flash_core_free`,
    /// never freed by the app. Empty for NONE.
    pub text: FlashStr,
}

/// One quicklink in a `FLASH_LIST_KIND_QUICKLINKS` block.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashQuicklinkRecord {
    /// Never reused, even after the quicklink is removed.
    pub id: i64,
    /// What the user calls it, UTF-8.
    pub name: FlashTextRef,
    /// The URL with `{query}` placeholders, UTF-8.
    pub url_template: FlashTextRef,
}

/// One alias in a `FLASH_LIST_KIND_ALIASES` block.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashAliasRecord {
    /// The alias as written, UTF-8.
    pub alias: FlashTextRef,
    /// The item it names (`plugin:stable-id`), UTF-8.
    pub item_key: FlashTextRef,
}

/// One hotkey in a `FLASH_LIST_KIND_HOTKEYS` block.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashHotkeyRecord {
    /// The canonical combo, for example `shift+cmd+KeyS`, UTF-8.
    pub combo: FlashTextRef,
    /// The item it runs (`plugin:stable-id`), UTF-8.
    pub item_key: FlashTextRef,
}

const _: () = assert!(std::mem::size_of::<FlashListHeader>() == flash_core::lists::LIST_HEADER_LEN);
const _: () =
    assert!(std::mem::size_of::<FlashQuicklinkRecord>() == flash_core::lists::QUICKLINK_RECORD_LEN);
const _: () =
    assert!(std::mem::size_of::<FlashAliasRecord>() == flash_core::lists::PAIR_RECORD_LEN);
const _: () =
    assert!(std::mem::size_of::<FlashHotkeyRecord>() == flash_core::lists::PAIR_RECORD_LEN);
const _: () = assert!(std::mem::size_of::<FlashClipRecord>() == flash_core::lists::CLIP_RECORD_LEN);
const _: () =
    assert!(std::mem::size_of::<FlashSnippetRecord>() == flash_core::lists::SNIPPET_RECORD_LEN);
const _: () = assert!(FLASH_SNIPPET_FLAG_DISABLED == flash_core::lists::SNIPPET_FLAG_DISABLED);
const _: () = assert!(std::mem::size_of::<FlashKeyDecision>() == 32);
const _: () = assert!(std::mem::align_of::<FlashKeyDecision>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashKeyDecision, text) == 16);
const _: () =
    assert!(std::mem::size_of::<FlashDisabledRecord>() == flash_core::lists::DISABLED_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashDisabledRecord>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashDisabledRecord, item_key) == 0);
const _: () = assert!(std::mem::offset_of!(FlashDisabledRecord, title) == 8);
const _: () = assert!(std::mem::offset_of!(FlashDisabledRecord, kind) == 16);
const _: () = assert!(std::mem::offset_of!(FlashDisabledRecord, flags) == 20);
const _: () = assert!(FLASH_DISABLED_FLAG_MISSING == flash_core::lists::DISABLED_FLAG_MISSING);
const _: () = assert!(
    std::mem::size_of::<FlashRootSourceRecord>() == flash_core::lists::ROOT_SOURCE_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashRootSourceRecord>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashRootSourceRecord, name) == 0);
const _: () = assert!(std::mem::offset_of!(FlashRootSourceRecord, title) == 8);
const _: () = assert!(std::mem::offset_of!(FlashRootSourceRecord, flags) == 16);
const _: () = assert!(std::mem::offset_of!(FlashRootSourceRecord, reserved) == 20);
const _: () = assert!(FLASH_ROOT_SOURCE_FLAG_OFF == flash_core::lists::ROOT_SOURCE_FLAG_OFF);
const _: () =
    assert!(std::mem::size_of::<FlashQueryRecord>() == flash_core::lists::QUERY_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashQueryRecord>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashQueryRecord, text) == 0);
const _: () =
    assert!(FlashListKind::QueryHistory as u32 == flash_core::lists::ListKind::QueryHistory as u32);
const _: () = assert!(
    FLASH_SNIPPET_RENDER_FLAG_CLIPBOARD_UNRECORDED
        == flash_core::plugins::snippets::SNIPPET_RENDER_FLAG_CLIPBOARD_UNRECORDED
);
const _: () = assert!(std::mem::size_of::<FlashSnippetRenderRequest>() == 48);
const _: () = assert!(std::mem::align_of::<FlashSnippetRenderRequest>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashSnippetRenderRequest, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashSnippetRenderRequest, flags) == 4);
const _: () = assert!(std::mem::offset_of!(FlashSnippetRenderRequest, utc_offset_s) == 8);
const _: () = assert!(std::mem::offset_of!(FlashSnippetRenderRequest, reserved) == 12);
const _: () = assert!(std::mem::offset_of!(FlashSnippetRenderRequest, date_words) == 16);
const _: () = assert!(std::mem::offset_of!(FlashSnippetRenderRequest, argument_values) == 32);
const _: () = assert!(std::mem::offset_of!(FlashSnippetRenderRequest, argument_count) == 40);
const _: () = assert!(std::mem::offset_of!(FlashSnippetRenderRequest, reserved2) == 44);
const _: () = assert!(
    std::mem::size_of::<FlashSnippetRenderRecord>() == flash_core::lists::SNIPPET_RENDER_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashSnippetRenderRecord>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashSnippetRenderRecord, text) == 0);
const _: () = assert!(std::mem::offset_of!(FlashSnippetRenderRecord, cursor_at) == 8);
const _: () = assert!(std::mem::offset_of!(FlashSnippetRenderRecord, mode) == 12);
const _: () = assert!(
    FlashListKind::SnippetRender as u32 == flash_core::lists::ListKind::SnippetRender as u32
);
const _: () = assert!(FlashListKind::Link as u32 == flash_core::lists::ListKind::Link as u32);
const _: () = assert!(FLASH_LINK_KIND_ITEM == flash_core::LINK_KIND_ITEM);
const _: () = assert!(FLASH_LINK_KIND_SEARCH == flash_core::LINK_KIND_SEARCH);
const _: () = assert!(std::mem::size_of::<FlashLinkRecord>() == flash_core::lists::LINK_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashLinkRecord>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashLinkRecord, kind) == 0);
const _: () = assert!(std::mem::offset_of!(FlashLinkRecord, scope) == 4);
const _: () = assert!(std::mem::offset_of!(FlashLinkRecord, text) == 8);
const _: () = assert!(std::mem::offset_of!(FlashLinkRecord, item_key) == 16);
const _: () = assert!(FlashListKind::Account as u32 == flash_core::lists::ListKind::Account as u32);
