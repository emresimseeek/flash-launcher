//! Search requests, actions, app records and clipboard types.

use super::core::FlashTextRef;
use super::status::{FlashBytes, FlashStr};

/// One `flash_search` request.
///
/// `struct_size` must be at least `sizeof(FlashSearchRequest)` of this header version; fields are
/// only appended, and a larger size from a newer app is accepted.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashSearchRequest {
    /// `sizeof(FlashSearchRequest)` as the app sees it.
    pub struct_size: u32,
    /// The typed text, UTF-8, at most 1024 bytes, or 16384 bytes in a plugin scope or dynamic
    /// plugin page whose newest reply for that command asked for multiline input (see
    /// `flash_search`); longer text is cut. Whitespace only is the empty query.
    pub text: FlashStr,
    /// A `FlashScope` value.
    pub scope: u32,
    /// Rows wanted; 0 means 50, above 50 is invalid. With `FLASH_CONFIG_FLAG_FALLBACKS`, a root
    /// block at offset 0 can hold up to `limit` + 12 rows: the fallback rows count toward no limit.
    pub limit: u32,
    /// Rows to skip; `offset + limit` must stay at or below 500.
    pub offset: u32,
    /// With `FLASH_SCOPE_PLUGIN` only: the id of the installed plugin to search, UTF-8 and
    /// non-empty. Read only when `struct_size` is at least 56; ignored in every other scope.
    pub plugin: FlashStr,
    /// `FLASH_CLIP_KINDS_*` bits: the clip kinds a `FLASH_SCOPE_CLIPBOARD` search returns; 0 is
    /// every kind. Read only when `struct_size >= 64`; ignored outside `FLASH_SCOPE_CLIPBOARD`;
    /// an unknown bit is `FLASH_STATUS_INVALID_ARGUMENT`.
    pub clip_kinds: u32,
    /// Must be 0 when `struct_size >= 64`; reserved for future fields.
    pub reserved: u32,
    /// Optional single tag filter for `FLASH_SCOPE_SNIPPETS` and `FLASH_SCOPE_QUICKLINKS`, UTF-8;
    /// empty means no filter. Read only when `struct_size >= 80`; ignored in every other scope.
    pub tag: FlashStr,
    /// Optional selected header filter dropdown value for `FLASH_SCOPE_PLUGIN` /
    /// `FLASH_SCOPE_PLUGIN_PAGE`, UTF-8; read only when `struct_size >= 112`.
    pub filter: FlashStr,
    /// Optional pagination cursor for `FLASH_SCOPE_PLUGIN` / `FLASH_SCOPE_PLUGIN_PAGE`, UTF-8;
    /// read only when `struct_size >= 112`.
    pub cursor: FlashStr,
}

/// `FlashSearchRequest.clip_kinds` bit: plain text clips.
pub const FLASH_CLIP_KINDS_TEXT: u32 = 1;
/// `FlashSearchRequest.clip_kinds` bit: image clips.
pub const FLASH_CLIP_KINDS_IMAGE: u32 = 2;
/// `FlashSearchRequest.clip_kinds` bit: file-list clips.
pub const FLASH_CLIP_KINDS_FILES: u32 = 4;

/// The first `FlashSearchRequest` (40 bytes): the prefix every request is read through, so a
/// request from an older app is never read past its end.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct FlashSearchRequestV1 {
    pub(crate) struct_size: u32,
    pub(crate) text: FlashStr,
    pub(crate) scope: u32,
    pub(crate) limit: u32,
    pub(crate) offset: u32,
}

/// One installed application as the app found it.
///
/// Arrays of records are passed with a `record_size` stride, so fields can be appended later.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashAppRecord {
    /// Bundle id on macOS, AUMID on Windows; non-empty and unique in one call.
    pub stable_id: FlashStr,
    /// Display name; non-empty.
    pub name: FlashStr,
    /// Other names the app is found by (localized names, the exe name); may be NULL when `alt_count` is 0.
    pub alt_names: *const FlashStr,
    /// Number of entries at `alt_names`, at most 32.
    pub alt_count: usize,
    /// What the app opens: a path on macOS, an AUMID on Windows; non-empty.
    pub launch: FlashStr,
    /// Key of the icon in the app's own cache; may be empty.
    pub icon_key: FlashStr,
    /// Modification time in Unix milliseconds.
    pub modified_ms: i64,
}

/// What the app does for a picked row. `arg` is owned by the app and freed with
/// `flash_string_free`; it is `{NULL, 0}` when empty.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashAction {
    /// A `FlashActionKind` value.
    pub kind: u32,
    /// The action's text argument, UTF-8.
    pub arg: FlashStr,
}

