//! Command visibility groups derived from `CoreConfig` feature flags and dynamic switches.

use crate::plugins::projects::IntegrationPresence;

/// Which opt-in group a command belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommandGroup {
    /// Always listed.
    Core,
    /// Volume and media transport controls.
    Media,
    /// App-wide commands (Quit All Apps, Show Desktop, Unhide All Apps).
    Apps,
    /// Toggle Hidden Files.
    HiddenFiles,
    /// Kill Process scope.
    Processes,
    /// Switch Audio Output / Input scopes.
    AudioDevices,
    /// Timers scope.
    Timers,
    /// Selected Text actions.
    SelectedText,
    /// Developer tools UUID commands.
    DevTools,
    /// Screen colour picker command.
    ColorPicker,
    /// Switch Windows scope.
    OpenWindows,
    /// Search Menu Items scope.
    MenuItems,
    /// Calculator History scope.
    CalcHistory,
    /// Search Projects scope (present when flag, setting, and >=1 editor hold).
    Projects,
    /// Search Obsidian Notes scope (present when flag, setting, and Obsidian hold).
    Obsidian,
    /// Run Shell Command entry row (gated on the shell config flag).
    Shell,
    /// Search Snippets and Search Quicklinks scopes.
    TextRecords,
    /// Paste Sequentially and Reset Paste Sequence commands.
    ClipTools,
    /// Create QR Code command.
    QrCodes,
    /// System Monitor scope.
    Monitor,
    /// IP Address scope.
    IpAddresses,
    /// Bluetooth Devices scope.
    Bluetooth,
    /// Wi-Fi scope and Toggle Wi-Fi command.
    Wifi,
    /// Toggle Dark Mode system command.
    DarkMode,
    /// Store command (`Store`).
    Store,
    /// `Check for Plugin Updates` command (visible only when >= 1 store plugin is installed).
    StoreCheck,
    /// `Publish Plugin` command (visible only when `core.developer_mode` is on).
    StorePublish,
    /// Finder / Explorer Selection command.
    FileSelection,
    /// `Public IP Address` command (visible when rates flag and `[calculator] online_rates` are on).
    Rates,
    /// `Create Plugin` command (visible only when `create_plugin` bit and `core.developer_mode` are on).
    CreatePlugin,
    /// Current Tab command.
    FrontTab,
    /// Now Playing command.
    NowPlaying,
    /// `Search Browser History` and `Search Bookmarks` commands (gated on `browsers` bit and `[browsers] enabled`).
    Browsers,
    /// `Search Tabs` command (`browser_tabs`, `browsers`, and `[browsers] enabled`).
    BrowserTabs,
    /// `Search Web History` command.
    WebHistory,
    /// `Search Screenshots`, `Paste Latest Screenshot`, and `Copy Latest Screenshot` commands.
    Screenshots,
    /// `Capture Area`, `Capture Window`, `Capture Screen`, and `Copy Text from Screen` commands (macOS).
    Capture,
    /// `Search Contacts` command (macOS, gated on `contacts` bit and `[contacts] enabled`).
    Contacts,
    /// `My Schedule`, `Open Calendar`, and `Join Next Meeting` commands.
    Calendar,
    /// `Search Reminders` and `Add Reminder` commands (macOS, gated on `reminders` bit and `[reminders] enabled`).
    Reminders,
    /// `Search Apple Notes` / `Search OneNote` command (`app_notes` bit and `[app_notes] enabled`).
    AppNotes,
    /// `Create Apple Note` / `Create Note` command (`app_notes`, `app_note_create`, and `[app_notes] enabled`).
    AppNoteCreate,
    /// `Search Emoji` command (`emoji` bit).
    Emoji,
    /// `Search Downloads`, `Recent Files`, and `Clean Keyboard` commands (`small_wins` bit).
    SmallWins,
    /// `Flash Notes`, `Open Floating Notes`, and `Flash Tasks` commands (`notes` bit).
    Notes,
    /// Pack-16A pure-Rust developer & file power-tool commands (`pack16_a` bit).
    Pack16A,
    /// Pack-16B File Buffer and Batch Rename commands (`pack16_b` bit).
    Pack16B,
    /// Pack-16 Batch 2b Local Docker Control & Paste Stack commands (`pack16_c` bit).
    Pack16C,
    /// Pack-16D Workspaces scene launcher command (`pack16_d` bit).
    Pack16D,
    /// Pack-16E App Shortcut Cheatsheet and 2FA / OTP commands (`pack16_e` bit).
    Pack16E,
    /// Pack-16 Batch 2e Floating Web Docs & Hyper Key commands (`pack16_f` bit).
    Pack16F,
    /// Pack-16G Fast Image Tools command (`pack16_g` bit).
    Pack16G,
    /// Pack-36 Batch 1 Disk Cache Hunter & File Hash Verifier commands (`pack36_a` bit).
    Pack36A,
    /// Pack-36 Batch 2 Folder Rules & LAN Drop commands (`pack36_b` bit).
    Pack36B,
    /// Pack-36 Batch 3 Hosts Profiles & Env Manager commands (`pack36_c` bit).
    Pack36C,
    /// Pack-30 Batch 1 Duplicate File Finder & One-Click Desktop Tidy commands (`pack30_a` bit).
    Pack30A,
    /// Pack-36 Batch 4 Startup Services & Archive Inspector commands (`pack36_d` bit).
    Pack36D,
    /// Pack-36 Batch 5 App Leftovers & X.509 Certificate Inspector commands (`pack36_e` bit).
    Pack36E,
    /// Pack-30 Batch 2 Folder Templates & Password Entropy Auditor commands (`pack30_b` bit).
    Pack30B,
    /// Pack-36 Batch 6 Folder Diff & Offline .gitignore Generator commands (`pack36_f` bit).
    Pack36F,
    /// Pack-30 Batch 3 Markdown Formatter & CIDR Subnet Calculator commands (`pack30_c` bit).
    Pack30C,
    /// Pack-30 Batch 4 Offline `.env` Diff & HTTP/cURL Inspector commands (`pack30_d` bit).
    Pack30D,
    /// Native host utility & overlay tool commands (`host_tools` bit).
    HostTools,
}

