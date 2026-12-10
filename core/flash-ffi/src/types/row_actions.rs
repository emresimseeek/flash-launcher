//! Commands, row actions and row-action shortcut records.

use super::core::FlashTextRef;
use super::lists::FlashListKind;

/// What one entry of a row's action list (Cmd+K on macOS, Ctrl+K on Windows) does. 0 is never
/// sent; append-only. An app skips a record whose kind it does not know, shows no shortcut for a
/// key it does not know and ignores flag bits it does not know, so a newer library never breaks
/// an older app.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashRowActionKind {
    /// Call `flash_activate` with the record's `pick` and perform the `FlashAction` it returns.
    Activate = 1,
    /// `flash_pin_set` with the row's item key at `UINT32_MAX`.
    Pin = 2,
    /// `flash_pin_remove` with the row's item key.
    Unpin = 3,
    /// `flash_suggestion_hide` with the row's item key.
    HideSuggestion = 4,
    /// Move the pin past the nearest pin above that the empty window shows.
    MoveUp = 5,
    /// Move the pin past the nearest pin below that the empty window shows.
    MoveDown = 6,
    /// Open the item's entry on the settings page for aliases and hotkeys.
    AddAlias = 7,
    /// Open the same page at the item's hotkey recorder.
    SetHotkey = 8,
    /// Open the quicklink on the quicklinks settings page.
    EditQuicklink = 9,
    /// Copy the row's title.
    CopyName = 10,
    /// `flash_clip_delete` with the id from the row's item key (`clipboard:<id>`); never an
    /// activation, which would count as a use.
    DeleteClip = 11,
    /// Drop the release-notes row; the app keeps that state.
    DismissWhatsNew = 12,
    /// Show the system's preview of the file at the row's icon key (its absolute path); nothing
    /// crosses the bridge, since a preview is not a use.
    QuickLook = 13,
    /// Copy the row's icon key (its absolute path) as plain text.
    CopyPath = 14,
    /// Ask every running instance of the row's app (item key `apps:<id>`) to quit normally.
    QuitApp = 15,
    /// End every running instance of the row's app at once; unsaved work is lost.
    ForceQuitApp = 16,
    /// Hide every running instance of the row's app, or, on a window row, the app instance that
    /// owns that window.
    HideApp = 17,
    /// Ask every running instance of the row's app to quit and reopen it once all have ended.
    RestartApp = 18,
    /// Copy the app's file (`reveal_path` sent by the app) as plain text.
    CopyAppPath = 19,
    /// Copy the row's app id (the item key after `apps:`, bundle id on macOS) as plain text.
    CopyAppId = 20,
    /// Open the bundle's `Contents` folder in the file manager (macOS).
    ShowPackageContents = 21,
    /// Open the row's app elevated; the system asks for consent (Windows).
    RunAsAdmin = 22,
    /// Move the app bundle to the Trash (macOS) or remove/open installed apps (Windows).
    UninstallApp = 23,
    /// List the apps that can open the row's file and open it with the one picked.
    OpenWith = 24,
    /// Move the row's file or folder to the Trash (Recycle Bin).
    MoveToTrash = 25,
    /// Open a terminal window at the row's folder.
    OpenInTerminal = 26,
    /// Copy the row's file or folder beside itself.
    Duplicate = 27,
    /// Show the system's share picker for the row's item.
    Share = 28,
    /// Add the row's item path to `[files] exclude`.
    ExcludeFromIndex = 29,
    /// Call `flash_clip_set_pinned` with the id from `clipboard:<id>` and `pinned = 1`.
    PinClip = 30,
    /// Call `flash_clip_set_pinned` with the id from `clipboard:<id>` and `pinned = 0`.
    UnpinClip = 31,
    /// Call `flash_program_cancel` with the row's item key to stop its running program.
    StopProgram = 32,
    /// Call `flash_item_disable` with the row's item key to hide it from root search and home.
    DisableItem = 33,
    /// Call `flash_ranking_forget` with the row's item key to reset its learned ranking.
    ResetRanking = 34,
    /// Minimize the row's open window (the token after `open_windows:`).
    MinimizeWindow = 35,
    /// Press the row's open window's full-screen button (macOS): enter full screen, or exit when
    /// `FLASH_OPEN_WINDOW_FLAG_FULL_SCREEN` is set.
    FullScreenWindow = 36,
    /// Maximize the row's open window (Windows).
    MaximizeWindow = 37,
    /// Ask the row's open window to close; its app may prompt to save.
    CloseWindow = 38,
    /// Call `flash_link_for` with the row's item key and copy the resulting `flash://` link as
    /// plain text. Listed only with `FLASH_CONFIG_FLAG_LINK_ENTRIES`.
    CopyLink = 39,
    /// Call `flash_calc_history_delete` with the row's item key (`calc_history:history:<hex>`).
    DeleteCalcEntry = 40,
    /// Open `FLASH_SCOPE_CALCULATOR` with an empty search field.
    ShowCalcHistory = 41,
    /// Open the Quicklink editor pre-filled with the file or folder's path and name.
    SaveAsQuicklink = 42,
    /// Open the inline rename field for the selected clipboard entry.
    RenameClip = 43,
    /// Open the editable text view for the selected text clip.
    EditClip = 44,
    /// Open the Snippet editor pre-filled with the selected text clip.
    SaveAsSnippet = 45,
    /// Open the Delete Entries sub-list of recent time windows (`flash_clip_recent_windows`).
    DeleteRecentClips = 46,
    /// Decode QR codes in the selected image clip and copy the joined payload text.
    CopyQrText = 47,
    /// Open the Paste as sub-list using the following `FLASH_ROW_ACTION_FLAG_IN_SUBLIST` entries.
    PasteAs = 48,
    /// Show the selected text clip's content as a QR code (`flash_qr_encode`).
    ShowQrCode = 49,
    /// Open Settings at the page of the plugin the row's item key names.
    ConfigurePlugin = 50,
    /// macOS: opens Finder's info window for the row's item (every item of a file-selection
    /// summary row) and brings Finder forward; Windows: opens the item's Properties.
    ShowInfo = 51,
    /// Toggle the plugin's menu-bar / tray item on or off via `flash_plugin_menu_set_enabled`.
    ToggleMenuBar = 52,
    /// Adds the row's page, with its title, to the browser's Reading List.
    AddToReadingList = 53,
    /// Skips that player to the next track.
    NextTrack = 54,
    /// Returns that player to the previous track.
    PreviousTrack = 55,
    /// Marks the track as a favorite, or with `FLASH_TRACK_FLAG_FAVORITED` removes it.
    FavoriteTrack = 56,
    /// Brings the player forward, revealing the track when supported.
    ShowTrackInApp = 57,
    /// Copy the row's `icon_key` URL, or the web panel's current address, as plain text.
    CopyUrl = 58,
    /// Navigates the web panel back one history entry.
    WebBack = 59,
    /// Navigates the web panel forward one history entry.
    WebForward = 60,
    /// Reloads the web panel's current page.
    WebReload = 61,
    /// Opens the web panel's current page (or a web history row's URL) in the system's default
    /// browser.
    OpenInBrowser = 62,
    /// Removes the selected web history entry through `flash_web_history_delete`.
    DeleteWebPage = 63,
    /// Opens the native Edit Event / Edit This Event form for a calendar event row.
    CalendarEditEvent = 64,
    /// Opens the native Edit All Events form for a recurring calendar event row.
    CalendarEditAll = 65,
    /// Deletes a calendar event (or opens the 1-step Cancel Meeting confirmation for meetings).
    CalendarDeleteEvent = 66,
    /// Deletes an entire recurring calendar series (or opens Cancel All Meetings confirmation).
    CalendarDeleteAll = 67,
    /// Accepts a received calendar meeting invitation.
    CalendarRespondAccept = 68,
    /// Tentatively accepts ("Maybe") a received calendar meeting invitation.
    CalendarRespondTentative = 69,
    /// Declines a received calendar meeting invitation.
    CalendarRespondDecline = 70,
}