/// Kinds of `FlashAction`. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashActionKind {
    /// Nothing to do.
    None = 0,
    /// Open an application; `arg` is its launch value.
    OpenApp = 1,
    /// Open a file; `arg` is its path.
    OpenFile = 2,
    /// Open a URL; `arg` is the URL. The URL may name a settings page (`x-apple.systempreferences:`,
    /// `ms-settings:`).
    OpenUrl = 3,
    /// Copy `arg` to the clipboard.
    CopyText = 4,
    /// Paste `arg` into the frontmost app: a snippet's or a plugin row's text.
    PasteText = 5,
    /// Run a system command named by `arg`: `lock`, `sleep`, `empty_trash`, `restart`, `shut_down`,
    /// `log_out`, `screen_saver`, `sleep_displays`, `eject_all`, `wifi_on`, `wifi_off`, or
    /// `wifi_toggle`.
    System = 6,
    /// Show a sub-list inside flash named by `arg`; `"clipboard"` is `FLASH_SCOPE_CLIPBOARD`;
    /// `"files"` is `FLASH_SCOPE_FILES`; `"text"` is `FLASH_SCOPE_TEXT` (the app reads the
    /// selection, sets the text input, and opens the scope); `"calculator"` is
    /// `FLASH_SCOPE_CALCULATOR`; `"packages"` is `FLASH_SCOPE_PACKAGES`.
    ShowList = 7,
    /// Paste clipboard item `arg` (its 64-char hex id) with all its formats; read it with
    /// `flash_clip_get`.
    PasteClip = 8,
    /// Paste the calculator result `arg` into the frontmost app: the copied form (up to 12
    /// significant digits, the effective decimal separator, no digit grouping), so it parses as a
    /// number there.
    PasteCalcResult = 9,
    /// Show `arg` (an absolute path) selected in the OS file manager (Finder, Explorer); do not
    /// open it.
    RevealFile = 10,
    /// Run one of flash's own commands named by `arg`: `"settings"` (open the settings window),
    /// `"whats_new"` (show the release notes), `"quit"` (quit flash), `"reload_apps"` (scan the
    /// installed apps again), `"translate_settings"` (open the settings window at the Translate
    /// page). The app ignores a name it does not know, so later versions can add commands without
    /// breaking older apps.
    FlashCommand = 11,
    /// Copy clipboard item `arg` (its 64-char hex id) with all its formats to the clipboard,
    /// without pasting; read it with `flash_clip_get`.
    CopyClip = 12,
    /// Open the sub-list named before the first LF in `arg` (`files`, `clipboard`, `translate`,
    /// `define`) with its search field holding the text after the LF (may be empty), and search
    /// it; the panel stays. Only cores created with `FLASH_CONFIG_FLAG_FALLBACKS` make it, and
    /// `translate`/`define` also require `FLASH_CONFIG_FLAG_LOOKUPS` and `[translate] enabled`.
    SearchList = 13,
    /// Open an installed plugin's scope: `arg` is the plugin id, an LF, then the text to search
    /// (may be empty); search it with `FLASH_SCOPE_PLUGIN`. The panel stays.
    OpenPlugin = 14,
    /// Replace the search field's text with `arg` in the current scope and search it; the panel
    /// stays.
    SetQuery = 15,
    /// The plugin performs it; keep the panel and do nothing else. A `FLASH_EVENT_KIND_PLUGIN_ACTION`
    /// may follow; no block of its own does.
    Pending = 16,
    /// Show `arg` (one line) in the panel's status line while the panel stays. Only arrives in a
    /// `FLASH_EVENT_KIND_PLUGIN_ACTION`, never from `flash_activate`.
    ShowMessage = 17,
    /// Copy an image file to the clipboard. `arg` is `<kind>\n<absolute path>` where `<kind>` is
    /// `"png"`, `"gif"`, or `"jpeg"` â€” on a screenshot row also `"heic"` or `"tiff"`.
    CopyImage = 18,
    /// Copy the file at `arg` (an absolute path) to the clipboard as a file reference.
    CopyFile = 19,
    /// Paste only the plain text of clipboard item `arg` (its 64-char hex id); HTML and RTF are
    /// left out.
    PasteClipPlain = 20,
    /// Run a core-managed program for item key `arg` through `flash_program_run`, after the panel
    /// hides.
    RunProgram = 21,
    /// Ask the process identified by `arg` (`"<pid>.<start_us>"`) to end cleanly.
    QuitProcess = 22,
    /// End the process identified by `arg` (`"<pid>.<start_us>"`) at once.
    ForceQuitProcess = 23,
    /// Set the default audio device; `arg` is `"output"` or `"input"`, LF, then the device UID.
    SetAudioDevice = 24,
    /// A timer, pomodoro, or keep-awake entry changed; `arg` is empty; read `flash_timer_list`.
    TimersChanged = 25,
    /// Place the front window using the built-in or custom command id named by `arg` (`"left_half"`,
    /// `"7"`). The app reads the front window, calls `flash_window_place` and sets the returned frame.
    Window = 26,
    /// Apply the saved window layout whose database id is `arg`.
    WindowLayout = 27,
    /// Copy `arg` as plain text marked confidential (macOS `org.nspasteboard.ConcealedType`;
    /// Windows clipboard history and cloud exclusion formats) and restricted to the current device
    /// (macOS current-host-only; Windows not uploaded to cloud clipboard): Flash's own clipboard
    /// history never records it, other managers that honour the mark treat it as confidential, and
    /// the app clears the clipboard after a timeout if it still holds this copy.
    CopyConcealed = 28,
    /// Show the system colour sampler with the panel hidden; report the picked sRGB colour to
    /// `flash_color_picked` and perform the action it returns; `arg` is empty.
    PickColor = 29,
    /// Paste `arg`, a text Flash produced (a generated value or transform), into the frontmost app
    /// with temporary-paste markers and clipboard restore; never a snippet.
    PasteResult = 30,
    /// Bring the open window whose token is `arg` to the front, unminimizing and showing its app
    /// if needed; the panel hides first.
    FocusWindow = 31,
    /// Render `arg` with `flash_snippet_render`, paste the result, and place the caret at
    /// `cursor_at`. Only returned by cores created with `FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES`.
    PasteSnippet = 32,
    /// Render `arg` with `flash_snippet_render` and copy the result; `cursor_at` is ignored.
    /// Only returned by cores created with `FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES`.
    CopySnippet = 33,
    /// Press the menu bar item whose token is `arg` in the app whose menus were fed, if it is
    /// still enabled; the panel hides first.
    PressMenuItem = 34,
    /// Open the system's dictionary app at the word or phrase in `arg`; the panel hides. Only
    /// returned by cores created with `FLASH_CONFIG_FLAG_LOOKUPS`.
    ShowDefinition = 35,
    /// Open one or more paths with a named application; `arg` is `mode LF app LF path (LF path)*`.
    /// `app` is the absolute path of the application to open with (macOS: `.app` bundle; Windows:
    /// executable); `mode` is `"documents"` or `"arguments"` (unknown modes are performed as
    /// `"documents"`). The panel hides first; the app never opens or stats the paths itself.
    /// Only returned by cores created with `FLASH_CONFIG_FLAG_INTEGRATIONS`.
    OpenInApp = 36,
    /// Switch to `FLASH_SCOPE_OUTPUT` and start the run key before the first LF in `arg` via
    /// `flash_program_run` (the text after the first LF is the command as typed); the panel stays.
    /// Leaving the scope via `flash_scope_shown` stops it. Requires `FLASH_CONFIG_FLAG_SHELL`.
    RunWithOutput = 37,
    /// Open a terminal tab, window, profile, or command described by five LF-separated fields in
    /// `arg`: terminal id, `"tab"` or `"window"`, folder (empty for home), profile (may be empty),
    /// and command (may be empty; remainder of `arg`, LFs included). The panel hides first.
    /// Requires `FLASH_CONFIG_FLAG_TERMINALS`.
    OpenTerminal = 38,
    /// Hide the panel, then call `flash_secret_fetch` with `arg` (decimal request id); the secret
    /// arrives as `FLASH_EVENT_KIND_SECRET_READY`.
    CopySecret = 39,
    /// Turn the search field into a password field for provider `arg` (`"bitwarden"`); Enter
    /// calls `flash_passwords_unlock`; the panel stays.
    AskMasterPassword = 40,
    /// Open a URL or path with a named app; `arg` is `<app_launch>\n<url_or_path>`.
    OpenWith = 41,
    /// Render quicklink `<id>` with `flash_quicklink_render` and open the result; `arg` is `<id>`
    /// or `<id>\n<inline_arg>`.
    OpenQuicklink = 42,
    /// Paste clipboard item in an explicit format; `arg` is `<hex>\n<rtf|html|html_source|paths>`.
    PasteClipAs = 43,
    /// Paste clipboard item `<hex>` using temporary-paste markers so Flash does not record or
    /// bump its history position (used by Paste Sequentially).
    PasteClipUnrecorded = 44,
    /// Show the QR code view in the panel for UTF-8 text `arg` (encoded via `flash_qr_encode`).
    ShowQrCode = 45,
    /// Connect or disconnect a paired Bluetooth device; `arg` is `"connect"` or `"disconnect"`,
    /// LF, then the device address. The panel stays, and the app feeds the list again when done.
    /// Requires `FLASH_CONFIG_FLAG_BLUETOOTH`.
    SetBluetoothConnection = 46,
    /// Join a Wi-Fi network using credentials held by the OS; `arg` is the SSID. The panel stays,
    /// and the app feeds the list again when done. Requires `FLASH_CONFIG_FLAG_WIFI`.
    JoinWifiNetwork = 47,
    /// Ask the OS once for Location access so Wi-Fi network names become visible; `arg` is empty.
    /// The panel stays, and the app feeds the list again when done. Requires
    /// `FLASH_CONFIG_FLAG_WIFI`.
    AllowWifiNames = 48,
    /// The panel hides and Settings opens at the plugin whose id is `arg`.
    OpenPluginSettings = 49,
    /// The core queued a store task (`install`, `update`, `uninstall`, `remove`, `dismiss`,
    /// `check`, `publish`, `refresh`); the panel stays and `RESULTS_STALE`/`STORE_CHANGED` follow.
    StoreTask = 50,
    /// Enter `FLASH_SCOPE_STORE_SOURCE` for the plugin id in `arg`.
    OpenStoreSource = 51,
    /// Ask the user for a plugin folder, call `flash_store_publish_prepare` off main, and open
    /// the `"store-publish"` list.
    PublishPlugin = 52,
    /// Show page number after LF for plugin id before LF (`PLUGIN_ACTION` only); 0 returns to scope rows.
    ShowPage = 53,
    /// Hide the launcher panel (`PLUGIN_ACTION` only); `arg` is empty.
    HidePanel = 54,
    /// Save file at absolute path before LF with suggested name after LF, marking it downloaded.
    SaveFile = 55,
    /// Open an app-object scope named before the first LF (`"selection"`, `"tab"`) and fill it
    /// from the frontmost app through the route after the LF (`"finder"`, `"explorer"`, `"safari"`,
    /// `"chromium"`, or empty when the required app is not in front). The panel stays open.
    OpenAppObjects = 56,
    /// Create a plugin from template id before LF and name after LF; call `flash_plugin_create` off main.
    CreatePlugin = 57,
    /// Arg = the row's token: play or pause that player; the panel hides first.
    TogglePlayback = 58,
    /// Open `arg` (an address `flash_web_check` answered `PANEL` for) inside Flash's web panel;
    /// the launcher stays. Only cores created with `FLASH_CONFIG_FLAG_WEB_PANEL` produce it; the
    /// app checks `arg` again with `flash_web_check` before loading.
    OpenWebPanel = 59,
    /// Browser tab action (`switch|reload|close LF app LF window LF tab LF url`, or `allow LF app`).
    BrowserTab = 60,
    /// Paste the image file named by `arg` (`"<kind>\n<absolute path>"` where `<kind>` is
    /// `"png"`, `"gif"`, `"jpeg"`, `"heic"`, or `"tiff"`) into the front app as a temporary paste
    /// (write with transient and own markers, post paste shortcut, restore).
    PasteImage = 61,
    /// Read the screenshot folders, pass records and `arg` (`"paste"` or `"copy"`) to
    /// `flash_screenshots_latest`, and perform the returned `PASTE_IMAGE` or `COPY_IMAGE` action.
    LatestScreenshot = 62,
    /// Core runs a calendar task (`"refresh"`). Panel stays open.
    CalendarTask = 63,
    /// Open the native Calendar day/week window (`arg` is an optional event item key or empty).
    OpenCalendarWindow = 64,
    /// Arg = the reminder's ephemeral token: mark that reminder completed; panel stays open.
    CompleteReminder = 70,
    /// Arg = the reminder's ephemeral token: mark that reminder incomplete; panel stays open.
    ReopenReminder = 71,
    /// Arg = the title text: add a reminder with this title to the default list; panel hides.
    AddReminder = 72,
    /// Arg = the note's ephemeral token: open that note in its notes app; panel hides first.
    ShowAppNote = 73,
    /// Arg = the note text: create a note in the default folder and open it; panel hides first.
    CreateAppNote = 74,
    /// Engage Clean Keyboard lock overlay; `arg` is unused.
    CleanKeyboard = 75,
    /// Open the floating Notes & Tasks window (`arg`: note id, `"new"`, `"tab:tasks"`,
    /// `"task:<id>"`, or empty).
    OpenFlashNotesWindow = 76,
    /// Quick-added a local Flash task (`arg`: created task id); panel stays open and refreshes.
    QuickAddFlashTask = 77,
}

