//! Numbers and sizes shared with the C bridge. All values are append-only.

pub use crate::abi_browsers::{
    BROWSER_FLAG_CAN_RELOAD, BROWSER_FLAGS_MASK, BROWSER_TAB_FLAG_ACTIVE,
    BROWSER_TAB_FLAG_FRONT_WINDOW, BROWSER_TAB_FLAGS_MASK, BrowserTabsState, MAX_BROWSER_STATES,
    MAX_TAB_APP_BYTES, MAX_TAB_REF_BYTES, MAX_TABS,
};
pub use crate::abi_capture::{ImageTextLevel, ImageTextPurpose, ImageTextRequest, ImageTextStatus};
pub use crate::abi_input::{
    DecisionKind, ExpandMode, KeyKind, TEXT_INPUT_FLAG_NOT_EDITABLE, TEXT_INPUT_FLAG_TURKISH,
    TEXT_INPUT_FLAGS_KNOWN, TEXT_INPUT_MAX_BYTES, TEXT_RESULT_MAX_BYTES, TextSource,
};
pub use crate::abi_limits::{
    DEFAULT_LIMIT, FILE_SELECTION_FLAG_CURRENT_FOLDER, FILE_SELECTION_FLAG_DIR,
    FILE_SELECTION_FLAG_PACKAGE, FILE_SELECTION_FLAGS_MASK, FILE_SELECTION_MAX_ITEMS,
    MAX_ALT_NAMES, MAX_APP_STRING_BYTES, MAX_LIMIT, MAX_MULTILINE_QUERY_BYTES, MAX_QUERY_BYTES,
    MAX_SETTING_KEY_BYTES, MAX_SETTING_VALUE_BYTES, MAX_WINDOW, MENU_ITEM_FLAG_CHECKED,
    MENU_ITEM_FLAG_DISABLED, MENU_ITEM_FLAG_SUBMENU, MENU_ITEM_FLAGS_MASK, MENU_ITEM_NO_PARENT,
    OPEN_WINDOW_FLAG_APP_HIDDEN, OPEN_WINDOW_FLAG_CAN_CLOSE, OPEN_WINDOW_FLAG_CAN_FULL_SCREEN,
    OPEN_WINDOW_FLAG_CAN_HIDE_APP, OPEN_WINDOW_FLAG_CAN_MAXIMIZE, OPEN_WINDOW_FLAG_CAN_MINIMIZE,
    OPEN_WINDOW_FLAG_FULL_SCREEN, OPEN_WINDOW_FLAG_MINIMIZED, OPEN_WINDOW_FLAGS_MASK,
};
pub use crate::abi_lookups::{
    LookupKind, LookupStatus, MAX_LOOKUP_NAME_BYTES, MAX_LOOKUP_RESULT_BYTES,
};
pub use crate::abi_plugin::{
    MenuItemKind, PLUGIN_ACTION_ORIGIN_MENU, PLUGIN_ACTION_ORIGIN_SCOPE, PLUGIN_FLAG_BOX,
    PLUGIN_FLAG_DEV, PLUGIN_FLAG_GIT, PLUGIN_FLAG_INPUT_ALLOWED, PLUGIN_FLAG_INPUT_CLIPBOARD,
    PLUGIN_FLAG_INPUT_SELECTION, PLUGIN_FLAG_INSTANT, PLUGIN_FLAG_MENU_BAR,
    PLUGIN_FLAG_MENU_BAR_ON, PLUGIN_FLAG_RUNNING, PLUGIN_FLAG_SCRIPTS, PLUGIN_FLAG_SIGN_IN,
    PLUGIN_FLAG_STORE, PLUGIN_FLAG_WINDOW_BROWSER, PLUGIN_FLAG_WINDOW_STUDIO,
    PLUGIN_INPUT_MAX_BYTES, PLUGIN_MENU_ITEM_FLAG_CHECKED, PLUGIN_MENU_ITEM_FLAG_DISABLED,
    PLUGIN_SETTING_FLAG_MISSING, PLUGIN_SETTING_FLAG_REQUIRED, PLUGIN_SETTING_FLAG_SECRET_PROVIDED,
    PLUGIN_SETTING_FLAG_STORED, PLUGIN_SETTING_FLAG_STORED_INVALID, PluginMenuItem,
    PluginSettingKind, PluginState, REVIEW_FLAG_ADDED, REVIEW_FLAG_CHANGED, REVIEW_FLAG_REMOVED,
    REVIEW_FLAG_WARNING, ReviewPart,
};
pub use crate::abi_web::{
    BookmarkSource, NOW_PLAYING_MAX_TRACKS, NOW_PLAYING_TOKEN_MAX_BYTES, ProjectSource,
    QUICKLINK_FLAG_OPENS_IN_FLASH, QUICKLINK_FLAG_PREFER_EXISTING_TAB, QUICKLINK_OPENS_IN_DEFAULT,
    QUICKLINK_OPENS_IN_FLASH, TAB_FLAG_CAN_READING_LIST, TAB_FLAGS_MASK, TAB_URL_MAX_BYTES,
    TRACK_FLAG_CAN_FAVORITE, TRACK_FLAG_FAVORITED, TRACK_FLAG_PLAYING, TRACK_FLAGS_MASK,
    WEB_STATE_CAN_GO_BACK, WEB_STATE_CAN_GO_FORWARD, WEB_STATE_LOADING, WEB_STATE_MASK,
    WEB_VISIT_FLAG_TITLE_ONLY, WEB_VISIT_FLAGS_MASK,
};

/// Version of the result block layout; the wrappers refuse any other value.
pub const LAYOUT_VERSION: u32 = 2;
/// Bytes in the result block header.
pub const HEADER_LEN: usize = 32;
/// Byte offset of `item_count` (`u32`) in the result block header.
pub const COUNT_AT: usize = 4;
/// Byte offset of `query_no` (`u64`) in the result block header.
pub const QUERY_NO_AT: usize = 8;
/// Byte offset of `text_offset` (`u32`) in the result block header.
pub const TEXT_OFFSET_AT: usize = 16;
/// Byte offset of `total_len` (`u32`) in the result block header.
pub const TOTAL_LEN_AT: usize = 20;
/// Byte offset of `block_no` (`u64`) in the result block header.
pub const BLOCK_NO_AT: usize = 24;
/// Bytes in one result record.
pub const RECORD_LEN: usize = 52;