/// The key of a shortcut (`FlashRowActionRecord.key`): one of these, or 65-90 for the letter keys
/// A-Z by their upper-case ASCII code. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashShortcutKey {
    /// No shortcut; `modifiers` is then 0.
    None = 0,
    /// Return or Enter.
    Enter = 1,
    /// Backspace (Delete on a Mac keyboard).
    Backspace = 2,
    /// The up arrow.
    ArrowUp = 3,
    /// The down arrow.
    ArrowDown = 4,
    /// The left arrow.
    ArrowLeft = 5,
    /// The right arrow.
    ArrowRight = 6,
    /// Left square bracket (`[`).
    BracketLeft = 7,
    /// Right square bracket (`]`).
    BracketRight = 8,
    /// Tab key (`api >= 1.12`).
    Tab = 9,
    /// Space bar (`api >= 1.12`).
    Space = 10,
}

/// Base `FlashRowActionRecord.key` code for function keys `F1..=F12` (`112..=123`).
pub const FLASH_SHORTCUT_KEY_F1: u32 = 112;

/// `FlashRowActionRecord.modifiers` bit: the platform's command key, Command on macOS and Ctrl on
/// Windows, so one table serves both.
pub const FLASH_SHORTCUT_MOD_PRIMARY: u32 = 1;
/// `FlashRowActionRecord.modifiers` bit: Shift.
pub const FLASH_SHORTCUT_MOD_SHIFT: u32 = 2;
/// `FlashRowActionRecord.modifiers` bit: Option on macOS, Alt on Windows.
pub const FLASH_SHORTCUT_MOD_ALT: u32 = 4;
/// `FlashRowActionRecord.modifiers` bit: the Control key on macOS; never set on Windows, where
/// Ctrl is `FLASH_SHORTCUT_MOD_PRIMARY`.
pub const FLASH_SHORTCUT_MOD_CONTROL: u32 = 8;
/// `FlashRowActionRecord.flags` bit: the app may put the name of the app in front into the title
/// and the footer ("Paste to <app>"). The name never crosses the bridge.
pub const FLASH_ROW_ACTION_FLAG_NAMES_FRONT_APP: u32 = 1;
/// `FlashRowActionRecord.flags` bit: the entry removes user data that cannot be brought back;
/// the app draws its title in the danger colour (the selected colour when selected). Older apps
/// ignore it.
pub const FLASH_ROW_ACTION_FLAG_DESTRUCTIVE: u32 = 2;
/// `FlashRowActionRecord.flags` bit: the entry acts on the row's app while it runs. Show the
/// entry, and answer its shortcut, only while at least one instance runs; drop it if unknown.
pub const FLASH_ROW_ACTION_FLAG_WHILE_RUNNING: u32 = 4;
/// `FlashRowActionRecord.flags` bit: Option-Return on macOS runs this entry; at most one entry of
/// a list carries it. The entry keeps its own shortcut. Set only with
/// `FLASH_CONFIG_FLAG_TERTIARY_KEY`.
pub const FLASH_ROW_ACTION_FLAG_TERTIARY: u32 = 8;
/// `FlashRowActionRecord.flags` bit: this entry belongs inside the preceding sub-list parent
/// (such as `FLASH_ROW_ACTION_KIND_PASTE_AS`) and is not shown at the top level of the action
/// popover.
pub const FLASH_ROW_ACTION_FLAG_IN_SUBLIST: u32 = 16;

