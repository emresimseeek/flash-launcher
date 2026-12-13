//! List blocks: one allocation the app reads in place, like the result block,
//! for the typed list functions (quicklinks, aliases, hotkeys, one clip, snippets, pins, the
//! commands, one row's actions and the row-action shortcuts).
//!
//! Layout, little-endian: a 24-byte header `{layout_version, item_count, record_size, list_kind,
//! text_offset, total_len}` (all u32), then `item_count` records of `record_size` bytes, then a
//! UTF-8 text area. Text refs are `(u32 offset, u32 len)` relative to `text_offset`; readers stride
//! by `record_size`, so fields can be appended. `total_len` sits at byte 20 as in the result header.

use crate::abi::{
    QUICKLINK_FLAG_OPENS_IN_FLASH, QUICKLINK_FLAG_PREFER_EXISTING_TAB, QUICKLINK_OPENS_IN_FLASH,
};
use crate::cloud::AccountSnapshot;
use crate::error::Error;
use crate::export::ExportedFile;
use crate::import::ImportItem;
use crate::links::ParsedLink;
use crate::plugins::clipboard::{Clip, ClipRecentWindow};
use crate::plugins::commands::Command;
use crate::plugins::quicklinks::Quicklink;
use crate::plugins::quicklinks_link::{QUICKLINK_FLAG_APP_MISSING, RenderedQuicklink};
use crate::plugins::snippets::{ARGUMENT_FLAG_REQUIRED, ArgumentSpec, RenderedSnippet, Snippet};
use crate::plugins::windows::{
    LAYOUT_ENTRY_FLAG_OPENS_APP, WindowCommandEntry, WindowLayout, WindowLength,
};
use crate::qr::QrCode;
use crate::results::{AlignedBytes, push_text_ref};
use crate::root::{DisabledItem, RootSource};
use crate::row_actions::{ComboText, RowAction, RowActionKind, SHORTCUT_KEY_NONE, Shortcut};

/// Version of the list block layout; readers refuse any other value.
pub const LIST_LAYOUT_VERSION: u32 = 1;
/// Bytes in the list header.
pub const LIST_HEADER_LEN: usize = 24;
/// Bytes in a V1 quicklink record: `{id i64, name, url_template}`.
pub const QUICKLINK_RECORD_LEN: usize = 24;
/// Bytes in a V2 quicklink record: `{v1, open_with, tags, flags u32, reserved u32}`.
pub const QUICKLINK_RECORD_V2_LEN: usize = 48;
/// Bytes in an alias or hotkey record: two text refs.
pub const PAIR_RECORD_LEN: usize = 16;
/// Bytes in a clip record: `{copied_at i64, last_used_at i64, kind u32, formats u32, id, text,
/// source_app, image_path, html_path, rtf_path}`.
pub const CLIP_RECORD_LEN: usize = 72;

