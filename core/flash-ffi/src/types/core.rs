//! Core handle, config, event kinds, logging enums, result block layout and plugin ids.

use std::ffi::c_void;

use super::account::FlashHostServices;
use super::status::FlashStr;

/// The app's event callback.
///
/// Called only from core threads, never inline on the caller's thread, and never while a core
/// lock is held. It may call back into the core (re-entry is allowed) but must not call
/// `flash_core_free` on the core that is calling it. No callback runs after `flash_core_free`
/// returns. What `payload` is depends on `kind`:
///
/// `FLASH_EVENT_KIND_RESULTS`: an owned `FlashResultHeader *`. Ownership moves to the app, which
/// always frees it with `flash_results_free`, stale blocks included.
///
/// `FLASH_EVENT_KIND_RESULTS_STALE`: NULL. The data under the last search changed; re-run it.
///
/// `FLASH_EVENT_KIND_SETTINGS_CHANGED`: a `const FlashStr *` naming the section whose settings
/// changed (`core`, a plugin's section). Borrowed: valid only until the callback returns.
///
/// `FLASH_EVENT_KIND_ERROR`: a `const FlashError *` describing a background error (a database
/// moved aside, a broken config.toml, a write that failed). Borrowed: valid only until the
/// callback returns, and the app must not call `flash_error_free` on it.
///
/// `FLASH_EVENT_KIND_INDEX_PROGRESS`: a `const FlashIndexStatus *` with the file index's state and
/// counts (counts only, never a path). Borrowed: valid only until the callback returns. It comes
/// after the index is opened (READY or EMPTY, with DISCARDED when a damaged file was deleted),
/// at least every 250 ms during a scan (SCANNING), at its end (READY), when STALE changes and
/// whenever a root's state changes (`flash_index_roots`).
///
/// `FLASH_EVENT_KIND_SHORTCUTS_DANGLING_CHANGED`: a `const FlashShortcutsDangling *` with the
/// counts `flash_shortcuts_dangling` returns now. Borrowed: valid only until the callback
/// returns, and never freed. Silent until the first successful `flash_apps_sync` of the core,
/// which always sends one; after it, sent only when the pair changes.
///
/// `FLASH_EVENT_KIND_PLUGIN_ACTION`: a `const FlashPluginActionEvent *`: a plugin's run action
/// asked for a follow-up (open URL, open file, reveal file, copy text, paste text or set query).
/// Borrowed: valid only until the callback returns, and never freed (neither the event nor its
/// strings).
/// Perform it only while the panel shows that plugin's scope.
///
/// `FLASH_EVENT_KIND_PLUGINS_CHANGED`: NULL. The installed plugins or their states changed;
/// re-read `flash_plugin_list`.
///
/// `FLASH_EVENT_KIND_PROGRAM_DONE`: a `const FlashProgramDone *`, borrowed for the callback only
/// and never freed: a core-managed program run started by `flash_program_run` ended (`plugin` is
/// `FLASH_PLUGIN_APPLE_SHORTCUTS`, `FLASH_PLUGIN_SHELL`, `FLASH_PLUGIN_PACKAGES`,
/// `FLASH_PLUGIN_SPEED_TEST`, or `FLASH_PLUGIN_CAPTURE`).
///
/// `FLASH_EVENT_KIND_SECRET_READY`: a `const FlashSecretReady *`, borrowed for the callback only
/// and never freed: a secret fetch started by `flash_secret_fetch` succeeded or failed. Copy
/// `secret` inside the callback; the core wipes its bytes immediately after the callback returns.
///
/// `FLASH_EVENT_KIND_VAULT_STATE`: a `const FlashVaultState *`, borrowed for the callback only
/// and never freed: Bitwarden's vault lock state or idle lock deadline changed.
///
/// `FLASH_EVENT_KIND_ACCOUNT_CHANGED`: a `const FlashAccountChange *`, borrowed for the callback
/// only and never freed: the Flash account state or record changed; re-read `flash_account_get`.
///
/// `FLASH_EVENT_KIND_PLUGIN_SECRETS_WANTED`: a `const FlashStr *` naming the plugin id whose
/// secrets are wanted before spawn, borrowed for the callback only and never freed; answer off
/// the UI thread with `flash_plugin_secret_provide`.
///
/// `FLASH_EVENT_KIND_SYNC_CHANGED`: NULL. The account sync state, counts, or conflict list changed;
/// re-read `flash_sync_get` or `flash_sync_conflicts`.
///
/// `FLASH_EVENT_KIND_STORE_CHANGED`: NULL. The Store catalog, detail lines, or home notices
/// changed; re-search active Store scopes or re-read `flash_home` / `flash_store_detail`.
///
/// `FLASH_EVENT_KIND_STORE_NOTICE`: a `const FlashStoreNoticeEvent *`, borrowed for the callback
/// only and never freed: one or more installed store plugins were revoked; the app should post
/// one local system notification with `title` and `body`.
///
/// `FLASH_EVENT_KIND_PAGE_STATE`: a `const FlashPageEvent *`, borrowed for the callback only and
/// never freed: a form page's errors, suggestions, or submitting state changed; re-read
/// `flash_page_state`.
///
/// `FLASH_EVENT_KIND_PLUGIN_IMAGE`: a `const FlashImageEvent *`, borrowed for the callback only
/// and never freed: a fetched plugin image finished loading or failed; re-call
/// `flash_plugin_image_open`.
///
/// `FLASH_EVENT_KIND_PLUGIN_MENU_CHANGED`: a `const FlashStr *` carrying the plugin id, borrowed
/// for the callback only and never freed: that plugin's menu-bar / tray snapshot changed; re-read
/// `flash_plugin_menu`.
///
/// `FLASH_EVENT_KIND_OAUTH_CHANGED`: a `const FlashStr *` carrying the plugin id, borrowed for the
/// callback only and never freed: that plugin's OAuth state changed; re-read
/// `flash_plugin_oauth_get`.
///
/// `FLASH_EVENT_KIND_IMAGE_TEXT_WANTED`: a `const FlashImageTextRequest *`, borrowed for the
/// callback only and never freed: the app should read text from the image at `path` and answer with
/// `flash_image_text_recognized`.
///
/// `FLASH_EVENT_KIND_CALENDAR_CHANGED`: a `const FlashCalendarChange *`, borrowed for the callback
/// only and never freed: calendar accounts, calendars, or cached events changed; re-read
/// `flash_calendar_accounts`, `flash_calendar_list`, or `flash_calendar_events`, and act on any
/// `FLASH_CALENDAR_NOTICE_*` bit once.
///
/// `FLASH_EVENT_KIND_NOTES_CHANGED`: NULL. First-party local Markdown notes or Flash tasks changed;
/// open Notes/Tasks windows should re-read `flash_notes_list` or `flash_tasks_list`.
///
/// `FLASH_EVENT_KIND_PLUGIN_HOST_CALL`: a `const FlashPluginHostCallEvent *`, borrowed for the
/// callback only and never freed: an external plugin requested an asynchronous OS capability call
/// (`op_kind` is a `FlashPluginHostOp`); answer off the callback with `flash_plugin_host_reply`.
///
/// `FLASH_EVENT_KIND_PLUGIN_TOAST`: a `const FlashPluginToastEvent *`, borrowed for the callback
/// only and never freed: an external plugin emitted a live launcher toast (`is_hud == 0`) or a
/// floating HUD (`is_hud != 0`).
///
/// `FLASH_EVENT_KIND_FOCUS_CHANGED`: NULL. The active Flash Focus session or category list
/// changed; re-read `flash_focus_state_json`.
///
/// `FLASH_EVENT_KIND_DICTATION_CHANGED`: NULL. Offline dictation history or custom vocabulary
/// changed; re-read via `flash_dictation_command_json`.
///
/// `FLASH_EVENT_KIND_AI_CHANGED`: NULL. Flash AI stream, chats, custom commands, models, or
/// memories changed; re-read via `flash_ai_state_json` or `flash_ai_command_json`.
///
/// `FLASH_EVENT_KIND_MCP_CHANGED`: NULL. Flash MCP Hub gateway, servers, clients, ACL, or live
/// watch traffic changed; re-read via `flash_mcp_state_json` or `flash_mcp_command_json`.
///
/// `FLASH_EVENT_KIND_BROWSER_BRIDGE_CHANGED`: NULL. Flash Browser Extension bridge status,
/// connected browsers, or Focus website rules changed; re-read via `flash_browser_state_json`.
///
/// `FLASH_EVENT_KIND_STUDIO_CHANGED`: NULL. Theme Studio, Root Search Widgets, Scheduled Encrypted
/// Backups, BYO-Folder Sync, or Cloud Sync E2EE state changed; re-read via `flash_studio_state_json`.
///
/// `FLASH_EVENT_KIND_AGENTS_CHANGED`: NULL. Flash Agents projects, threads, runs, approvals,
/// automations, or live ambient presence changed; re-read via `flash_agents_state_json`.
///
/// Wrappers copy borrowed payloads inside the callback, before any thread hop. Unknown kinds
/// must be ignored and their payload neither read nor freed.
pub type FlashEventCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, kind: u32, payload: *const c_void)>;