/// How a row was picked. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashPick {
    /// The main action (Enter).
    Primary = 0,
    /// The alternate action (modifier + Enter).
    Alternate = 1,
    /// The third action of a `FLASH_RECORD_KIND_PLUGIN_ITEM` row.
    Action3 = 2,
    /// The fourth action of a `FLASH_RECORD_KIND_PLUGIN_ITEM` row.
    Action4 = 3,
    /// The fifth action of a `FLASH_RECORD_KIND_PLUGIN_ITEM` row.
    Action5 = 4,
    /// The sixth action of a `FLASH_RECORD_KIND_PLUGIN_ITEM` row.
    Action6 = 5,
    /// The seventh action of a `FLASH_RECORD_KIND_PLUGIN_ITEM` row.
    Action7 = 6,
    /// The eighth action of a `FLASH_RECORD_KIND_PLUGIN_ITEM` row.
    Action8 = 7,
    /// A text clip pasted without its rich formats (`FLASH_ACTION_KIND_PASTE_CLIP_PLAIN`).
    PlainText = 8,
    /// A password row's username, answered with `FLASH_ACTION_KIND_COPY_TEXT`.
    Username = 9,
    /// Paste a text clip's RTF representation (`FLASH_ACTION_KIND_PASTE_CLIP_AS`).
    PasteRtf = 10,
    /// Paste a text clip's HTML representation (`FLASH_ACTION_KIND_PASTE_CLIP_AS`).
    PasteHtml = 11,
    /// Paste a text clip's HTML source as plain text (`FLASH_ACTION_KIND_PASTE_CLIP_AS`).
    PasteHtmlSource = 12,
    /// Paste a file-list clip's paths as plain text (`FLASH_ACTION_KIND_PASTE_CLIP_AS`).
    PastePaths = 13,
    /// Copy the text read from this image clip or screenshot row; `INVALID_ARGUMENT` elsewhere.
    ImageText = 14,
}