/// Bytes in a V1 snippet record: `{id i64, flags u32, reserved u32, name, keyword, text}`.
pub const SNIPPET_RECORD_LEN: usize = 40;
/// Bytes in a V2 snippet record: `{v1, tags}`.
pub const SNIPPET_RECORD_V2_LEN: usize = 48;
/// Snippet record flag: its keyword conflicts with an older snippet's, so it never expands.
pub const SNIPPET_FLAG_DISABLED: u32 = 1;
/// Bytes in a disabled-item record: `{item_key, title, kind u32, flags u32}`.
pub const DISABLED_RECORD_LEN: usize = 24;
/// Disabled-item record flag: no such item exists now.
pub const DISABLED_FLAG_MISSING: u32 = 1;
/// Bytes in a root-source record: `{name, title, flags u32, reserved u32}`.
pub const ROOT_SOURCE_RECORD_LEN: usize = 24;
/// Root-source record flag: `[root] sources_off` names this source.
pub const ROOT_SOURCE_FLAG_OFF: u32 = 1;
/// Bytes in a query-history record: one text ref.
pub const QUERY_RECORD_LEN: usize = 8;
/// Bytes in a snippet-render record: `{text FlashTextRef, cursor_at u32, mode u32}`.
pub const SNIPPET_RENDER_RECORD_LEN: usize = 16;
/// Bytes in a parsed-link record: `{kind u32, scope u32, text FlashTextRef, item_key FlashTextRef}`.
pub const LINK_RECORD_LEN: usize = 24;
/// Bytes in an argument record: `{name, default_value, options, flags u32, reserved u32}`.
pub const ARGUMENT_RECORD_LEN: usize = 32;
/// Bytes in a quicklink-render record: `{link, launch, kind u32, reserved u32}`.
pub const QUICKLINK_RENDER_RECORD_LEN: usize = 24;
/// Bytes in a V2 quicklink-render record: `{v1, flags u32, reserved2 u32}`.
pub const QUICKLINK_RENDER_RECORD_V2_LEN: usize = 32;
/// Bytes in a clip-window record: `{within_ms i64, title}`.
pub const CLIP_WINDOW_RECORD_LEN: usize = 16;
/// Bytes in a QR-code record: `{size u32, version u32, modules}`.
pub const QR_RECORD_LEN: usize = 16;
/// Bytes in an import-preview item record: `{kind u32, status u32, 5 text refs}`.
pub const IMPORT_ITEM_RECORD_LEN: usize = 48;
/// Bytes in an export record: `{bytes, file_name}`.
pub const EXPORT_RECORD_LEN: usize = 16;
/// Bytes in an account record (`FlashAccountRecord`).
pub const ACCOUNT_RECORD_LEN: usize = 128;
/// Bytes in a plugin review record: `{part u32, flags u32, label, text}`.
pub const PLUGIN_REVIEW_RECORD_LEN: usize = 24;
/// Bytes in a plugin setting record: `{kind u32, flags u32, 7 text refs}`.
pub const PLUGIN_SETTING_RECORD_LEN: usize = 64;
/// Bytes in a plugin entry record: `{item_key, title, keyword, subtitle}`.
pub const PLUGIN_ENTRY_RECORD_LEN: usize = 32;
/// Bytes in a V2 plugin list record: `{v1 (64), version, author, source}`.
pub const PLUGIN_RECORD_V2_LEN: usize = 88;
/// Bytes in a store detail line record: `{kind u32, flags u32, text FlashTextRef}`.
pub const STORE_DETAIL_LINE_LEN: usize = 16;

/// What a list block holds. 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListKind {
    /// `{id, name, url_template}` records.
    Quicklinks = 1,
    /// `{alias, item_key}` records.
    Aliases = 2,
    /// `{combo, item_key}` records.
    Hotkeys = 3,
    /// One clip record (`flash_clip_get`).
    Clip = 4,
    /// `{id, flags, reserved, name, keyword, text}` records.
    Snippets = 5,
    /// `{item_key}` records, in pin order.
    Pins = 6,
    /// `{item_key, title, icon_key, accessory}` records, in the commands' table order.
    Commands = 7,
    /// `{kind, pick, key, modifiers, flags, title, footer, title_with_app, footer_with_app}`
    /// records, in display order.
    RowActions = 8,
    /// `{key, modifiers, combo}` records, sorted by combo.
    Shortcuts = 9,
    /// `{path, state, reserved}` records, in `[files] roots` order.
    Roots = 10,
    /// `{item_key, title, kind, flags}` records: the fallback entries, shown ones first.
    Fallbacks = 11,
    /// `{state, flags, id, name, keyword, description, folder, icon_path, detail}` records: the
    /// installed plugins in `[plugins] local` order.
    Plugins = 12,
    /// `{id, ends_at_ms, remaining_ms, kind, state, phase, round, flags, 9 text refs, pad}`
    /// records: active timers, pomodoro and keep awake in end order (`flash_timer_list`).
    Timers = 13,
    /// `{item_key, title, icon_key, flags, anchor, width, height, offset_x, offset_y}` records
    /// (`FlashWindowCommandRecordV2` stride).
    WindowCommands = 14,
    /// `{id, item_key, name, others, first_entry, entry_count, reserved}` layout records followed
    /// by `{app, display, flags}` entry records before the text area.
    WindowLayouts = 15,
    /// `{item_key, title, kind, flags}` records, in `[root] disabled` order.
    Disabled = 16,
    /// `{name, title, flags, reserved}` records, in registry order.
    RootSources = 17,
    /// `{text}` records of recent root searches, newest first.
    QueryHistory = 18,
    /// One `{text, cursor_at, mode}` record (`flash_snippet_render`).
    SnippetRender = 19,
    /// One `{kind, scope, text, item_key}` record (`flash_link_parse`).
    Link = 20,
    /// `FlashArgumentRecord`s in argument order (`flash_item_arguments`).
    Arguments = 21,
    /// One `FlashQuicklinkRenderRecord` (`flash_quicklink_render`).
    QuicklinkRender = 22,
    /// `FlashClipWindowRecord`s (`flash_clip_recent_windows`).
    ClipWindows = 23,
    /// One `FlashQrRecord` (`flash_qr_encode`).
    QrCode = 24,
    /// `FlashImportItemRecord`s (`flash_import_preview`).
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
    /// `FlashMenuItemRecord`s (`flash_plugin_menu`).
    PluginMenu = 38,
    /// One `FlashOAuthGrantRecord` (`flash_plugin_oauth_get`).
    PluginOAuth = 39,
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