/// What a result row is, so the UIs can style it.
#[repr(u16)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecordKind {
    /// An installed application.
    App = 0,
    /// A file.
    File = 1,
    /// A command.
    Command = 2,
    /// A clipboard history item.
    Clip = 3,
    /// A snippet.
    Snippet = 4,
    /// A calculator result.
    Calc = 5,
    /// A quicklink.
    Quicklink = 6,
    /// A folder.
    Dir = 7,
    /// An installed local plugin's entry row in the root list; Enter opens its scope.
    Plugin = 8,
    /// A row an installed local plugin answered in its own scope; its icon key is the plugin id.
    PluginItem = 9,
    /// A script command's root row; Enter runs it, Alternate reveals the script.
    Script = 10,
    /// A System Settings pane (macOS) or Settings page (Windows); Enter opens it by URL.
    SettingsPane = 11,
    /// An Apple Shortcut in root (macOS); Enter runs it, Alternate opens it in Shortcuts.
    AppleShortcut = 12,
    /// A running process in the Kill Process scope.
    Process = 13,
    /// An audio output or input device in the Switch Audio scopes.
    AudioDevice = 14,
    /// A running or paused timer, pomodoro, or keep-awake entry in the Timers scope.
    Timer = 15,
    /// A text action row in the text scope.
    TextAction = 16,
    /// A typed colour row; `icon_key` is `"color:rrggbbaa"`.
    Color = 17,
    /// A drawn number, coin flip, dice roll, or password generator row.
    Generator = 18,
    /// Another app's open window in the Switch Windows scope.
    Window = 19,
    /// A menu bar item of another app in the Search Menu Items scope.
    MenuItem = 20,
    /// An answer the app computed with an OS service (translation or dictionary definition).
    Lookup = 21,
    /// A recent editor project or an Obsidian vault; `icon_key` is its absolute path.
    Project = 22,
    /// An Obsidian markdown note; `icon_key` is its absolute path.
    Note = 23,
    /// One line of a shell command's output, or its status row (row 0).
    OutputLine = 24,
    /// One package of the OS package manager (Homebrew or winget).
    Package = 25,
    /// One login of a password manager; never in the root list.
    PasswordItem = 26,
    /// One reading in the System Monitor scope (CPU, memory, disk, battery, or network).
    SystemStat = 27,
    /// One local IP address or the default router in the IP Address scope.
    IpAddress = 28,
    /// One speed test value, status row, or Run Again row in the Speed Test scope.
    SpeedResult = 29,
    /// One paired Bluetooth device or status row in the Bluetooth Devices scope.
    BluetoothDevice = 30,
    /// One Wi-Fi network, current link, power row, or access row in the Wi-Fi scope.
    WifiNetwork = 31,
    /// A native integration or store plugin entry in the Store scope.
    StoreEntry = 32,
    /// One file inside a store plugin's source bundle in the Store Source scope.
    StoreFile = 33,
    /// A publish action row, check finding, or submission row in the Store Publish scope.
    StoreLine = 34,
    /// A store safety or staleness notice shown in Home and at the top of the Store scope.
    StoreNotice = 35,
    /// The summary row of the file-selection scope.
    FileSelection = 36,
    /// A built-in plugin template in the Create Plugin scope.
    PluginTemplate = 37,
    /// The active browser tab row of the current-tab scope.
    Tab = 38,
    /// What a music app plays in the Now Playing scope.
    Track = 39,
    /// A browser history web page or a page visited in Flash's web panel; `icon_key` is its URL
    /// (`CopyUrl` copies it).
    WebPage = 40,
    /// A browser bookmark; `icon_key` is its URL (`CopyUrl` copies it).
    Bookmark = 41,
    /// An image in a screenshot folder; `icon_key` and `stable_id` hold its absolute path.
    Screenshot = 42,
    /// A calendar event or notice row (`Scope::Root` Up Next or `Scope::Calendar`).
    CalendarEvent = 43,
    /// One email address or phone number of a person in Contacts; `stable_id` holds its ephemeral
    /// token and `icon_key` identifies `"contacts.email"` or `"contacts.phone"`.
    Contact = 44,
    /// An open reminder, or one completed during the open session; `stable_id` holds its ephemeral
    /// token and `icon_key` identifies `"reminders.open"` or `"reminders.completed"`.
    Reminder = 45,
    /// A note held by the OS notes app (`FLASH_CONFIG_FLAG2_APP_NOTES`); `stable_id` holds its
    /// ephemeral token and `icon_key` identifies `"app_notes.note"` or `"app_notes.locked"`.
    AppNote = 46,
    /// A static Unicode emoji entry (`FLASH_CONFIG_FLAG2_EMOJI`).
    Emoji = 47,
    /// A `!bang` search shortcut row matched by the bangs plugin (`FLASH_CONFIG_FLAG2_SMALL_WINS`).
    Bang = 48,
    /// A first-party local Markdown note (`FLASH_CONFIG_FLAG2_NOTES`).
    FlashNote = 49,
    /// A first-party local task / todo item (`FLASH_CONFIG_FLAG2_NOTES`).
    FlashTask = 50,
    /// A local Git repository row (`Scope::GitRepos`, `FLASH_CONFIG_FLAG2_PACK16_A`).
    GitRepo = 51,
    /// An SSH host configuration row (`Scope::SshHosts`, `FLASH_CONFIG_FLAG2_PACK16_A`).
    SshHost = 52,
    /// An offline Cron or Regex tester result row (`Scope::DevTester`, `FLASH_CONFIG_FLAG2_PACK16_A`).
    DevTester = 53,
}

/// Fixed ids of the built-in plugins, as stored in a record's `plugin` field.
pub struct PluginId;

