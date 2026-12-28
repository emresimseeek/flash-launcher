//! What a row offers in the action list (⌘K on macOS, Ctrl+K on Windows) and what the footer
//! names for Enter and for the alternate pick. Both apps read these lists from the core, so the
//! table exists once: each plugin writes its own entries, and the core adds the entries that
//! depend on where the row sits (pins, suggestions, the pinned section's moves).
//!
//! The built-in tables are const data with `'static` texts, so their lists cost one `Vec` per
//! call; only a plugin row's action titles are owned, one `String` each.

use std::borrow::Cow;

use crate::abi::Pick;

/// What one entry of a row's action list does. 0 is never sent; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowActionKind {
    /// Activates the row with the entry's pick; the app performs the action that comes back.
    Activate = 1,
    /// Pins the row's item at the end of the pin list.
    Pin = 2,
    /// Unpins the row's item.
    Unpin = 3,
    /// Never suggests the row's item again.
    HideSuggestion = 4,
    /// Moves the pin past the nearest shown pin above.
    MoveUp = 5,
    /// Moves the pin past the nearest shown pin below.
    MoveDown = 6,
    /// Opens the item's entry on the settings page for aliases and hotkeys.
    AddAlias = 7,
    /// Opens the same page at the hotkey recorder.
    SetHotkey = 8,
    /// Opens the quicklink on the quicklinks settings page.
    EditQuicklink = 9,
    /// Copies the row's title.
    CopyName = 10,
    /// Deletes the clip; never an activation, which would count as a use and move it up.
    DeleteClip = 11,
    /// Drops the release-notes row; the app owns that state.
    DismissWhatsNew = 12,
    /// Shows the system's preview of the file; the app owns the preview window, and a preview is
    /// not a use, so it never reaches the core.
    QuickLook = 13,
    /// Copies the row's full path as plain text.
    CopyPath = 14,
    /// Asks every running instance of the row's app to quit normally.
    QuitApp = 15,
    /// Ends every running instance of the row's app at once; unsaved work is lost.
    ForceQuitApp = 16,
    /// Hides every running instance of the row's app.
    HideApp = 17,
    /// Asks every running instance of the row's app to quit and opens it again once all exit.
    RestartApp = 18,
    /// Copies the app's file (`reveal_path`) as plain text.
    CopyAppPath = 19,
    /// Copies the row's app id (the item key after `apps:`).
    CopyAppId = 20,
    /// Opens the bundle's `Contents` folder in the file manager (macOS).
    ShowPackageContents = 21,
    /// Opens the row's app elevated; the system asks for consent (Windows).
    RunAsAdmin = 22,
    /// Moves the app bundle to the Trash (macOS) or removes/opens installed apps (Windows).
    UninstallApp = 23,
    /// Lists the apps that can open the row's item and opens it with the one picked.
    OpenWith = 24,
    /// Moves the row's item to the Trash (Recycle Bin).
    MoveToTrash = 25,
    /// Opens a terminal window at the row's folder.
    OpenInTerminal = 26,
    /// Copies the row's item beside itself.
    Duplicate = 27,
    /// Shows the system's share picker for the row's item.
    Share = 28,
    /// Adds the row's item path to `[files] exclude`.
    ExcludeFromIndex = 29,
    /// Pins the clip to the top of clipboard history.
    PinClip = 30,
    /// Unpins the clip.
    UnpinClip = 31,
    /// Stops a running program for the row's item key through `flash_program_cancel`.
    StopProgram = 32,
    /// Disables the row's item through `flash_item_disable` so it leaves root search and home.
    DisableItem = 33,
    /// Resets the learned ranking of the row's item through `flash_ranking_forget`.
    ResetRanking = 34,
    /// Minimizes the row's open window (token after `open_windows:`).
    MinimizeWindow = 35,
    /// Presses the row's open window's full-screen button (macOS).
    FullScreenWindow = 36,
    /// Maximizes the row's open window (Windows).
    MaximizeWindow = 37,
    /// Asks the row's open window to close; its app may prompt to save.
    CloseWindow = 38,
    /// Copies a `flash://item/...` link for the row's item through `flash_link_for`.
    CopyLink = 39,
    /// Deletes the calculator history entry through `flash_calc_history_delete`.
    DeleteCalcEntry = 40,
    /// Opens the Calculator History scope with an empty search field.
    ShowCalcHistory = 41,
    /// Opens the quicklink editor pre-filled from a file, folder, or browser tab row.
    SaveAsQuicklink = 42,
    /// Opens an inline rename field for the selected clipboard entry.
    RenameClip = 43,
    /// Opens an inline text editor to edit the clip's text before pasting or copying.
    EditClip = 44,
    /// Opens the snippet editor pre-filled from a text clip.
    SaveAsSnippet = 45,
    /// Opens the delete-recent-entries sub-list for clipboard history.
    DeleteRecentClips = 46,
    /// Decodes QR codes in an image clip and copies their text.
    CopyQrText = 47,
    /// Opens the Paste as sub-list of this row's `IN_SUBLIST` entries.
    PasteAs = 48,
    /// Shows a QR code for a text clip.
    ShowQrCode = 49,
    /// Opens Settings at the page of the plugin named by the row's item key.
    ConfigurePlugin = 50,
    /// macOS: opens Finder's info window for the row's item (every item of a file-selection
    /// summary row) and brings Finder forward; Windows: opens the item's Properties.
    ShowInfo = 51,
    /// Toggles the plugin's menu-bar / tray item on or off via `flash_plugin_menu_set_enabled`.
    ToggleMenuBar = 52,
    /// Adds the row's browser page, with its title, to the browser's Reading List.
    AddToReadingList = 53,
    /// Skips the track's player to the next track.
    NextTrack = 54,
    /// Returns the track's player to the previous track.
    PreviousTrack = 55,
    /// Marks the track as a favorite, or removes it from favorites when already favorited.
    FavoriteTrack = 56,
    /// Brings the track's player forward, revealing the track when supported.
    ShowTrackInApp = 57,
    /// Copies the row's `icon_key` URL, or the web panel's current address, as plain text.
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