/// Byte size of one `FlashOAuthGrantRecord` (80 bytes: 32 fixed + six 8-byte text refs).
pub const OAUTH_GRANT_RECORD_LEN: usize = 80;

const TOO_LARGE: Error = Error::InvalidArgument {
    what: "list block larger than 4 GiB",
};

/// Builds one list block.
#[derive(Debug)]
pub(crate) struct ListBuilder {
    kind: ListKind,
    record_size: usize,
    records: Vec<u8>,
    text: Vec<u8>,
    count: u32,
}

impl ListBuilder {
    pub(crate) fn new(kind: ListKind, record_size: usize) -> Self {
        Self {
            kind,
            record_size,
            records: Vec::new(),
            text: Vec::new(),
            count: 0,
        }
    }

    pub(crate) fn push_bytes(&mut self, bytes: &[u8]) {
        self.records.extend_from_slice(bytes);
    }
    pub(crate) fn text(&mut self, s: &str) -> Result<(), Error> {
        let (off, len) =
            push_text_ref(&mut self.text, s.as_bytes(), "list block larger than 4 GiB")?;
        self.records.extend_from_slice(&off.to_le_bytes());
        self.records.extend_from_slice(&len.to_le_bytes());
        Ok(())
    }

    pub(crate) fn u32(&mut self, value: u32) {
        self.records.extend_from_slice(&value.to_le_bytes());
    }
    pub(crate) fn end_record(&mut self) -> Result<(), Error> {
        self.count = self.count.checked_add(1).ok_or(TOO_LARGE)?;
        debug_assert_eq!(self.records.len(), self.count as usize * self.record_size);
        Ok(())
    }

    pub(crate) fn finish(self) -> Result<AlignedBytes, Error> {
        let text_offset = LIST_HEADER_LEN + self.records.len();
        let total = text_offset + self.text.len();
        let record_size = u32::try_from(self.record_size).map_err(|_| TOO_LARGE)?;
        let text_offset = u32::try_from(text_offset).map_err(|_| TOO_LARGE)?;
        let total_u32 = u32::try_from(total).map_err(|_| TOO_LARGE)?;
        let mut header = [0_u8; LIST_HEADER_LEN];
        header[0..4].copy_from_slice(&LIST_LAYOUT_VERSION.to_le_bytes());
        header[4..8].copy_from_slice(&self.count.to_le_bytes());
        header[8..12].copy_from_slice(&record_size.to_le_bytes());
        header[12..16].copy_from_slice(&(self.kind as u32).to_le_bytes());
        header[16..20].copy_from_slice(&text_offset.to_le_bytes());
        header[20..24].copy_from_slice(&total_u32.to_le_bytes());
        Ok(AlignedBytes::from_parts(&[
            &header,
            &self.records,
            &self.text,
        ]))
    }
}

/// The quicklinks as a V2 list block, in the given order.
pub fn quicklinks_block(links: &[Quicklink]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Quicklinks, QUICKLINK_RECORD_V2_LEN);
    for link in links {
        b.records.extend_from_slice(&link.id.to_le_bytes());
        b.text(&link.name)?;
        b.text(&link.url_template)?;
        b.text(&link.open_with)?;
        b.text(&link.tags)?;
        let mut flags = if link.is_app_missing {
            QUICKLINK_FLAG_APP_MISSING
        } else {
            0
        };
        if link.opens_in == crate::abi::QUICKLINK_OPENS_IN_FLASH {
            flags |= crate::abi::QUICKLINK_FLAG_OPENS_IN_FLASH;
        }
        if link.prefer_existing_tab {
            flags |= QUICKLINK_FLAG_PREFER_EXISTING_TAB;
        }
        b.records.extend_from_slice(&flags.to_le_bytes());
        b.records.extend_from_slice(&0_u32.to_le_bytes());
        b.end_record()?;
    }
    b.finish()
}