impl PluginId {
    /// Never a valid plugin; a zeroed record is detectable.
    pub const INVALID: u16 = 0;
    /// Installed applications.
    pub const APPS: u16 = 1;
    /// The file index.
    pub const FILES: u16 = 2;
    /// Clipboard history.
    pub const CLIPBOARD: u16 = 3;
    /// Snippets.
    pub const SNIPPETS: u16 = 4;
    /// Commands.
    pub const COMMANDS: u16 = 5;
    /// The calculator.
    pub const CALCULATOR: u16 = 6;
    /// Quicklinks.
    pub const QUICKLINKS: u16 = 7;
    /// The fallback rows that end a root list ("Use â€¦ with").
    pub const FALLBACKS: u16 = 8;
    /// The entry rows of installed local plugins in the root list.
    pub const EXTERNAL: u16 = 9;
    /// The rows an installed local plugin answered in its own scope.
    pub const EXTERNAL_ROWS: u16 = 10;
    /// System Settings panes (macOS) or Settings pages (Windows).
    pub const SETTINGS_PANES: u16 = 11;
    /// Apple Shortcuts (macOS).
    pub const APPLE_SHORTCUTS: u16 = 12;
    /// Running processes in the Kill Process scope.
    pub const PROCESSES: u16 = 13;
    /// Audio output and input devices in the Switch Audio scopes.
    pub const AUDIO_DEVICES: u16 = 14;
    /// Root rows for starting timers, pomodoro and keep awake.
    pub const TIMERS: u16 = 15;
    /// Running and paused rows in the Timers scope.
    pub const TIMER_LIST: u16 = 16;
    /// The text actions of the text scope.
    pub const TEXT: u16 = 17;
    /// Window management commands and layouts.
    pub const WINDOWS: u16 = 18;
    /// Typed colours, random numbers, coin flips, dice rolls, and password generator.
    pub const DEVTOOLS: u16 = 19;
    /// Open windows of running apps in the Switch Windows scope.
    pub const OPEN_WINDOWS: u16 = 20;
    /// Menu bar items of the frontmost app in the Search Menu Items scope.
    pub const MENU_ITEMS: u16 = 21;
    /// On-device translation answer row in the Translate scope.
    pub const TRANSLATE: u16 = 22;
    /// System dictionary definition row in the Define Word scope.
    pub const DEFINE: u16 = 23;
    /// Calculator history entries in the Calculator History scope.
    pub const CALC_HISTORY: u16 = 24;
    /// Recent projects of installed editors in the Projects scope.
    pub const PROJECTS: u16 = 25;
    /// Obsidian vaults, daily notes, and notes in the Obsidian scope.
    pub const OBSIDIAN: u16 = 26;
    /// Access and Create Note tail rows that end an Obsidian list.
    pub const OBSIDIAN_TAIL: u16 = 27;
    /// Shell command rows (`> ...`) and live output lines.
    pub const SHELL: u16 = 28;
    /// Terminal tabs, windows, launch configurations, and profiles.
    pub const TERMINALS: u16 = 29;
    /// OS package manager (Homebrew / winget) rows.
    pub const PACKAGES: u16 = 30;
    /// 1Password items and their entry command.
    pub const ONEPASSWORD: u16 = 31;
    /// Bitwarden items and its entry commands.
    pub const BITWARDEN: u16 = 32;
    /// System Monitor rows (CPU, memory, disk, battery, network).
    pub const MONITOR: u16 = 33;
    /// Local IP addresses and default router rows.
    pub const IP_ADDRESSES: u16 = 34;
    /// Speed Test results and Run Again row (macOS).
    pub const SPEED_TEST: u16 = 35;
    /// Paired Bluetooth devices and status rows.
    pub const BLUETOOTH: u16 = 36;
    /// Wi-Fi power, current link, access, and nearby networks.
    pub const WIFI: u16 = 37;
    /// In-app Store entries, source files, publish rows, and safety notices.
    pub const STORE: u16 = 38;
    /// Rows of a plugin's pushed list page (`Scope::PluginPage`).
    pub const EXTERNAL_PAGE_ROWS: u16 = 39;
    /// Rows of the file-selection scope.
    pub const FILE_SELECTION: u16 = 40;
    /// Live public IPv4 and IPv6 rows in the root list.
    pub const PUBLIC_IP: u16 = 41;
    /// Rows of the Create Plugin templates scope (`Scope::PluginTemplates`).
    pub const PLUGIN_TEMPLATES: u16 = 42;
    /// Row of the current-tab scope.
    pub const FRONT_TAB: u16 = 43;
    /// Rows of the now-playing scope.
    pub const NOW_PLAYING: u16 = 44;
    /// Pages visited in the user's browsers (`Scope::BrowserHistory`).
    pub const BROWSER_HISTORY: u16 = 45;
    /// Bookmarks of the user's browsers (`Scope::Bookmarks`).
    pub const BOOKMARKS: u16 = 46;
    /// Loading and access rows ending a browser scope; never learned or a shortcut target.
    pub const BROWSERS_TAIL: u16 = 47;
    /// Rows of pages visited in Flash's web panel (`Scope::WebHistory`).
    pub const WEB_HISTORY: u16 = 48;
    /// Open browser tabs across running macOS browsers (`Scope::BrowserTabs`).
    pub const BROWSER_TABS: u16 = 49;
    /// Screenshots scope rows (`Scope::Screenshots`).
    pub const SCREENSHOTS: u16 = 50;
    /// Screen capture commands (`capture:*` programs); has no rows.
    pub const CAPTURE: u16 = 51;
    /// Built-in calendar plugin (`Scope::Root` Up Next and `Scope::Calendar` My Schedule).
    pub const CALENDAR: u16 = 52;
    /// Contacts scope rows (`Scope::Contacts`).
    pub const CONTACTS: u16 = 53;
    /// Reminders scope rows (`Scope::Reminders`).
    pub const REMINDERS: u16 = 54;
    /// Add Reminder tail row appended in `Scope::Reminders` and `Scope::ReminderAdd`.
    pub const REMINDERS_TAIL: u16 = 55;
    /// Notes scope rows (`Scope::AppNotes`).
    pub const APP_NOTES: u16 = 56;
    /// Create Apple Note / Create Note tail row appended in `Scope::AppNotes` and
    /// `Scope::AppNoteCreate`; never learns and is never a shortcut target.
    pub const APP_NOTES_TAIL: u16 = 57;
    /// Static Unicode CLDR emoji catalog (`Scope::Emoji`, `FLASH_CONFIG_FLAG2_EMOJI`).
    pub const EMOJI: u16 = 58;
    /// Built-in and Quicklink-overridden `!bang` search shortcuts (`FLASH_CONFIG_FLAG2_SMALL_WINS`).
    pub const BANGS: u16 = 59;
    /// Downloads and Recent Files views backed by the file index (`FLASH_CONFIG_FLAG2_SMALL_WINS`).
    pub const RECENT_FILES: u16 = 60;
    /// First-party local Markdown notes (`Scope::FlashNotes`, `FLASH_CONFIG_FLAG2_NOTES`).
    pub const FLASH_NOTES: u16 = 61;
    /// First-party local tasks / todo (`Scope::FlashTasks`, `FLASH_CONFIG_FLAG2_NOTES`).
    pub const FLASH_TASKS: u16 = 62;
    /// Hierarchical in-RAM folder drill-down (`Scope::FolderBrowse`, `FLASH_CONFIG_FLAG2_PACK16_A`).
    pub const FOLDER_BROWSE: u16 = 63;
    /// In-RAM largest and oldest file hunter (`Scope::LargeFiles`, `FLASH_CONFIG_FLAG2_PACK16_A`).
    pub const LARGE_FILES: u16 = 64;
    /// Local Git repositories and branches (`Scope::GitRepos`, `FLASH_CONFIG_FLAG2_PACK16_A`).
    pub const GIT_REPOS: u16 = 65;
    /// SSH host launcher parsed from `~/.ssh/config` (`Scope::SshHosts`, `FLASH_CONFIG_FLAG2_PACK16_A`).
    pub const SSH_HOSTS: u16 = 66;
    /// Offline Cron & Regex tester (`Scope::DevTester`, `FLASH_CONFIG_FLAG2_PACK16_A`).
    pub const DEV_TESTER: u16 = 67;
    /// RAM-only multi-file buffer (`Scope::FileBuffer`, `FLASH_CONFIG_FLAG2_PACK16_B`).
    pub const FILE_BUFFER: u16 = 68;
    /// Batch Rename (`Scope::BatchRename`, `FLASH_CONFIG_FLAG2_PACK16_B`).
    pub const BATCH_RENAME: u16 = 69;
    /// Local Docker container control (`Scope::Docker`, `FLASH_CONFIG_FLAG2_PACK16_C`).
    pub const DOCKER: u16 = 70;
    /// RAM-only FIFO / LIFO paste stack (`Scope::PasteStack`, `FLASH_CONFIG_FLAG2_PACK16_C`).
    pub const PASTE_STACK: u16 = 71;
    /// Workspaces scene launcher (`Scope::Workspaces`, `FLASH_CONFIG_FLAG2_PACK16_D`).
    pub const WORKSPACES: u16 = 72;
    /// App Shortcut Cheatsheet (`Scope::ShortcutCheatsheet`, `FLASH_CONFIG_FLAG2_PACK16_E`).
    pub const SHORTCUT_CHEATSHEET: u16 = 73;
    /// Offline 2FA / OTP generator and extractor (`Scope::Otp`, `FLASH_CONFIG_FLAG2_PACK16_E`).
    pub const OTP: u16 = 74;
    /// Pinned floating web documentation URLs (`Scope::FloatingWebDocs`, `FLASH_CONFIG_FLAG2_PACK16_F`).
    pub const FLOATING_WEB_DOCS: u16 = 75;
    /// Hyper Key chord-to-target mappings (`Scope::HyperKey`, `FLASH_CONFIG_FLAG2_PACK16_F`).
    pub const HYPER_KEY: u16 = 76;
    /// Fast Image Tools (`Scope::ImageTools`, `FLASH_CONFIG_FLAG2_PACK16_G`).
    pub const IMAGE_TOOLS: u16 = 77;
    /// Disk Space Map & Dev Cache Hunter (`Scope::DiskCacheHunter`, `FLASH_CONFIG_FLAG2_PACK36_A`).
    pub const DISK_CACHE_HUNTER: u16 = 78;
    /// File Integrity & Hash Verifier (`Scope::FileHash`, `FLASH_CONFIG_FLAG2_PACK36_A`).
    pub const FILE_HASH: u16 = 79;
    /// Rule-based folder automation (`Scope::FolderRules`, `FLASH_CONFIG_FLAG2_PACK36_B`).
    pub const FOLDER_RULES: u16 = 80;
    /// One-click LAN file drop server (`Scope::LanDrop`, `FLASH_CONFIG_FLAG2_PACK36_B`).
    pub const LAN_DROP: u16 = 81;
    /// Hosts & Local DNS Profiles (`Scope::HostsProfiles`, `FLASH_CONFIG_FLAG2_PACK36_C`).
    pub const HOSTS_PROFILES: u16 = 82;
    /// Environment Variables & PATH Inspector (`Scope::EnvManager`, `FLASH_CONFIG_FLAG2_PACK36_C`).
    pub const ENV_MANAGER: u16 = 83;
    /// Duplicate File & Photo Finder (`Scope::DuplicateFinder`, `FLASH_CONFIG_FLAG2_PACK30_A`).
    pub const DUPLICATE_FINDER: u16 = 84;
    /// One-Click Desktop Tidy (`Scope::DesktopTidy`, `FLASH_CONFIG_FLAG2_PACK30_A`).
    pub const DESKTOP_TIDY: u16 = 85;
    /// Startup & Background Services Inspector (`Scope::StartupServices`, `FLASH_CONFIG_FLAG2_PACK36_D`).
    pub const STARTUP_SERVICES: u16 = 86;
    /// Universal Archive Inspector & Safe Extractor (`Scope::ArchiveInspector`, `FLASH_CONFIG_FLAG2_PACK36_D`).
    pub const ARCHIVE_INSPECTOR: u16 = 87;
    /// App Leftover & Data Inspector (`Scope::AppLeftovers`, `FLASH_CONFIG_FLAG2_PACK36_E`).
    pub const APP_LEFTOVERS: u16 = 88;
    /// Local X.509 PEM/DER Certificate Inspector (`Scope::CertInspector`, `FLASH_CONFIG_FLAG2_PACK36_E`).
    pub const CERT_INSPECTOR: u16 = 89;
    /// Project Folder Template Scaffolder (`Scope::FolderTemplates`, `FLASH_CONFIG_FLAG2_PACK30_B`).
    pub const FOLDER_TEMPLATES: u16 = 90;
    /// Offline Password Strength & Entropy Auditor (`Scope::PasswordAudit`, `FLASH_CONFIG_FLAG2_PACK30_B`).
    pub const PASSWORD_AUDIT: u16 = 91;
    /// Folder Diff & BLAKE3 Content Compare (`Scope::DirCompare`, `FLASH_CONFIG_FLAG2_PACK36_F`).
    pub const DIR_COMPARE: u16 = 92;
    /// Composable Offline `.gitignore` Generator & Matcher (`Scope::GitignoreGen`, `FLASH_CONFIG_FLAG2_PACK36_F`).
    pub const GITIGNORE_GEN: u16 = 93;
    /// Offline Markdown Table/TOC/Links Formatter (`Scope::MarkdownTools`, `FLASH_CONFIG_FLAG2_PACK30_C`).
    pub const MARKDOWN_TOOLS: u16 = 94;
    /// Offline IPv4/IPv6 CIDR Subnet Calculator (`Scope::SubnetCalc`, `FLASH_CONFIG_FLAG2_PACK30_C`).
    pub const SUBNET_CALC: u16 = 95;
    /// Offline `.env` Diff & Template Validator (`Scope::EnvDiff`, `FLASH_CONFIG_FLAG2_PACK30_D`).
    pub const ENV_DIFF: u16 = 96;
    /// Offline HTTP/cURL & Query-String Inspector (`Scope::HttpInspector`, `FLASH_CONFIG_FLAG2_PACK30_D`).
    pub const HTTP_INSPECTOR: u16 = 97;
    /// Flash Focus live session status row in Root Search.
    pub const FOCUS: u16 = 98;
    /// Ids from here through 0xFFFF are given to no plugin: bridge v1 published them as reserved,
    /// and plugin ids are never reused.
    pub const RESERVED_FIRST: u16 = 0x8000;
}

