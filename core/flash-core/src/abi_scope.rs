//! Search scopes shared across the core and C bridge. Append-only.

/// Where a search looks.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    /// The root list.
    Root = 0,
    /// Clipboard history only.
    Clipboard = 1,
    /// Files and folders only.
    Files = 2,
    /// One installed plugin's rows; the request names the plugin.
    Plugin = 3,
    /// Running processes and their listening TCP ports.
    Processes = 4,
    /// Audio output devices.
    AudioOutput = 5,
    /// Audio input devices.
    AudioInput = 6,
    /// Running and paused timers, pomodoro, and keep awake.
    Timers = 7,
    /// The actions on the held text input; the query filters them by title.
    Text = 8,
    /// Open windows of running apps.
    OpenWindows = 9,
    /// Menu bar items of the frontmost app.
    MenuItems = 10,
    /// The query is the text to translate; the row is the app's last answer for it.
    Translate = 11,
    /// The query is the word or phrase to define; the row is the app's last answer for it.
    Define = 12,
    /// Calculator history entries.
    Calculator = 13,
    /// Recent projects of installed editors.
    Projects = 14,
    /// Obsidian vaults, daily notes, and notes.
    Obsidian = 15,
    /// The latest shell run's live output; requires the shell opt-in bit.
    Output = 16,
    /// The OS package manager catalog; requires the packages opt-in bit.
    Packages = 17,
    /// 1Password items.
    OnePassword = 18,
    /// Bitwarden items.
    Bitwarden = 19,
    /// All snippets, optionally filtered by tag.
    Snippets = 20,
    /// All quicklinks, optionally filtered by tag.
    Quicklinks = 21,
    /// Live system monitor readings; requires the monitor opt-in bit.
    Monitor = 22,
    /// Local IP addresses and default router; requires the IP addresses opt-in bit.
    IpAddresses = 23,
    /// macOS internet speed test; requires the speed test opt-in bit.
    SpeedTest = 24,
    /// Paired Bluetooth devices; requires the Bluetooth opt-in bit.
    Bluetooth = 25,
    /// Wi-Fi power, current link, and nearby networks; requires the Wi-Fi opt-in bit.
    Wifi = 26,
    /// In-app plugin store entries; requires the store opt-in bit.
    Store = 27,
    /// Source files of a store plugin; `SearchRequest.plugin` names the plugin id.
    StoreSource = 28,
    /// Publish draft findings or author submissions; requires the store opt-in bit.
    StorePublish = 29,
    /// Top list page of the plugin named in `SearchRequest.plugin`.
    PluginPage = 30,
    /// Selected items (or current folder) of the frontmost file manager; requires the file-selection opt-in bit.
    FileSelection = 31,
    /// Built-in plugin templates for Create Plugin; the query is the new plugin's name.
    PluginTemplates = 32,
    /// Active tab of the frontmost browser; requires the front-tab opt-in bit.
    FrontTab = 33,
    /// Tracks playing or paused in supported music apps; requires the now-playing opt-in bit.
    NowPlaying = 34,
    /// Browser history pages across installed browsers; needs `browsers` flag.
    BrowserHistory = 35,
    /// Browser bookmarks across installed browsers; needs `browsers` flag.
    Bookmarks = 36,
    /// Pages visited in Flash's web panel; requires the web-panel opt-in bit.
    WebHistory = 37,
    /// Open tabs across running macOS browsers; requires the `browser_tabs` flag.
    BrowserTabs = 38,
    /// Screenshots found in the configured or system screenshot folders; needs screenshots flag.
    Screenshots = 39,
    /// My Schedule calendar agenda; needs calendar flag.
    Calendar = 40,
    /// macOS Contacts emails and phone numbers (`FLASH_CONFIG_FLAG_CONTACTS`); empty until fed.
    Contacts = 41,
    /// macOS open reminders (`FLASH_CONFIG_FLAG2_REMINDERS`); empty until fed.
    Reminders = 42,
    /// Add Reminder scope (`FLASH_CONFIG_FLAG2_REMINDERS`); shows the single Add Reminder row.
    ReminderAdd = 43,
    /// OS notes search scope (`FLASH_CONFIG_FLAG2_APP_NOTES`); empty until fed.
    AppNotes = 44,
    /// Create Note scope (`FLASH_CONFIG_FLAG2_APP_NOTE_CREATE`); shows only the Create Note row.
    AppNoteCreate = 45,
    /// Static Unicode emoji catalog scope (`FLASH_CONFIG_FLAG2_EMOJI`).
    Emoji = 46,
    /// Downloads folder files sorted newest first (`FLASH_CONFIG_FLAG2_SMALL_WINS`).
    Downloads = 47,
    /// Recently modified non-system files sorted newest first (`FLASH_CONFIG_FLAG2_SMALL_WINS`).
    RecentFiles = 48,
    /// First-party local Markdown notes scope (`FLASH_CONFIG_FLAG2_NOTES`).
    FlashNotes = 49,
    /// First-party local tasks / todo scope (`FLASH_CONFIG_FLAG2_NOTES`).
    FlashTasks = 50,
    /// In-RAM hierarchical folder drill-down (`FLASH_CONFIG_FLAG2_PACK16_A`).
    FolderBrowse = 51,
    /// Large & old non-system file finder (`FLASH_CONFIG_FLAG2_PACK16_A`).
    LargeFiles = 52,
    /// Local Git repositories discovered from index (`FLASH_CONFIG_FLAG2_PACK16_A`).
    GitRepos = 53,
    /// SSH connections parsed from `~/.ssh/config` (`FLASH_CONFIG_FLAG2_PACK16_A`).
    SshHosts = 54,
    /// Offline Cron & Regex tester (`FLASH_CONFIG_FLAG2_PACK16_A`).
    DevTester = 55,
    /// RAM-only multi-file buffer and bulk file actions (`FLASH_CONFIG_FLAG2_PACK16_B`).
    FileBuffer = 56,
    /// Live-preview batch renamer with atomic two-phase rename and undo (`FLASH_CONFIG_FLAG2_PACK16_B`).
    BatchRename = 57,
    /// Local Docker container control (`FLASH_CONFIG_FLAG2_PACK16_C`).
    Docker = 58,
    /// RAM-only FIFO / LIFO paste stack (`FLASH_CONFIG_FLAG2_PACK16_C`).
    PasteStack = 59,
    /// Persistent workspace scenes launcher (`FLASH_CONFIG_FLAG2_PACK16_D`).
    Workspaces = 60,
    /// Frontmost app keyboard shortcut cheatsheet (`FLASH_CONFIG_FLAG2_PACK16_E`).
    ShortcutCheatsheet = 61,
    /// Offline 2FA / TOTP generator and verification code extractor (`FLASH_CONFIG_FLAG2_PACK16_E`).
    Otp = 62,
    /// Pinned floating documentation / web URLs (`FLASH_CONFIG_FLAG2_PACK16_F`).
    FloatingWebDocs = 63,
    /// Hyper Key chord-to-target mappings (`FLASH_CONFIG_FLAG2_PACK16_F`).
    HyperKey = 64,
    /// Fast Image Tools (resize, compress, convert, remove background; `FLASH_CONFIG_FLAG2_PACK16_G`).
    ImageTools = 65,
    /// Disk Space Map & Dev Cache Hunter (`FLASH_CONFIG_FLAG2_PACK36_A`).
    DiskCacheHunter = 66,
    /// File Integrity & Hash Verifier (`FLASH_CONFIG_FLAG2_PACK36_A`).
    FileHash = 67,
    /// Rule-based folder automation / Mini Hazel (`FLASH_CONFIG_FLAG2_PACK36_B`).
    FolderRules = 68,
    /// One-click local LAN file share with PIN + QR (`FLASH_CONFIG_FLAG2_PACK36_B`).
    LanDrop = 69,
    /// Hosts & Local DNS Profiles (`FLASH_CONFIG_FLAG2_PACK36_C`).
    HostsProfiles = 70,
    /// Environment Variables & PATH Inspector (`FLASH_CONFIG_FLAG2_PACK36_C`).
    EnvManager = 71,
    /// Duplicate File & Photo Finder (`FLASH_CONFIG_FLAG2_PACK30_A`).
    DuplicateFinder = 72,
    /// One-Click Desktop Tidy (`FLASH_CONFIG_FLAG2_PACK30_A`).
    DesktopTidy = 73,
    /// Startup & Background Services Inspector (`FLASH_CONFIG_FLAG2_PACK36_D`).
    StartupServices = 74,
    /// Universal Archive Inspector & Safe Extractor (`FLASH_CONFIG_FLAG2_PACK36_D`).
    ArchiveInspector = 75,
    /// App Leftover & Data Inspector (`FLASH_CONFIG_FLAG2_PACK36_E`).
    AppLeftovers = 76,
    /// Local X.509 PEM/DER Certificate Inspector (`FLASH_CONFIG_FLAG2_PACK36_E`).
    CertInspector = 77,
    /// Project Folder Template Scaffolder (`FLASH_CONFIG_FLAG2_PACK30_B`).
    FolderTemplates = 78,
    /// Offline Password Strength & Entropy Auditor (`FLASH_CONFIG_FLAG2_PACK30_B`).
    PasswordAudit = 79,
    /// Folder Diff & BLAKE3 Content Compare (`FLASH_CONFIG_FLAG2_PACK36_F`).
    DirCompare = 80,
    /// Composable Offline `.gitignore` Generator & Matcher (`FLASH_CONFIG_FLAG2_PACK36_F`).
    GitignoreGen = 81,
    /// Offline Markdown Table/TOC/Links Formatter (`FLASH_CONFIG_FLAG2_PACK30_C`).
    MarkdownTools = 82,
    /// Offline IPv4/IPv6 CIDR Subnet Calculator (`FLASH_CONFIG_FLAG2_PACK30_C`).
    SubnetCalc = 83,
    /// Offline `.env` Diff & Template Validator (`FLASH_CONFIG_FLAG2_PACK30_D`).
    EnvDiff = 84,
    /// Offline HTTP/cURL & Query-String Inspector (`FLASH_CONFIG_FLAG2_PACK30_D`).
    HttpInspector = 85,
}