/// The snippets as a V2 list block, in the given order (id order from [`crate::Core::snippets`]).
pub fn snippets_block(snippets: &[Snippet]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Snippets, SNIPPET_RECORD_V2_LEN);
    for snippet in snippets {
        b.records.extend_from_slice(&snippet.id.to_le_bytes());
        let flags = if snippet.is_disabled {
            SNIPPET_FLAG_DISABLED
        } else {
            0
        };
        b.records.extend_from_slice(&flags.to_le_bytes());
        // Keeps the text refs 8-aligned for a later field.
        b.records.extend_from_slice(&0_u32.to_le_bytes());
        b.text(&snippet.name)?;
        b.text(&snippet.keyword)?;
        b.text(&snippet.text)?;
        b.text(&snippet.tags)?;
        b.end_record()?;
    }
    b.finish()
}

/// Bytes in a pin record: one text ref.
pub const PIN_RECORD_LEN: usize = 8;

/// The pins as a list block, in pin order.
pub fn pins_block(keys: &[String]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Pins, PIN_RECORD_LEN);
    for key in keys {
        b.text(key)?;
        b.end_record()?;
    }
    b.finish()
}

/// Bytes in a command record: four text refs.
pub const COMMAND_RECORD_LEN: usize = 32;
/// Bytes in a row action record: five u32 fields, then four text refs. The first 36 bytes are the
/// record as it was before the front-app templates, so a reader of that size still strides right.
pub const ROW_ACTION_RECORD_LEN: usize = 52;
/// Bytes in a shortcut record: two u32 fields, then one text ref.
pub const SHORTCUT_RECORD_LEN: usize = 16;
/// Bytes in a root record: one text ref, then the state and a reserved u32.
pub const ROOT_RECORD_LEN: usize = 16;

/// The commands as a list block, in table order, under their list titles. The icon key is the
/// stable id, as on the result row.
pub(crate) fn commands_block(commands: &[Command]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Commands, COMMAND_RECORD_LEN);
    let mut key = String::new();
    for command in commands {
        key.clear();
        key.push_str("commands:");
        key.push_str(command.stable_id);
        b.text(&key)?;
        b.text(command.list_title)?;
        b.text(command.stable_id)?;
        b.text(command.accessory)?;
        b.end_record()?;
    }
    b.finish()
}

/// Bytes in a V3 row action record (`FlashRowActionRecordV3`: V2 52B + `action_index` 4B + 5 text refs 40B).
pub const ROW_ACTION_RECORD_V3_LEN: usize = 96;

/// One row's action list as a list block, in display order.
pub fn row_actions_block(actions: &[RowAction]) -> Result<AlignedBytes, Error> {
    let use_v3 = actions.iter().any(|a| a.extra.is_some());
    let rec_len = if use_v3 {
        ROW_ACTION_RECORD_V3_LEN
    } else {
        ROW_ACTION_RECORD_LEN
    };
    let mut b = ListBuilder::new(ListKind::RowActions, rec_len);
    for action in actions {
        let (key, mods) = action
            .shortcut
            .map_or((SHORTCUT_KEY_NONE, 0), |s| (s.key.code(), s.mods));
        let pick = match action.kind {
            RowActionKind::Activate => action.pick as u32,
            _ => 0,
        };
        for field in [action.kind as u32, pick, key, mods, action.flags] {
            b.records.extend_from_slice(&field.to_le_bytes());
        }
        b.text(&action.title)?;
        b.text(&action.footer)?;
        b.text(action.title_with_app)?;
        b.text(action.footer_with_app)?;
        if use_v3 {
            if let Some(extra) = action.extra.as_deref() {
                b.records
                    .extend_from_slice(&extra.action_index.to_le_bytes());
                b.text(&extra.section)?;
                b.text(&extra.icon)?;
                b.text(&extra.confirm_title)?;
                b.text(&extra.confirm_message)?;
                b.text(&extra.confirm_primary)?;
            } else {
                b.records.extend_from_slice(&u32::MAX.to_le_bytes());
                for _ in 0..5 {
                    b.text("")?;
                }
            }
        }
        b.end_record()?;
    }
    b.finish()
}

/// One rendered snippet as a `ListKind::SnippetRender` list block.
pub fn snippet_render_block(rendered: &RenderedSnippet) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::SnippetRender, SNIPPET_RENDER_RECORD_LEN);
    b.text(&rendered.text)?;
    b.records
        .extend_from_slice(&rendered.cursor_at.to_le_bytes());
    b.records
        .extend_from_slice(&(rendered.mode as u32).to_le_bytes());
    b.end_record()?;
    b.finish()
}