/// Kinds of events the core sends to the app's callback.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventKind {
    /// A result block is ready; the payload is an owned block.
    Results = 1,
    /// The data under the last search changed; the payload is NULL and the app re-searches.
    ResultsStale = 2,
    /// Settings of one section changed; the payload names the section and is borrowed.
    SettingsChanged = 3,
    /// A background error (database, config, watcher); the payload is borrowed.
    Error = 4,
    /// The file index's state or scan counts changed; the payload is a borrowed status.
    IndexProgress = 5,
    /// The dangling-shortcut counts changed; the payload is a borrowed pair.
    ShortcutsDanglingChanged = 6,
    /// A plugin's `run` action asked for a follow-up; the payload is a borrowed plugin action.
    PluginAction = 7,
    /// The installed plugins or their states changed; the payload is NULL and the app re-reads
    /// the plugin list.
    PluginsChanged = 8,
    /// A core-managed program run ended; the payload is a borrowed `ProgramDone`.
    ProgramDone = 9,
    /// A fetched secret is ready to copy or failed; the payload is a borrowed `SecretReady`.
    SecretReady = 10,
    /// Bitwarden's vault lock state or deadline changed; the payload is a borrowed `VaultState`.
    VaultState = 11,
    /// A plugin declaring secrets is about to spawn; the payload is a borrowed `FlashStr` plugin id.
    PluginSecretsWanted = 12,
    /// Store rows, catalog, or notices changed; payload is NULL.
    StoreChanged = 13,
    /// One or more store plugins were revoked; payload is a borrowed `StoreNoticeEvent`.
    StoreNotice = 14,
    /// A form page's errors, suggestions, or submitting state changed; borrowed `FlashPageEvent`.
    PageState = 15,
    /// A fetched plugin image is ready or refused; borrowed `FlashImageEvent`.
    PluginImage = 16,
    /// A plugin's menu-bar item changed or was toggled; payload is a borrowed `FlashStr` plugin id.
    PluginMenuChanged = 17,
    /// The app should recognize text from the image named in the borrowed `ImageTextRequest`.
    ImageTextWanted = 21,
    /// Calendar accounts, calendars, or cached events changed; payload is `FlashCalendarChange`.
    CalendarChanged = 22,
    /// First-party local notes or tasks changed; payload is NULL and open windows refresh.
    NotesChanged = 23,
    /// A plugin system capability requested an asynchronous OS RPC call; answered via
    /// `flash_plugin_host_reply`.
    PluginHostCall = 24,
    /// Flash Focus session or category state changed; payload is NULL.
    FocusChanged = 26,
    /// Offline Dictation history or state changed; payload is NULL.
    DictationChanged = 27,
    /// Flash AI stream, chats, commands, models, or memories changed; payload is NULL.
    AiChanged = 28,
    /// Flash MCP Hub gateway, servers, clients, ACL, or watch events changed; payload is NULL.
    McpChanged = 29,
    /// Flash Browser Extension bridge status, connected browsers, or Focus blocking rules changed;
    /// payload is NULL.
    BrowserBridgeChanged = 30,
    /// Theme Studio, Root Search Widgets, Scheduled Encrypted Backups, BYO-Folder Sync, or Cloud
    /// Sync E2EE state changed; payload is NULL.
    StudioChanged = 31,
}