impl Scope {
    /// Highest assigned ABI scope number, allowing sparse gaps between concurrent feature branches.
    pub const MAX_CODE: u32 = 85;

    /// The scope with this ABI number, if there is one.
    #[must_use]
    pub fn from_u32(value: u32) -> Option<Scope> {
        match value {
            0 => Some(Scope::Root),
            1 => Some(Scope::Clipboard),
            2 => Some(Scope::Files),
            3 => Some(Scope::Plugin),
            4 => Some(Scope::Processes),
            5 => Some(Scope::AudioOutput),
            6 => Some(Scope::AudioInput),
            7 => Some(Scope::Timers),
            8 => Some(Scope::Text),
            9 => Some(Scope::OpenWindows),
            10 => Some(Scope::MenuItems),
            11 => Some(Scope::Translate),
            12 => Some(Scope::Define),
            13 => Some(Scope::Calculator),
            14 => Some(Scope::Projects),
            15 => Some(Scope::Obsidian),
            16 => Some(Scope::Output),
            17 => Some(Scope::Packages),
            18 => Some(Scope::OnePassword),
            19 => Some(Scope::Bitwarden),
            20 => Some(Scope::Snippets),
            21 => Some(Scope::Quicklinks),
            22 => Some(Scope::Monitor),
            23 => Some(Scope::IpAddresses),
            24 => Some(Scope::SpeedTest),
            25 => Some(Scope::Bluetooth),
            26 => Some(Scope::Wifi),
            27 => Some(Scope::Store),
            28 => Some(Scope::StoreSource),
            29 => Some(Scope::StorePublish),
            30 => Some(Scope::PluginPage),
            31 => Some(Scope::FileSelection),
            32 => Some(Scope::PluginTemplates),
            33 => Some(Scope::FrontTab),
            34 => Some(Scope::NowPlaying),
            35 => Some(Scope::BrowserHistory),
            36 => Some(Scope::Bookmarks),
            37 => Some(Scope::WebHistory),
            38 => Some(Scope::BrowserTabs),
            39 => Some(Scope::Screenshots),
            40 => Some(Scope::Calendar),
            41 => Some(Scope::Contacts),
            42 => Some(Scope::Reminders),
            43 => Some(Scope::ReminderAdd),
            44 => Some(Scope::AppNotes),
            45 => Some(Scope::AppNoteCreate),
            46 => Some(Scope::Emoji),
            47 => Some(Scope::Downloads),
            48 => Some(Scope::RecentFiles),
            49 => Some(Scope::FlashNotes),
            50 => Some(Scope::FlashTasks),
            51 => Some(Scope::FolderBrowse),
            52 => Some(Scope::LargeFiles),
            53 => Some(Scope::GitRepos),
            54 => Some(Scope::SshHosts),
            55 => Some(Scope::DevTester),
            56 => Some(Scope::FileBuffer),
            57 => Some(Scope::BatchRename),
            58 => Some(Scope::Docker),
            59 => Some(Scope::PasteStack),
            60 => Some(Scope::Workspaces),
            61 => Some(Scope::ShortcutCheatsheet),
            62 => Some(Scope::Otp),
            63 => Some(Scope::FloatingWebDocs),
            64 => Some(Scope::HyperKey),
            65 => Some(Scope::ImageTools),
            66 => Some(Scope::DiskCacheHunter),
            67 => Some(Scope::FileHash),
            68 => Some(Scope::FolderRules),
            69 => Some(Scope::LanDrop),
            70 => Some(Scope::HostsProfiles),
            71 => Some(Scope::EnvManager),
            72 => Some(Scope::DuplicateFinder),
            73 => Some(Scope::DesktopTidy),
            74 => Some(Scope::StartupServices),
            75 => Some(Scope::ArchiveInspector),
            76 => Some(Scope::AppLeftovers),
            77 => Some(Scope::CertInspector),
            78 => Some(Scope::FolderTemplates),
            79 => Some(Scope::PasswordAudit),
            80 => Some(Scope::DirCompare),
            81 => Some(Scope::GitignoreGen),
            82 => Some(Scope::MarkdownTools),
            83 => Some(Scope::SubnetCalc),
            84 => Some(Scope::EnvDiff),
            85 => Some(Scope::HttpInspector),
            _ => None,
        }
    }
}