/// Shortcuts with their combo text as a list block, in the given order.
pub(crate) fn shortcuts_block(shortcuts: &[(Shortcut, ComboText)]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Shortcuts, SHORTCUT_RECORD_LEN);
    for (shortcut, combo) in shortcuts {
        for field in [shortcut.key.code(), shortcut.mods] {
            b.records.extend_from_slice(&field.to_le_bytes());
        }
        b.text(combo.as_str())?;
        b.end_record()?;
    }
    b.finish()
}

/// The file index roots with their states as a list block, in the given order.
pub fn roots_block(roots: &[crate::IndexRoot]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Roots, ROOT_RECORD_LEN);
    for root in roots {
        b.text(&root.path)?;
        for field in [root.state as u32, 0] {
            b.records.extend_from_slice(&field.to_le_bytes());
        }
        b.end_record()?;
    }
    b.finish()
}

/// Bytes in a fallback record: two text refs, then the record kind and the flags.
pub const FALLBACK_RECORD_LEN: usize = 24;
/// The fallback record flag of an entry `[fallbacks] hidden` keeps out of the rows.
pub const FALLBACK_FLAG_HIDDEN: u32 = 1;

/// Every eligible fallback entry as a list block: the shown ones in shown order, then the hidden
/// ones in default order with [`FALLBACK_FLAG_HIDDEN`].
pub fn fallbacks_block(
    entries: &[crate::plugins::fallbacks::FallbackEntry],
) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Fallbacks, FALLBACK_RECORD_LEN);
    for entry in entries {
        b.text(&entry.item_key)?;
        b.text(&entry.title)?;
        let flags = if entry.hidden {
            FALLBACK_FLAG_HIDDEN
        } else {
            0
        };
        for field in [entry.kind as u32, flags] {
            b.records.extend_from_slice(&field.to_le_bytes());
        }
        b.end_record()?;
    }
    b.finish()
}

/// Bytes of one plugin record: two `u32`s and seven texts.
pub const PLUGIN_RECORD_LEN: usize = 64;
/// Bytes of one timer record: three 8-byte ints, five `u32`s, nine text refs, and 4 bytes padding.
pub const TIMER_RECORD_LEN: usize = 120;

/// Active timers, pomodoro and keep awake as a list block, in end order.
pub fn timers_block(
    items: &[crate::plugins::timers::state::TimerListItem],
) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Timers, TIMER_RECORD_LEN);
    for item in items {
        b.records.extend_from_slice(&item.id.to_le_bytes());
        b.records.extend_from_slice(&item.ends_at_ms.to_le_bytes());
        b.records
            .extend_from_slice(&item.remaining_ms.to_le_bytes());
        for field in [item.kind, item.state, item.phase, item.round, item.flags] {
            b.records.extend_from_slice(&field.to_le_bytes());
        }
        for text in [
            &item.title,
            &item.subtitle,
            &item.short_text,
            &item.icon_key,
            &item.alert_title,
            &item.alert_body,
            &item.primary_verb,
            &item.stop_verb,
            &item.skip_verb,
        ] {
            b.text(text)?;
        }
        // Pad 116 bytes to 8-byte alignment (120 bytes) to match C struct layout.
        b.records.extend_from_slice(&0_u32.to_le_bytes());
        b.end_record()?;
    }
    b.finish()
}

/// Every installed plugin as a V2 list block, in `[plugins] local` order.
pub fn plugins_block(
    entries: &[crate::plugins::external::installed::PluginEntry],
) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Plugins, PLUGIN_RECORD_V2_LEN);
    for entry in entries {
        let flags = crate::lists_plugin::plugin_entry_flags(entry);
        for field in [entry.state as u32, flags] {
            b.records.extend_from_slice(&field.to_le_bytes());
        }
        for text in [
            &entry.id,
            &entry.name,
            &entry.keyword,
            &entry.description,
            &entry.folder,
            &entry.icon_path,
            &entry.detail,
            &entry.version,
            &entry.author,
            &entry.source,
        ] {
            b.text(text)?;
        }
        b.end_record()?;
    }
    b.finish()
}

/// `(first, second)` text pairs as an alias or hotkey list block, in the given order.
pub fn pairs_block(kind: ListKind, pairs: &[(String, String)]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(kind, PAIR_RECORD_LEN);
    for (first, second) in pairs {
        b.text(first)?;
        b.text(second)?;
        b.end_record()?;
    }
    b.finish()
}

