//! Configuration accepted by [`super::Core::new`].

use std::path::PathBuf;
use std::sync::Arc;

use super::DeveloperModeHook;
use super::EventSink;
use crate::clock::CoreClock;
use crate::cloud::HostServices;
use crate::error::Error;
use crate::plugins::calculator::DecimalSeparator;

/// What the app hands the core at start-up. `Default` is an empty data folder (refused by
/// `Core::new`), no events, a system clock and a `.` decimal separator.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each opt-in flag maps one-to-one to a FlashConfig.flags bit"
)]
#[derive(Clone, Default)]
pub struct CoreConfig {
    /// flash's data folder; created if missing.
    pub data_dir: PathBuf,
    /// Where events go; `None` drops them.
    pub events: Option<EventSink>,
    /// The clock to read; `None` creates a system clock. Tests and the replay runner share one
    /// fake clock across the cores they create, so start-up work runs on fake time too.
    pub clock: Option<Arc<CoreClock>>,
    /// Applies `core.developer_mode`; `None` leaves the log level alone.
    pub developer_mode: Option<DeveloperModeHook>,
    /// The OS decimal separator the calculator reads and writes.
    pub decimal_separator: DecimalSeparator,
    /// Workers of one large file search; `None` is `min(4, cores - 2)`, at least 1.
    /// Rust only: tests and benches pin it.
    pub file_search_threads: Option<usize>,
    /// The folder `~` means in `[files] roots`; `None` asks the OS. Rust only: tests point it
    /// at a temp folder so nothing scans the real home folder.
    pub home_dir: Option<PathBuf>,
    /// Ends root blocks with the fallback rows. Off by default: an app that cannot perform their
    /// action never gets them.
    pub fallbacks: bool,
    /// Seeds the Google and `DuckDuckGo` quicklinks once per database.
    pub seed_web_searches: bool,
    /// Lists the extended app row-action entries (Quit, Hide, Restart, Force Quit, Copy Path,
    /// Copy Bundle ID, Show Package Contents, Run as Administrator, Uninstall).
    pub app_actions: bool,
    /// Lists the extended file row-action entries (Open With, Move to Trash, Open in Terminal,
    /// Duplicate, Share, Exclude from Index).
    pub file_actions: bool,
    /// Lists the extended clip row-action entries (Pin/Unpin, Paste as Plain Text).
    pub clip_actions: bool,
    /// Enables the media system commands (Volume Up/Down, Toggle Mute, Play/Pause, Next/Previous).
    pub media_commands: bool,
    /// Enables the app-wide system commands (Quit All Apps, Show Desktop, Unhide All Apps).
    pub app_commands: bool,
    /// Enables Toggle Hidden Files.
    pub hidden_files_command: bool,
    /// Lists this OS's System Settings panes / Settings pages in the root list.
    pub settings_panes: bool,
    /// Lists macOS Apple Shortcuts in the root list; invalid on non-macOS targets.
    pub apple_shortcuts: bool,
    /// Enables Kill Process command, `Scope::Processes`, and process end actions.
    pub processes: bool,
    /// Enables Switch Audio Output/Input commands, audio scopes, and `SetAudioDevice`.
    pub audio_devices: bool,
    /// Enables Timers command, timers root rows, `Scope::Timers`, and `TimersChanged`.
    pub timers: bool,
    /// Enables the Selected Text command, text scope and `text_input_set`.
    pub selected_text: bool,
    /// Enables the window management built-in and custom command rows and `WINDOW` actions.
    pub windows: bool,
    /// Enables the window layout rows and `WINDOW_LAYOUT` actions.
    pub window_layouts: bool,
    /// Lists Disable and Reset Ranking in row action menus.
    pub row_controls: bool,
    /// Enables the `devtools` plugin rows, UUID commands, and `COPY_CONCEALED` / `PASTE_RESULT`.
    pub dev_tools: bool,
    /// Enables the Pick Color command, `PICK_COLOR`, and `Core::color_picked`.
    pub color_picker: bool,
    /// Enables the Switch Windows command, `Scope::OpenWindows`, and window focus/row actions.
    pub open_windows: bool,
    /// Marks at most one entry per row-action list with `ROW_ACTION_FLAG_TERTIARY`.
    pub tertiary_key: bool,
    /// Lists `Copy Link` on linkable rows in `row_actions`.
    pub link_entries: bool,
    /// Enables snippet placeholder templates (`ExpandTemplate`, `PasteSnippet`, `CopySnippet`,
    /// `Core::snippet_render`). Requires a non-zero `random_key`.
    pub snippet_templates: bool,
    /// Enables the Search Menu Items command, `Scope::MenuItems`, and `ActionKind::PressMenuItem`.
    pub menu_items: bool,
    /// Enables Translate and Define Word scopes, `RecordKind::Lookup`, `ActionKind::ShowDefinition`,
    /// `Core::lookup_answer`, and `Core::clear_lookups`.
    pub lookups: bool,
    /// Enables calculator history recording, `Scope::Calculator`, `commands:calculator.history`,
    /// and the `ShowCalcHistory` / `DeleteCalcEntry` row actions.
    pub calc_history: bool,
    /// Enables the Projects and Obsidian integrations, their scopes, and `ActionKind::OpenInApp`.
    pub integrations: bool,
    /// Enables Run Shell Command (`shell.run`), `> <command>` root rows, `Scope::Output`, and
    /// `ActionKind::RunWithOutput`.
    pub shell: bool,
    /// Enables terminal tab/window rows, Warp configs, Windows Terminal profiles, `ActionKind::OpenTerminal`,
    /// and `Core::terminal_open_action`.
    pub terminals: bool,
    /// Enables Homebrew / winget rows and `Scope::Packages` (still gated by `[packages] enabled`).
    pub packages: bool,
    /// Enables 1Password entry command, `Scope::OnePassword`, `COPY_SECRET`, `Pick::Username`,
    /// and `Event::SecretReady`.
    pub onepassword: bool,
    /// Enables Bitwarden entry commands, `Scope::Bitwarden`, `ASK_MASTER_PASSWORD`,
    /// `Event::VaultState`, and the unlock/lock/expire APIs.
    pub bitwarden: bool,
    /// Enables tags on snippets/quicklinks, optional snippet keywords, path quicklinks with Open
    /// With, `Scope::Snippets` and `Scope::Quicklinks`, and `SaveAsQuicklink`.
    pub text_records: bool,
    /// Enables delimiter-triggered and within-word snippet expansion modes.
    pub snippet_expansion_modes: bool,
    /// Enables `{argument}` fields on snippets, quicklinks, and built-in commands.
    pub arguments: bool,
    /// Enables clipboard tools (Rename, Edit Content, Save as Snippet, Delete Recent Entries,
    /// Paste asâ€¦, Paste Sequentially).
    pub clip_tools: bool,
    /// Enables `CopyQrText` on image clip rows.
    pub qr_decode: bool,
    /// Enables QR code generation (`ShowQrCode`, `text.qr_code`, `qr_code` text action).
    pub qr_codes: bool,
    /// Enables System Monitor command and `Scope::Monitor`.
    pub monitor: bool,
    /// Enables IP Address command and `Scope::IpAddresses`.
    pub ip_addresses: bool,
    /// Retired no-op flag kept for Bridge v1 compatibility; built-in Speed Test was removed.
    pub speed_test: bool,
    /// Enables Bluetooth Devices command, `Scope::Bluetooth`, and `SetBluetoothConnection`.
    pub bluetooth: bool,
    /// Enables Wi-Fi and Toggle Wi-Fi commands, `Scope::Wifi`, `JoinWifiNetwork`, and `AllowWifiNames`.
    pub wifi: bool,
    /// Enables Toggle Dark Mode (`system.toggle_dark_mode`).
    pub dark_mode_command: bool,
    /// Opts into answering `Event::PluginSecretsWanted` requests via `plugin_secret_provide`.
    pub plugin_secrets: bool,
    /// Enables account sync (`flash_sync_*` exports and `[sync]` settings). Requires a non-zero
    /// `random_key`.
    pub sync: bool,
    /// Enables the in-app Store commands, scopes, notices, and detail/publish APIs.
    pub store: bool,
    /// Opts into plugin layouts (grid, agenda), pushed pages (list, detail, reading, form),
    /// `fullOutput` script mode, and `SHOW_PAGE`/`HIDE_PANEL`/`SAVE_FILE` actions.
    pub plugin_views: bool,
    /// Enables the Finder / Explorer Selection command, `Scope::FileSelection`,
    /// `ActionKind::OpenAppObjects`, and `RowActionKind::ShowInfo` on file, folder, and macOS app
    /// rows.
    pub file_selection: bool,
    /// Enables currency, crypto, and public IP rows and the lazy `flash.rates` worker.
    pub rates: bool,
    /// Enables plugin menu-bar / tray items, persistence, and activation.
    pub plugin_menu_bar: bool,
    /// Enables the Create Plugin command and templates scope in developer mode.
    pub create_plugin: bool,
    /// Enables the Current Tab command, `Scope::FrontTab`, and `RowActionKind::AddToReadingList`.
    pub front_tab: bool,
    /// Enables the Now Playing command, `Scope::NowPlaying`, `ActionKind::TogglePlayback`, and track row actions.
    pub now_playing: bool,
    /// Enables Search Browser History and Search Bookmarks scopes and commands.
    pub browsers: bool,
    /// Enables the web panel (`ActionKind::OpenWebPanel`, `Scope::WebHistory`, quicklink/fallback
    /// open-in-Flash, and plugin `openUrl` panel target).
    pub web_panel: bool,
    /// Enables Search Screenshots, Paste/Copy Latest Screenshot, `Scope::Screenshots`,
    /// `ActionKind::PasteImage`, and `ActionKind::LatestScreenshot`.
    pub screenshots: bool,
    /// Enables Search Tabs command, `Scope::BrowserTabs`, and `flash_browser_tabs_set` (macOS).
    pub browser_tabs: bool,
    /// Enables plugin OAuth sign-in (`flash_plugin_oauth_*`, `auth.token`, `Event::OAuthChanged`).
    pub plugin_oauth: bool,
    /// Enables the Capture command group (macOS, Windows, and Linux). On macOS it also enables
    /// the capture plugin, `Event::ImageTextWanted` and `image_text_recognized`; Windows and
    /// Linux capture in the app.
    pub capture: bool,
    /// Enables the `native.text_in_images` store entry, background OCR for copied images and
    /// screenshots, and `Pick::ImageText`.
    pub text_in_images: bool,
    /// Enables the `native.calendar` store entry, My Schedule (`Scope::Calendar`), Up Next,
    /// Calendar window actions, and `flash_calendar_*` exports.
    pub calendar: bool,
    /// Enables the Search Contacts command, `Scope::Contacts`, contact actions, and
    /// `native.contacts` (macOS).
    pub contacts: bool,
    /// Enables Search Reminders and Add Reminder commands, `Scope::Reminders`,
    /// `Scope::ReminderAdd`, `commands:reminders.add` fallback, and `native.reminders` (macOS).
    pub reminders: bool,
    /// Enables Search Apple Notes / Search `OneNote` command, `Scope::AppNotes`, and
    /// `native.apple_notes` (macOS).
    pub app_notes: bool,
    /// Enables Create Apple Note command, `Scope::AppNoteCreate`, create tail row, and
    /// `commands:app_notes.create` fallback (requires `app_notes`).
    pub app_note_create: bool,
    /// Enables Search Emoji command (`commands:emoji.search`) and `Scope::Emoji`.
    pub emoji: bool,
    /// Enables `!bang` shortcuts plugin (`PluginId::BANGS`, `RecordKind::Bang`),
    /// `Scope::Downloads`, `Scope::RecentFiles`, and `ActionKind::CleanKeyboard`.
    pub small_wins: bool,
    /// Enables first-party floating Markdown Notes & local Tasks (`Scope::FlashNotes`,
    /// `Scope::FlashTasks`, `flash_notes_*`, `flash_tasks_*`).
    pub notes: bool,
    /// Enables Pack-16A pure Rust power tools (`Scope::FolderBrowse`, `Scope::LargeFiles`,
    /// `Scope::GitRepos`, `Scope::SshHosts`, `Scope::DevTester`).
    pub pack16_a: bool,
    /// Enables Pack-16 Batch 2b tools (`Scope::Docker`, `Scope::PasteStack`, clipboard
    /// `Add to Paste Stack`, and `Paste Next from Stack`).
    pub pack16_c: bool,
    /// Enables Core & OS system capability bridges for plugins (`api >= 1.9`, `permissions.system`,
    /// `Event::PluginHostCall`, `Core::plugin_host_reply`, `Core::plugin_env_set`).
    pub plugin_core_caps: bool,
    /// Enables multi-command plugins (`api >= 1.11`, `commands[]`, inline arguments, background
    /// `interval` commands, `updateCommandMetadata`, `launchCommand`, plugin fallbacks).
    pub plugin_commands: bool,
    /// Enables rich plugin UI surfaces (`api >= 1.12`, split-view row detail, sections, filter
    /// dropdown, pagination, empty views, semantic badges, V3 row actions, live toast & HUD).
    pub plugin_rich_ui: bool,
    /// Enables API 1.14 composable plugin visual primitives (`FLASH_CONFIG_FLAG2_PLUGIN_VISUALS`).
    pub plugin_visuals: bool,
    /// Enables Pack-16B file tools (`Scope::FileBuffer`, `Scope::BatchRename`, and file buffer
    /// row actions across file views).
    pub pack16_b: bool,
    /// Enables Pack-16D Workspaces scene launcher (`Scope::Workspaces`, `workspaces.open`).
    pub pack16_d: bool,
    /// Enables Pack-16E App Shortcut Cheatsheet and offline 2FA / OTP (`Scope::ShortcutCheatsheet`,
    /// `Scope::Otp`).
    pub pack16_e: bool,
    /// Enables Pack-16 Batch 2e tools (`Scope::FloatingWebDocs` and `Scope::HyperKey`).
    pub pack16_f: bool,
    /// Enables Pack-16G Fast Image Tools (`Scope::ImageTools`, `PluginId::IMAGE_TOOLS`).
    pub pack16_g: bool,
    /// Enables Pack-36 Batch 1 pure-Rust file/disk tools (`Scope::DiskCacheHunter`, `Scope::FileHash`).
    pub pack36_a: bool,
    /// Enables Pack-36 Batch 2 tools (`Scope::FolderRules` and `Scope::LanDrop`).
    pub pack36_b: bool,
    /// Enables Pack-36 Batch 3 tools (`Scope::HostsProfiles` and `Scope::EnvManager`).
    pub pack36_c: bool,
    /// Enables Pack-30 Batch 1 tools (`Scope::DuplicateFinder` and `Scope::DesktopTidy`).
    pub pack30_a: bool,
    /// Enables Pack-36 Batch 4 tools (`Scope::StartupServices` and `Scope::ArchiveInspector`).
    pub pack36_d: bool,
    /// Enables Pack-36 Batch 5 tools (`Scope::AppLeftovers` and `Scope::CertInspector`).
    pub pack36_e: bool,
    /// Enables Pack-30 Batch 2 tools (`Scope::FolderTemplates` and `Scope::PasswordAudit`).
    pub pack30_b: bool,
    /// Enables Pack-36 Batch 6 tools (`Scope::DirCompare` and `Scope::GitignoreGen`).
    pub pack36_f: bool,
    /// Enables Pack-30 Batch 3 tools (`Scope::MarkdownTools` and `Scope::SubnetCalc`).
    pub pack30_c: bool,
    /// Enables Pack-30 Batch 4 tools (`Scope::EnvDiff` and `Scope::HttpInspector`).
    pub pack30_d: bool,
    /// Enables searchable launcher commands for native host overlay & utility tools (`FLASH_CONFIG_FLAG2_HOST_TOOLS`).
    pub host_tools: bool,
    /// Enables Flash Agents workspace commands, background runner, and presence (`FLASH_CONFIG_FLAG2_AGENTS`).
    pub agents: bool,
    /// 32-byte random key from the OS secure generator; required and non-zero when `dev_tools`,
    /// `snippet_templates`, `arguments`, or `sync` is set, ignored otherwise. Lives in RAM only.
    pub random_key: Option<[u8; crate::devtools::random::RANDOM_KEY_LEN]>,
    /// Absolute path to the `flash-box` helper executable; `None` means box plugins read `NoBox`.
    pub box_helper: Option<PathBuf>,
    /// App-provided OS keychain and proxy callbacks; `None` disables accounts and box-plugin proxy.
    pub host_services: Option<Arc<dyn HostServices>>,
}

impl CoreConfig {
    /// Validates startup configuration and OS-gated feature flags.
    pub(super) fn validate(&self) -> Result<(), Error> {
        if self.data_dir.as_os_str().is_empty() {
            return Err(Error::InvalidArgument { what: "data_dir" });
        }
        if self.apple_shortcuts && !cfg!(target_os = "macos") {
            return Err(Error::InvalidArgument { what: "flags" });
        }
        if self.capture
            && !cfg!(any(
                target_os = "macos",
                target_os = "windows",
                target_os = "linux"
            ))
        {
            return Err(Error::InvalidArgument { what: "flags" });
        }
        if self.app_note_create && !self.app_notes {
            return Err(Error::InvalidArgument {
                what: "app_note_create",
            });
        }
        if self.dev_tools || self.snippet_templates || self.arguments || self.sync {
            let valid = self
                .random_key
                .is_some_and(|key| key.iter().any(|&b| b != 0));
            if !valid {
                return Err(Error::InvalidArgument { what: "random_key" });
            }
        }
        Ok(())
    }
}