pub use crate::plugins::external::host_rpc::{
    MAX_HOST_REPLY_BYTES, PluginHostCallRequest, PluginHostOp, PluginHostReplyStatus,
};
pub use flash_plugin_protocol::system_caps::EnvInfo as PluginEnv;

/// Kind of one line in a store detail list (`FLASH_LIST_KIND_STORE_DETAIL`). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StoreLineKind {
    /// Entry title heading.
    Title = 0,
    /// Author / version / verified or built-in subtitle.
    Byline = 1,
    /// Body paragraph text.
    Paragraph = 2,
    /// Section heading (e.g. "Asks for", "What's new").
    Heading = 3,
    /// Bulleted capability, permission, or finding line.
    Item = 4,
    /// Negative capability line (e.g. "No files or folders").
    ItemNone = 5,
    /// Secondary trust or informational note.
    Note = 6,
    /// Safety or compatibility warning line.
    Warning = 7,
    /// Monospaced source code text.
    Code = 8,
}

/// Store detail line flag: a right added by a pending update.
pub const STORE_LINE_FLAG_NEW: u32 = 1;

/// Kind of a store notice. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StoreNoticeKind {
    /// One or more installed store plugins were revoked by the signed kill list.
    Revoked = 1,
    /// No successful store safety check completed for 30 days.
    CheckStale = 2,
    /// A store plugin update requires additional rights and waits for user approval.
    UpdateRights = 3,
}