/// Start-up configuration for `flash_core_new`.
///
/// `struct_size` must be at least 40, the size of the first version (`data_dir`, `callback`,
/// `ctx`); fields are only ever appended. A 40-byte config from an older app keeps working and
/// means a `.` decimal separator; a larger size from a newer app is accepted and only the known
/// prefix is read.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashConfig {
    /// `sizeof(FlashConfig)` as the app sees it.
    pub struct_size: u32,
    /// flash's data folder, UTF-8, non-empty; created if missing.
    pub data_dir: FlashStr,
    /// Event callback; NULL drops all events.
    pub callback: FlashEventCallback,
    /// Passed back to `callback` unchanged; must be usable from any thread.
    pub ctx: *mut c_void,
    /// The OS decimal separator for the calculator: 0 or `'.'` (0x2E) for a dot, `','`
    /// (0x2C) for a comma; anything else is `FLASH_STATUS_INVALID_ARGUMENT`. Read only when
    /// `struct_size >= 44`.
    pub decimal_separator: u32,
    /// `FLASH_CONFIG_FLAG_*` bits: behaviour an older app cannot perform, turned on by the app
    /// that can. `FLASH_CONFIG_FLAG_FALLBACKS` ends every root block with the fallback rows;
    /// `FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES` adds the Google and `DuckDuckGo` quicklinks once per
    /// database. An unknown bit is `FLASH_STATUS_INVALID_ARGUMENT`. Read only when
    /// `struct_size >= 56`; at offset 48, after the padding that follows `decimal_separator`, so an
    /// older app's padding is never read as flags.
    pub flags: u64,
    /// Absolute UTF-8 path to the `flash-box` helper executable; empty means sandboxed plugins are
    /// unavailable (`FLASH_PLUGIN_STATE_NO_BOX`). Read only when `struct_size >= 72`.
    pub box_helper: FlashStr,
    /// 32 random bytes from the OS's secure generator; read only when `struct_size >= 104`.
    /// Required, and not all zero, when `FLASH_CONFIG_FLAG_DEV_TOOLS` or
    /// `FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES` is set; ignored otherwise.
    /// The core copies the bytes into RAM only and never logs, persists or returns them; the app
    /// should overwrite its own buffer after `flash_core_new` returns.
    pub random_key: [u8; 32],
    /// App-provided OS keychain and proxy-settings callbacks; read only when `struct_size >= 112`.
    /// NULL disables accounts and box-plugin proxy support.
    pub host_services: *const FlashHostServices,
    /// Additional opt-in `FLASH_CONFIG_FLAG2_*` bits; read only when `struct_size >= 120`.
    pub flags2: u64,
}