/// The key of a shortcut. Letter keys carry their upper-case ASCII letter, which is also their
/// ABI number (65-90), so the numbers 1-4 can never collide with a letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShortcutKey {
    /// Return or Enter.
    Enter,
    /// Backspace (Delete on a Mac keyboard).
    Backspace,
    /// The up arrow.
    ArrowUp,
    /// The down arrow.
    ArrowDown,
    /// The left arrow.
    ArrowLeft,
    /// The right arrow.
    ArrowRight,
    /// Left square bracket (`[`).
    BracketLeft,
    /// Right square bracket (`]`).
    BracketRight,
    /// Tab key.
    Tab,
    /// Space bar.
    Space,
    /// A digit key, `b'0'..=b'9'`.
    Digit(u8),
    /// A function key, `1..=12` (`F1`..`F12`).
    Function(u8),
    /// A letter key, `b'A'..=b'Z'`.
    Letter(u8),
}

/// ABI number of "no shortcut".
pub const SHORTCUT_KEY_NONE: u32 = 0;
/// ABI number of [`ShortcutKey::Enter`].
pub const SHORTCUT_KEY_ENTER: u32 = 1;
/// ABI number of [`ShortcutKey::Backspace`].
pub const SHORTCUT_KEY_BACKSPACE: u32 = 2;
/// ABI number of [`ShortcutKey::ArrowUp`].
pub const SHORTCUT_KEY_ARROW_UP: u32 = 3;
/// ABI number of [`ShortcutKey::ArrowDown`].
pub const SHORTCUT_KEY_ARROW_DOWN: u32 = 4;
/// ABI number of [`ShortcutKey::ArrowLeft`].
pub const SHORTCUT_KEY_ARROW_LEFT: u32 = 5;
/// ABI number of [`ShortcutKey::ArrowRight`].
pub const SHORTCUT_KEY_ARROW_RIGHT: u32 = 6;
/// ABI number of [`ShortcutKey::BracketLeft`].
pub const SHORTCUT_KEY_BRACKET_LEFT: u32 = 7;
/// ABI number of [`ShortcutKey::BracketRight`].
pub const SHORTCUT_KEY_BRACKET_RIGHT: u32 = 8;
/// ABI number of [`ShortcutKey::Tab`].
pub const SHORTCUT_KEY_TAB: u32 = 9;
/// ABI number of [`ShortcutKey::Space`].
pub const SHORTCUT_KEY_SPACE: u32 = 10;
/// Base ABI number of `F1` (`112..=123` for `F1..=F12`).
pub const SHORTCUT_KEY_F1: u32 = 112;