/// Payload for [`EventKind::StoreNotice`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreNoticeEvent {
    /// Notice kind.
    pub kind: StoreNoticeKind,
    /// Monotonically increasing notice identifier (never reused).
    pub notice_id: u64,
    /// Human-readable notification title.
    pub title: String,
    /// Human-readable notification body.
    pub body: String,
}

/// How a core-managed program run ended. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProgramOutcome {
    /// Exited normally; `exit_code` holds the code (0 is success).
    Exited = 0,
    /// Ended on Unix by a signal Flash did not send; `exit_code` holds the signal number.
    Signalled = 1,
    /// Killed at its deadline with its process group or job.
    TimedOut = 2,
    /// The program could not be started.
    NotStarted = 3,
    /// The concurrent program limit was reached; nothing started.
    Busy = 4,
    /// This row already has a live run; nothing started.
    AlreadyRunning = 5,
    /// Stopped by `cancel_program` or leaving the output scope.
    Cancelled = 6,
    /// Stopped because captured output exceeded the run's byte cap.
    OutputCapped = 7,
}

/// Completion payload for [`EventKind::ProgramDone`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramDone {
    /// How the run ended.
    pub outcome: ProgramOutcome,
    /// The run id returned by `run_program`.
    pub run_id: u64,
    /// The `PluginId` of the row that started the run.
    pub plugin: u16,
    /// Process exit code or signal number when applicable; 0 otherwise.
    pub exit_code: i32,
    /// Human-readable status words from the owning plugin, or empty when the app formats it.
    pub message: String,
}

/// Outcome of a password-manager secret fetch. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecretOutcome {
    /// `secret` holds the UTF-8 bytes to copy.
    Copied = 0,
    /// `message` explains why the fetch failed; `secret` is empty.
    Failed = 1,
}

/// Kind of secret fetched from a password manager. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecretKind {
    /// A login password.
    Password = 0,
    /// A one-time password code.
    OneTimeCode = 1,
}

/// Payload for [`EventKind::SecretReady`].
pub struct SecretReady {
    /// Whether the fetch succeeded or failed.
    pub outcome: SecretOutcome,
    /// Run id returned by `flash_secret_fetch`.
    pub run_id: u64,
    /// UTF-8 secret bytes on `Copied`, wiped on drop; empty on `Failed`.
    pub secret: flash_plugin_host::SecretBytes,
    /// Failure explanation on `Failed`; empty on `Copied`.
    pub message: String,
    /// Whether this secret is a password or a one-time code.
    pub kind: SecretKind,
    /// Milliseconds before the app clears the clipboard if still ours; 0 means never.
    pub clear_after_ms: u32,
}

impl std::fmt::Debug for SecretReady {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretReady")
            .field("outcome", &self.outcome)
            .field("run_id", &self.run_id)
            .field("secret", &"***")
            .field("message", &self.message)
            .field("kind", &self.kind)
            .field("clear_after_ms", &self.clear_after_ms)
            .finish()
    }
}

/// Lock state of the Bitwarden vault. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VaultStatus {
    /// The vault is locked; no session key is held.
    Locked = 0,
    /// The vault is unlocked; a session key is held in RAM.
    Unlocked = 1,
}

/// Payload for [`EventKind::VaultState`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultState {
    /// Current lock status.
    pub status: VaultStatus,
    /// Unlock run id this answers, or 0 for a lock or deadline refresh.
    pub run_id: u64,
    /// Failure explanation on a failed unlock; empty otherwise.
    pub message: String,
    /// Milliseconds until the app should call `expire_passwords`; 0 when locked.
    pub lock_after_ms: u64,
}

/// Bytes of the dangling-counts payload: `struct_size`, aliases, hotkeys, reserved.
pub const SHORTCUTS_DANGLING_LEN: usize = 16;

/// The bridge ABI version: 1 for bridge v1, and it stays 1 while every v1 rule holds.
pub const ABI_VERSION: u32 = 1;

/// The value type of a setting. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingKind {
    /// `true` or `false`.
    Bool = 0,
    /// A 64-bit integer.
    Integer = 1,
    /// A 64-bit float; an integer is accepted and read as a float.
    Float = 2,
    /// A string.
    String = 3,
    /// An array of strings.
    StringList = 4,
    /// A table of string to string, such as item key = shortcut.
    StringMap = 5,
    /// A table of string to array of strings, such as item key = aliases.
    StringListMap = 6,
}