/// `FlashConfig.flags` bit: root blocks end with the fallback rows (`FLASH_PLUGIN_FALLBACKS`),
/// whose action is `FLASH_ACTION_KIND_SEARCH_LIST` or `FLASH_ACTION_KIND_OPEN_URL`.
pub const FLASH_CONFIG_FLAG_FALLBACKS: u64 = 1;
/// `FlashConfig.flags` bit: seed the Google and `DuckDuckGo` quicklinks once per database; a seeded
/// quicklink the user deletes stays deleted.
pub const FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES: u64 = 2;
/// `FlashConfig.flags` bit: app rows list the extended app actions (`QUIT_APP` through
/// `UNINSTALL_APP`), including `WHILE_RUNNING` entries and macOS Control shortcuts.
pub const FLASH_CONFIG_FLAG_APP_ACTIONS: u64 = 4;
/// `FlashConfig.flags` bit: file and folder rows list the extended file actions (`OPEN_WITH`
/// through `EXCLUDE_FROM_INDEX`).
pub const FLASH_CONFIG_FLAG_FILE_ACTIONS: u64 = 8;
/// `FlashConfig.flags` bit: clipboard rows list `PIN_CLIP`/`UNPIN_CLIP` and, on text clips,
/// Paste as Plain Text (`FLASH_PICK_PLAIN_TEXT`).
pub const FLASH_CONFIG_FLAG_CLIP_ACTIONS: u64 = 16;
/// `FlashConfig.flags` bit: enable Volume Up/Down, Toggle Mute, Play/Pause, Next and Previous Track.
pub const FLASH_CONFIG_FLAG_MEDIA_COMMANDS: u64 = 32;
/// `FlashConfig.flags` bit: enable Quit All Apps, Show Desktop and Unhide All Apps.
pub const FLASH_CONFIG_FLAG_APP_COMMANDS: u64 = 64;
/// `FlashConfig.flags` bit: enable Toggle Hidden Files.
pub const FLASH_CONFIG_FLAG_HIDDEN_FILES_COMMAND: u64 = 128;
/// `FlashConfig.flags` bit: root lists this OS's System Settings panes (macOS) or Settings pages
/// (Windows).
pub const FLASH_CONFIG_FLAG_SETTINGS_PANES: u64 = 256;
/// `FlashConfig.flags` bit: root lists macOS Apple Shortcuts; `FLASH_STATUS_INVALID_ARGUMENT` on
/// non-macOS targets.
pub const FLASH_CONFIG_FLAG_APPLE_SHORTCUTS: u64 = 512;
/// `FlashConfig.flags` bit: enable Kill Process, `FLASH_SCOPE_PROCESSES`, and process end actions.
pub const FLASH_CONFIG_FLAG_PROCESSES: u64 = 1024;
/// `FlashConfig.flags` bit: enable Switch Audio Output/Input, audio scopes, and `SET_AUDIO_DEVICE`.
pub const FLASH_CONFIG_FLAG_AUDIO_DEVICES: u64 = 2048;
/// `FlashConfig.flags` bit: enable Timers command, timers root rows, `FLASH_SCOPE_TIMERS`, and `TIMERS_CHANGED`.
pub const FLASH_CONFIG_FLAG_TIMERS: u64 = 4096;
/// `FlashConfig.flags` bit: enable the Selected Text command, `FLASH_SCOPE_TEXT` and
/// `flash_text_input_set`.
pub const FLASH_CONFIG_FLAG_SELECTED_TEXT: u64 = 8192;
/// `FlashConfig.flags` bit: enable window management built-in and custom command rows and
/// `FLASH_ACTION_KIND_WINDOW`.
pub const FLASH_CONFIG_FLAG_WINDOWS: u64 = 16384;
/// `FlashConfig.flags` bit: enable saved window layout rows and `FLASH_ACTION_KIND_WINDOW_LAYOUT`.
pub const FLASH_CONFIG_FLAG_WINDOW_LAYOUTS: u64 = 32768;
/// `FlashConfig.flags` bit: rows list Disable and Reset Ranking in `flash_row_actions`.
pub const FLASH_CONFIG_FLAG_ROW_CONTROLS: u64 = 65536;
/// `FlashConfig.flags` bit: enable the UUID commands, `devtools` plugin rows (typed `#hex`
/// colours, random number, coin, dice, password), `FLASH_RECORD_KIND_COLOR`,
/// `FLASH_RECORD_KIND_GENERATOR`, `FLASH_ACTION_KIND_COPY_CONCEALED`, and
/// `FLASH_ACTION_KIND_PASTE_RESULT`. Requires a non-zero `random_key` in `FlashConfig`.
pub const FLASH_CONFIG_FLAG_DEV_TOOLS: u64 = 131_072;
/// `FlashConfig.flags` bit: enable the Pick Color command, `FLASH_ACTION_KIND_PICK_COLOR`, and
/// `flash_color_picked`.
pub const FLASH_CONFIG_FLAG_COLOR_PICKER: u64 = 262_144;
/// `FlashConfig.flags` bit: enable Switch Windows, `FLASH_SCOPE_OPEN_WINDOWS`,
/// `FLASH_ACTION_KIND_FOCUS_WINDOW`, and open-window row actions.
pub const FLASH_CONFIG_FLAG_OPEN_WINDOWS: u64 = 524_288;
/// `FlashConfig.flags` bit: at most one entry per row-action list may carry
/// `FLASH_ROW_ACTION_FLAG_TERTIARY`.
pub const FLASH_CONFIG_FLAG_TERTIARY_KEY: u64 = 1_048_576;
/// `FlashConfig.flags` bit: snippets with valid placeholders expand as
/// `FLASH_DECISION_KIND_EXPAND_TEMPLATE`, pick as `FLASH_ACTION_KIND_PASTE_SNIPPET` /
/// `FLASH_ACTION_KIND_COPY_SNIPPET`, and may be rendered with `flash_snippet_render`. Without
/// this bit they behave as plain text and `flash_snippet_render` is refused. Requires a non-zero
/// `random_key` in `FlashConfig`.
pub const FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES: u64 = 2_097_152;
/// `FlashConfig.flags` bit: enable Search Menu Items, `FLASH_SCOPE_MENU_ITEMS`, and
/// `FLASH_ACTION_KIND_PRESS_MENU_ITEM`.
pub const FLASH_CONFIG_FLAG_MENU_ITEMS: u64 = 4_194_304;
/// `FlashConfig.flags` bit: linkable rows list Copy Link (`FLASH_ROW_ACTION_KIND_COPY_LINK`) in
/// `flash_row_actions`.
pub const FLASH_CONFIG_FLAG_LINK_ENTRIES: u64 = 8_388_608;
/// `FlashConfig.flags` bit: enable Translate and Define Word scopes, `FLASH_RECORD_KIND_LOOKUP`,
/// `FLASH_ACTION_KIND_SHOW_DEFINITION`, `flash_lookup_answer`, and `flash_lookup_clear`.
pub const FLASH_CONFIG_FLAG_LOOKUPS: u64 = 16_777_216;
/// `FLASH_CONFIG_FLAG_CALC_HISTORY` bit: enable calculator history recording, `FLASH_SCOPE_CALCULATOR`,
/// `commands:calculator.history`, `FLASH_ROW_ACTION_KIND_SHOW_CALC_HISTORY`, and
/// `FLASH_ROW_ACTION_KIND_DELETE_CALC_ENTRY`.
pub const FLASH_CONFIG_FLAG_CALC_HISTORY: u64 = 33_554_432;
/// `FlashConfig.flags` bit: enable Editor Projects and Obsidian integrations,
/// `FLASH_SCOPE_PROJECTS`, `FLASH_SCOPE_OBSIDIAN`, and `FLASH_ACTION_KIND_OPEN_IN_APP`.
pub const FLASH_CONFIG_FLAG_INTEGRATIONS: u64 = 67_108_864;
/// `FlashConfig.flags` bit: enable Run Shell Command (`shell.run`), `>` root rows,
/// `FLASH_SCOPE_OUTPUT`, `FLASH_RECORD_KIND_OUTPUT_LINE`, and `FLASH_ACTION_KIND_RUN_WITH_OUTPUT`.
pub const FLASH_CONFIG_FLAG_SHELL: u64 = 134_217_728;
/// `FlashConfig.flags` bit: enable terminal tab/window rows, Warp launch configurations, Windows
/// Terminal profiles, `FLASH_ACTION_KIND_OPEN_TERMINAL`, and `flash_terminal_open_action`.
pub const FLASH_CONFIG_FLAG_TERMINALS: u64 = 268_435_456;
/// `FlashConfig.flags` bit: enable OS package manager rows, `FLASH_SCOPE_PACKAGES`, and
/// `FLASH_RECORD_KIND_PACKAGE` (still off until `[packages] enabled = true`).
pub const FLASH_CONFIG_FLAG_PACKAGES: u64 = 536_870_912;
/// `FlashConfig.flags` bit: enable 1Password entry command, `FLASH_SCOPE_ONEPASSWORD`,
/// `FLASH_RECORD_KIND_PASSWORD_ITEM`, `FLASH_ACTION_KIND_COPY_SECRET`, `FLASH_PICK_USERNAME`,
/// `FLASH_EVENT_KIND_SECRET_READY`, and `flash_secret_fetch`.
pub const FLASH_CONFIG_FLAG_ONEPASSWORD: u64 = 1_073_741_824;
/// `FlashConfig.flags` bit: enable Bitwarden entry commands, `FLASH_SCOPE_BITWARDEN`,
/// `FLASH_ACTION_KIND_ASK_MASTER_PASSWORD`, `FLASH_EVENT_KIND_VAULT_STATE`, and the
/// `flash_passwords_unlock` / `flash_passwords_lock` / `flash_passwords_expire` exports.
pub const FLASH_CONFIG_FLAG_BITWARDEN: u64 = 2_147_483_648;
/// `FlashConfig.flags` bit: enable tags on snippets and quicklinks, keyword-less snippets,
/// path quicklinks with Open With, `FLASH_SCOPE_SNIPPETS`, `FLASH_SCOPE_QUICKLINKS`, and
/// `FLASH_ROW_ACTION_KIND_SAVE_AS_QUICKLINK`.
pub const FLASH_CONFIG_FLAG_TEXT_RECORDS: u64 = 4_294_967_296;
/// `FlashConfig.flags` bit: enable delimiter-triggered and within-word snippet expansion modes.
pub const FLASH_CONFIG_FLAG_SNIPPET_EXPANSION_MODES: u64 = 8_589_934_592;
/// `FlashConfig.flags` bit: enable `{argument}` fields on snippets, quicklinks, and built-in
/// commands. Requires a non-zero `random_key` in `FlashConfig`.
pub const FLASH_CONFIG_FLAG_ARGUMENTS: u64 = 17_179_869_184;
/// `FlashConfig.flags` bit: enable clipboard tools (Rename, Edit Content, Save as Snippet,
/// Delete Entries, Paste as, Paste Sequentially).
pub const FLASH_CONFIG_FLAG_CLIP_TOOLS: u64 = 34_359_738_368;
/// `FlashConfig.flags` bit: enable Copy Text from QR Code on image clips.
pub const FLASH_CONFIG_FLAG_QR_DECODE: u64 = 68_719_476_736;
/// `FlashConfig.flags` bit: enable QR code generation (`FLASH_ACTION_KIND_SHOW_QR_CODE`,
/// `commands:text.qr_code`, `qr_code` text action, `FLASH_ROW_ACTION_KIND_SHOW_QR_CODE`).
pub const FLASH_CONFIG_FLAG_QR_CODES: u64 = 137_438_953_472;
/// `FlashConfig.flags` bit: enable System Monitor command and `FLASH_SCOPE_MONITOR`.
pub const FLASH_CONFIG_FLAG_MONITOR: u64 = 274_877_906_944;
/// `FlashConfig.flags` bit: enable IP Address command and `FLASH_SCOPE_IP_ADDRESSES`.
pub const FLASH_CONFIG_FLAG_IP_ADDRESSES: u64 = 549_755_813_888;
/// `FlashConfig.flags` bit: enable Speed Test command and `FLASH_SCOPE_SPEED_TEST`; macOS only
/// (`FLASH_STATUS_INVALID_ARGUMENT` on non-macOS targets).
pub const FLASH_CONFIG_FLAG_SPEED_TEST: u64 = 1_099_511_627_776;
/// `FlashConfig.flags` bit: enable Bluetooth Devices command, `FLASH_SCOPE_BLUETOOTH`, and
/// `FLASH_ACTION_KIND_SET_BLUETOOTH_CONNECTION`.
pub const FLASH_CONFIG_FLAG_BLUETOOTH: u64 = 2_199_023_255_552;
/// `FlashConfig.flags` bit: enable Wi-Fi and Toggle Wi-Fi commands, `FLASH_SCOPE_WIFI`,
/// `FLASH_ACTION_KIND_JOIN_WIFI_NETWORK`, `FLASH_ACTION_KIND_ALLOW_WIFI_NAMES`, and the `wifi_*`
/// system names.
pub const FLASH_CONFIG_FLAG_WIFI: u64 = 4_398_046_511_104;
/// `FlashConfig.flags` bit: enable Toggle Dark Mode in the command table.
pub const FLASH_CONFIG_FLAG_DARK_MODE_COMMAND: u64 = 8_796_093_022_208;
/// `FlashConfig.flags` bit: opt into answering `FLASH_EVENT_KIND_PLUGIN_SECRETS_WANTED` via
/// `flash_plugin_secret_provide`. Without this bit, no secret is asked for and every secret reads
/// as not provided.
pub const FLASH_CONFIG_FLAG_PLUGIN_SECRETS: u64 = 17_592_186_044_416;
/// `FlashConfig.flags` bit: enable account sync (`flash_sync_*` exports and `[sync]` settings).
/// Requires a non-zero `random_key` in `FlashConfig`.
pub const FLASH_CONFIG_FLAG_SYNC: u64 = 35_184_372_088_832;
/// `FlashConfig.flags` bit: enable the in-app Plugin Store commands, scopes, notices, and APIs.
pub const FLASH_CONFIG_FLAG_STORE: u64 = 70_368_744_177_664;
/// `FlashConfig.flags` bit: opt into plugin layouts (grid, agenda), pushed pages (list, detail,
/// reading, form), `fullOutput` scripts, and `SHOW_PAGE`/`HIDE_PANEL`/`SAVE_FILE` actions.
pub const FLASH_CONFIG_FLAG_PLUGIN_VIEWS: u64 = 140_737_488_355_328;
/// `FlashConfig.flags` bit: enable the Finder / Explorer Selection command,
/// `FLASH_SCOPE_FILE_SELECTION`, `FLASH_ACTION_KIND_OPEN_APP_OBJECTS`, and
/// `FLASH_ROW_ACTION_KIND_SHOW_INFO` on file, folder, and macOS app rows.
pub const FLASH_CONFIG_FLAG_FILE_SELECTION: u64 = 281_474_976_710_656;
/// `FlashConfig.flags` bit: enable currency, crypto, and public IP rows and the lazy rates worker.
/// Without it, the core never sends a rates request, starts no rates thread, and reads no rates file.
pub const FLASH_CONFIG_FLAG_RATES: u64 = 562_949_953_421_312;
/// `FlashConfig.flags` bit: opt into plugin menu-bar / tray items, persistence, and activation.
pub const FLASH_CONFIG_FLAG_PLUGIN_MENU_BAR: u64 = 1_125_899_906_842_624;
/// `FlashConfig.flags` bit: opt into the Create Plugin command and templates scope in developer mode.
pub const FLASH_CONFIG_FLAG_CREATE_PLUGIN: u64 = 2_251_799_813_685_248;
/// `FlashConfig.flags` bit: enable the Current Tab command, `FLASH_SCOPE_FRONT_TAB`,
/// `FLASH_RECORD_KIND_TAB`, and `FLASH_ROW_ACTION_KIND_ADD_TO_READING_LIST`.
pub const FLASH_CONFIG_FLAG_FRONT_TAB: u64 = 4_503_599_627_370_496;
/// `FlashConfig.flags` bit: enable the Now Playing command, `FLASH_SCOPE_NOW_PLAYING`,
/// `FLASH_RECORD_KIND_TRACK`, `FLASH_ACTION_KIND_TOGGLE_PLAYBACK`, and track row actions.
pub const FLASH_CONFIG_FLAG_NOW_PLAYING: u64 = 9_007_199_254_740_992;
/// `FlashConfig.flags` bit: enable Search Browser History and Search Bookmarks scopes and commands.
pub const FLASH_CONFIG_FLAG_BROWSERS: u64 = 18_014_398_509_481_984;
/// `FlashConfig.flags` bit: enable Flash's web panel (`FLASH_ACTION_KIND_OPEN_WEB_PANEL`,
/// `FLASH_SCOPE_WEB_HISTORY`, quicklink/fallback open-in-Flash, and plugin `openUrl` panel target).
/// Without it, every panel target answers `FLASH_ACTION_KIND_OPEN_URL` and nothing offers the panel.
pub const FLASH_CONFIG_FLAG_WEB_PANEL: u64 = 36_028_797_018_963_968;
/// `FlashConfig.flags` bit: enable plugin OAuth sign-in (`flash_plugin_oauth_*`, `auth.token`,
/// `FLASH_EVENT_KIND_OAUTH_CHANGED`). Without it, plugin OAuth exports return `NOT_FOUND`.
pub const FLASH_CONFIG_FLAG_PLUGIN_OAUTH: u64 = 72_057_594_037_927_936;
/// `FlashConfig.flags` bit: enable Search Tabs command, `FLASH_SCOPE_BROWSER_TABS`,
/// `FLASH_ACTION_KIND_BROWSER_TAB`, and `flash_browser_tabs_set` (macOS).
pub const FLASH_CONFIG_FLAG_BROWSER_TABS: u64 = 144_115_188_075_855_872;
/// `FlashConfig.flags` bit: enable Search Screenshots, Paste/Copy Latest Screenshot,
/// `FLASH_SCOPE_SCREENSHOTS`, `FLASH_ACTION_KIND_PASTE_IMAGE`, and
/// `FLASH_ACTION_KIND_LATEST_SCREENSHOT`.
pub const FLASH_CONFIG_FLAG_SCREENSHOTS: u64 = 288_230_376_151_711_744;
/// `FlashConfig.flags` bit: enable Screen Capture commands (`capture.*`), `capture:*` programs,
/// `FLASH_EVENT_KIND_IMAGE_TEXT_WANTED`, and `flash_image_text_recognized` (macOS only;
/// `FLASH_STATUS_INVALID_ARGUMENT` on other operating systems).
pub const FLASH_CONFIG_FLAG_CAPTURE: u64 = 576_460_752_303_423_488;
/// `FlashConfig.flags` bit: enable the `native.text_in_images` store entry, background OCR for
/// copied images and screenshots (`FLASH_IMAGE_TEXT_PURPOSE_CLIP` / `SCREENSHOT`), and
/// `FLASH_PICK_IMAGE_TEXT`.
pub const FLASH_CONFIG_FLAG_TEXT_IN_IMAGES: u64 = 1_152_921_504_606_846_976;
/// `FlashConfig.flags` bit: enable native Calendar (`native.calendar`), `FLASH_SCOPE_CALENDAR`,
/// Up Next home rows, `FLASH_RECORD_KIND_CALENDAR_EVENT`, `FLASH_EVENT_KIND_CALENDAR_CHANGED`,
/// `flash_panel_shown`, and the `flash_calendar_*` exports.
pub const FLASH_CONFIG_FLAG_CALENDAR: u64 = 2_305_843_009_213_693_952;
/// `FlashConfig.flags` bit: enable Search Contacts command, `FLASH_SCOPE_CONTACTS`, contact row
/// actions, and the `native.contacts` store entry (macOS).
pub const FLASH_CONFIG_FLAG_CONTACTS: u64 = 4_611_686_018_427_387_904;
/// `FlashConfig.flags2` bit: enable Search Reminders and Add Reminder commands,
/// `FLASH_SCOPE_REMINDERS`, `FLASH_SCOPE_REMINDER_ADD`, `FLASH_ACTION_KIND_COMPLETE_REMINDER`,
/// `FLASH_ACTION_KIND_REOPEN_REMINDER`, `FLASH_ACTION_KIND_ADD_REMINDER`, the
/// `commands:reminders.add` fallback, and the `native.reminders` store entry (macOS).
pub const FLASH_CONFIG_FLAG2_REMINDERS: u64 = 1;
/// `FlashConfig.flags2` bit: enable Search Apple Notes / Search `OneNote` command,
/// `FLASH_SCOPE_APP_NOTES`, `FLASH_ACTION_KIND_SHOW_APP_NOTE`, and the `native.apple_notes`
/// store entry (macOS).
pub const FLASH_CONFIG_FLAG2_APP_NOTES: u64 = 2;
/// `FlashConfig.flags2` bit: enable Create Apple Note / Create Note command,
/// `FLASH_SCOPE_APP_NOTE_CREATE`, the create tail row, `FLASH_ACTION_KIND_CREATE_APP_NOTE`, and
/// the `commands:app_notes.create` fallback; requires `FLASH_CONFIG_FLAG2_APP_NOTES` or
/// `flash_core_new` fails with `FLASH_STATUS_INVALID_ARGUMENT`.
pub const FLASH_CONFIG_FLAG2_APP_NOTE_CREATE: u64 = 4;
/// `FlashConfig.flags2` bit: enable Search Emoji command (`commands:emoji.search`) and
/// `FLASH_SCOPE_EMOJI`.
pub const FLASH_CONFIG_FLAG2_EMOJI: u64 = 8;
/// `FlashConfig.flags2` bit: enable `!bang` shortcuts (`FLASH_PLUGIN_BANGS`,
/// `FLASH_RECORD_KIND_BANG`), `FLASH_SCOPE_DOWNLOADS`, `FLASH_SCOPE_RECENT_FILES`, and
/// `FLASH_ACTION_KIND_CLEAN_KEYBOARD`.
pub const FLASH_CONFIG_FLAG2_SMALL_WINS: u64 = 16;
/// `FlashConfig.flags2` bit: enable first-party floating Markdown Notes and Flash Tasks
/// (`FLASH_SCOPE_FLASH_NOTES`, `FLASH_SCOPE_FLASH_TASKS`, `flash_notes_*`, `flash_tasks_*`).
pub const FLASH_CONFIG_FLAG2_NOTES: u64 = 32;
/// `FlashConfig.flags2` bit: enable Pack-16A pure Rust tools (`FLASH_SCOPE_FOLDER_BROWSE`,
/// `FLASH_SCOPE_LARGE_FILES`, `FLASH_SCOPE_GIT_REPOS`, `FLASH_SCOPE_SSH_HOSTS`,
/// `FLASH_SCOPE_DEV_TESTER`, and `FLASH_PLUGIN_FOLDER_BROWSE`..=`FLASH_PLUGIN_DEV_TESTER`).
pub const FLASH_CONFIG_FLAG2_PACK16_A: u64 = 64;
/// `FlashConfig.flags2` bit: enable Core & OS system capability bridges for plugins (`api >= 1.9`,
/// `permissions.system`, `FLASH_EVENT_KIND_PLUGIN_HOST_CALL`, `flash_plugin_host_reply`,
/// `flash_plugin_env_set`).
pub const FLASH_CONFIG_FLAG2_PLUGIN_CORE_CAPS: u64 = 128;
/// `FlashConfig.flags2` bit: enable multi-command plugins (`api >= 1.11`, `commands[]`,
/// inline arguments, background `interval` commands, `updateCommandMetadata`, `launchCommand`,
/// plugin fallbacks, and `flash_plugin_command_run`).
pub const FLASH_CONFIG_FLAG2_PLUGIN_COMMANDS: u64 = 256;
/// `FlashConfig.flags2` bit: enable rich plugin UI surfaces (`api >= 1.12`, split-view row detail,
/// sections, filter dropdown, pagination, empty views, semantic badges, V3 row actions,
/// `flash_plugin_row_detail`, `flash_activate_plugin_action`, and `FLASH_EVENT_KIND_PLUGIN_TOAST`).
pub const FLASH_CONFIG_FLAG2_PLUGIN_RICH_UI: u64 = 512;
/// `FlashConfig.flags2` bit (bit 10; bits 7..=9 are reserved for plugin capabilities): enable
/// Pack-16B File Buffer and Batch Rename (`FLASH_SCOPE_FILE_BUFFER`, `FLASH_SCOPE_BATCH_RENAME`,
/// `FLASH_PLUGIN_FILE_BUFFER`, `FLASH_PLUGIN_BATCH_RENAME`, and buffer row actions).
pub const FLASH_CONFIG_FLAG2_PACK16_B: u64 = 1024;
/// `FlashConfig.flags2` bit 11 (`1 << 11`): enable Pack-16 Batch 2b tools (`FLASH_SCOPE_DOCKER`,
/// `FLASH_SCOPE_PASTE_STACK`, `FLASH_PLUGIN_DOCKER`, `FLASH_PLUGIN_PASTE_STACK`, clipboard
/// `Add to Paste Stack`, and `Paste Next from Stack`).
pub const FLASH_CONFIG_FLAG2_PACK16_C: u64 = 2048;
/// `FlashConfig.flags2` bit 12 (`1 << 12`): enable Pack-16D Workspaces scene launcher
/// (`FLASH_SCOPE_WORKSPACES`, `FLASH_PLUGIN_WORKSPACES`).
pub const FLASH_CONFIG_FLAG2_PACK16_D: u64 = 4096;
/// `FlashConfig.flags2` bit (bit 13): enable Pack-16E App Shortcut Cheatsheet and offline 2FA /
/// OTP (`FLASH_SCOPE_SHORTCUT_CHEATSHEET`, `FLASH_SCOPE_OTP`, `FLASH_PLUGIN_SHORTCUT_CHEATSHEET`,
/// `FLASH_PLUGIN_OTP`).
pub const FLASH_CONFIG_FLAG2_PACK16_E: u64 = 8192;
/// `FlashConfig.flags2` bit 14 (`1 << 14`): enable Pack-16 Batch 2e tools
/// (`FLASH_SCOPE_FLOATING_WEB_DOCS`, `FLASH_SCOPE_HYPER_KEY`, `FLASH_PLUGIN_FLOATING_WEB_DOCS`,
/// and `FLASH_PLUGIN_HYPER_KEY`).
pub const FLASH_CONFIG_FLAG2_PACK16_F: u64 = 16_384;
/// `FlashConfig.flags2` bit 15 (`1 << 15`): enable Pack-16G Fast Image Tools
/// (`FLASH_SCOPE_IMAGE_TOOLS`, `FLASH_PLUGIN_IMAGE_TOOLS`).
pub const FLASH_CONFIG_FLAG2_PACK16_G: u64 = 32768;
/// `FlashConfig.flags2` bit 16 (`1 << 16`): enable Pack-36 Batch 1 tools
/// (`FLASH_SCOPE_DISK_CACHE_HUNTER`, `FLASH_SCOPE_FILE_HASH`, `FLASH_PLUGIN_DISK_CACHE_HUNTER`,
/// and `FLASH_PLUGIN_FILE_HASH`).
pub const FLASH_CONFIG_FLAG2_PACK36_A: u64 = 65_536;
/// `FlashConfig.flags2` bit 17 (`1 << 17`): enable Pack-36 Batch 2 tools
/// (`FLASH_SCOPE_FOLDER_RULES`, `FLASH_SCOPE_LAN_DROP`, `FLASH_PLUGIN_FOLDER_RULES`,
/// and `FLASH_PLUGIN_LAN_DROP`).
pub const FLASH_CONFIG_FLAG2_PACK36_B: u64 = 131_072;
/// `FlashConfig.flags2` bit 18 (`1 << 18`): enable Pack-36 Batch 3 tools
/// (`FLASH_SCOPE_HOSTS_PROFILES`, `FLASH_SCOPE_ENV_MANAGER`, `FLASH_PLUGIN_HOSTS_PROFILES`,
/// and `FLASH_PLUGIN_ENV_MANAGER`).
pub const FLASH_CONFIG_FLAG2_PACK36_C: u64 = 262_144;
/// `FlashConfig.flags2` bit 19 (`1 << 19`): enable Pack-30 Batch 1 tools
/// (`FLASH_SCOPE_DUPLICATE_FINDER`, `FLASH_SCOPE_DESKTOP_TIDY`, `FLASH_PLUGIN_DUPLICATE_FINDER`,
/// and `FLASH_PLUGIN_DESKTOP_TIDY`).
pub const FLASH_CONFIG_FLAG2_PACK30_A: u64 = 524_288;
/// `FlashConfig.flags2` bit 20 (`1 << 20`): enable Pack-36 Batch 4 tools (`FLASH_SCOPE_STARTUP_SERVICES`, `FLASH_SCOPE_ARCHIVE_INSPECTOR`).
pub const FLASH_CONFIG_FLAG2_PACK36_D: u64 = 1_048_576;
/// `FlashConfig.flags2` bit 21 (`1 << 21`): enable Pack-36 Batch 5 tools (`FLASH_SCOPE_APP_LEFTOVERS`, `FLASH_SCOPE_CERT_INSPECTOR`).
pub const FLASH_CONFIG_FLAG2_PACK36_E: u64 = 2_097_152;
/// `FlashConfig.flags2` bit 22 (`1 << 22`): enable Pack-30 Batch 2 tools (`FLASH_SCOPE_FOLDER_TEMPLATES`, `FLASH_SCOPE_PASSWORD_AUDIT`).
pub const FLASH_CONFIG_FLAG2_PACK30_B: u64 = 4_194_304;
/// `FlashConfig.flags2` bit 23 (`1 << 23`): enable Pack-36 Batch 6 tools (`FLASH_SCOPE_DIR_COMPARE`, `FLASH_SCOPE_GITIGNORE_GEN`).
pub const FLASH_CONFIG_FLAG2_PACK36_F: u64 = 8_388_608;
/// `FlashConfig.flags2` bit 24 (`1 << 24`): enable Pack-30 Batch 3 tools (`FLASH_SCOPE_MARKDOWN_TOOLS`, `FLASH_SCOPE_SUBNET_CALC`).
pub const FLASH_CONFIG_FLAG2_PACK30_C: u64 = 16_777_216;
/// `FlashConfig.flags2` bit 25 (`1 << 25`): enable Pack-30 Batch 4 tools (`FLASH_SCOPE_ENV_DIFF`, `FLASH_SCOPE_HTTP_INSPECTOR`).
pub const FLASH_CONFIG_FLAG2_PACK30_D: u64 = 33_554_432;
/// `FlashConfig.flags2` bit 26 (`1 << 26`): enable searchable native host tool commands (`tool.*`).
pub const FLASH_CONFIG_FLAG2_HOST_TOOLS: u64 = 67_108_864;
/// `FlashConfig.flags2` bit 27 (`1 << 27`): enable API 1.14 composable plugin visual primitives
/// (`Gauge`, `RangeBar`, `Compass`, `ArcGauge`, `Strip`, `Contrast`, `ImagePreview`, `Placement`,
/// `Backdrop`, `Progress`, `Timeline`, `Countdown`, `DocumentPage`, `RowHierarchy`, multi-filter tabs, multiline input).
pub const FLASH_CONFIG_FLAG2_PLUGIN_VISUALS: u64 = 134_217_728;
/// `FlashConfig.flags2` bit 28 (`1 << 28`): enable Flash Agents workspace, background runs,
/// automations, and live ambient presence (`flash_agents_*`, `FLASH_EVENT_KIND_AGENTS_CHANGED`).
pub const FLASH_CONFIG_FLAG2_AGENTS: u64 = 268_435_456;
/// Every `FLASH_CONFIG_FLAG2_*` bit this library knows.
pub(crate) const FLASH_CONFIG_FLAGS2_KNOWN: u64 = FLASH_CONFIG_FLAG2_REMINDERS
    | FLASH_CONFIG_FLAG2_APP_NOTES
    | FLASH_CONFIG_FLAG2_APP_NOTE_CREATE
    | FLASH_CONFIG_FLAG2_EMOJI
    | FLASH_CONFIG_FLAG2_SMALL_WINS
    | FLASH_CONFIG_FLAG2_NOTES
    | FLASH_CONFIG_FLAG2_PACK16_A
    | FLASH_CONFIG_FLAG2_PLUGIN_CORE_CAPS
    | FLASH_CONFIG_FLAG2_PLUGIN_COMMANDS
    | FLASH_CONFIG_FLAG2_PLUGIN_RICH_UI
    | FLASH_CONFIG_FLAG2_PACK16_B
    | FLASH_CONFIG_FLAG2_PACK16_C
    | FLASH_CONFIG_FLAG2_PACK16_D
    | FLASH_CONFIG_FLAG2_PACK16_E
    | FLASH_CONFIG_FLAG2_PACK16_F
    | FLASH_CONFIG_FLAG2_PACK16_G
    | FLASH_CONFIG_FLAG2_PACK36_A
    | FLASH_CONFIG_FLAG2_PACK36_B
    | FLASH_CONFIG_FLAG2_PACK36_C
    | FLASH_CONFIG_FLAG2_PACK30_A
    | FLASH_CONFIG_FLAG2_PACK36_D
    | FLASH_CONFIG_FLAG2_PACK36_E
    | FLASH_CONFIG_FLAG2_PACK30_B
    | FLASH_CONFIG_FLAG2_PACK36_F
    | FLASH_CONFIG_FLAG2_PACK30_C
    | FLASH_CONFIG_FLAG2_PACK30_D
    | FLASH_CONFIG_FLAG2_HOST_TOOLS
    | FLASH_CONFIG_FLAG2_PLUGIN_VISUALS
    | FLASH_CONFIG_FLAG2_AGENTS;