impl ShortcutKey {
    /// Its ABI number.
    #[must_use]
    pub const fn code(self) -> u32 {
        match self {
            ShortcutKey::Enter => SHORTCUT_KEY_ENTER,
            ShortcutKey::Backspace => SHORTCUT_KEY_BACKSPACE,
            ShortcutKey::ArrowUp => SHORTCUT_KEY_ARROW_UP,
            ShortcutKey::ArrowDown => SHORTCUT_KEY_ARROW_DOWN,
            ShortcutKey::ArrowLeft => SHORTCUT_KEY_ARROW_LEFT,
            ShortcutKey::ArrowRight => SHORTCUT_KEY_ARROW_RIGHT,
            ShortcutKey::BracketLeft => SHORTCUT_KEY_BRACKET_LEFT,
            ShortcutKey::BracketRight => SHORTCUT_KEY_BRACKET_RIGHT,
            ShortcutKey::Tab => SHORTCUT_KEY_TAB,
            ShortcutKey::Space => SHORTCUT_KEY_SPACE,
            ShortcutKey::Digit(digit) => digit as u32,
            ShortcutKey::Function(n) => SHORTCUT_KEY_F1 + (n.saturating_sub(1) as u32),
            ShortcutKey::Letter(letter) => letter as u32,
        }
    }

    /// Its W3C `KeyboardEvent.code`, the hotkey grammar's key name; a letter is `Key` and its
    /// upper-case letter, which [`ComboText`] appends.
    #[must_use]
    pub const fn grammar_name(self) -> &'static str {
        match self {
            ShortcutKey::Enter => "Enter",
            ShortcutKey::Backspace => "Backspace",
            ShortcutKey::ArrowUp => "ArrowUp",
            ShortcutKey::ArrowDown => "ArrowDown",
            ShortcutKey::ArrowLeft => "ArrowLeft",
            ShortcutKey::ArrowRight => "ArrowRight",
            ShortcutKey::BracketLeft => "BracketLeft",
            ShortcutKey::BracketRight => "BracketRight",
            ShortcutKey::Tab => "Tab",
            ShortcutKey::Space => "Space",
            ShortcutKey::Digit(_) => "Digit",
            ShortcutKey::Function(1) => "F1",
            ShortcutKey::Function(2) => "F2",
            ShortcutKey::Function(3) => "F3",
            ShortcutKey::Function(4) => "F4",
            ShortcutKey::Function(5) => "F5",
            ShortcutKey::Function(6) => "F6",
            ShortcutKey::Function(7) => "F7",
            ShortcutKey::Function(8) => "F8",
            ShortcutKey::Function(9) => "F9",
            ShortcutKey::Function(10) => "F10",
            ShortcutKey::Function(11) => "F11",
            ShortcutKey::Function(_) => "F12",
            ShortcutKey::Letter(_) => "Key",
        }
    }
}

/// Which system's hotkey grammar a combo is spelled for: the primary modifier is `cmd` on macOS
/// and `ctrl` on Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutOs {
    /// macOS: primary is Command.
    Mac,
    /// Windows: primary is Ctrl.
    Windows,
}

/// The system this build runs on.
#[cfg(not(target_os = "windows"))]
pub const THIS_OS: ShortcutOs = ShortcutOs::Mac;
/// The system this build runs on.
#[cfg(target_os = "windows")]
pub const THIS_OS: ShortcutOs = ShortcutOs::Windows;

/// Room for the longest combo a row-action shortcut can spell: "ctrl+alt+shift+cmd+ArrowDown" is
/// 28 bytes.
const COMBO_CAP: usize = 32;

/// A shortcut as hotkey grammar text, held inline so a list of them is one allocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ComboText {
    bytes: [u8; COMBO_CAP],
    len: usize,
}

impl ComboText {
    const fn push(mut self, text: &str) -> ComboText {
        let text = text.as_bytes();
        let mut i = 0;
        while i < text.len() {
            self.bytes[self.len] = text[i];
            self.len += 1;
            i += 1;
        }
        self
    }