/// One built-in command in a `FLASH_LIST_KIND_COMMANDS` block; readers stride by `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashCommandRecord {
    /// `commands:<stable id>`, UTF-8.
    pub item_key: FlashTextRef,
    /// The title for a list of commands on this OS, UTF-8.
    pub title: FlashTextRef,
    /// The icon key, the stable id as on the command's result row, UTF-8.
    pub icon_key: FlashTextRef,
    /// The right-side hint, UTF-8; may be empty.
    pub accessory: FlashTextRef,
}

/// One entry in a `FLASH_LIST_KIND_ROW_ACTIONS` block; readers stride by `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashRowActionRecord {
    /// A `FlashRowActionKind` value.
    pub kind: u32,
    /// The `FlashPick` an `ACTIVATE` entry activates with; 0 for every other kind.
    pub pick: u32,
    /// A `FlashShortcutKey` value or 65-90 for A-Z; 0 when the entry has no shortcut.
    pub key: u32,
    /// `FLASH_SHORTCUT_MOD_*` bits; 0 when `key` is 0.
    pub modifiers: u32,
    /// `FLASH_ROW_ACTION_FLAG_*` bits.
    pub flags: u32,
    /// The list's name for the entry, UTF-8.
    pub title: FlashTextRef,
    /// The footer's words for it, UTF-8; empty when the footer does not name it. The first
    /// `ACTIVATE` entry of each pick with footer words is what the footer shows for that pick.
    pub footer: FlashTextRef,
}