/// Every `FLASH_CONFIG_FLAG_*` bit this library knows.
pub(crate) const FLASH_CONFIG_FLAGS_KNOWN: u64 = FLASH_CONFIG_FLAG_FALLBACKS
    | FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES
    | FLASH_CONFIG_FLAG_APP_ACTIONS
    | FLASH_CONFIG_FLAG_FILE_ACTIONS
    | FLASH_CONFIG_FLAG_CLIP_ACTIONS
    | FLASH_CONFIG_FLAG_MEDIA_COMMANDS
    | FLASH_CONFIG_FLAG_APP_COMMANDS
    | FLASH_CONFIG_FLAG_HIDDEN_FILES_COMMAND
    | FLASH_CONFIG_FLAG_SETTINGS_PANES
    | FLASH_CONFIG_FLAG_APPLE_SHORTCUTS
    | FLASH_CONFIG_FLAG_PROCESSES
    | FLASH_CONFIG_FLAG_AUDIO_DEVICES
    | FLASH_CONFIG_FLAG_TIMERS
    | FLASH_CONFIG_FLAG_SELECTED_TEXT
    | FLASH_CONFIG_FLAG_WINDOWS
    | FLASH_CONFIG_FLAG_WINDOW_LAYOUTS
    | FLASH_CONFIG_FLAG_ROW_CONTROLS
    | FLASH_CONFIG_FLAG_DEV_TOOLS
    | FLASH_CONFIG_FLAG_COLOR_PICKER
    | FLASH_CONFIG_FLAG_OPEN_WINDOWS
    | FLASH_CONFIG_FLAG_TERTIARY_KEY
    | FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES
    | FLASH_CONFIG_FLAG_MENU_ITEMS
    | FLASH_CONFIG_FLAG_LINK_ENTRIES
    | FLASH_CONFIG_FLAG_LOOKUPS
    | FLASH_CONFIG_FLAG_CALC_HISTORY
    | FLASH_CONFIG_FLAG_INTEGRATIONS
    | FLASH_CONFIG_FLAG_SHELL
    | FLASH_CONFIG_FLAG_TERMINALS
    | FLASH_CONFIG_FLAG_PACKAGES
    | FLASH_CONFIG_FLAG_ONEPASSWORD
    | FLASH_CONFIG_FLAG_BITWARDEN
    | FLASH_CONFIG_FLAG_TEXT_RECORDS
    | FLASH_CONFIG_FLAG_SNIPPET_EXPANSION_MODES
    | FLASH_CONFIG_FLAG_ARGUMENTS
    | FLASH_CONFIG_FLAG_CLIP_TOOLS
    | FLASH_CONFIG_FLAG_QR_DECODE
    | FLASH_CONFIG_FLAG_QR_CODES
    | FLASH_CONFIG_FLAG_MONITOR
    | FLASH_CONFIG_FLAG_IP_ADDRESSES
    | FLASH_CONFIG_FLAG_SPEED_TEST
    | FLASH_CONFIG_FLAG_BLUETOOTH
    | FLASH_CONFIG_FLAG_WIFI
    | FLASH_CONFIG_FLAG_DARK_MODE_COMMAND
    | FLASH_CONFIG_FLAG_PLUGIN_SECRETS
    | FLASH_CONFIG_FLAG_SYNC
    | FLASH_CONFIG_FLAG_STORE
    | FLASH_CONFIG_FLAG_PLUGIN_VIEWS
    | FLASH_CONFIG_FLAG_FILE_SELECTION
    | FLASH_CONFIG_FLAG_RATES
    | FLASH_CONFIG_FLAG_PLUGIN_MENU_BAR
    | FLASH_CONFIG_FLAG_CREATE_PLUGIN
    | FLASH_CONFIG_FLAG_FRONT_TAB
    | FLASH_CONFIG_FLAG_NOW_PLAYING
    | FLASH_CONFIG_FLAG_BROWSERS
    | FLASH_CONFIG_FLAG_WEB_PANEL
    | FLASH_CONFIG_FLAG_PLUGIN_OAUTH
    | FLASH_CONFIG_FLAG_BROWSER_TABS
    | FLASH_CONFIG_FLAG_SCREENSHOTS
    | FLASH_CONFIG_FLAG_CAPTURE
    | FLASH_CONFIG_FLAG_TEXT_IN_IMAGES
    | FLASH_CONFIG_FLAG_CALENDAR
    | FLASH_CONFIG_FLAG_CONTACTS;