    /// The text; every byte written is ASCII.
    #[must_use]
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

/// Entry flag: the app may put the front app's name into the title and the footer. The name
/// stays in the app; it never reaches the core.
pub const ROW_ACTION_FLAG_NAMES_FRONT_APP: u32 = 1;
/// Entry flag: the entry removes user data that Flash cannot bring back, so the apps draw its
/// title in the danger colour.
pub const ROW_ACTION_FLAG_DESTRUCTIVE: u32 = 2;
/// Entry flag: the entry acts on the row's app while it runs; show and answer its shortcut only
/// while at least one instance runs.
pub const ROW_ACTION_FLAG_WHILE_RUNNING: u32 = 4;
/// Entry flag: Option-Return on macOS runs this entry; at most one entry of a list carries it.
/// The entry keeps its own shortcut.
pub const ROW_ACTION_FLAG_TERTIARY: u32 = 8;
/// Entry flag: drawn only inside the sub-list opened by a `PasteAs` entry, never in the main list.
pub const ROW_ACTION_FLAG_IN_SUBLIST: u32 = 16;
/// Where a template names the front app; it appears exactly once in each template.
pub const FRONT_APP_PLACEHOLDER: &str = "{app}";

/// The platform's command key: Command on macOS, Ctrl on Windows. Naming the role rather than a
/// physical key lets one table serve both systems.
pub const SHORTCUT_MOD_PRIMARY: u32 = 1;
/// Shift.
pub const SHORTCUT_MOD_SHIFT: u32 = 2;
/// Option on macOS, Alt on Windows.
pub const SHORTCUT_MOD_ALT: u32 = 4;
/// The Control key on macOS; never set in a Windows table, where Ctrl is `SHORTCUT_MOD_PRIMARY`.
pub const SHORTCUT_MOD_CONTROL: u32 = 8;

/// A key with its modifiers (`SHORTCUT_MOD_*` bits).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Shortcut {
    /// The key.
    pub key: ShortcutKey,
    /// `SHORTCUT_MOD_*` bits.
    pub mods: u32,
}

impl Shortcut {
    /// The key alone.
    #[must_use]
    pub const fn bare(key: ShortcutKey) -> Shortcut {
        Shortcut { key, mods: 0 }
    }

    /// The key with the primary modifier and `extra` bits.
    #[must_use]
    pub const fn primary(key: ShortcutKey, extra: u32) -> Shortcut {
        Shortcut {
            key,
            mods: SHORTCUT_MOD_PRIMARY | extra,
        }
    }

    /// The key with the macOS Control modifier and `extra` bits.
    #[must_use]
    pub const fn control(key: ShortcutKey, extra: u32) -> Shortcut {
        Shortcut {
            key,
            mods: SHORTCUT_MOD_CONTROL | extra,
        }
    }

    /// This shortcut in `os`'s hotkey grammar, its modifiers in the grammar's fixed order (ctrl,
    /// alt, shift, cmd), so it is byte-equal to what the hotkey store keeps for the same keys.
    #[must_use]
    pub const fn combo(self, os: ShortcutOs) -> ComboText {
        let mut text = ComboText {
            bytes: [0; COMBO_CAP],
            len: 0,
        };
        let primary = self.mods & SHORTCUT_MOD_PRIMARY != 0;
        let control = self.mods & SHORTCUT_MOD_CONTROL != 0;
        if (primary && matches!(os, ShortcutOs::Windows))
            || (control && matches!(os, ShortcutOs::Mac))
        {
            text = text.push("ctrl+");
        }
        if self.mods & SHORTCUT_MOD_ALT != 0 {
            text = text.push("alt+");
        }
        if self.mods & SHORTCUT_MOD_SHIFT != 0 {
            text = text.push("shift+");
        }
        if primary && matches!(os, ShortcutOs::Mac) {
            text = text.push("cmd+");
        }
        text = text.push(self.key.grammar_name());
        match self.key {
            ShortcutKey::Letter(ch) | ShortcutKey::Digit(ch) => {
                text.bytes[text.len] = ch;
                text.len += 1;
            }
            _ => {}
        }
        text
    }
}

