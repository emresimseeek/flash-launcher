//! Pre-dispatch checks for search scopes (query text cap, enabled scope) and row activation picks.

use crate::abi::{MAX_MULTILINE_QUERY_BYTES, MAX_QUERY_BYTES, PluginId, Scope};
use crate::core::Pick;
use crate::core::personal::AppNotesMode;
use crate::error::Error;

use super::Core;

impl Core {
    /// The most query bytes a search in `scope` keeps: [`MAX_MULTILINE_QUERY_BYTES`] in a plugin
    /// or plugin page scope whose newest reply for that command asked for multiline input,
    /// [`MAX_QUERY_BYTES`] everywhere else. The bridge reads it to size the text it reads from the
    /// app, which cannot widen it: the core decides again from its own state when the search is
    /// queued.
    #[must_use]
    pub fn query_text_cap(&self, scope: Scope, plugin: &str) -> usize {
        let is_page_scope = match scope {
            Scope::Plugin => false,
            Scope::PluginPage => true,
            _ => return MAX_QUERY_BYTES,
        };
        let multiline = self
            .external
            .as_ref()
            .is_some_and(|external| external.asks_multiline(plugin, is_page_scope));
        if multiline {
            MAX_MULTILINE_QUERY_BYTES
        } else {
            MAX_QUERY_BYTES
        }
    }

    pub(super) fn validate_search_scope(&self, scope: Scope) -> Result<(), Error> {
        let enabled = match scope {
            Scope::Processes => self.processes_enabled,
            Scope::AudioOutput | Scope::AudioInput => self.audio_devices_enabled,
            Scope::Timers => self.timers_enabled,
            Scope::Text => self.selected_text,
            Scope::OpenWindows => self.open_windows_enabled,
            Scope::MenuItems => self.menu_items_enabled,
            Scope::FileSelection => self.file_selection_enabled,
            Scope::FrontTab => self.front_tab_enabled,
            Scope::NowPlaying => self.now_playing_enabled,
            Scope::WebHistory => self.web_panel_enabled,
            Scope::BrowserTabs => self.browser_tabs_enabled,
            Scope::Screenshots => self.screenshots_enabled,
            Scope::Calendar => self.calendar_enabled && self.calendar.is_enabled(),
            Scope::Contacts => self.personal_flags.contacts,
            Scope::Reminders | Scope::ReminderAdd => self.personal_flags.reminders,
            Scope::AppNotes => self.personal_flags.app_notes != AppNotesMode::Off,
            Scope::AppNoteCreate => self.personal_flags.app_notes == AppNotesMode::SearchAndCreate,
            Scope::Emoji => self.emoji_enabled,
            Scope::Downloads | Scope::RecentFiles => self.small_wins_enabled,
            Scope::FlashNotes | Scope::FlashTasks => self.personal_flags.notes,
            Scope::FolderBrowse
            | Scope::LargeFiles
            | Scope::GitRepos
            | Scope::SshHosts
            | Scope::DevTester => self.pack16_a.is_enabled(),
            Scope::FileBuffer | Scope::BatchRename => self.pack16_b.is_enabled(),
            Scope::Docker | Scope::PasteStack => self.pack16_c.is_enabled(),
            Scope::Workspaces => self.pack16_d.is_enabled(),
            Scope::ShortcutCheatsheet | Scope::Otp => self.pack16_e.is_enabled(),
            Scope::HyperKey => self.pack16_f.is_enabled(),
            Scope::ImageTools => self.pack16_g.is_enabled(),
            Scope::DiskCacheHunter | Scope::FileHash => self.pack36_a.is_enabled(),
            Scope::FolderRules | Scope::LanDrop => self.pack36_b.is_enabled(),
            Scope::HostsProfiles | Scope::EnvManager => self.pack36_c.is_enabled(),
            Scope::DuplicateFinder | Scope::DesktopTidy => self.pack30_a.is_enabled(),
            Scope::StartupServices | Scope::ArchiveInspector => self.pack36_d.is_enabled(),
            Scope::AppLeftovers => self.pack36_e.app_leftovers_enabled(),
            Scope::CertInspector => self.pack36_e.is_enabled(),
            Scope::FolderTemplates | Scope::PasswordAudit => self.pack30_b.is_enabled(),
            Scope::DirCompare | Scope::GitignoreGen => self.pack36_f.is_enabled(),
            Scope::MarkdownTools | Scope::SubnetCalc => self.pack30_c.is_enabled(),
            Scope::EnvDiff | Scope::HttpInspector => self.pack30_d.is_enabled(),
            Scope::Translate | Scope::Define | Scope::SpeedTest | Scope::FloatingWebDocs => false,
            Scope::Calculator => self.calc_history_enabled,
            Scope::Output => self.shell_enabled,
            Scope::Packages => self.packages_enabled,
            Scope::OnePassword => self.onepassword_enabled,
            Scope::Bitwarden => self.bitwarden_enabled,
            Scope::Snippets | Scope::Quicklinks => self.text_records_enabled,
            Scope::Monitor => self.monitor_enabled,
            Scope::IpAddresses => self.ip_addresses_enabled,
            Scope::Bluetooth => self.bluetooth_enabled,
            Scope::Wifi => self.wifi_enabled,
            Scope::Store | Scope::StoreSource | Scope::StorePublish => self.store_enabled,
            Scope::Root
            | Scope::Clipboard
            | Scope::Files
            | Scope::Plugin
            | Scope::PluginPage
            | Scope::Projects
            | Scope::Obsidian
            | Scope::PluginTemplates
            | Scope::BrowserHistory
            | Scope::Bookmarks => true,
        };
        if !enabled {
            return Err(Error::InvalidArgument { what: "scope" });
        }
        Ok(())
    }