/// Where a search looks. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashScope {
    /// The root list.
    Root = 0,
    /// Clipboard history only.
    Clipboard = 1,
    /// Files and folders only, up to 50 rows.
    Files = 2,
    /// One installed plugin's rows; `FlashSearchRequest.plugin` names it.
    Plugin = 3,
    /// Running processes and listening TCP ports; needs `FLASH_CONFIG_FLAG_PROCESSES`.
    Processes = 4,
    /// Audio output devices; needs `FLASH_CONFIG_FLAG_AUDIO_DEVICES`.
    AudioOutput = 5,
    /// Audio input devices; needs `FLASH_CONFIG_FLAG_AUDIO_DEVICES`.
    AudioInput = 6,
    /// Running and paused timers, pomodoro and keep awake; needs `FLASH_CONFIG_FLAG_TIMERS`.
    Timers = 7,
    /// The actions on the held text input; the query filters them by title.
    Text = 8,
    /// Open windows of running apps; needs `FLASH_CONFIG_FLAG_OPEN_WINDOWS`.
    OpenWindows = 9,
    /// Menu bar items of the frontmost app; needs `FLASH_CONFIG_FLAG_MENU_ITEMS`.
    MenuItems = 10,
    /// The query is the text to translate; the row is the app's last answer for it. Needs
    /// `FLASH_CONFIG_FLAG_LOOKUPS`.
    Translate = 11,
    /// The query is the word or phrase to define; the row is the app's last answer for it. Needs
    /// `FLASH_CONFIG_FLAG_LOOKUPS`.
    Define = 12,
    /// Calculator history entries; needs `FLASH_CONFIG_FLAG_CALC_HISTORY`.
    Calculator = 13,
    /// Recent projects of installed editors; needs `FLASH_CONFIG_FLAG_INTEGRATIONS`.
    Projects = 14,
    /// Obsidian vaults, daily notes, and notes; needs `FLASH_CONFIG_FLAG_INTEGRATIONS`.
    Obsidian = 15,
    /// The latest shell run's live output; needs `FLASH_CONFIG_FLAG_SHELL`.
    Output = 16,
    /// The OS package manager catalog; needs `FLASH_CONFIG_FLAG_PACKAGES`.
    Packages = 17,
    /// 1Password items; needs `FLASH_CONFIG_FLAG_ONEPASSWORD`.
    OnePassword = 18,
    /// Bitwarden items; needs `FLASH_CONFIG_FLAG_BITWARDEN`.
    Bitwarden = 19,
    /// Snippets scope with optional tag filter; needs `FLASH_CONFIG_FLAG_TEXT_RECORDS`.
    Snippets = 20,
    /// Quicklinks scope with optional tag filter; needs `FLASH_CONFIG_FLAG_TEXT_RECORDS`.
    Quicklinks = 21,
    /// Live system monitor readings; needs `FLASH_CONFIG_FLAG_MONITOR`.
    Monitor = 22,
    /// Local IP addresses and default router; needs `FLASH_CONFIG_FLAG_IP_ADDRESSES`.
    IpAddresses = 23,
    /// macOS internet speed test; needs `FLASH_CONFIG_FLAG_SPEED_TEST`.
    SpeedTest = 24,
    /// Paired Bluetooth devices; needs `FLASH_CONFIG_FLAG_BLUETOOTH`.
    Bluetooth = 25,
    /// Wi-Fi power, current link, and nearby networks; needs `FLASH_CONFIG_FLAG_WIFI`.
    Wifi = 26,
    /// In-app plugin store entries; needs `FLASH_CONFIG_FLAG_STORE`.
    Store = 27,
    /// Source files of a store plugin; `FlashSearchRequest.plugin` names the plugin id.
    StoreSource = 28,
    /// Publish draft findings or author submissions; needs `FLASH_CONFIG_FLAG_STORE`.
    StorePublish = 29,
    /// Top list page of the plugin named in `FlashSearchRequest.plugin`.
    PluginPage = 30,
    /// Selected items (or current folder) of the frontmost file manager; needs `FLASH_CONFIG_FLAG_FILE_SELECTION`.
    FileSelection = 31,
    /// Built-in plugin templates for Create Plugin; the query is the new plugin's name.
    PluginTemplates = 32,
    /// Active tab of the frontmost browser; needs `FLASH_CONFIG_FLAG_FRONT_TAB`.
    FrontTab = 33,
    /// Playing or paused tracks in supported music apps; needs `FLASH_CONFIG_FLAG_NOW_PLAYING`.
    NowPlaying = 34,
    /// Browser history pages across installed browsers; needs `FLASH_CONFIG_FLAG_BROWSERS`.
    BrowserHistory = 35,
    /// Browser bookmarks across installed browsers; needs `FLASH_CONFIG_FLAG_BROWSERS`.
    Bookmarks = 36,
    /// Pages visited in Flash's web panel; needs `FLASH_CONFIG_FLAG_WEB_PANEL`.
    WebHistory = 37,
    /// Open tabs across running macOS browsers; needs `FLASH_CONFIG_FLAG_BROWSER_TABS`.
    BrowserTabs = 38,
    /// Screenshots in configured or system screenshot folders; needs `FLASH_CONFIG_FLAG_SCREENSHOTS`.
    Screenshots = 39,
    /// Upcoming calendar events in My Schedule; needs `FLASH_CONFIG_FLAG_CALENDAR` and `[calendar] enabled`.
    Calendar = 40,
    /// macOS Contacts emails and phone numbers; needs `FLASH_CONFIG_FLAG_CONTACTS`.
    Contacts = 41,
    /// macOS open reminders (`Search Reminders`); needs `FLASH_CONFIG_FLAG2_REMINDERS`.
    Reminders = 42,
    /// Add Reminder scope (`Add Reminder`); needs `FLASH_CONFIG_FLAG2_REMINDERS`.
    ReminderAdd = 43,
    /// OS notes search scope (`Search Apple Notes` / `Search OneNote`); needs `FLASH_CONFIG_FLAG2_APP_NOTES`.
    AppNotes = 44,
    /// Create Note scope (`Create Apple Note` / `Create Note`); needs `FLASH_CONFIG_FLAG2_APP_NOTES`
    /// and `FLASH_CONFIG_FLAG2_APP_NOTE_CREATE`.
    AppNoteCreate = 45,
    /// Static Unicode emoji catalog scope (`Search Emoji`); needs `FLASH_CONFIG_FLAG2_EMOJI`.
    Emoji = 46,
    /// Downloads folder files sorted newest first; needs `FLASH_CONFIG_FLAG2_SMALL_WINS`.
    Downloads = 47,
    /// Recently modified non-system files sorted newest first; needs `FLASH_CONFIG_FLAG2_SMALL_WINS`.
    RecentFiles = 48,
    /// First-party local Markdown notes scope (`Flash Notes`); needs `FLASH_CONFIG_FLAG2_NOTES`.
    FlashNotes = 49,
    /// First-party local tasks / todo scope (`Flash Tasks`); needs `FLASH_CONFIG_FLAG2_NOTES`.
    FlashTasks = 50,
    /// In-RAM hierarchical folder drill-down; needs `FLASH_CONFIG_FLAG2_PACK16_A`.
    FolderBrowse = 51,
    /// Large & old non-system file finder; needs `FLASH_CONFIG_FLAG2_PACK16_A`.
    LargeFiles = 52,
    /// Local Git repositories discovered from index; needs `FLASH_CONFIG_FLAG2_PACK16_A`.
    GitRepos = 53,
    /// SSH connections parsed from `~/.ssh/config`; needs `FLASH_CONFIG_FLAG2_PACK16_A`.
    SshHosts = 54,
    /// Offline Cron & Regex tester; needs `FLASH_CONFIG_FLAG2_PACK16_A`.
    DevTester = 55,
    /// RAM-only multi-file buffer; needs `FLASH_CONFIG_FLAG2_PACK16_B`.
    FileBuffer = 56,
    /// Live-preview batch renamer with atomic rename and undo; needs `FLASH_CONFIG_FLAG2_PACK16_B`.
    BatchRename = 57,
    /// Local Docker container control; needs `FLASH_CONFIG_FLAG2_PACK16_C`.
    Docker = 58,
    /// RAM-only FIFO / LIFO paste stack; needs `FLASH_CONFIG_FLAG2_PACK16_C`.
    PasteStack = 59,
    /// Persistent workspace scenes launcher; needs `FLASH_CONFIG_FLAG2_PACK16_D`.
    Workspaces = 60,
    /// Frontmost app keyboard shortcut cheatsheet; needs `FLASH_CONFIG_FLAG2_PACK16_E`.
    ShortcutCheatsheet = 61,
    /// Offline 2FA / TOTP generator and code extractor; needs `FLASH_CONFIG_FLAG2_PACK16_E`.
    Otp = 62,
    /// Pinned floating documentation / web URLs; needs `FLASH_CONFIG_FLAG2_PACK16_F`.
    FloatingWebDocs = 63,
    /// Hyper Key chord-to-target mappings; needs `FLASH_CONFIG_FLAG2_PACK16_F`.
    HyperKey = 64,
    /// Fast Image Tools (resize, compress, convert, remove background); needs `FLASH_CONFIG_FLAG2_PACK16_G`.
    ImageTools = 65,
    /// Disk Space Map & Dev Cache Hunter; needs `FLASH_CONFIG_FLAG2_PACK36_A`.
    DiskCacheHunter = 66,
    /// File Integrity & Hash Verifier; needs `FLASH_CONFIG_FLAG2_PACK36_A`.
    FileHash = 67,
    /// Rule-based folder automation / Mini Hazel; needs `FLASH_CONFIG_FLAG2_PACK36_B`.
    FolderRules = 68,
    /// One-click LAN file share with PIN + QR; needs `FLASH_CONFIG_FLAG2_PACK36_B`.
    LanDrop = 69,
    /// Hosts & Local DNS Profiles; needs `FLASH_CONFIG_FLAG2_PACK36_C`.
    HostsProfiles = 70,
    /// Environment Variables & PATH Inspector; needs `FLASH_CONFIG_FLAG2_PACK36_C`.
    EnvManager = 71,
    /// Duplicate File & Photo Finder; needs `FLASH_CONFIG_FLAG2_PACK30_A`.
    DuplicateFinder = 72,
    /// One-Click Desktop Tidy; needs `FLASH_CONFIG_FLAG2_PACK30_A`.
    DesktopTidy = 73,
    /// Startup & Background Services Inspector; needs `FLASH_CONFIG_FLAG2_PACK36_D`.
    StartupServices = 74,
    /// Universal Archive Inspector & Safe Extractor; needs `FLASH_CONFIG_FLAG2_PACK36_D`.
    ArchiveInspector = 75,
    /// App Leftover & Data Inspector; needs `FLASH_CONFIG_FLAG2_PACK36_E`.
    AppLeftovers = 76,
    /// Local X.509 PEM/DER Certificate Inspector; needs `FLASH_CONFIG_FLAG2_PACK36_E`.
    CertInspector = 77,
    /// Project Folder Template Scaffolder; needs `FLASH_CONFIG_FLAG2_PACK30_B`.
    FolderTemplates = 78,
    /// Offline Password Strength & Entropy Auditor; needs `FLASH_CONFIG_FLAG2_PACK30_B`.
    PasswordAudit = 79,
    /// Folder Diff & BLAKE3 Content Compare; needs `FLASH_CONFIG_FLAG2_PACK36_F`.
    DirCompare = 80,
    /// Composable Offline `.gitignore` Generator & Matcher; needs `FLASH_CONFIG_FLAG2_PACK36_F`.
    GitignoreGen = 81,
    /// Offline Markdown Table/TOC/Links Formatter; needs `FLASH_CONFIG_FLAG2_PACK30_C`.
    MarkdownTools = 82,
    /// Offline IPv4/IPv6 CIDR Subnet Calculator; needs `FLASH_CONFIG_FLAG2_PACK30_C`.
    SubnetCalc = 83,
    /// Offline `.env` Diff & Template Validator; needs `FLASH_CONFIG_FLAG2_PACK30_D`.
    EnvDiff = 84,
    /// Offline HTTP/cURL & Query-String Inspector; needs `FLASH_CONFIG_FLAG2_PACK30_D`.
    HttpInspector = 85,
}