/// What the app does for a picked row.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionKind {
    /// Nothing to do.
    None = 0,
    /// Open an application by its launch value.
    OpenApp = 1,
    /// Open a file by path.
    OpenFile = 2,
    /// Open a URL.
    OpenUrl = 3,
    /// Copy the text to the clipboard.
    CopyText = 4,
    /// Paste the text into the frontmost app.
    PasteText = 5,
    /// Run a named system command.
    System = 6,
    /// Show a named sub-list inside flash.
    ShowList = 7,
    /// Paste clipboard item `arg` (its hex id) with every format it has; the app reads it with
    /// `flash_clip_get`.
    PasteClip = 8,
    /// Paste a calculator result (`arg`, the copy form) into the frontmost app.
    PasteCalcResult = 9,
    /// Show `arg`, an absolute path, selected in the OS file manager.
    RevealFile = 10,
    /// Run one of flash's own commands named by `arg` (`settings`, `whats_new`, `quit`,
    /// `reload_apps`); the app ignores names it does not know.
    FlashCommand = 11,
    /// Copy clipboard item `arg` (its hex id) with every format it has, without pasting; the app
    /// reads it with `flash_clip_get`.
    CopyClip = 12,
    /// Open the sub-list named before the LF in `arg` (`files`, `clipboard`) and search it for the
    /// text after the LF (may be empty); the panel stays. Only cores with the fallbacks flag make it.
    SearchList = 13,
    /// Open an installed plugin's scope: `arg` is the plugin id, an LF, then the text to search
    /// (may be empty); the panel stays.
    OpenPlugin = 14,
    /// Replace the search text with `arg` in the current scope and search it; the panel stays.
    SetQuery = 15,
    /// The plugin performs it; the panel stays, and a plugin action event may follow.
    Pending = 16,
    /// Show `arg` (one line) in the panel's status line while the panel stays; `PLUGIN_ACTION` only.
    ShowMessage = 17,
    /// Copy an image file to the clipboard; `arg` is `<png|gif|jpeg>\n<absolute path>`.
    CopyImage = 18,
    /// Copy a file reference to the clipboard; `arg` is `<absolute path>`.
    CopyFile = 19,
    /// Paste only the plain text of the clip with this hex id; its HTML and RTF are left out.
    PasteClipPlain = 20,
    /// Run the program for the row's item key through `flash_program_run` after the panel hides.
    RunProgram = 21,
    /// Ask the process identified by `arg` (`"<pid>.<start_us>"`) to quit cleanly.
    QuitProcess = 22,
    /// Force-quit the process identified by `arg` (`"<pid>.<start_us>"`) at once.
    ForceQuitProcess = 23,
    /// Set the default audio device; `arg` is `"output"` or `"input"`, LF, then the device UID.
    SetAudioDevice = 24,
    /// Timer, pomodoro, or keep-awake state changed; `arg` is empty; app reconciles from `timer_list`.
    TimersChanged = 25,
    /// Place the front window with the built-in or custom window command named by `arg`.
    Window = 26,
    /// Apply the saved window layout whose database id is `arg`.
    WindowLayout = 27,
    /// Copy `arg` as plain text marked confidential and restricted to the current device; Flash's
    /// clipboard history never records it, and the app clears the clipboard after a timeout if it
    /// still holds this copy.
    CopyConcealed = 28,
    /// Show the system colour sampler with the panel hidden and report the picked sRGB colour to
    /// `flash_color_picked`; `arg` is empty.
    PickColor = 29,
    /// Paste `arg`, a text produced by Flash (a generated value or transform), into the front app
    /// with temporary-paste markers and restore; never a snippet.
    PasteResult = 30,
    /// Focus the open window whose token is `arg`.
    FocusWindow = 31,
    /// Render `arg` with `flash_snippet_render`, paste it, and place the caret at `cursor_at`.
    PasteSnippet = 32,
    /// Render `arg` with `flash_snippet_render` and copy it; `cursor_at` is ignored.
    CopySnippet = 33,
    /// Press the menu bar item whose token is `arg` in the app whose menus were fed.
    PressMenuItem = 34,
    /// Open the system's dictionary app at the word or phrase in `arg`.
    ShowDefinition = 35,
    /// Open one or more paths with a named application; `arg` is `mode LF app LF path (LF path)*`.
    OpenInApp = 36,
    /// Switch to `Scope::Output` and run the shell command named by `arg` (`<run_key>\n<command>`).
    RunWithOutput = 37,
    /// Open a terminal tab, window, profile, or command described by `arg` (five LF-separated fields).
    OpenTerminal = 38,
    /// Hide the panel, then call `flash_secret_fetch` with `arg` (decimal request id).
    CopySecret = 39,
    /// Turn the search field into a password field for provider `arg`; Enter calls `flash_passwords_unlock`.
    AskMasterPassword = 40,
    /// Open the target after the first LF with the application whose launch value is before it.
    OpenWith = 41,
    /// Collect arguments for quicklink `<id>` (before LF; optional `:alt` suffix when the
    /// alternate pick inverted where it opens; optional first value after LF), render with
    /// `flash_quicklink_render`, and open the resulting link.
    OpenQuicklink = 42,
    /// Paste clipboard item `<hex>` (before LF) in only the format named after LF (`rtf`, `html`,
    /// `html_source`, `paths`), using a marked temporary paste.
    PasteClipAs = 43,
    /// Paste clipboard item `<hex>` in all its formats using a marked temporary paste so history
    /// is untouched and the clipboard is restored afterward.
    PasteClipUnrecorded = 44,
    /// Render and display a QR code for `arg` (or the QR command's argument value when empty).
    ShowQrCode = 45,
    /// Connect or disconnect a paired Bluetooth device; `arg` is `"connect"` or `"disconnect"`, LF, address.
    SetBluetoothConnection = 46,
    /// Join a Wi-Fi network using credentials held by the OS; `arg` is the SSID.
    JoinWifiNetwork = 47,
    /// Ask the OS once for Location access so Wi-Fi network names become visible; `arg` is empty.
    AllowWifiNames = 48,
    /// Hide the launcher and open Settings at the plugin whose id is `arg`.
    OpenPluginSettings = 49,
    /// The core runs a store task (`install`, `update`, `uninstall`, `remove`, `dismiss`, `check`,
    /// `publish`, `refresh`); the panel stays and `ResultsStale` / `StoreChanged` follow.
    StoreTask = 50,
    /// Enter `Scope::StoreSource` for the plugin id in `arg`.
    OpenStoreSource = 51,
    /// Prompt the user for a plugin folder, run `store_publish_prepare` off the UI thread, then
    /// open the `"store-publish"` list.
    PublishPlugin = 52,
    /// Show page number after LF for plugin id before LF (`PLUGIN_ACTION` only); 0 returns to scope rows.
    ShowPage = 53,
    /// Hide the launcher panel (`PLUGIN_ACTION` only); `arg` is empty.
    HidePanel = 54,
    /// Save file at absolute path before LF with suggested name after LF, marking it downloaded.
    SaveFile = 55,
    /// Open an app-object scope named before LF and fill it through the route after LF
    /// (`"finder"`, `"explorer"`, `"safari"`, `"chromium"`, or empty when the target app is not in
    /// front); the panel stays.
    OpenAppObjects = 56,
    /// Create a plugin from template id before LF and name after LF; call `flash_plugin_create` off main.
    CreatePlugin = 57,
    /// Toggle play/pause on the player identified by `arg` (the row's token); the panel hides first.
    TogglePlayback = 58,
    /// Open `arg` (an address `flash_web_check` answered `PANEL` for) inside Flash's web panel;
    /// the launcher stays. Only cores created with `FLASH_CONFIG_FLAG_WEB_PANEL` produce it.
    OpenWebPanel = 59,
    /// Browser tab action (`mode LF app LF window LF tab LF url`, or `allow LF app`).
    BrowserTab = 60,
    /// Paste the image file named by `arg` (`"<type>\n<absolute path>"`) into the front app as a
    /// temporary paste (write with transient and own markers, post paste shortcut, restore).
    PasteImage = 61,
    /// Read the screenshot folders and ask `screenshots_latest` with `arg` (`"paste"` or `"copy"`),
    /// then perform the returned action (`PasteImage` or `CopyImage`).
    LatestScreenshot = 62,
    /// Core runs a calendar background task (`arg`: `"refresh"`). Keep the panel open.
    CalendarTask = 63,
    /// Open the native Calendar day/week window (`arg`: optional event item key or empty).
    OpenCalendarWindow = 64,
    /// Mark the open reminder identified by `arg` (ephemeral token) completed; panel stays open.
    CompleteReminder = 70,
    /// Mark the completed reminder identified by `arg` (ephemeral token) open again; panel stays open.
    ReopenReminder = 71,
    /// Add a reminder whose title is `arg` to the default list; panel hides immediately.
    AddReminder = 72,
    /// Open the note identified by `arg` (ephemeral token) in the notes app; panel hides first.
    ShowAppNote = 73,
    /// Create a note whose body text is `arg` in the default folder and open it; panel hides first.
    CreateAppNote = 74,
    /// Engage the Clean Keyboard lock overlay (`FLASH_CONFIG_FLAG2_SMALL_WINS`); `arg` is empty.
    CleanKeyboard = 75,
    /// Open the floating Markdown Notes & Tasks window (`arg`: note id, `"new"`, `"tab:tasks"`,
    /// `"task:<id>"`, or empty).
    OpenFlashNotesWindow = 76,
    /// Quick-added a local Flash task (`arg`: created task id); panel stays open and refreshes.
    QuickAddFlashTask = 77,
}