/// Parses a plugin-declared shortcut string (e.g. `"cmd+shift+d"`, `"ctrl+alt+1"`, `"f5"`),
/// returning `None` if invalid or colliding with Flash's reserved launcher shortcuts
/// (`⌘K`, `⌘,`, `⌘1..9`, `⌘P`, `⌘⇧P`, bare `Enter`/`Tab`/`Backspace`/`Space`).
#[must_use]
pub fn parse_plugin_shortcut(raw: &str) -> Option<Shortcut> {
    let mut mods = 0u32;
    let mut key: Option<ShortcutKey> = None;
    for part in raw.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "cmd" | "command" | "primary" | "meta" | "super" => mods |= SHORTCUT_MOD_PRIMARY,
            "ctrl" | "control" => {
                if cfg!(target_os = "macos") {
                    mods |= SHORTCUT_MOD_CONTROL;
                } else {
                    mods |= SHORTCUT_MOD_PRIMARY;
                }
            }
            "shift" => mods |= SHORTCUT_MOD_SHIFT,
            "alt" | "opt" | "option" => mods |= SHORTCUT_MOD_ALT,
            _ => {
                if key.is_some() {
                    return None;
                }
                key = Some(parse_shortcut_key(&lower)?);
            }
        }
    }
    let key = key?;
    if is_reserved_plugin_shortcut(key, mods) {
        return None;
    }
    Some(Shortcut { key, mods })
}

fn parse_shortcut_key(lower: &str) -> Option<ShortcutKey> {
    match lower {
        "enter" | "return" => Some(ShortcutKey::Enter),
        "backspace" | "delete" => Some(ShortcutKey::Backspace),
        "arrowup" | "up" => Some(ShortcutKey::ArrowUp),
        "arrowdown" | "down" => Some(ShortcutKey::ArrowDown),
        "arrowleft" | "left" => Some(ShortcutKey::ArrowLeft),
        "arrowright" | "right" => Some(ShortcutKey::ArrowRight),
        "[" | "bracketleft" => Some(ShortcutKey::BracketLeft),
        "]" | "bracketright" => Some(ShortcutKey::BracketRight),
        "tab" => Some(ShortcutKey::Tab),
        "space" => Some(ShortcutKey::Space),
        s if s.len() == 1 => {
            let b = s.as_bytes()[0];
            if b.is_ascii_alphabetic() {
                Some(ShortcutKey::Letter(b.to_ascii_uppercase()))
            } else if b.is_ascii_digit() {
                Some(ShortcutKey::Digit(b))
            } else {
                None
            }
        }
        s if s.starts_with('f') => {
            let n = s[1..].parse::<u8>().ok()?;
            (1..=12).contains(&n).then_some(ShortcutKey::Function(n))
        }
        _ => None,
    }
}

fn is_reserved_plugin_shortcut(key: ShortcutKey, mods: u32) -> bool {
    if mods == 0 {
        return !matches!(key, ShortcutKey::Function(_));
    }
    let primary_only = mods == SHORTCUT_MOD_PRIMARY;
    let primary_shift = mods == (SHORTCUT_MOD_PRIMARY | SHORTCUT_MOD_SHIFT);
    match key {
        ShortcutKey::Letter(b'K' | b'P' | b'Q' | b'W' | b'H' | b'C' | b'V' | b'X' | b'A')
        | ShortcutKey::Digit(b'1'..=b'9')
        | ShortcutKey::Enter
            if primary_only =>
        {
            true
        }
        ShortcutKey::Letter(b'P' | b'H') if primary_shift => true,
        _ => false,
    }
}

/// Optional rich UI metadata carried by plugin row/page actions (`api >= 1.12`).
/// Boxed on [`RowAction`] so built-in rows allocate zero heap memory (`extra: None`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RowActionExtra {
    /// 0-based action index in the plugin row's actions list (`0..20`), used by `activate_plugin_action`.
    pub action_index: u32,
    /// Optional section heading in the Actions panel.
    pub section: Cow<'static, str>,
    /// Optional semantic token icon name.
    pub icon: Cow<'static, str>,
    /// Optional confirmation heading.
    pub confirm_title: Cow<'static, str>,
    /// Optional confirmation message.
    pub confirm_message: Cow<'static, str>,
    /// Optional confirmation primary button label.
    pub confirm_primary: Cow<'static, str>,
}