const _: () = assert!(
    FlashActionKind::CleanKeyboard as u32 == flash_core::abi::ActionKind::CleanKeyboard as u32
);
const _: () = assert!(FlashScope::Downloads as u32 == flash_core::abi::Scope::Downloads as u32);
const _: () = assert!(FlashScope::RecentFiles as u32 == flash_core::abi::Scope::RecentFiles as u32);
const _: () =
    assert!(FlashScope::FolderBrowse as u32 == flash_core::abi::Scope::FolderBrowse as u32);
const _: () = assert!(FlashScope::LargeFiles as u32 == flash_core::abi::Scope::LargeFiles as u32);
const _: () = assert!(FlashScope::GitRepos as u32 == flash_core::abi::Scope::GitRepos as u32);
const _: () = assert!(FlashScope::SshHosts as u32 == flash_core::abi::Scope::SshHosts as u32);
const _: () = assert!(FlashScope::DevTester as u32 == flash_core::abi::Scope::DevTester as u32);
const _: () = assert!(FlashScope::FileBuffer as u32 == flash_core::abi::Scope::FileBuffer as u32);
const _: () = assert!(FlashScope::BatchRename as u32 == flash_core::abi::Scope::BatchRename as u32);
const _: () = assert!(FlashScope::Docker as u32 == flash_core::abi::Scope::Docker as u32);
const _: () =
    assert!(FlashScope::DiskCacheHunter as u32 == flash_core::abi::Scope::DiskCacheHunter as u32);