/// One clip as a list block of one record. Paths are written as the OS spells them; a
/// path that is not UTF-8 is written empty.
pub fn clip_block(clip: &Clip) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Clip, CLIP_RECORD_LEN);
    b.records.extend_from_slice(&clip.copied_at.to_le_bytes());
    b.records
        .extend_from_slice(&clip.last_used_at.to_le_bytes());
    b.records
        .extend_from_slice(&u32::from(clip.kind as u8).to_le_bytes());
    b.records
        .extend_from_slice(&u32::from(clip.formats).to_le_bytes());
    b.text(&clip.hex)?;
    b.text(&clip.text)?;
    b.text(&clip.source_app)?;
    for path in [&clip.image_path, &clip.html_path, &clip.rtf_path] {
        b.text(
            path.as_deref()
                .and_then(std::path::Path::to_str)
                .unwrap_or(""),
        )?;
    }
    b.end_record()?;
    b.finish()
}

/// Bytes in a `FlashWindowCommandRecordV2` record.
pub const WINDOW_COMMAND_RECORD_V2_LEN: usize = 96;
/// Bytes in a `FlashWindowLayoutRecord` record.
pub const WINDOW_LAYOUT_RECORD_LEN: usize = 40;
/// Bytes in a `FlashWindowLayoutEntryRecord` record.
pub const WINDOW_LAYOUT_ENTRY_RECORD_LEN: usize = 16;

fn push_window_length(records: &mut Vec<u8>, len: Option<WindowLength>) {
    let (value, unit) = match len {
        Some(l) => (l.value, l.unit as u32),
        None => (0.0, 0),
    };
    records.extend_from_slice(&value.to_le_bytes());
    records.extend_from_slice(&unit.to_le_bytes());
    records.extend_from_slice(&0_u32.to_le_bytes());
}

/// Window commands (built-ins then custom) as a `WindowCommands` list block with V2 stride.
pub fn window_commands_block(entries: &[WindowCommandEntry]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::WindowCommands, WINDOW_COMMAND_RECORD_V2_LEN);
    for entry in entries {
        b.text(&entry.item_key)?;
        b.text(&entry.title)?;
        b.text(&entry.icon_key)?;
        b.records.extend_from_slice(&entry.flags.to_le_bytes());
        let anchor = entry.geometry.map_or(0_u32, |g| g.anchor as u32);
        b.records.extend_from_slice(&anchor.to_le_bytes());
        push_window_length(&mut b.records, entry.geometry.map(|g| g.width));
        push_window_length(&mut b.records, entry.geometry.map(|g| g.height));
        push_window_length(&mut b.records, entry.geometry.map(|g| g.offset_x));
        push_window_length(&mut b.records, entry.geometry.map(|g| g.offset_y));
        b.end_record()?;
    }
    b.finish()
}

/// Window layouts as a `WindowLayouts` list block: layout records followed by entry records,
/// followed by the UTF-8 text area.
pub fn window_layouts_block(layouts: &[WindowLayout]) -> Result<AlignedBytes, Error> {
    let mut layout_bytes = Vec::with_capacity(layouts.len() * WINDOW_LAYOUT_RECORD_LEN);
    let total_entries: usize = layouts.iter().map(|l| l.entries.len()).sum();
    let mut entry_bytes = Vec::with_capacity(total_entries * WINDOW_LAYOUT_ENTRY_RECORD_LEN);
    let mut text = Vec::new();
    let mut first_entry: u32 = 0;

    for layout in layouts {
        layout_bytes.extend_from_slice(&layout.id.to_le_bytes());
        let (k_off, k_len) = push_text_ref(
            &mut text,
            layout.item_key.as_bytes(),
            "list block larger than 4 GiB",
        )?;
        layout_bytes.extend_from_slice(&k_off.to_le_bytes());
        layout_bytes.extend_from_slice(&k_len.to_le_bytes());
        let (n_off, n_len) = push_text_ref(
            &mut text,
            layout.name.as_bytes(),
            "list block larger than 4 GiB",
        )?;
        layout_bytes.extend_from_slice(&n_off.to_le_bytes());
        layout_bytes.extend_from_slice(&n_len.to_le_bytes());
        layout_bytes.extend_from_slice(&layout.others.to_le_bytes());
        let entry_count = u32::try_from(layout.entries.len()).map_err(|_| TOO_LARGE)?;
        layout_bytes.extend_from_slice(&first_entry.to_le_bytes());
        layout_bytes.extend_from_slice(&entry_count.to_le_bytes());
        layout_bytes.extend_from_slice(&0_u32.to_le_bytes());
        first_entry = first_entry.checked_add(entry_count).ok_or(TOO_LARGE)?;

        for entry in &layout.entries {
            let (a_off, a_len) = push_text_ref(
                &mut text,
                entry.app.as_bytes(),
                "list block larger than 4 GiB",
            )?;
            entry_bytes.extend_from_slice(&a_off.to_le_bytes());
            entry_bytes.extend_from_slice(&a_len.to_le_bytes());
            entry_bytes.extend_from_slice(&entry.display.to_le_bytes());
            let flags = if entry.opens_app {
                LAYOUT_ENTRY_FLAG_OPENS_APP
            } else {
                0
            };
            entry_bytes.extend_from_slice(&flags.to_le_bytes());
        }
    }

    let item_count = u32::try_from(layouts.len()).map_err(|_| TOO_LARGE)?;
    let record_size = u32::try_from(WINDOW_LAYOUT_RECORD_LEN).map_err(|_| TOO_LARGE)?;
    let text_offset_usize = LIST_HEADER_LEN
        .checked_add(layout_bytes.len())
        .and_then(|n| n.checked_add(entry_bytes.len()))
        .ok_or(TOO_LARGE)?;
    let total_len_usize = text_offset_usize.checked_add(text.len()).ok_or(TOO_LARGE)?;
    let text_offset = u32::try_from(text_offset_usize).map_err(|_| TOO_LARGE)?;
    let total_len = u32::try_from(total_len_usize).map_err(|_| TOO_LARGE)?;

    let mut header = [0_u8; LIST_HEADER_LEN];
    header[0..4].copy_from_slice(&LIST_LAYOUT_VERSION.to_le_bytes());
    header[4..8].copy_from_slice(&item_count.to_le_bytes());
    header[8..12].copy_from_slice(&record_size.to_le_bytes());
    header[12..16].copy_from_slice(&(ListKind::WindowLayouts as u32).to_le_bytes());
    header[16..20].copy_from_slice(&text_offset.to_le_bytes());
    header[20..24].copy_from_slice(&total_len.to_le_bytes());
    Ok(AlignedBytes::from_parts(&[
        &header,
        &layout_bytes,
        &entry_bytes,
        &text,
    ]))
}