/// Header of a result block. The block is 8-byte aligned.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashResultHeader {
    /// Layout version; this header describes version 2.
    pub layout_version: u32,
    /// Number of `FlashResultRecord`s that follow the header.
    pub item_count: u32,
    /// The query this block answers.
    pub query_no: u64,
    /// Byte offset of the text area from the start of the block (`32 + 52 * item_count`).
    pub text_offset: u32,
    /// Size of the whole block in bytes; every text ref must end within it.
    pub total_len: u32,
    /// This block's number, passed back to `flash_activate`: per core, from 1, one per delivered
    /// block, so the fast and the slow block of one query differ. The test block is 0, and
    /// 0 never resolves.
    pub block_no: u64,
}

/// A text inside the block's text area: `len` bytes starting `offset` bytes after `text_offset`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashTextRef {
    /// Offset from the start of the text area.
    pub offset: u32,
    /// Length in bytes; 0 means empty.
    pub len: u32,
}

/// One result row.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashResultRecord {
    /// The plugin's slot number for this item.
    pub slot: u32,
    /// The plugin that produced the row (`FLASH_PLUGIN_*`).
    pub plugin: u16,
    /// A `FlashRecordKind` value.
    pub kind: u16,
    /// Display and debug score.
    pub score: f32,
    /// Main text, UTF-8.
    pub title: FlashTextRef,
    /// Second line, UTF-8.
    pub subtitle: FlashTextRef,
    /// Icon key the app resolves from its own cache, UTF-8.
    pub icon_key: FlashTextRef,
    /// Matched title ranges as (u16 start, u16 len) pairs in UTF-16 units; len is in bytes.
    pub matches: FlashTextRef,
    /// Right-side hint, UTF-8.
    pub accessory: FlashTextRef,
}