const _: () = assert!(FlashScope::FileHash as u32 == flash_core::abi::Scope::FileHash as u32);
const _: () = assert!(FlashScope::PasteStack as u32 == flash_core::abi::Scope::PasteStack as u32);
const _: () = assert!(FlashScope::Workspaces as u32 == flash_core::abi::Scope::Workspaces as u32);
const _: () = assert!(
    FlashScope::ShortcutCheatsheet as u32 == flash_core::abi::Scope::ShortcutCheatsheet as u32
);
const _: () = assert!(FlashScope::Otp as u32 == flash_core::abi::Scope::Otp as u32);
const _: () =
    assert!(FlashScope::FloatingWebDocs as u32 == flash_core::abi::Scope::FloatingWebDocs as u32);
const _: () = assert!(FlashScope::HyperKey as u32 == flash_core::abi::Scope::HyperKey as u32);
const _: () = assert!(FlashScope::ImageTools as u32 == flash_core::abi::Scope::ImageTools as u32);
const _: () = assert!(FlashScope::FolderRules as u32 == flash_core::abi::Scope::FolderRules as u32);
const _: () = assert!(FlashScope::LanDrop as u32 == flash_core::abi::Scope::LanDrop as u32);
const _: () =
    assert!(FlashScope::HostsProfiles as u32 == flash_core::abi::Scope::HostsProfiles as u32);
const _: () = assert!(FlashScope::EnvManager as u32 == flash_core::abi::Scope::EnvManager as u32);
const _: () =
    assert!(FlashScope::DuplicateFinder as u32 == flash_core::abi::Scope::DuplicateFinder as u32);
const _: () = assert!(FlashScope::DesktopTidy as u32 == flash_core::abi::Scope::DesktopTidy as u32);
const _: () =
    assert!(FlashScope::StartupServices as u32 == flash_core::abi::Scope::StartupServices as u32);
const _: () =
    assert!(FlashScope::ArchiveInspector as u32 == flash_core::abi::Scope::ArchiveInspector as u32);
const _: () =
    assert!(FlashScope::AppLeftovers as u32 == flash_core::abi::Scope::AppLeftovers as u32);
const _: () =
    assert!(FlashScope::CertInspector as u32 == flash_core::abi::Scope::CertInspector as u32);