/// A `FLASH_LIST_KIND_ROW_ACTIONS` entry with the front-app templates, 52 bytes; blocks carry
/// `record_size = sizeof(FlashRowActionRecordV2)`, so a reader of the first 36 bytes still strides
/// right and sees exactly the fields it knows.
///
/// For an entry with `FLASH_ROW_ACTION_FLAG_NAMES_FRONT_APP`, `title` and `footer` stay the words
/// without a name ("Paste"). An app that knows the front app's name and reads a non-empty
/// template replaces the one `{app}` in it with the name, verbatim and in one pass (a name that
/// itself holds `{app}` is never expanded again); in every other case it shows `title` and
/// `footer`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashRowActionRecordV2 {
    /// The record as before, unchanged.
    pub v1: FlashRowActionRecord,
    /// With `FLASH_ROW_ACTION_FLAG_NAMES_FRONT_APP`: the title with `{app}` exactly once where the
    /// name goes ("Paste to {app}"), UTF-8; empty otherwise.
    pub title_with_app: FlashTextRef,
    /// The same for the footer; empty when the footer names nothing or the flag is clear.
    pub footer_with_app: FlashTextRef,
}

/// A `FLASH_LIST_KIND_ROW_ACTIONS` entry with M6 rich UI metadata (96 bytes, align 4); blocks
/// carry `record_size = sizeof(FlashRowActionRecordV3)` only when at least one action uses rich UI
/// metadata or exceeds the 8-pick limit, so V1/V2 readers stride cleanly.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashRowActionRecordV3 {
    /// The V2 record prefix (52 bytes), unchanged.
    pub v2: FlashRowActionRecordV2,
    /// 0-based plugin action index (`0..20`) passed to `flash_activate_plugin_action`.
    pub action_index: u32,
    /// Optional section heading in the Actions panel, UTF-8; empty when ungrouped.
    pub section: FlashTextRef,
    /// Optional semantic token icon name, UTF-8; empty when omitted.
    pub icon: FlashTextRef,
    /// Optional confirmation heading, UTF-8; non-empty requires user confirmation before running.
    pub confirm_title: FlashTextRef,
    /// Optional confirmation detail message, UTF-8; empty when omitted.
    pub confirm_message: FlashTextRef,
    /// Optional confirmation button label, UTF-8; empty defaults to the action title.
    pub confirm_primary: FlashTextRef,
}

/// One row-action shortcut in a `FLASH_LIST_KIND_SHORTCUTS` block; readers stride by
/// `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashShortcutRecord {
    /// A `FlashShortcutKey` value or 65-90 for A-Z.
    pub key: u32,
    /// `FLASH_SHORTCUT_MOD_*` bits; never 0.
    pub modifiers: u32,
    /// The same shortcut in this OS's hotkey grammar, UTF-8: modifiers in the order ctrl, alt,
    /// shift, cmd, the primary modifier spelled `cmd` on macOS and `ctrl` on Windows
    /// ("shift+cmd+KeyP" on macOS, "ctrl+shift+KeyP" on Windows), byte-equal to what
    /// `flash_hotkey_set` stores for those keys.
    pub combo: FlashTextRef,
}