/// Which optional command groups a core turns on.
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the independent FlashConfig command-group flag bits"
)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CommandGroups {
    /// Volume Up/Down, Toggle Mute, Play/Pause, Next and Previous Track.
    pub media: bool,
    /// Quit All Apps, Show Desktop, Unhide All Apps.
    pub apps: bool,
    /// Toggle Hidden Files.
    pub hidden_files: bool,
    /// Kill Process.
    pub processes: bool,
    /// Switch Audio Output and Switch Audio Input.
    pub audio_devices: bool,
    /// Timers.
    pub timers: bool,
    /// Selected Text command.
    pub selected_text: bool,
    /// Generate UUID and Generate UUID v7 commands.
    pub dev_tools: bool,
    /// Pick Color command.
    pub color_picker: bool,
    /// Switch Windows command.
    pub open_windows: bool,
    /// Search Menu Items command.
    pub menu_items: bool,
    /// Calculator History command.
    pub calc_history: bool,
    /// Run Shell Command entry row.
    pub shell: bool,
    /// Search Snippets and Search Quicklinks commands.
    pub text_records: bool,
    /// Paste Sequentially and Reset Paste Sequence commands.
    pub clip_tools: bool,
    /// Create QR Code command.
    pub qr_codes: bool,
    /// System Monitor command.
    pub monitor: bool,
    /// IP Address command.
    pub ip_addresses: bool,
    /// Bluetooth Devices command.
    pub bluetooth: bool,
    /// Wi-Fi and Toggle Wi-Fi commands.
    pub wifi: bool,
    /// Toggle Dark Mode system command.
    pub dark_mode: bool,
    /// Store command (`Store`).
    pub store: bool,
    /// `Check for Plugin Updates` command (enabled dynamically when >= 1 store plugin is installed).
    pub store_check: bool,
    /// `Publish Plugin` command (enabled dynamically when `core.developer_mode` is on).
    pub store_publish: bool,
    /// Finder / Explorer Selection command.
    pub file_selection: bool,
    /// `Public IP Address` command (enabled dynamically when `rates` flag and `online_rates` are on).
    pub rates: bool,
    /// `Create Plugin` command (enabled dynamically when `core.developer_mode` is on).
    pub create_plugin: bool,
    /// Current Tab command.
    pub front_tab: bool,
    /// Now Playing command.
    pub now_playing: bool,
    /// `Search Browser History` and `Search Bookmarks` commands (also requires `[browsers] enabled`).
    pub browsers: bool,
    /// `Search Tabs` command (requires `browsers`, `browser_tabs`, and `[browsers] enabled`).
    pub browser_tabs: bool,
    /// `Search Web History` command.
    pub web_history: bool,
    /// Screenshot search and latest-screenshot commands.
    pub screenshots: bool,
    /// Screen capture and screen-area text recognition commands (macOS).
    pub capture: bool,
    /// `Search Contacts` command (macOS, gated on `contacts` bit and `[contacts] enabled`).
    pub contacts: bool,
    /// Native calendar commands (`My Schedule`, `Open Calendar`, `Join Next Meeting`).
    pub calendar: bool,
    /// `Search Reminders` and `Add Reminder` commands (macOS, gated on `reminders` bit and `[reminders] enabled`).
    pub reminders: bool,
    /// `Search Apple Notes` / `Search OneNote` command (`app_notes` bit and `[app_notes] enabled`).
    pub app_notes: bool,
    /// `Create Apple Note` / `Create Note` command (`app_notes`, `app_note_create`, and `[app_notes] enabled`).
    pub app_note_create: bool,
    /// `Search Emoji` command (`emoji` bit).
    pub emoji: bool,
    /// `Search Downloads`, `Recent Files`, and `Clean Keyboard` commands (`small_wins` bit).
    pub small_wins: bool,
    /// `Flash Notes`, `Open Floating Notes`, and `Flash Tasks` commands (`notes` bit).
    pub notes: bool,
    /// Pack-16A pure-Rust developer & file power-tool commands (`pack16_a` bit).
    pub pack16_a: bool,
    /// Pack-16B File Buffer and Batch Rename commands (`pack16_b` bit).
    pub pack16_b: bool,
    /// Pack-16 Batch 2b Local Docker Control & Paste Stack commands (`pack16_c` bit).
    pub pack16_c: bool,
    /// Pack-16D Workspaces scene launcher command (`pack16_d` bit).
    pub pack16_d: bool,
    /// Pack-16E App Shortcut Cheatsheet and 2FA / OTP commands (`pack16_e` bit).
    pub pack16_e: bool,
    /// Pack-16 Batch 2e Floating Web Docs & Hyper Key commands (`pack16_f` bit).
    pub pack16_f: bool,
    /// Pack-16G Fast Image Tools command (`pack16_g` bit).
    pub pack16_g: bool,
    /// Pack-36 Batch 1 Disk Cache Hunter & File Hash Verifier commands (`pack36_a` bit).
    pub pack36_a: bool,
    /// Pack-36 Batch 2 Folder Rules & LAN Drop commands (`pack36_b` bit).
    pub pack36_b: bool,
    /// Pack-36 Batch 3 Hosts Profiles & Env Manager commands (`pack36_c` bit).
    pub pack36_c: bool,
    /// Pack-30 Batch 1 Duplicate File Finder & One-Click Desktop Tidy commands (`pack30_a` bit).
    pub pack30_a: bool,
    /// Pack-36 Batch 4 Startup Services & Archive Inspector commands (`pack36_d` bit).
    pub pack36_d: bool,
    /// Pack-36 Batch 5 App Leftovers & X.509 Certificate Inspector commands (`pack36_e` bit).
    pub pack36_e: bool,
    /// Pack-30 Batch 2 Folder Templates & Password Entropy Auditor commands (`pack30_b` bit).
    pub pack30_b: bool,
    /// Pack-36 Batch 6 (`pack36_f` bit).
    pub pack36_f: bool,
    /// Pack-30 Batch 3 (`pack30_c` bit).
    pub pack30_c: bool,
    /// Pack-30 Batch 4 (`pack30_d` bit).
    pub pack30_d: bool,
    /// Native host utility & overlay tool commands (`host_tools` bit).
    pub host_tools: bool,
}