    pub(super) fn validate_activate_pick(&self, plugin_id: u16, pick: Pick) -> Result<(), Error> {
        if pick == Pick::Action3 && !allows_action3(plugin_id) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        if matches!(pick, Pick::Action4 | Pick::Action5 | Pick::Action6)
            && !matches!(
                plugin_id,
                PluginId::EXTERNAL_ROWS
                    | PluginId::EXTERNAL_PAGE_ROWS
                    | PluginId::BROWSER_TABS
                    | PluginId::CALENDAR
                    | PluginId::FLASH_NOTES
                    | PluginId::FLASH_TASKS
                    | PluginId::GIT_REPOS
                    | PluginId::SSH_HOSTS
                    | PluginId::FILES
                    | PluginId::FOLDER_BROWSE
                    | PluginId::RECENT_FILES
                    | PluginId::LARGE_FILES
                    | PluginId::FILE_SELECTION
                    | PluginId::FILE_BUFFER
                    | PluginId::DOCKER
                    | PluginId::WORKSPACES
                    | PluginId::FLOATING_WEB_DOCS
                    | PluginId::DISK_CACHE_HUNTER
                    | PluginId::STARTUP_SERVICES
                    | PluginId::ARCHIVE_INSPECTOR
                    | PluginId::APP_LEFTOVERS
                    | PluginId::CERT_INSPECTOR
                    | PluginId::FOLDER_TEMPLATES
                    | PluginId::DIR_COMPARE
                    | PluginId::CLIPBOARD
            )
        {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        if matches!(pick, Pick::Action7 | Pick::Action8)
            && !matches!(
                plugin_id,
                PluginId::EXTERNAL_ROWS
                    | PluginId::EXTERNAL_PAGE_ROWS
                    | PluginId::CALENDAR
                    | PluginId::FLASH_TASKS
            )
        {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        if matches!(
            pick,
            Pick::PlainText
                | Pick::PasteRtf
                | Pick::PasteHtml
                | Pick::PasteHtmlSource
                | Pick::PastePaths
        ) && plugin_id != PluginId::CLIPBOARD
        {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        if matches!(
            pick,
            Pick::PasteRtf | Pick::PasteHtml | Pick::PasteHtmlSource | Pick::PastePaths
        ) && !self.clip_tools_enabled
        {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        if pick == Pick::Username
            && !matches!(plugin_id, PluginId::ONEPASSWORD | PluginId::BITWARDEN)
        {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        if pick == Pick::ImageText
            && !matches!(plugin_id, PluginId::CLIPBOARD | PluginId::SCREENSHOTS)
        {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        Ok(())
    }
}

fn allows_action3(plugin_id: u16) -> bool {
    matches!(
        plugin_id,
        PluginId::EXTERNAL_ROWS
            | PluginId::EXTERNAL_PAGE_ROWS
            | PluginId::BROWSER_HISTORY
            | PluginId::BOOKMARKS
            | PluginId::BROWSER_TABS
            | PluginId::CALENDAR
            | PluginId::CONTACTS
            | PluginId::EMOJI
            | PluginId::FLASH_NOTES
            | PluginId::FLASH_TASKS
            | PluginId::FILES
            | PluginId::FOLDER_BROWSE
            | PluginId::GIT_REPOS
            | PluginId::SSH_HOSTS
            | PluginId::FILE_BUFFER
            | PluginId::DOCKER
            | PluginId::PASTE_STACK
            | PluginId::WORKSPACES
            | PluginId::FLOATING_WEB_DOCS
            | PluginId::HYPER_KEY
            | PluginId::OTP
            | PluginId::DISK_CACHE_HUNTER
            | PluginId::FILE_HASH
            | PluginId::FOLDER_RULES
            | PluginId::LAN_DROP
            | PluginId::HOSTS_PROFILES
            | PluginId::ENV_MANAGER
            | PluginId::DUPLICATE_FINDER
            | PluginId::DESKTOP_TIDY
            | PluginId::STARTUP_SERVICES
            | PluginId::ARCHIVE_INSPECTOR
            | PluginId::APP_LEFTOVERS
            | PluginId::CERT_INSPECTOR
            | PluginId::FOLDER_TEMPLATES
            | PluginId::DIR_COMPARE
            | PluginId::SUBNET_CALC
            | PluginId::HTTP_INSPECTOR
    )
}