const _: () = assert!(
    std::mem::size_of::<FlashRowActionRecordV2>() == flash_core::lists::ROW_ACTION_RECORD_LEN
);
const _: () = assert!(std::mem::align_of::<FlashRowActionRecordV2>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashRowActionRecordV2, v1) == 0);
const _: () = assert!(std::mem::offset_of!(FlashRowActionRecordV2, title_with_app) == 36);
const _: () = assert!(std::mem::offset_of!(FlashRowActionRecordV2, footer_with_app) == 44);
const _: () = assert!(
    std::mem::size_of::<FlashRowActionRecordV3>() == flash_core::lists::ROW_ACTION_RECORD_V3_LEN
);
const _: () = assert!(std::mem::align_of::<FlashRowActionRecordV3>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashRowActionRecordV3, v2) == 0);
const _: () = assert!(std::mem::offset_of!(FlashRowActionRecordV3, action_index) == 52);
const _: () = assert!(std::mem::offset_of!(FlashRowActionRecordV3, section) == 56);
const _: () = assert!(std::mem::offset_of!(FlashRowActionRecordV3, confirm_primary) == 88);
const _: () =
    assert!(std::mem::size_of::<FlashShortcutRecord>() == flash_core::lists::SHORTCUT_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashShortcutRecord>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashShortcutRecord, modifiers) == 4);
const _: () = assert!(std::mem::offset_of!(FlashShortcutRecord, combo) == 8);
const _: () =
    assert!(FlashListKind::Shortcuts as u32 == flash_core::lists::ListKind::Shortcuts as u32);
const _: () = assert!(
    FLASH_ROW_ACTION_FLAG_DESTRUCTIVE == flash_core::row_actions::ROW_ACTION_FLAG_DESTRUCTIVE
);
const _: () = assert!(
    FLASH_ROW_ACTION_FLAG_WHILE_RUNNING == flash_core::row_actions::ROW_ACTION_FLAG_WHILE_RUNNING
);
const _: () =
    assert!(FLASH_ROW_ACTION_FLAG_TERTIARY == flash_core::row_actions::ROW_ACTION_FLAG_TERTIARY);
const _: () = assert!(FLASH_SHORTCUT_MOD_CONTROL == flash_core::row_actions::SHORTCUT_MOD_CONTROL);
const _: () = assert!(
    FlashRowActionKind::QuitApp as u32 == flash_core::row_actions::RowActionKind::QuitApp as u32
);
const _: () = assert!(
    FlashRowActionKind::UninstallApp as u32
        == flash_core::row_actions::RowActionKind::UninstallApp as u32
);
const _: () = assert!(
    FlashRowActionKind::OpenWith as u32 == flash_core::row_actions::RowActionKind::OpenWith as u32
);
const _: () = assert!(
    FlashRowActionKind::ExcludeFromIndex as u32
        == flash_core::row_actions::RowActionKind::ExcludeFromIndex as u32
);
const _: () = assert!(
    FlashRowActionKind::PinClip as u32 == flash_core::row_actions::RowActionKind::PinClip as u32
);
const _: () = assert!(
    FlashRowActionKind::UnpinClip as u32
        == flash_core::row_actions::RowActionKind::UnpinClip as u32
);
const _: () = assert!(
    FlashRowActionKind::StopProgram as u32
        == flash_core::row_actions::RowActionKind::StopProgram as u32
);

const _: () =
    assert!(std::mem::size_of::<FlashCommandRecord>() == flash_core::lists::COMMAND_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashCommandRecord>() == 4);
const _: () = assert!(std::mem::size_of::<FlashRowActionRecord>() == 36);
const _: () = assert!(std::mem::align_of::<FlashRowActionRecord>() == 4);
const _: () = assert!(std::mem::offset_of!(FlashRowActionRecord, title) == 20);
const _: () = assert!(std::mem::offset_of!(FlashRowActionRecord, footer) == 28);
const _: () =
    assert!(FlashListKind::Commands as u32 == flash_core::lists::ListKind::Commands as u32);
const _: () =
    assert!(FlashListKind::RowActions as u32 == flash_core::lists::ListKind::RowActions as u32);