/// Builds a `ListKind::Disabled` block of 24-byte disabled-item records, in config order.
pub fn disabled_block(items: &[DisabledItem]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Disabled, DISABLED_RECORD_LEN);
    for item in items {
        b.text(&item.item_key)?;
        b.text(&item.title)?;
        let kind: u32 = item.kind.map_or(0, |k| k as u32);
        let flags: u32 = if item.is_missing {
            DISABLED_FLAG_MISSING
        } else {
            0
        };
        b.records.extend_from_slice(&kind.to_le_bytes());
        b.records.extend_from_slice(&flags.to_le_bytes());
        b.end_record()?;
    }
    b.finish()
}

/// Builds a `ListKind::RootSources` block of 24-byte root-source records, in registry order.
pub fn root_sources_block(sources: &[RootSource]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::RootSources, ROOT_SOURCE_RECORD_LEN);
    for source in sources {
        b.text(source.name)?;
        b.text(source.title)?;
        let flags: u32 = if source.is_off {
            ROOT_SOURCE_FLAG_OFF
        } else {
            0
        };
        b.records.extend_from_slice(&flags.to_le_bytes());
        b.records.extend_from_slice(&0_u32.to_le_bytes());
        b.end_record()?;
    }
    b.finish()
}

/// Builds a `ListKind::QueryHistory` block of 8-byte query records, newest first.
pub fn query_history_block(texts: &[String]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::QueryHistory, QUERY_RECORD_LEN);
    for text in texts {
        b.text(text)?;
        b.end_record()?;
    }
    b.finish()
}

/// Builds a `ListKind::Link` block containing one 24-byte parsed-link record.
pub fn link_block(link: &ParsedLink) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Link, LINK_RECORD_LEN);
    b.records
        .extend_from_slice(&(link.kind as u32).to_le_bytes());
    b.records
        .extend_from_slice(&(link.scope as u32).to_le_bytes());
    b.text(&link.text)?;
    b.text(&link.item_key)?;
    b.end_record()?;
    b.finish()
}

/// Builds a `ListKind::Arguments` block of 32-byte argument records.
pub fn arguments_block(args: &[ArgumentSpec]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Arguments, ARGUMENT_RECORD_LEN);
    for arg in args {
        b.text(&arg.name)?;
        b.text(&arg.default_value)?;
        let opts = arg.options.join("\n");
        b.text(&opts)?;
        let flags = if arg.is_required {
            ARGUMENT_FLAG_REQUIRED
        } else {
            0
        };
        b.records.extend_from_slice(&flags.to_le_bytes());
        b.records.extend_from_slice(&0_u32.to_le_bytes());
        b.end_record()?;
    }
    b.finish()
}