/// One entry of a row's action list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowAction {
    /// What it does.
    pub kind: RowActionKind,
    /// The pick an [`RowActionKind::Activate`] entry activates with; `Primary` for every other
    /// kind, which the bridge sends as 0.
    pub pick: Pick,
    /// Its shortcut, if it has one.
    pub shortcut: Option<Shortcut>,
    /// `ROW_ACTION_FLAG_*` bits.
    pub flags: u32,
    /// The list's name for it.
    pub title: Cow<'static, str>,
    /// The footer's words for it; empty when the footer does not name it.
    pub footer: Cow<'static, str>,
    /// With [`ROW_ACTION_FLAG_NAMES_FRONT_APP`]: the title with [`FRONT_APP_PLACEHOLDER`] where
    /// the front app's name goes; empty otherwise.
    pub title_with_app: &'static str,
    /// The same for the footer; empty when the footer names nothing.
    pub footer_with_app: &'static str,
    /// Optional plugin rich UI metadata (`api >= 1.12`); always `None` for built-in rows.
    pub extra: Option<Box<RowActionExtra>>,
}

impl RowAction {
    /// An entry that activates the row with `pick`.
    #[must_use]
    pub const fn activate(
        pick: Pick,
        shortcut: Shortcut,
        title: &'static str,
        footer: &'static str,
    ) -> RowAction {
        RowAction {
            kind: RowActionKind::Activate,
            pick,
            shortcut: Some(shortcut),
            flags: 0,
            title: Cow::Borrowed(title),
            footer: Cow::Borrowed(footer),
            title_with_app: "",
            footer_with_app: "",
            extra: None,
        }
    }

    /// An entry that activates the row with `pick` and no keyboard shortcut.
    #[must_use]
    pub const fn activate_unkeyed(
        pick: Pick,
        title: &'static str,
        footer: &'static str,
    ) -> RowAction {
        RowAction {
            kind: RowActionKind::Activate,
            pick,
            shortcut: None,
            flags: 0,
            title: Cow::Borrowed(title),
            footer: Cow::Borrowed(footer),
            title_with_app: "",
            footer_with_app: "",
            extra: None,
        }
    }

    /// An entry that does something other than activate, with no footer words.
    #[must_use]
    pub const fn other(
        kind: RowActionKind,
        shortcut: Option<Shortcut>,
        title: &'static str,
    ) -> RowAction {
        RowAction {
            kind,
            pick: Pick::Primary,
            shortcut,
            flags: 0,
            title: Cow::Borrowed(title),
            footer: Cow::Borrowed(""),
            title_with_app: "",
            footer_with_app: "",
            extra: None,
        }
    }

    /// The same entry with `flags` set.
    #[must_use]
    pub const fn with_flags(mut self, flags: u32) -> RowAction {
        self.flags = flags;
        self
    }

    /// The same entry with `flag` added to its existing flags.
    #[must_use]
    pub const fn with_flag(mut self, flag: u32) -> RowAction {
        self.flags |= flag;
        self
    }

    /// The same entry naming the front app: the flag and both templates. `title` and `footer`
    /// stay the words an app shows when it knows no name, which is all an older app reads.
    #[must_use]
    pub const fn names_front_app(mut self, title: &'static str, footer: &'static str) -> RowAction {
        self.flags |= ROW_ACTION_FLAG_NAMES_FRONT_APP;
        self.title_with_app = title;
        self.footer_with_app = footer;
        self
    }
}

/// One line of a plugin's action table: a fixed entry, or a marker the core expands from facts
/// only it has at call time (the pin list, the row's section).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionSpec {
    /// This entry as it stands.
    Fixed(RowAction),
    /// Pin, or Unpin when the item is pinned now.
    PinToggle,
    /// Remove from Suggestions, only for a row in the suggested section.
    HideIfSuggested,
}

