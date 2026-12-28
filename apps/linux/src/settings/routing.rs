//! Settings page enum and deep-link target types shared between the launcher and Settings window.

/// Active settings pages in exact macOS sidebar order (`SettingsSidebar.swift`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsPage {
    Account,
    General,
    Shortcuts,
    Advanced,
    ImportExport,
    Search,
    Clipboard,
    Snippets,
    Quicklinks,
    Files,
    WindowManagement,
    Timers,
    Calendar,
    Widgets,
    Dictation,
    ThemeStudio,
    Fallbacks,
    Integrations,
    AppActions,
    Plugins,
    /// Reached from the Plugins page and the launcher Store scope, not listed in the sidebar.
    Store,
}

impl SettingsPage {
    pub const CORE_PAGES: &[Self] = &[
        Self::General,
        Self::Shortcuts,
        Self::Advanced,
        Self::ImportExport,
    ];

    pub const EXTENSION_PAGES: &[Self] = &[
        Self::Search,
        Self::Clipboard,
        Self::Snippets,
        Self::Quicklinks,
        Self::Files,
        Self::WindowManagement,
        Self::Timers,
        Self::Calendar,
        Self::Widgets,
        Self::Dictation,
        Self::ThemeStudio,
        Self::Fallbacks,
        Self::Integrations,
        Self::AppActions,
        Self::Plugins,
    ];

    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug.trim().to_ascii_lowercase().as_str() {
            "account" | "sync" => Some(Self::Account),
            "general" => Some(Self::General),
            "shortcuts" | "commands" => Some(Self::Shortcuts),
            "advanced" => Some(Self::Advanced),
            "import-export" | "import_export" => Some(Self::ImportExport),
            "search" => Some(Self::Search),
            "clipboard" => Some(Self::Clipboard),
            "snippets" => Some(Self::Snippets),
            "quicklinks" => Some(Self::Quicklinks),
            "files" => Some(Self::Files),
            "window-management" | "window_management" | "windows" => Some(Self::WindowManagement),
            "timers" => Some(Self::Timers),
            "calendar" => Some(Self::Calendar),
            "widgets" | "monitor" | "system" | "media" => Some(Self::Widgets),
            "dictation" => Some(Self::Dictation),
            "theme-studio" | "theme_studio" | "themes" | "studio" => Some(Self::ThemeStudio),
            "fallbacks" => Some(Self::Fallbacks),
            "integrations" | "browsers" | "passwords" | "packages" | "focus" => {
                Some(Self::Integrations)
            }
            "app-actions" | "app_actions" | "permissions" => Some(Self::AppActions),
            "store" => Some(Self::Store),
            "plugins" | "extensions" => Some(Self::Plugins),
            _ => None,
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::General => "general",
            Self::Shortcuts => "shortcuts",
            Self::Advanced => "advanced",
            Self::ImportExport => "import-export",
            Self::Search => "search",
            Self::Clipboard => "clipboard",
            Self::Snippets => "snippets",
            Self::Quicklinks => "quicklinks",
            Self::Files => "files",
            Self::WindowManagement => "window-management",
            Self::Timers => "timers",
            Self::Calendar => "calendar",
            Self::Widgets => "widgets",
            Self::Dictation => "dictation",
            Self::ThemeStudio => "theme-studio",
            Self::Fallbacks => "fallbacks",
            Self::Integrations => "integrations",
            Self::AppActions => "app-actions",
            Self::Plugins => "plugins",
            Self::Store => "store",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Account => "Account",
            Self::General => "General",
            Self::Shortcuts => "Shortcuts",
            Self::Advanced => "Advanced",
            Self::ImportExport => "Import & Export",
            Self::Search => "Search",
            Self::Clipboard => "Clipboard",
            Self::Snippets => "Snippets",
            Self::Quicklinks => "Quicklinks",
            Self::Files => "Files",
            Self::WindowManagement => "Window Management",
            Self::Timers => "Timers",
            Self::Calendar => "Calendar",
            Self::Widgets => "Widgets",
            Self::Dictation => "Dictation",
            Self::ThemeStudio => "Theme Studio",
            Self::Fallbacks => "Fallbacks",
            Self::Integrations => "Integrations",
            Self::AppActions => "App Actions",
            Self::Plugins => "Plugins",
            Self::Store => "Store",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Search => "Search ranking, web shortcuts, and search preferences",
            Self::Clipboard => "Private history for copied text, links, and images",
            Self::Snippets => "Keyword text expansion and reusable templates",
            Self::Quicklinks => "Instant links and custom web searches",
            Self::Files => "Folders Flash searches and index preferences",
            Self::WindowManagement => "Window snapping commands, gaps, layouts, and auto-quit",
            Self::Timers => "Countdown timers, Pomodoro focus, and keep-awake",
            Self::Calendar => "Calendar accounts and upcoming meeting reminders",
            Self::Widgets => {
                "Opt-in mini-cards above empty Root Search, system monitor, audio, and desktop tools"
            }
            Self::Dictation => "Offline dictation into any app, vocabulary, and history",
            Self::ThemeStudio => "Custom .flashtheme editor and live WCAG 2.1 AA contrast",
            Self::Fallbacks => "Web searches when nothing on your computer matches",
            Self::Integrations => {
                "Editor projects, Obsidian, browsers, shell, terminals, packages, and passwords"
            }
            Self::AppActions => "Desktop automation readiness and connected Linux apps",
            Self::Plugins => "Install, configure, and review community extensions",
            Self::Store => "Browse, install, and manage Flash extensions",
            _ => "",
        }
    }
}

/// Optional focus action after opening Settings on a specific page from a row action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsFocus {
    None,
    Alias,
    Hotkey,
    EditQuicklink,
}

/// Target page and optional selected item / editor to open in Settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsTarget {
    pub page: SettingsPage,
    pub item: Option<String>,
    pub focus: SettingsFocus,
}