const _: () = assert!(
    FlashRowActionKind::Activate as u32 == flash_core::row_actions::RowActionKind::Activate as u32
);
const _: () = assert!(
    FlashRowActionKind::DismissWhatsNew as u32
        == flash_core::row_actions::RowActionKind::DismissWhatsNew as u32
);
const _: () = assert!(
    FlashRowActionKind::QuickLook as u32
        == flash_core::row_actions::RowActionKind::QuickLook as u32
);
const _: () = assert!(
    FlashRowActionKind::CopyPath as u32 == flash_core::row_actions::RowActionKind::CopyPath as u32
);
const _: () = assert!(FlashShortcutKey::None as u32 == flash_core::row_actions::SHORTCUT_KEY_NONE);
const _: () =
    assert!(FlashShortcutKey::Enter as u32 == flash_core::row_actions::ShortcutKey::Enter.code());
const _: () = assert!(
    FlashShortcutKey::Backspace as u32 == flash_core::row_actions::ShortcutKey::Backspace.code()
);
const _: () = assert!(
    FlashShortcutKey::ArrowUp as u32 == flash_core::row_actions::ShortcutKey::ArrowUp.code()
);
const _: () = assert!(
    FlashShortcutKey::ArrowDown as u32 == flash_core::row_actions::ShortcutKey::ArrowDown.code()
);
const _: () = assert!(FLASH_SHORTCUT_MOD_PRIMARY == flash_core::row_actions::SHORTCUT_MOD_PRIMARY);
const _: () = assert!(FLASH_SHORTCUT_MOD_SHIFT == flash_core::row_actions::SHORTCUT_MOD_SHIFT);
const _: () = assert!(FLASH_SHORTCUT_MOD_ALT == flash_core::row_actions::SHORTCUT_MOD_ALT);
const _: () = assert!(
    FLASH_ROW_ACTION_FLAG_NAMES_FRONT_APP
        == flash_core::row_actions::ROW_ACTION_FLAG_NAMES_FRONT_APP
);
const _: () =
    assert!(FlashRowActionKind::Pin as u32 == flash_core::row_actions::RowActionKind::Pin as u32);
const _: () = assert!(
    FlashRowActionKind::Unpin as u32 == flash_core::row_actions::RowActionKind::Unpin as u32
);
const _: () = assert!(
    FlashRowActionKind::HideSuggestion as u32
        == flash_core::row_actions::RowActionKind::HideSuggestion as u32
);
const _: () = assert!(
    FlashRowActionKind::MoveUp as u32 == flash_core::row_actions::RowActionKind::MoveUp as u32
);
const _: () = assert!(
    FlashRowActionKind::MoveDown as u32 == flash_core::row_actions::RowActionKind::MoveDown as u32
);
const _: () = assert!(
    FlashRowActionKind::AddAlias as u32 == flash_core::row_actions::RowActionKind::AddAlias as u32
);
const _: () = assert!(
    FlashRowActionKind::SetHotkey as u32
        == flash_core::row_actions::RowActionKind::SetHotkey as u32
);
const _: () = assert!(
    FlashRowActionKind::EditQuicklink as u32
        == flash_core::row_actions::RowActionKind::EditQuicklink as u32
);
const _: () = assert!(
    FlashRowActionKind::CopyName as u32 == flash_core::row_actions::RowActionKind::CopyName as u32
);
const _: () = assert!(
    FlashRowActionKind::DeleteClip as u32
        == flash_core::row_actions::RowActionKind::DeleteClip as u32
);
const _: () = assert!(
    FlashRowActionKind::AddToReadingList as u32
        == flash_core::row_actions::RowActionKind::AddToReadingList as u32
);
const _: () = assert!(
    FlashRowActionKind::NextTrack as u32
        == flash_core::row_actions::RowActionKind::NextTrack as u32
);
const _: () = assert!(
    FlashRowActionKind::PreviousTrack as u32
        == flash_core::row_actions::RowActionKind::PreviousTrack as u32
);
const _: () = assert!(
    FlashRowActionKind::FavoriteTrack as u32
        == flash_core::row_actions::RowActionKind::FavoriteTrack as u32
);
const _: () = assert!(
    FlashRowActionKind::ShowTrackInApp as u32
        == flash_core::row_actions::RowActionKind::ShowTrackInApp as u32
);