/// Pushes every shortcut `table` can list into `out`: a marker's entries both ways, since which
/// one a row gets is only known at call time.
pub fn shortcuts_of(table: &[ActionSpec], out: &mut Vec<Shortcut>) {
    for spec in table {
        match spec {
            ActionSpec::Fixed(action) => out.extend(action.shortcut),
            ActionSpec::PinToggle => out.extend(PIN.shortcut.into_iter().chain(UNPIN.shortcut)),
            ActionSpec::HideIfSuggested => out.extend(HIDE_SUGGESTION.shortcut),
        }
    }
}

/// The shortcuts of entries a plugin pushes one by one.
pub fn shortcuts_of_actions(actions: &[RowAction], out: &mut Vec<Shortcut>) {
    out.extend(actions.iter().filter_map(|a| a.shortcut));
}

/// The entries [`ActionsOut::finish`] adds to a pinned row, whatever its plugin.
pub(crate) const PINNED_MOVES: [RowAction; 2] = [MOVE_UP, MOVE_DOWN];

/// Where the row sits in the block it came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowPlace {
    /// A search block.
    Search,
    /// The empty window's own rows (the release notes, the cold-start settings row).
    Flash,
    /// The empty window's pinned rows.
    Pinned,
    /// The empty window's suggested rows.
    Suggested,
    /// The empty window's own commands that fill it up after the suggestions.
    Commands,
}

/// Most entries one list holds: the longest built-in list, a pinned running app on macOS with
/// app actions enabled, has 16 entries; 20 leaves room for one more group without a bridge change.
pub const MAX_ROW_ACTIONS: usize = 20;

pub(crate) const PIN: RowAction = RowAction::other(
    RowActionKind::Pin,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'P'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Pin",
);
pub(crate) const UNPIN: RowAction = RowAction::other(
    RowActionKind::Unpin,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'P'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Unpin",
);
pub(crate) const HIDE_SUGGESTION: RowAction = RowAction::other(
    RowActionKind::HideSuggestion,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'H'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Remove from Suggestions",
);
pub(crate) const MOVE_UP: RowAction = RowAction::other(
    RowActionKind::MoveUp,
    Some(Shortcut::primary(ShortcutKey::ArrowUp, SHORTCUT_MOD_ALT)),
    "Move Up",
);
pub(crate) const MOVE_DOWN: RowAction = RowAction::other(
    RowActionKind::MoveDown,
    Some(Shortcut::primary(ShortcutKey::ArrowDown, SHORTCUT_MOD_ALT)),
    "Move Down",
);
pub(crate) const ADD_ALIAS: RowAction =
    RowAction::other(RowActionKind::AddAlias, None, "Add Alias\u{2026}");
pub(crate) const SET_HOTKEY: RowAction =
    RowAction::other(RowActionKind::SetHotkey, None, "Set Hotkey\u{2026}");
pub(crate) const COPY_NAME: RowAction = RowAction::other(
    RowActionKind::CopyName,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'C'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Copy Name",
);
pub(crate) const DISABLE_ITEM: RowAction =
    RowAction::other(RowActionKind::DisableItem, None, "Disable");
pub(crate) const RESET_RANKING: RowAction =
    RowAction::other(RowActionKind::ResetRanking, None, "Reset Ranking");
pub(crate) const COPY_LINK: RowAction =
    RowAction::other(RowActionKind::CopyLink, None, "Copy Link");
pub(crate) const ENTER: Shortcut = Shortcut::bare(ShortcutKey::Enter);
pub(crate) const PRIMARY_ENTER: Shortcut = Shortcut::primary(ShortcutKey::Enter, 0);

/// The list a plugin writes for one row. The core opens it with the facts of the row, so the
/// markers expand as they are written and the whole list lives in one `Vec`.
#[derive(Debug)]
pub struct ActionsOut {
    place: RowPlace,
    is_pinned: bool,
    actions: Vec<RowAction>,
}

impl ActionsOut {
    /// An empty list for a row at `place` whose item is pinned now or not.
    #[must_use]
    pub fn new(place: RowPlace, is_pinned: bool) -> ActionsOut {
        ActionsOut {
            place,
            is_pinned,
            actions: Vec::with_capacity(MAX_ROW_ACTIONS),
        }
    }

    /// Appends a fixed entry.
    pub fn push(&mut self, action: RowAction) {
        self.actions.push(action);
    }