/// Builds a `ListKind::QuicklinkRender` block containing one 32-byte rendered-link record.
pub fn quicklink_render_block(rendered: &RenderedQuicklink) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::QuicklinkRender, QUICKLINK_RENDER_RECORD_V2_LEN);
    b.text(&rendered.link)?;
    b.text(&rendered.launch)?;
    b.records.extend_from_slice(&rendered.kind.to_le_bytes());
    b.records.extend_from_slice(&0_u32.to_le_bytes());
    let mut flags = if rendered.opens_in == QUICKLINK_OPENS_IN_FLASH {
        QUICKLINK_FLAG_OPENS_IN_FLASH
    } else {
        0
    };
    if rendered.prefer_existing_tab {
        flags |= QUICKLINK_FLAG_PREFER_EXISTING_TAB;
    }
    b.records.extend_from_slice(&flags.to_le_bytes());
    b.records.extend_from_slice(&0_u32.to_le_bytes());
    b.end_record()?;
    b.finish()
}

/// Builds a `ListKind::ClipWindows` block of 16-byte recent-delete window records.
pub fn clip_windows_block(windows: &[ClipRecentWindow]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::ClipWindows, CLIP_WINDOW_RECORD_LEN);
    for w in windows {
        b.records.extend_from_slice(&w.within_ms.to_le_bytes());
        b.text(w.title)?;
        b.end_record()?;
    }
    b.finish()
}

/// Builds a `ListKind::QrCode` block containing one 16-byte QR record.
pub fn qr_code_block(qr: &QrCode) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::QrCode, QR_RECORD_LEN);
    b.records.extend_from_slice(&qr.size.to_le_bytes());
    b.records.extend_from_slice(&qr.version.to_le_bytes());
    b.text(&qr.modules)?;
    b.end_record()?;
    b.finish()
}

/// Builds a `ListKind::ImportPreview` block of 48-byte import-item records.
pub fn import_preview_block(items: &[ImportItem]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::ImportPreview, IMPORT_ITEM_RECORD_LEN);
    for item in items {
        b.records
            .extend_from_slice(&u32::from(item.kind as u16).to_le_bytes());
        b.records
            .extend_from_slice(&(item.status as u32).to_le_bytes());
        b.text(&item.name)?;
        b.text(&item.keyword)?;
        b.text(&item.preview)?;
        b.text(&item.link)?;
        b.text(&item.tags)?;
        b.end_record()?;
    }
    b.finish()
}

/// Builds a `ListKind::Export` block containing one 16-byte exported-file record.
pub fn export_block(exported: &ExportedFile) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Export, EXPORT_RECORD_LEN);
    b.text(&exported.bytes)?;
    b.text(&exported.file_name)?;
    b.end_record()?;
    b.finish()
}

/// Serializes one [`AccountSnapshot`] into a `FLASH_LIST_KIND_ACCOUNT` block.
pub fn account_block(snap: &AccountSnapshot) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Account, ACCOUNT_RECORD_LEN);
    b.records
        .extend_from_slice(&(snap.state as u32).to_le_bytes());
    b.records
        .extend_from_slice(&(snap.reason as u32).to_le_bytes());
    b.records.extend_from_slice(&snap.flags.to_le_bytes());
    b.records
        .extend_from_slice(&snap.backup_codes_left.to_le_bytes());
    b.records
        .extend_from_slice(&snap.code_expires_at.to_le_bytes());
    b.records.extend_from_slice(&snap.checked_at.to_le_bytes());
    b.records
        .extend_from_slice(&snap.deletion_purge_at.to_le_bytes());
    b.records
        .extend_from_slice(&snap.recovery_requested_at.to_le_bytes());
    b.records
        .extend_from_slice(&snap.recovery_completes_at.to_le_bytes());
    b.records
        .extend_from_slice(&snap.email_changed_at.to_le_bytes());
    b.records
        .extend_from_slice(&snap.email_revert_until.to_le_bytes());
    b.records.extend_from_slice(&snap.host_status.to_le_bytes());
    b.records.extend_from_slice(&0u32.to_le_bytes());
    b.text(&snap.email)?;
    b.text(&snap.user_code)?;
    b.text(&snap.verification_uri)?;
    b.text(&snap.verification_uri_complete)?;
    b.text(&snap.manage_url)?;
    b.text(&snap.server_origin)?;
    b.count = 1;
    b.finish()
}