impl CommandGroups {
    pub(super) fn allows(
        self,
        group: CommandGroup,
        presence: Option<&IntegrationPresence>,
    ) -> bool {
        match group {
            CommandGroup::Core => true,
            CommandGroup::Media => self.media,
            CommandGroup::Apps => self.apps,
            CommandGroup::HiddenFiles => self.hidden_files,
            CommandGroup::Processes => self.processes,
            CommandGroup::AudioDevices => self.audio_devices,
            CommandGroup::Timers => self.timers,
            CommandGroup::SelectedText => self.selected_text,
            CommandGroup::DevTools => self.dev_tools,
            CommandGroup::ColorPicker => self.color_picker,
            CommandGroup::OpenWindows => self.open_windows,
            CommandGroup::MenuItems => self.menu_items,
            CommandGroup::CalcHistory => self.calc_history,
            CommandGroup::Projects => presence.is_some_and(IntegrationPresence::projects_present),
            CommandGroup::Obsidian => presence.is_some_and(IntegrationPresence::obsidian_present),
            CommandGroup::Shell => self.shell,
            CommandGroup::TextRecords => self.text_records,
            CommandGroup::ClipTools => self.clip_tools,
            CommandGroup::QrCodes => self.qr_codes,
            CommandGroup::Monitor => self.monitor,
            CommandGroup::IpAddresses => self.ip_addresses,
            CommandGroup::Bluetooth => self.bluetooth,
            CommandGroup::Wifi => self.wifi,
            CommandGroup::DarkMode => self.dark_mode,
            CommandGroup::Store => self.store,
            CommandGroup::StoreCheck => self.store_check,
            CommandGroup::StorePublish => self.store_publish,
            CommandGroup::FileSelection => self.file_selection,
            CommandGroup::Rates => self.rates,
            CommandGroup::CreatePlugin => self.create_plugin,
            CommandGroup::FrontTab => self.front_tab,
            CommandGroup::NowPlaying => self.now_playing,
            CommandGroup::Browsers => self.browsers,
            CommandGroup::BrowserTabs => self.browser_tabs && self.browsers,
            CommandGroup::WebHistory => self.web_history,
            CommandGroup::Screenshots => self.screenshots,
            CommandGroup::Capture => self.capture,
            CommandGroup::Contacts => self.contacts,
            CommandGroup::Calendar => self.calendar,
            CommandGroup::Reminders => self.reminders,
            CommandGroup::AppNotes => self.app_notes,
            CommandGroup::AppNoteCreate => self.app_notes && self.app_note_create,
            CommandGroup::Emoji => self.emoji,
            CommandGroup::SmallWins => self.small_wins,
            CommandGroup::Notes => self.notes,
            CommandGroup::Pack16A => self.pack16_a,
            CommandGroup::Pack16B => self.pack16_b,
            CommandGroup::Pack16C => self.pack16_c,
            CommandGroup::Pack16D => self.pack16_d,
            CommandGroup::Pack16E => self.pack16_e,
            CommandGroup::Pack16F => self.pack16_f,
            CommandGroup::Pack16G => self.pack16_g,
            CommandGroup::Pack36A => self.pack36_a,
            CommandGroup::Pack36B => self.pack36_b,
            CommandGroup::Pack36C => self.pack36_c,
            CommandGroup::Pack30A => self.pack30_a,
            CommandGroup::Pack36D => self.pack36_d,
            CommandGroup::Pack36E => self.pack36_e,
            CommandGroup::Pack30B => self.pack30_b,
            CommandGroup::Pack36F => self.pack36_f,
            CommandGroup::Pack30C => self.pack30_c,
            CommandGroup::Pack30D => self.pack30_d,
            CommandGroup::HostTools => self.host_tools,
        }
    }
}