/// The core handle; opaque to the app.
pub struct FlashCore {
    pub(crate) inner: flash_core::Core,
}

/// Event kinds passed to `FlashEventCallback`. 0 is never sent.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashEventKind {
    /// The payload is an owned `FlashResultHeader *`.
    Results = 1,
    /// The payload is NULL; the data under the last search changed, so re-run it.
    ResultsStale = 2,
    /// The payload is a borrowed `const FlashStr *` naming the section whose settings changed.
    SettingsChanged = 3,
    /// The payload is a borrowed `const FlashError *` describing a background error.
    Error = 4,
    /// The payload is a borrowed `const FlashIndexStatus *`: the file index's state or scan counts.
    IndexProgress = 5,
    /// The payload is a borrowed `const FlashShortcutsDangling *`, valid for the callback only and
    /// never freed: the counts `flash_shortcuts_dangling` returns now. Silent until the first
    /// successful `flash_apps_sync` of this core, which always sends one (zeros included);
    /// after it, sent only when the pair differs from the last one sent.
    ShortcutsDanglingChanged = 6,
    /// The payload is a borrowed `const FlashPluginActionEvent *`, valid for the callback only and
    /// never freed: a plugin's run action asked for a follow-up. Its action kind is one of
    /// `OPEN_URL`, `OPEN_FILE`, `REVEAL_FILE`, `COPY_TEXT`, `PASTE_TEXT` and `SET_QUERY`; perform it
    /// only while the panel shows that plugin's scope, and drop it otherwise.
    PluginAction = 7,
    /// The payload is NULL: the installed plugins or their states changed, so re-read
    /// `flash_plugin_list`.
    PluginsChanged = 8,
    /// The payload is a borrowed `const FlashProgramDone *`: a core-managed program run ended.
    ProgramDone = 9,
    /// The payload is a borrowed `const FlashSecretReady *`: a fetched secret is ready or failed.
    SecretReady = 10,
    /// The payload is a borrowed `const FlashVaultState *`: Bitwarden's vault lock state changed.
    VaultState = 11,
    /// The payload is a borrowed `const FlashAccountChange *`: the Flash account state changed.
    AccountChanged = 12,
    /// The payload is a borrowed `const FlashStr *` naming the plugin id whose secrets are wanted
    /// before spawn; answer with `flash_plugin_secret_provide` off the UI thread.
    PluginSecretsWanted = 13,
    /// The payload is NULL: the account sync state, counts, or conflict list changed.
    SyncChanged = 14,
    /// The payload is NULL: store rows, catalog, or notices changed.
    StoreChanged = 15,
    /// The payload is a borrowed `const FlashStoreNoticeEvent *`: post one local notification.
    StoreNotice = 16,
    /// The payload is a borrowed `const FlashPageEvent *`: a form page's state changed.
    PageState = 17,
    /// The payload is a borrowed `const FlashImageEvent *`: a fetched plugin image finished.
    PluginImage = 18,
    /// The payload is a borrowed `const FlashStr *`: plugin id whose menu-bar item changed.
    PluginMenuChanged = 19,
    /// The payload is a borrowed `const FlashStr *`: plugin id whose OAuth state changed;
    /// re-read `flash_plugin_oauth_get`.
    OauthChanged = 20,
    /// The payload is a borrowed `const FlashImageTextRequest *`: recognize text in the image file
    /// and answer via `flash_image_text_recognized`.
    ImageTextWanted = 21,
    /// The payload is a borrowed `const FlashCalendarChange *`: calendar accounts, calendars, or
    /// cached events changed.
    CalendarChanged = 22,
    /// The payload is NULL: first-party local notes or tasks changed.
    NotesChanged = 23,
    /// The payload is a borrowed `const FlashPluginHostCallEvent *`: execute the requested OS RPC
    /// off the UI thread (or on main actor if UI is required) and answer via
    /// `flash_plugin_host_reply`.
    PluginHostCall = 24,
    /// The payload is a borrowed `const FlashPluginToastEvent *`: show or update an in-launcher
    /// live toast (`is_hud == 0`) or a floating HUD (`is_hud != 0`).
    PluginToast = 25,
    /// The payload is NULL: Flash Focus session or category state changed.
    FocusChanged = 26,
    /// The payload is NULL: offline Dictation history changed.
    DictationChanged = 27,
    /// The payload is NULL: Flash AI stream, chats, commands, models, or memories changed.
    AiChanged = 28,
    /// The payload is NULL: Flash MCP Hub gateway, servers, clients, ACL, or live watch changed.
    McpChanged = 29,
    /// The payload is NULL: Flash Browser Extension bridge status, connected browsers, or Focus
    /// website rules changed.
    BrowserBridgeChanged = 30,
    /// The payload is NULL: Theme Studio, Root Search Widgets, Scheduled Encrypted Backups,
    /// BYO-Folder Sync, or Cloud Sync E2EE state changed.
    StudioChanged = 31,
    /// The payload is NULL: Flash Agents projects, threads, runs, approvals, automations, or
    /// live ambient presence changed.
    AgentsChanged = 32,
}