    /// Appends Pin, or Unpin when the item is pinned now.
    pub fn pin_toggle(&mut self) {
        self.push(if self.is_pinned { UNPIN } else { PIN });
    }

    /// Appends Remove from Suggestions when the row sits in the suggested section.
    pub fn hide_if_suggested(&mut self) {
        if self.place == RowPlace::Suggested {
            self.push(HIDE_SUGGESTION);
        }
    }

    /// Appends every line of `table` in order.
    pub fn extend(&mut self, table: &[ActionSpec]) {
        for spec in table {
            match spec {
                ActionSpec::Fixed(action) => self.push(action.clone()),
                ActionSpec::PinToggle => self.pin_toggle(),
                ActionSpec::HideIfSuggested => self.hide_if_suggested(),
            }
        }
    }

    /// Appends every line of `table` in order, adapting macOS-only action labels on Linux.
    pub fn extend_for_os(&mut self, table: &[ActionSpec]) {
        #[cfg(target_os = "linux")]
        for spec in table {
            match spec {
                ActionSpec::Fixed(action) => self.push(adapt_action_for_linux(action.clone())),
                ActionSpec::PinToggle => self.pin_toggle(),
                ActionSpec::HideIfSuggested => self.hide_if_suggested(),
            }
        }
        #[cfg(not(target_os = "linux"))]
        self.extend(table);
    }

    /// The finished list: a row in the pinned section can always move, whatever its plugin.
    #[must_use]
    pub fn finish(self) -> Vec<RowAction> {
        self.finish_with(RowActionFinish::default())
    }

    /// The finished list with optional root controls (`Disable` and `Reset Ranking`) and optional
    /// tertiary-key marking applied.
    #[must_use]
    pub fn finish_with(mut self, options: RowActionFinish) -> Vec<RowAction> {
        if !options.tertiary_key {
            for action in &mut self.actions {
                action.flags &= !ROW_ACTION_FLAG_TERTIARY;
            }
        }
        if options.row_controls && self.place != RowPlace::Flash {
            if options.disable_able {
                self.actions.push(DISABLE_ITEM);
            }
            if options.learns {
                self.actions.push(RESET_RANKING);
            }
        }
        if options.link_entries && options.linkable {
            self.actions.push(COPY_LINK);
        }
        if self.place == RowPlace::Pinned {
            self.actions.extend(PINNED_MOVES);
        }
        self.actions
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn adapt_action_for_linux(mut action: RowAction) -> RowAction {
    let map = |s: &str| match s {
        "Show in Finder" => Some("Show in File Manager"),
        "Quick Look" => Some("Preview"),
        _ => None,
    };
    if let Cow::Borrowed(t) = action.title
        && let Some(next) = map(t)
    {
        action.title = Cow::Borrowed(next);
    }
    if let Cow::Borrowed(f) = action.footer
        && let Some(next) = map(f)
    {
        action.footer = Cow::Borrowed(next);
    }
    action
}

/// Core-level options applied when finishing a row's action list.
#[derive(Debug, Clone, Copy, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool mirrors one independent core opt-in or per-row fact"
)]
pub struct RowActionFinish {
    /// Core opted into `Disable` and `Reset Ranking` entries.
    pub row_controls: bool,
    /// The row's item key may be disabled.
    pub disable_able: bool,
    /// The row's plugin learns ranking.
    pub learns: bool,
    /// Core opted into preserving `ROW_ACTION_FLAG_TERTIARY`.
    pub tertiary_key: bool,
    /// Core opted into `Copy Link` entries on linkable rows.
    pub link_entries: bool,
    /// The row's item key is linkable.
    pub linkable: bool,
}

/// A built-in entry's text as the `'static` string it is; tests compare tables through it, and
/// it fails when a built-in text became owned, which would cost an allocation per list.
#[cfg(test)]
#[expect(clippy::ptr_arg, reason = "the check is whether the text is borrowed")]
pub(crate) fn static_text(text: &Cow<'static, str>) -> &'static str {
    match text {
        Cow::Borrowed(text) => text,
        Cow::Owned(_) => panic!("a built-in action text is owned"),
    }
}

/// The entry a plugin that says nothing about its rows offers: open it.
pub(crate) const DEFAULT_ACTIONS: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    "Open",
    "Open",
))];