pub(crate) fn command_groups(config: &crate::core::CoreConfig) -> CommandGroups {
    CommandGroups {
        media: config.media_commands,
        apps: config.app_commands,
        hidden_files: config.hidden_files_command,
        processes: config.processes,
        audio_devices: config.audio_devices,
        timers: config.timers,
        selected_text: config.selected_text,
        dev_tools: config.dev_tools,
        color_picker: config.color_picker,
        open_windows: config.open_windows,
        menu_items: config.menu_items,
        calc_history: config.calc_history,
        shell: config.shell,
        text_records: config.text_records,
        clip_tools: config.clip_tools,
        qr_codes: config.qr_codes,
        monitor: config.monitor,
        ip_addresses: config.ip_addresses,
        bluetooth: config.bluetooth,
        wifi: config.wifi,
        dark_mode: config.dark_mode_command,
        store: config.store,
        store_check: false,
        store_publish: false,
        file_selection: config.file_selection,
        rates: config.rates,
        create_plugin: config.create_plugin,
        front_tab: config.front_tab,
        now_playing: config.now_playing,
        browsers: config.browsers,
        browser_tabs: config.browser_tabs,
        web_history: config.web_panel,
        screenshots: config.screenshots,
        capture: config.capture,
        contacts: config.contacts,
        calendar: config.calendar,
        reminders: config.reminders,
        app_notes: config.app_notes,
        app_note_create: config.app_note_create,
        emoji: config.emoji,
        small_wins: config.small_wins,
        notes: config.notes,
        pack16_a: config.pack16_a,
        pack16_b: config.pack16_b,
        pack16_c: config.pack16_c,
        pack16_d: config.pack16_d,
        pack16_e: config.pack16_e,
        pack16_f: config.pack16_f,
        pack16_g: config.pack16_g,
        pack36_a: config.pack36_a,
        pack36_b: config.pack36_b,
        pack36_c: config.pack36_c,
        pack30_a: config.pack30_a,
        pack36_d: config.pack36_d,
        pack36_e: config.pack36_e,
        pack30_b: config.pack30_b,
        pack36_f: config.pack36_f,
        pack30_c: config.pack30_c,
        pack30_d: config.pack30_d,
        host_tools: config.host_tools,
    }
}