const _: () =
    assert!(FlashScope::FolderTemplates as u32 == flash_core::abi::Scope::FolderTemplates as u32);
const _: () =
    assert!(FlashScope::PasswordAudit as u32 == flash_core::abi::Scope::PasswordAudit as u32);
const _: () = assert!(FlashScope::DirCompare as u32 == flash_core::abi::Scope::DirCompare as u32);
const _: () =
    assert!(FlashScope::GitignoreGen as u32 == flash_core::abi::Scope::GitignoreGen as u32);
const _: () =
    assert!(FlashScope::MarkdownTools as u32 == flash_core::abi::Scope::MarkdownTools as u32);
const _: () = assert!(FlashScope::SubnetCalc as u32 == flash_core::abi::Scope::SubnetCalc as u32);
const _: () = assert!(FlashScope::EnvDiff as u32 == flash_core::abi::Scope::EnvDiff as u32);
const _: () =
    assert!(FlashScope::HttpInspector as u32 == flash_core::abi::Scope::HttpInspector as u32);

/// App-supplied project source for `flash_projects_supply`. 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashProjectSource {
    /// Xcode recent projects supplied by the macOS app.
    Xcode = 1,
}

/// Where the held text input came from. 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashTextSource {
    /// Text the app read from the front app's selection.
    Selection = 1,
    /// The core takes its newest text clip; `text` must be empty.
    ClipboardHistory = 2,
}

/// What a clipboard item holds. 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashClipKind {
    /// Plain text, maybe with HTML and RTF.
    Text = 1,
    /// A PNG image.
    Image = 2,
    /// A list of file paths.
    Files = 3,
}

/// Which clips `flash_clip_clear` removes. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashClipClear {
    /// Every clip, including pinned clips.
    All = 0,
    /// Clips last used before `before_ms`, including pinned clips.
    LastUsedBefore = 1,
    /// Every clip that is not pinned.
    Unpinned = 2,
    /// Unpinned clips last used before `before_ms`.
    UnpinnedLastUsedBefore = 3,
}

impl FlashClipClear {
    pub(crate) fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::All),
            1 => Some(Self::LastUsedBefore),
            2 => Some(Self::Unpinned),
            3 => Some(Self::UnpinnedLastUsedBefore),
            _ => None,
        }
    }
}

/// Format bit of a clip with an HTML side file (`FlashClipRecord.formats`).
pub const FLASH_CLIP_FORMAT_HTML: u32 = 1;
/// Format bit of a clip with an RTF side file (`FlashClipRecord.formats`).
pub const FLASH_CLIP_FORMAT_RTF: u32 = 2;

/// One copy the app saw, for `flash_clipboard_changed`. Every pointer is read during
/// the call only.
///
/// `struct_size` must be at least 104, the size of this first version; fields are only ever
/// appended, and a larger size from a newer app is accepted. Each payload belongs to one kind:
/// `text`, `html` and `rtf` to `FLASH_CLIP_KIND_TEXT`, `png` to `FLASH_CLIP_KIND_IMAGE`, `paths`
/// to `FLASH_CLIP_KIND_FILES`; the others must be empty.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashClipItem {
    /// `sizeof(FlashClipItem)` as the app sees it.
    pub struct_size: u32,
    /// A `FlashClipKind` value.
    pub kind: u32,
    /// Plain text, UTF-8 (text kind only).
    pub text: FlashStr,
    /// HTML bytes (text kind only); empty when absent.
    pub html: FlashBytes,
    /// RTF bytes (text kind only); empty when absent.
    pub rtf: FlashBytes,
    /// PNG bytes (image kind only).
    pub png: FlashBytes,
    /// `path_count` UTF-8 paths (files kind only); NULL when `path_count` is 0.
    pub paths: *const FlashStr,
    /// Number of entries at `paths`, at most 4096.
    pub path_count: usize,
    /// Stable id (bundle id, AUMID) of the app the copy came from; may be empty.
    pub source_app: FlashStr,
}

/// Size of the first `FlashClipItem`; smaller `struct_size` values are rejected.
pub(crate) const FLASH_CLIP_ITEM_V1_SIZE: usize = 104;

const _: () = assert!(std::mem::size_of::<FlashClipItem>() == FLASH_CLIP_ITEM_V1_SIZE);

/// One clip in a `FLASH_LIST_KIND_CLIP` block (`flash_clip_get`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashClipRecord {
    /// First copied, Unix ms.
    pub copied_at_ms: i64,
    /// Last copied or pasted, Unix ms.
    pub last_used_at_ms: i64,
    /// A `FlashClipKind` value.
    pub kind: u32,
    /// `FLASH_CLIP_FORMAT_*` bits.
    pub formats: u32,
    /// The 64-char hex id, UTF-8.
    pub id: FlashTextRef,
    /// Plain text; for files the paths joined by `\n`; empty for images.
    pub text: FlashTextRef,
    /// Stable id of the app it came from; may be empty.
    pub source_app: FlashTextRef,
    /// Absolute path of the PNG; empty unless an image whose file exists.
    pub image_path: FlashTextRef,
    /// Absolute path of the HTML side file; empty when none.
    pub html_path: FlashTextRef,
    /// Absolute path of the RTF side file; empty when none.
    pub rtf_path: FlashTextRef,
}

/// Size of the first `FlashSearchRequest`; smaller `struct_size` values are rejected.
pub(crate) const FLASH_SEARCH_REQUEST_V1_SIZE: usize = 40;
/// Size of `FlashSearchRequest` with `plugin`, from which `plugin` is read.
pub(crate) const FLASH_SEARCH_REQUEST_V2_SIZE: usize = 56;
/// Size of `FlashSearchRequest` with `clip_kinds` and `reserved`, from which both are read.
pub(crate) const FLASH_SEARCH_REQUEST_V3_SIZE: usize = 64;
/// Size of `FlashSearchRequest` with `tag`, from which `tag` is read.
pub(crate) const FLASH_SEARCH_REQUEST_V4_SIZE: usize = 80;
/// Size of `FlashSearchRequest` with `filter` and `cursor`, from which both are read.
pub(crate) const FLASH_SEARCH_REQUEST_V5_SIZE: usize = 112;