/// What a result row is.
#[repr(u16)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashRecordKind {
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
    /// An installed plugin's entry row in the root list; Enter opens its scope, and `icon_key` is
    /// the plugin id.
    Plugin = 8,
    /// A row an installed plugin answered in its own scope; `icon_key` is the plugin id.
    PluginItem = 9,
    /// A script command's root row; Enter runs it, and Alternate reveals the script.
    Script = 10,
    /// A System Settings pane (macOS) or Settings page (Windows); Enter opens it via `OPEN_URL`.
    SettingsPane = 11,
    /// An Apple Shortcut root row (macOS); Enter runs it via `RUN_PROGRAM`, Alternate opens it.
    AppleShortcut = 12,
    /// A running process in the Kill Process scope.
    Process = 13,
    /// An audio output or input device in the Switch Audio scopes.
    AudioDevice = 14,
    /// A running or paused timer, pomodoro, or keep-awake entry.
    Timer = 15,
    /// A text action row in `FLASH_SCOPE_TEXT`.
    TextAction = 16,
    /// A typed colour row; `icon_key` is `"color:rrggbbaa"` (14 lower-case hex bytes) for the swatch.
    Color = 17,
    /// A drawn number, coin flip, dice roll, or password generator row.
    Generator = 18,
    /// Another app's open window in `FLASH_SCOPE_OPEN_WINDOWS`.
    Window = 19,
    /// A menu bar item of another app in `FLASH_SCOPE_MENU_ITEMS`.
    MenuItem = 20,
    /// An answer the app computed with an OS service: `title` is the full text drawn in a pane,
    /// and `subtitle` is its caption.
    Lookup = 21,
    /// A recent editor project or an Obsidian vault; `icon_key` is its absolute path; draw a type
    /// icon without reading the item on disk.
    Project = 22,
    /// An Obsidian markdown note; `icon_key` is its absolute path; draw a type icon without
    /// reading the item on disk.
    Note = 23,
    /// One line of a shell run's output, or its status row (row 0 of an output block).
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
    /// A store safety or staleness notice in Home and at the top of the Store scope.
    StoreNotice = 35,
    /// The summary row of the file-selection scope (`FLASH_SCOPE_FILE_SELECTION`).
    FileSelection = 36,
    /// A built-in plugin template in the Create Plugin scope.
    PluginTemplate = 37,
    /// The active browser tab row of the current-tab scope (`FLASH_SCOPE_FRONT_TAB`).
    Tab = 38,
    /// What a music app plays in the Now Playing scope (`FLASH_SCOPE_NOW_PLAYING`).
    Track = 39,
    /// A browser history web page or a page visited in Flash's web panel; `icon_key` is its URL
    /// (`FLASH_ROW_ACTION_KIND_COPY_URL` copies it).
    WebPage = 40,
    /// A browser bookmark; `icon_key` is its URL (`FLASH_ROW_ACTION_KIND_COPY_URL` copies it).
    Bookmark = 41,
    /// An image in a screenshot folder; `icon_key` is its absolute path.
    Screenshot = 42,
    /// A calendar event row in Up Next or `FLASH_SCOPE_CALENDAR`.
    CalendarEvent = 43,
    /// One email address or phone number of a contact (`FLASH_SCOPE_CONTACTS`).
    Contact = 44,
    /// An open reminder or one completed during the open session (`FLASH_SCOPE_REMINDERS`).
    Reminder = 45,
    /// A note held by the OS notes app (`FLASH_SCOPE_APP_NOTES`); not a file.
    AppNote = 46,
    /// A static Unicode emoji entry (`FLASH_SCOPE_EMOJI`).
    Emoji = 47,
    /// A `!bang` search shortcut row (`FLASH_PLUGIN_BANGS`, `FLASH_CONFIG_FLAG2_SMALL_WINS`).
    Bang = 48,
    /// A first-party local Markdown note (`FLASH_SCOPE_FLASH_NOTES`).
    FlashNote = 49,
    /// A first-party local task / todo item (`FLASH_SCOPE_FLASH_TASKS`).
    FlashTask = 50,
    /// A local Git repository row (`FLASH_SCOPE_GIT_REPOS`, `FLASH_CONFIG_FLAG2_PACK16_A`).
    GitRepo = 51,
    /// An SSH host configuration row (`FLASH_SCOPE_SSH_HOSTS`, `FLASH_CONFIG_FLAG2_PACK16_A`).
    SshHost = 52,
    /// An offline Cron or Regex tester row (`FLASH_SCOPE_DEV_TESTER`, `FLASH_CONFIG_FLAG2_PACK16_A`).
    DevTester = 53,
}