/// Bitmask for `SearchRequest.clip_kinds`: plain text clips.
pub const CLIP_KINDS_TEXT: u32 = 1;
/// Bitmask for `SearchRequest.clip_kinds`: image clips.
pub const CLIP_KINDS_IMAGE: u32 = 2;
/// Bitmask for `SearchRequest.clip_kinds`: file-list clips.
pub const CLIP_KINDS_FILES: u32 = 4;
/// All valid bits of `SearchRequest.clip_kinds`.
pub const CLIP_KINDS_MASK: u32 = CLIP_KINDS_TEXT | CLIP_KINDS_IMAGE | CLIP_KINDS_FILES;

/// How a row was picked.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pick {
    /// The main action.
    Primary = 0,
    /// The alternate action.
    Alternate = 1,
    /// The third action of a plugin row.
    Action3 = 2,
    /// The fourth action of a plugin row.
    Action4 = 3,
    /// The fifth action of a plugin row.
    Action5 = 4,
    /// The sixth action of a plugin row.
    Action6 = 5,
    /// The seventh action of a plugin row.
    Action7 = 6,
    /// The eighth action of a plugin row.
    Action8 = 7,
    /// A text clip pasted without its rich formats.
    PlainText = 8,
    /// A password row's username, answered with `CopyText`.
    Username = 9,
    /// Paste a text clip's RTF and plain text representations.
    PasteRtf = 10,
    /// Paste a text clip's HTML and plain text representations.
    PasteHtml = 11,
    /// Paste a text clip's raw HTML markup as plain text.
    PasteHtmlSource = 12,
    /// Paste a files clip's paths, one per line, as plain text.
    PastePaths = 13,
    /// Copy the text read from this image clip or screenshot row.
    ImageText = 14,
}

impl Pick {
    /// The pick with this ABI number, if there is one.
    #[must_use]
    pub fn from_u32(value: u32) -> Option<Pick> {
        match value {
            0 => Some(Pick::Primary),
            1 => Some(Pick::Alternate),
            2 => Some(Pick::Action3),
            3 => Some(Pick::Action4),
            4 => Some(Pick::Action5),
            5 => Some(Pick::Action6),
            6 => Some(Pick::Action7),
            7 => Some(Pick::Action8),
            8 => Some(Pick::PlainText),
            9 => Some(Pick::Username),
            10 => Some(Pick::PasteRtf),
            11 => Some(Pick::PasteHtml),
            12 => Some(Pick::PasteHtmlSource),
            13 => Some(Pick::PastePaths),
            14 => Some(Pick::ImageText),
            _ => None,
        }
    }
}

pub use crate::abi_scope::Scope;