const _: () = assert!(std::mem::size_of::<FlashSearchRequestV1>() == FLASH_SEARCH_REQUEST_V1_SIZE);
const _: () =
    assert!(std::mem::offset_of!(FlashSearchRequest, plugin) == FLASH_SEARCH_REQUEST_V1_SIZE);
const _: () =
    assert!(std::mem::offset_of!(FlashSearchRequest, clip_kinds) == FLASH_SEARCH_REQUEST_V2_SIZE);
const _: () = assert!(std::mem::offset_of!(FlashSearchRequest, reserved) == 60);
const _: () =
    assert!(std::mem::offset_of!(FlashSearchRequest, tag) == FLASH_SEARCH_REQUEST_V3_SIZE);
const _: () =
    assert!(std::mem::offset_of!(FlashSearchRequest, filter) == FLASH_SEARCH_REQUEST_V4_SIZE);
const _: () = assert!(std::mem::offset_of!(FlashSearchRequest, cursor) == 96);
const _: () = assert!(std::mem::size_of::<FlashSearchRequest>() == FLASH_SEARCH_REQUEST_V5_SIZE);
const _: () = assert!(std::mem::align_of::<FlashSearchRequest>() == 8);
const _: () = assert!(FLASH_CLIP_KINDS_TEXT == flash_core::abi::CLIP_KINDS_TEXT);
const _: () = assert!(FLASH_CLIP_KINDS_IMAGE == flash_core::abi::CLIP_KINDS_IMAGE);
const _: () = assert!(FLASH_CLIP_KINDS_FILES == flash_core::abi::CLIP_KINDS_FILES);
const _: () = assert!(
    std::mem::offset_of!(FlashSearchRequestV1, text)
        == std::mem::offset_of!(FlashSearchRequest, text)
);
const _: () = assert!(
    std::mem::offset_of!(FlashSearchRequestV1, scope)
        == std::mem::offset_of!(FlashSearchRequest, scope)
);
const _: () = assert!(
    std::mem::offset_of!(FlashSearchRequestV1, limit)
        == std::mem::offset_of!(FlashSearchRequest, limit)
);
const _: () = assert!(
    std::mem::offset_of!(FlashSearchRequestV1, offset)
        == std::mem::offset_of!(FlashSearchRequest, offset)
);
/// An app record with the file its reveal action shows, read when the stride covers it. The first
/// member is the original record, so an older reader of the same array still finds its fields.
///
/// Passed to `flash_apps_sync` and `flash_apps_changed` as `const FlashAppRecord*` with
/// `record_size = sizeof(FlashAppRecordV2)`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashAppRecordV2 {
    /// The record as before, unchanged.
    pub v1: FlashAppRecord,
    /// The file "Show in Finder" or "Show in File Explorer" selects, UTF-8, at most 4096 bytes; an
    /// empty string (a packaged app) means the app has none, so its list has no reveal entry and
    /// its alternate pick opens it.
    pub reveal_path: FlashStr,
}

/// Size of the first `FlashAppRecord`; a smaller `record_size` stride is rejected.
pub(crate) const FLASH_APP_RECORD_V1_SIZE: usize =
    std::mem::offset_of!(FlashAppRecordV2, reveal_path);
/// The stride from which `reveal_path` is read.
pub(crate) const FLASH_APP_RECORD_V2_SIZE: usize = std::mem::size_of::<FlashAppRecordV2>();

const _: () = assert!(std::mem::size_of::<FlashAppRecord>() == 88);
const _: () = assert!(FLASH_APP_RECORD_V1_SIZE == 88);
const _: () = assert!(FLASH_APP_RECORD_V2_SIZE == 104);
const _: () = assert!(std::mem::align_of::<FlashAppRecordV2>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashAppRecordV2, v1) == 0);

/// Maximum UTF-8 byte length of any string field on `FlashAppRecord` / `FlashAppRecordV2`.
pub const FLASH_APP_MAX_STRING_BYTES: u32 = 4096;
/// Maximum number of `alt_names` entries on `FlashAppRecord`.
pub const FLASH_APP_MAX_ALT_NAMES: u32 = 32;
/// Maximum UTF-8 byte length of plain text on `FlashClipItem`.
pub const FLASH_CLIP_MAX_TEXT_BYTES: u32 = 10_485_760;
/// Maximum byte length of PNG image payload on `FlashClipItem`.
pub const FLASH_CLIP_MAX_PNG_BYTES: u32 = 52_428_800;
/// Maximum byte length of HTML or RTF sidecar payload on `FlashClipItem`.
pub const FLASH_CLIP_MAX_RICH_BYTES: u32 = 10_485_760;
/// Maximum number of file paths on a files `FlashClipItem`.
pub const FLASH_CLIP_MAX_PATHS: u32 = 4096;
/// Maximum UTF-8 byte length of a clip id or ignored-app bundle id.
pub const FLASH_CLIP_MAX_ID_BYTES: u32 = 4096;

const _: () = assert!(FLASH_APP_MAX_STRING_BYTES as usize == flash_core::abi::MAX_APP_STRING_BYTES);
const _: () = assert!(FLASH_APP_MAX_ALT_NAMES as usize == flash_core::abi::MAX_ALT_NAMES);
const _: () =
    assert!(FLASH_CLIP_MAX_TEXT_BYTES as usize == flash_core::plugins::clipboard::MAX_TEXT_BYTES);
const _: () =
    assert!(FLASH_CLIP_MAX_PNG_BYTES as usize == flash_core::plugins::clipboard::MAX_PNG_BYTES);
const _: () =
    assert!(FLASH_CLIP_MAX_RICH_BYTES as usize == flash_core::plugins::clipboard::MAX_RICH_BYTES);
const _: () = assert!(FLASH_CLIP_MAX_PATHS as usize == flash_core::plugins::clipboard::MAX_PATHS);
const _: () =
    assert!(FLASH_CLIP_MAX_ID_BYTES as usize == flash_core::plugins::clipboard::MAX_ID_BYTES);