/// Log levels for `flash_log_init` and `flash_log`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashLogLevel {
    /// Errors only.
    Error = 0,
    /// Warnings and errors.
    Warn = 1,
    /// Normal operation.
    Info = 2,
    /// Developer detail.
    Debug = 3,
    /// Everything; compiled out of release builds.
    Trace = 4,
}

impl FlashLogLevel {
    pub(crate) fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Error),
            1 => Some(Self::Warn),
            2 => Some(Self::Info),
            3 => Some(Self::Debug),
            4 => Some(Self::Trace),
            _ => None,
        }
    }
}

/// Who wrote a log line passed to `flash_log`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashLogSource {
    /// The Rust core.
    Core = 0,
    /// The macOS app.
    MacApp = 1,
    /// The Windows app.
    WindowsApp = 2,
}

impl FlashLogSource {
    pub(crate) fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Core),
            1 => Some(Self::MacApp),
            2 => Some(Self::WindowsApp),
            _ => None,
        }
    }
}

pub use super::plugin_ids::*;

/// Size of the first `FlashConfig` (up to `ctx`); smaller `struct_size` values are rejected.
pub(crate) const FLASH_CONFIG_V1_SIZE: usize = 40;
/// Size of `FlashConfig` with `decimal_separator` and its padding.
pub(crate) const FLASH_CONFIG_V2_SIZE: usize = 48;
/// `struct_size` from which `decimal_separator` is read: its offset plus its 4 bytes.
pub(crate) const FLASH_CONFIG_SEPARATOR_END: usize = 44;
/// `struct_size` from which `flags` is read: its offset plus its 8 bytes.
pub(crate) const FLASH_CONFIG_FLAGS_END: usize = 56;
/// `struct_size` from which `box_helper` is read: its offset plus its 16 bytes.
pub(crate) const FLASH_CONFIG_BOX_HELPER_END: usize = 72;
/// `struct_size` from which `random_key` is read: its offset plus its 32 bytes.
pub(crate) const FLASH_CONFIG_RANDOM_KEY_END: usize = 104;
/// `struct_size` from which `host_services` is read: its offset plus its 8 bytes.
pub(crate) const FLASH_CONFIG_HOST_SERVICES_END: usize = 112;
/// `struct_size` from which `flags2` is read: its offset plus its 8 bytes.
pub(crate) const FLASH_CONFIG_FLAGS2_END: usize = 120;
