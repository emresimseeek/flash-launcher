//! Keyboard shortcuts and navigation for the launcher panel.

use flash_core::abi::{Pick, Scope};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::{EditableExt, ObjectExt, WidgetExt};

use crate::panel::{PanelApp, ROOT_PLACEHOLDER};
use crate::rows::key_digit;
use crate::tokens;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActiveScope {
    Root,
    Clipboard,
    Files,
    Calculator,
    Snippets,
    Quicklinks,
    OpenWindows,
    Emoji,
    Output,
    Timers,
    IpAddresses,
    Projects,
    Obsidian,
    Downloads,
    RecentFiles,
    FolderBrowse,
    LargeFiles,
    GitRepos,
    SshHosts,
    DevTester,
    FileBuffer,
    BatchRename,
    Docker,
    PasteStack,
    Workspaces,
    Otp,
    ImageTools,
    DiskCacheHunter,
    FileHash,
    FolderRules,
    LanDrop,
    HostsProfiles,
    EnvManager,
    DuplicateFinder,
    DesktopTidy,
    StartupServices,
    ArchiveInspector,
    AppLeftovers,
    CertInspector,
    FolderTemplates,
    PasswordAudit,
    DirCompare,
    GitignoreGen,
    MarkdownTools,
    SubnetCalc,
    EnvDiff,
    HttpInspector,
    FlashNotes,
    FlashTasks,
    Calendar,
    Monitor,
    Processes,
    NowPlaying,
    AudioOutput,
    AudioInput,
    Bluetooth,
    Wifi,
    Screenshots,
    Plugin,
    PluginPage,
    PluginTemplates,
    Store,
    StoreSource,
    StorePublish,
    BrowserHistory,
    Bookmarks,
    BrowserTabs,
    FrontTab,
    WebHistory,
    OnePassword,
    Bitwarden,
    Packages,
    Text,
}

impl ActiveScope {
    pub(crate) fn core_scope(self) -> Scope {
        match self {
            Self::Root => Scope::Root,
            Self::Clipboard => Scope::Clipboard,
            Self::Files => Scope::Files,
            Self::Calculator => Scope::Calculator,
            Self::Snippets => Scope::Snippets,
            Self::Quicklinks => Scope::Quicklinks,
            Self::OpenWindows => Scope::OpenWindows,
            Self::Emoji => Scope::Emoji,
            Self::Output => Scope::Output,
            Self::Timers => Scope::Timers,
            Self::IpAddresses => Scope::IpAddresses,
            Self::Projects => Scope::Projects,
            Self::Obsidian => Scope::Obsidian,
            Self::Downloads => Scope::Downloads,
            Self::RecentFiles => Scope::RecentFiles,
            Self::FolderBrowse => Scope::FolderBrowse,
            Self::LargeFiles => Scope::LargeFiles,
            Self::GitRepos => Scope::GitRepos,
            Self::SshHosts => Scope::SshHosts,
            Self::DevTester => Scope::DevTester,
            Self::FileBuffer => Scope::FileBuffer,
            Self::BatchRename => Scope::BatchRename,
            Self::Docker => Scope::Docker,
            Self::PasteStack => Scope::PasteStack,
            Self::Workspaces => Scope::Workspaces,
            Self::Otp => Scope::Otp,
            Self::ImageTools => Scope::ImageTools,
            Self::DiskCacheHunter => Scope::DiskCacheHunter,
            Self::FileHash => Scope::FileHash,
            Self::FolderRules => Scope::FolderRules,
            Self::LanDrop => Scope::LanDrop,
            Self::HostsProfiles => Scope::HostsProfiles,
            Self::EnvManager => Scope::EnvManager,
            Self::DuplicateFinder => Scope::DuplicateFinder,
            Self::DesktopTidy => Scope::DesktopTidy,
            Self::StartupServices => Scope::StartupServices,
            Self::ArchiveInspector => Scope::ArchiveInspector,
            Self::AppLeftovers => Scope::AppLeftovers,
            Self::CertInspector => Scope::CertInspector,
            Self::FolderTemplates => Scope::FolderTemplates,
            Self::PasswordAudit => Scope::PasswordAudit,
            Self::DirCompare => Scope::DirCompare,
            Self::GitignoreGen => Scope::GitignoreGen,
            Self::MarkdownTools => Scope::MarkdownTools,
            Self::SubnetCalc => Scope::SubnetCalc,
            Self::EnvDiff => Scope::EnvDiff,
            Self::HttpInspector => Scope::HttpInspector,
            Self::FlashNotes => Scope::FlashNotes,
            Self::FlashTasks => Scope::FlashTasks,
            Self::Calendar => Scope::Calendar,
            Self::Monitor => Scope::Monitor,
            Self::Processes => Scope::Processes,
            Self::NowPlaying => Scope::NowPlaying,
            Self::AudioOutput => Scope::AudioOutput,
            Self::AudioInput => Scope::AudioInput,
            Self::Bluetooth => Scope::Bluetooth,
            Self::Wifi => Scope::Wifi,
            Self::Screenshots => Scope::Screenshots,
            Self::Plugin => Scope::Plugin,
            Self::PluginPage => Scope::PluginPage,
            Self::PluginTemplates => Scope::PluginTemplates,
            Self::Store => Scope::Store,
            Self::StoreSource => Scope::StoreSource,
            Self::StorePublish => Scope::StorePublish,
            Self::BrowserHistory => Scope::BrowserHistory,
            Self::Bookmarks => Scope::Bookmarks,
            Self::BrowserTabs => Scope::BrowserTabs,
            Self::FrontTab => Scope::FrontTab,
            Self::WebHistory => Scope::WebHistory,
            Self::OnePassword => Scope::OnePassword,
            Self::Bitwarden => Scope::Bitwarden,
            Self::Packages => Scope::Packages,
            Self::Text => Scope::Text,
        }
    }

    pub(crate) fn placeholder(self) -> &'static str {
        match self {
            Self::Root => ROOT_PLACEHOLDER,
            Self::Clipboard => "Search clipboard history\u{2026}",
            Self::Files => "Search files and folders\u{2026}",
            Self::Calculator => "Search calculator history\u{2026}",
            Self::Snippets => "Search snippets\u{2026}",
            Self::Quicklinks => "Search quicklinks\u{2026}",
            Self::OpenWindows => "Search open windows\u{2026}",
            Self::Emoji => "Search emoji\u{2026}",
            Self::Output => "Filter output\u{2026}",
            Self::Timers => "Search or start a timer\u{2026}",
            Self::IpAddresses => "Filter IP addresses\u{2026}",
            Self::Projects => "Search projects\u{2026}",
            Self::Obsidian => "Search Obsidian notes\u{2026}",
            Self::Downloads => "Search downloads\u{2026}",
            Self::RecentFiles => "Search recent files\u{2026}",
            Self::FolderBrowse => "Browse folders\u{2026}",
            Self::LargeFiles => "Search large files\u{2026}",
            Self::GitRepos => "Search Git repositories\u{2026}",
            Self::SshHosts => "Search SSH hosts\u{2026}",
            Self::DevTester => "Type cron expression or /regex/flags text\u{2026}",
            Self::FileBuffer => "Filter File Buffer\u{2026}",
            Self::BatchRename => "Type rename rule\u{2026}",
            Self::Docker => "Search Docker containers\u{2026}",
            Self::PasteStack => "Filter paste stack\u{2026}",
            Self::Workspaces => "Search workspaces\u{2026}",
            Self::Otp => "Search 2FA accounts\u{2026}",
            Self::ImageTools => "e.g. resize 1200 ~/photo.png\u{2026}",
            Self::DiskCacheHunter => "Filter dev caches\u{2026}",
            Self::FileHash => "Type a file path to hash\u{2026}",
            Self::FolderRules => "Filter folder rules\u{2026}",
            Self::LanDrop => "Type a file path to share\u{2026}",
            Self::HostsProfiles => "Filter hosts entries\u{2026}",
            Self::EnvManager => "Filter env vars or PATH\u{2026}",
            Self::DuplicateFinder => "Filter duplicate files\u{2026}",
            Self::DesktopTidy => "Filter tidy plan\u{2026}",
            Self::StartupServices => "Filter startup items\u{2026}",
            Self::ArchiveInspector => "Type a .zip or .tar path\u{2026}",
            Self::AppLeftovers => "Filter app data folders\u{2026}",
            Self::CertInspector => "Paste PEM or type cert path\u{2026}",
            Self::FolderTemplates => "Type '<template> <project-name>'\u{2026}",
            Self::PasswordAudit => "Type a password (stays in RAM)\u{2026}",
            Self::DirCompare => "Type 'left_folder | right_folder'\u{2026}",
            Self::GitignoreGen => "Type stack names (e.g. rust node)\u{2026}",
            Self::MarkdownTools => "Paste CSV/table, or toc:/links:\u{2026}",
            Self::SubnetCalc => "Type CIDR (e.g. 192.168.1.42/24)\u{2026}",
            Self::EnvDiff => "Paste .env --- .env.example or a | b\u{2026}",
            Self::HttpInspector => "Paste curl command or URL\u{2026}",
            Self::FlashNotes => "Search notes\u{2026}",
            Self::FlashTasks => "Search or quick-add tasks\u{2026}",
            Self::Calendar => "Search upcoming events\u{2026}",
            Self::Monitor => "Search system stats\u{2026}",
            Self::Processes => "Search processes or port\u{2026}",
            Self::NowPlaying => "Search playing tracks\u{2026}",
            Self::AudioOutput => "Search audio outputs\u{2026}",
            Self::AudioInput => "Search audio inputs\u{2026}",
            Self::Bluetooth => "Search Bluetooth devices\u{2026}",
            Self::Wifi => "Search Wi-Fi networks\u{2026}",
            Self::Screenshots => "Search screenshots\u{2026}",
            Self::Plugin => "Search plugin\u{2026}",
            Self::PluginPage => "Filter page\u{2026}",
            Self::PluginTemplates => "New plugin name\u{2026}",
            Self::Store => "Search Store extensions\u{2026}",
            Self::StoreSource => "Search plugin source files\u{2026}",
            Self::StorePublish => "Filter publish checks\u{2026}",
            Self::BrowserHistory => "Search browser history\u{2026}",
            Self::Bookmarks => "Search bookmarks\u{2026}",
            Self::BrowserTabs => "Search open browser tabs\u{2026}",
            Self::FrontTab => "Current browser tab\u{2026}",
            Self::WebHistory => "Search web history\u{2026}",
            Self::OnePassword => "Search 1Password\u{2026}",
            Self::Bitwarden => "Search Bitwarden\u{2026}",
            Self::Packages => "Search pacman & AUR packages\u{2026}",
            Self::Text => "Filter actions for selected text\u{2026}",
        }
    }

    pub(crate) fn header_name(self) -> &'static str {
        match self {
            Self::Root => "Results",
            Self::Clipboard => "Clipboard History",
            Self::Files => "Files",
            Self::Calculator => "Calculator History",
            Self::Snippets => "Snippets",
            Self::Quicklinks => "Quicklinks",
            Self::OpenWindows => "Open Windows",
            Self::Emoji => "Emoji",
            Self::Output => "Output",
            Self::Timers => "Timers",
            Self::IpAddresses => "IP Addresses",
            Self::Projects => "Projects",
            Self::Obsidian => "Obsidian",
            Self::Downloads => "Downloads",
            Self::RecentFiles => "Recent Files",
            Self::FolderBrowse => "Folder Browse",
            Self::LargeFiles => "Large Files",
            Self::GitRepos => "Git Repositories",
            Self::SshHosts => "SSH Hosts",
            Self::DevTester => "Dev Tester",
            Self::FileBuffer => "File Buffer",
            Self::BatchRename => "Batch Rename",
            Self::Docker => "Docker",
            Self::PasteStack => "Paste Stack",
            Self::Workspaces => "Workspaces",
            Self::Otp => "2FA & OTP",
            Self::ImageTools => "Image Tools",
            Self::DiskCacheHunter => "Dev Cache Hunter",
            Self::FileHash => "File Hash",
            Self::FolderRules => "Folder Rules",
            Self::LanDrop => "LAN Drop",
            Self::HostsProfiles => "Hosts Profiles",
            Self::EnvManager => "Environment",
            Self::DuplicateFinder => "Duplicate Finder",
            Self::DesktopTidy => "Desktop Tidy",
            Self::StartupServices => "Startup Services",
            Self::ArchiveInspector => "Archive Inspector",
            Self::AppLeftovers => "App Leftovers",
            Self::CertInspector => "Certificate Inspector",
            Self::FolderTemplates => "Folder Templates",
            Self::PasswordAudit => "Password Audit",
            Self::DirCompare => "Directory Compare",
            Self::GitignoreGen => "Gitignore Generator",
            Self::MarkdownTools => "Markdown Tools",
            Self::SubnetCalc => "Subnet Calculator",
            Self::EnvDiff => "Env Diff",
            Self::HttpInspector => "HTTP Inspector",
            Self::FlashNotes => "Flash Notes",
            Self::FlashTasks => "Flash Tasks",
            Self::Calendar => "My Schedule",
            Self::Monitor => "System Monitor",
            Self::Processes => "Processes",
            Self::NowPlaying => "Now Playing",
            Self::AudioOutput => "Audio Output",
            Self::AudioInput => "Audio Input",
            Self::Bluetooth => "Bluetooth Devices",
            Self::Wifi => "Wi-Fi",
            Self::Screenshots => "Screenshots",
            Self::Plugin => "Plugin",
            Self::PluginPage => "Page",
            Self::PluginTemplates => "Create Plugin",
            Self::Store => "Store",
            Self::StoreSource => "Plugin Source",
            Self::StorePublish => "Publish Plugin",
            Self::BrowserHistory => "Browser History",
            Self::Bookmarks => "Bookmarks",
            Self::BrowserTabs => "Browser Tabs",
            Self::FrontTab => "Current Tab",
            Self::WebHistory => "Web History",
            Self::OnePassword => "1Password",
            Self::Bitwarden => "Bitwarden",
            Self::Packages => "Packages",
            Self::Text => "Selected Text",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name {
            "clipboard" => Some(Self::Clipboard),
            "files" => Some(Self::Files),
            "calculator" => Some(Self::Calculator),
            "snippets" => Some(Self::Snippets),
            "quicklinks" => Some(Self::Quicklinks),
            "open_windows" => Some(Self::OpenWindows),
            "emoji" => Some(Self::Emoji),
            "output" => Some(Self::Output),
            "timers" => Some(Self::Timers),
            "ip_addresses" => Some(Self::IpAddresses),
            "projects" => Some(Self::Projects),
            "obsidian" => Some(Self::Obsidian),
            "downloads" => Some(Self::Downloads),
            "recent_files" => Some(Self::RecentFiles),
            "folder_browse" => Some(Self::FolderBrowse),
            "large_files" => Some(Self::LargeFiles),
            "git_repos" => Some(Self::GitRepos),
            "ssh_hosts" => Some(Self::SshHosts),
            "dev_tester" => Some(Self::DevTester),
            "file_buffer" => Some(Self::FileBuffer),
            "batch_rename" => Some(Self::BatchRename),
            "docker" => Some(Self::Docker),
            "paste_stack" => Some(Self::PasteStack),
            "workspaces" => Some(Self::Workspaces),
            "otp" => Some(Self::Otp),
            "image_tools" => Some(Self::ImageTools),
            "disk_cache" => Some(Self::DiskCacheHunter),
            "file_hash" => Some(Self::FileHash),
            "folder_rules" => Some(Self::FolderRules),
            "lan_drop" => Some(Self::LanDrop),
            "hosts_profiles" => Some(Self::HostsProfiles),
            "env_manager" => Some(Self::EnvManager),
            "duplicate_finder" => Some(Self::DuplicateFinder),
            "desktop_tidy" => Some(Self::DesktopTidy),
            "startup_services" => Some(Self::StartupServices),
            "archive_inspector" => Some(Self::ArchiveInspector),
            "app_leftovers" => Some(Self::AppLeftovers),
            "cert_inspector" => Some(Self::CertInspector),
            "folder_templates" => Some(Self::FolderTemplates),
            "password_audit" => Some(Self::PasswordAudit),
            "dir_compare" => Some(Self::DirCompare),
            "gitignore_gen" => Some(Self::GitignoreGen),
            "markdown_tools" => Some(Self::MarkdownTools),
            "subnet_calc" => Some(Self::SubnetCalc),
            "env_diff" => Some(Self::EnvDiff),
            "http_inspector" => Some(Self::HttpInspector),
            "flash_notes" => Some(Self::FlashNotes),
            "flash_tasks" => Some(Self::FlashTasks),
            "calendar" => Some(Self::Calendar),
            "monitor" => Some(Self::Monitor),
            "processes" => Some(Self::Processes),
            "now_playing" => Some(Self::NowPlaying),
            "audio_output" => Some(Self::AudioOutput),
            "audio_input" => Some(Self::AudioInput),
            "bluetooth" => Some(Self::Bluetooth),
            "wifi" => Some(Self::Wifi),
            "screenshots" => Some(Self::Screenshots),
            "plugin" => Some(Self::Plugin),
            "plugin_page" => Some(Self::PluginPage),
            "plugin-templates" | "plugin_templates" => Some(Self::PluginTemplates),
            "store" => Some(Self::Store),
            "store_source" | "store-source" => Some(Self::StoreSource),
            "store_publish" | "store-publish" => Some(Self::StorePublish),
            "browser-history" | "browser_history" => Some(Self::BrowserHistory),
            "bookmarks" => Some(Self::Bookmarks),
            "browser-tabs" | "browser_tabs" => Some(Self::BrowserTabs),
            "front-tab" | "front_tab" => Some(Self::FrontTab),
            "web-history" | "web_history" => Some(Self::WebHistory),
            "onepassword" => Some(Self::OnePassword),
            "bitwarden" => Some(Self::Bitwarden),
            "packages" => Some(Self::Packages),
            "text" => Some(Self::Text),
            "root" | "" => Some(Self::Root),
            _ => None,
        }
    }
}

fn modifier_bit_for_key(keyval: gdk::Key) -> Option<gdk::ModifierType> {
    match keyval {
        gdk::Key::Alt_L | gdk::Key::Alt_R | gdk::Key::Meta_L | gdk::Key::Meta_R => {
            Some(gdk::ModifierType::ALT_MASK)
        }
        gdk::Key::Super_L | gdk::Key::Super_R => Some(gdk::ModifierType::SUPER_MASK),
        gdk::Key::Control_L | gdk::Key::Control_R => Some(gdk::ModifierType::CONTROL_MASK),
        _ => None,
    }
}

/// Computes effective chord modifiers after a key press or release event so widget shortcut
/// overlays appear immediately on press and disappear on release.
fn widget_modifier_held(keyval: gdk::Key, mods: gdk::ModifierType, pressed: bool) -> bool {
    let mut effective = mods;
    if let Some(bit) = modifier_bit_for_key(keyval) {
        if pressed {
            effective.insert(bit);
        } else {
            effective.remove(bit);
        }
    }
    let alt = effective.contains(gdk::ModifierType::ALT_MASK);
    let primary = effective.contains(gdk::ModifierType::SUPER_MASK)
        || effective.contains(gdk::ModifierType::CONTROL_MASK);
    alt && primary
}

impl PanelApp {
    pub(crate) fn on_key_released(&mut self, keyval: gdk::Key, mods: gdk::ModifierType) {
        let held = widget_modifier_held(keyval, mods, false);
        self.widget_strip.set_modifier_held(held);
    }

    pub(crate) fn on_key_pressed(
        &mut self,
        keyval: gdk::Key,
        mods: gdk::ModifierType,
    ) -> glib::Propagation {
        let held = widget_modifier_held(keyval, mods, true);
        self.widget_strip.set_modifier_held(held);
        let primary = mods.contains(gdk::ModifierType::SUPER_MASK)
            || mods.contains(gdk::ModifierType::CONTROL_MASK);
        let super_down = mods.contains(gdk::ModifierType::SUPER_MASK);
        let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
        let alt = mods.contains(gdk::ModifierType::ALT_MASK);
        let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);

        // Route keys to active feature overlays (Confirm, QR, Form, Page, Emoji Grid, Shell Output).
        if let Some(prop) = self.handle_integration_key_pressed(keyval) {
            return prop;
        }
        if let Some(prop) = self.handle_views_key_pressed(keyval, mods) {
            return prop;
        }

        // Route keys to clip/save overlays while open.
        if self.clip_overlays.is_open() {
            if let Some(act) = self.clip_overlays.handle_key(keyval, primary, shift) {
                match act {
                    crate::clip_overlays::OverlayAction::Close => self.close_overlays(),
                    crate::clip_overlays::OverlayAction::CommitRename => self.commit_clip_rename(),
                    crate::clip_overlays::OverlayAction::EditorPaste => self.editor_paste(),
                    crate::clip_overlays::OverlayAction::EditorCopy => self.editor_copy(),
                    crate::clip_overlays::OverlayAction::CommitSave => self.commit_save_record(),
                }
                return glib::Propagation::Stop;
            }
            return glib::Propagation::Proceed;
        }

        // Route keys to File Info or Quick Look overlays while open.
        if self.info_overlay.is_open() {
            let is_ql = self.info_overlay.active == crate::info_overlay::InfoOverlayKind::QuickLook;
            let close_ql = is_ql
                && (keyval == gdk::Key::Escape
                    || keyval == gdk::Key::space
                    || (primary && (keyval == gdk::Key::y || keyval == gdk::Key::Y)));
            let close_info = !is_ql
                && (keyval == gdk::Key::Escape
                    || (primary && (keyval == gdk::Key::i || keyval == gdk::Key::I)));
            if close_ql || close_info {
                self.close_overlays();
                return glib::Propagation::Stop;
            }
            return glib::Propagation::Proceed;
        }

        // In Vim mode (`launcher.navigation_keys = "vim"`), Ctrl+J/K move selection, so
        // Actions stays on Super+K (mirroring macOS `⌃K` vs `⌘K`).
        let vim_ctrl_k = self.vim_navigation_keys
            && ctrl
            && !super_down
            && !alt
            && !shift
            && (keyval == gdk::Key::k || keyval == gdk::Key::K);

        // Toggle Actions popover from anywhere.
        if primary
            && !alt
            && !shift
            && !vim_ctrl_k
            && (keyval == gdk::Key::k || keyval == gdk::Key::K)
        {
            self.open_actions();
            return glib::Propagation::Stop;
        }

        // Route Enter/Esc to the inline argument strip while active.
        if self.arg_strip.is_open {
            match keyval {
                gdk::Key::Escape => {
                    self.arg_strip.close();
                    self.entry.grab_focus();
                    return glib::Propagation::Stop;
                }
                gdk::Key::Return | gdk::Key::KP_Enter => {
                    self.submit_arg_strip();
                    return glib::Propagation::Stop;
                }
                _ => return glib::Propagation::Proceed,
            }
        }

        // Route all navigation/activation keys to the Actions popover while open.
        if self.actions_panel.is_open {
            return self.on_actions_key_pressed(keyval, ctrl, alt, shift);
        }

        // Alt+Super/Ctrl+1-9 activates widget slot N (matching macOS `PanelCommand.openWidget`).
        if primary
            && alt
            && !shift
            && self.widget_strip.root.is_visible()
            && let Some(digit) = key_digit(keyval)
            && self.widget_strip.trigger_slot(digit)
        {
            return glib::Propagation::Stop;
        }

        // Super+1-9 or Ctrl+1-9 activates row N; Super/Ctrl+Enter activates alternate.
        // If a newer search block is still in flight (held back), queue the action for that
        // block rather than activating a stale row from the previous query.
        if primary && !alt && !shift {
            if let Some(digit) = key_digit(keyval) {
                let idx = (digit - 1) as usize;
                self.activate_or_defer(idx, Pick::Primary);
                return glib::Propagation::Stop;
            }
            if keyval == gdk::Key::comma {
                self.open_settings();
                return glib::Propagation::Stop;
            }
            if keyval == gdk::Key::Return || keyval == gdk::Key::KP_Enter {
                self.activate_secondary_shortcut();
                return glib::Propagation::Stop;
            }
        }

        // Alt+Return runs the row's tertiary action if present.
        if alt && !primary && !shift && (keyval == gdk::Key::Return || keyval == gdk::Key::KP_Enter)
        {
            self.run_tertiary_action();
            return glib::Propagation::Stop;
        }

        // Super+P / Ctrl+P opens the kind filter pop-up in Clipboard scope.
        if primary
            && !alt
            && !shift
            && self.scope == ActiveScope::Clipboard
            && (keyval == gdk::Key::p || keyval == gdk::Key::P)
            && !ctrl
        {
            self.clip_preview
                .filter_dropdown
                .emit_by_name::<()>("activate", &[]);
            return glib::Propagation::Stop;
        }

        // Ctrl+N / Ctrl+P navigation (always), plus Ctrl+J / Ctrl+K when Vim mode is enabled.
        if ctrl && !super_down && !alt && !shift {
            if keyval == gdk::Key::n || keyval == gdk::Key::N {
                self.move_selection(1);
                return glib::Propagation::Stop;
            }
            if keyval == gdk::Key::p || keyval == gdk::Key::P {
                self.move_selection(-1);
                return glib::Propagation::Stop;
            }
            if self.vim_navigation_keys {
                if keyval == gdk::Key::j || keyval == gdk::Key::J {
                    self.move_selection(1);
                    return glib::Propagation::Stop;
                }
                if keyval == gdk::Key::k || keyval == gdk::Key::K {
                    self.move_selection(-1);
                    return glib::Propagation::Stop;
                }
            }
        }

        // Direct row-action shortcuts (work without opening the Actions popover).
        if (primary || alt) && self.run_row_shortcut(keyval, mods) {
            return glib::Propagation::Stop;
        }

        match keyval {
            gdk::Key::Escape => {
                self.pending_action = None;
                let close_directly = self
                    .core
                    .setting_get("launcher.escape_behavior")
                    .ok()
                    .is_some_and(|v| v.trim().trim_matches('"') == "close");
                if close_directly {
                    self.hide();
                } else if !self.query.is_empty() {
                    self.set_status("");
                    self.set_query_text("");
                    if self.scope == ActiveScope::Root {
                        self.refresh_home();
                    } else {
                        self.submit_search();
                    }
                } else if self.scope != ActiveScope::Root {
                    self.enter_scope(ActiveScope::Root, "");
                } else {
                    self.hide();
                }
                glib::Propagation::Stop
            }
            gdk::Key::Up | gdk::Key::KP_Up => {
                let step = if alt {
                    -(tokens::launcher::MAX_VISIBLE_ROWS as isize)
                } else {
                    -1
                };
                self.move_selection(step);
                glib::Propagation::Stop
            }
            gdk::Key::Down | gdk::Key::KP_Down => {
                let step = if alt {
                    tokens::launcher::MAX_VISIBLE_ROWS as isize
                } else {
                    1
                };
                self.move_selection(step);
                glib::Propagation::Stop
            }
            gdk::Key::Page_Up => {
                self.move_selection(-(tokens::launcher::MAX_VISIBLE_ROWS as isize));
                glib::Propagation::Stop
            }
            gdk::Key::Page_Down => {
                self.move_selection(tokens::launcher::MAX_VISIBLE_ROWS as isize);
                glib::Propagation::Stop
            }
            gdk::Key::Return | gdk::Key::KP_Enter => {
                self.activate_selected_or_defer(Pick::Primary);
                glib::Propagation::Stop
            }
            gdk::Key::Tab if !primary && !alt && !shift && self.scope == ActiveScope::Root => {
                let typed = self.query.clone();
                self.enter_scope(ActiveScope::Clipboard, &typed);
                glib::Propagation::Stop
            }
            gdk::Key::Tab | gdk::Key::ISO_Left_Tab
                if !primary && !alt && self.scope == ActiveScope::Clipboard =>
            {
                let delta = if keyval == gdk::Key::ISO_Left_Tab || shift {
                    -1
                } else {
                    1
                };
                self.clip_preview.cycle_filter(delta);
                glib::Propagation::Stop
            }
            gdk::Key::BackSpace if self.scope != ActiveScope::Root && self.query.is_empty() => {
                self.enter_scope(ActiveScope::Root, "");
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    }

    fn on_actions_key_pressed(
        &mut self,
        keyval: gdk::Key,
        ctrl: bool,
        alt: bool,
        shift: bool,
    ) -> glib::Propagation {
        if ctrl && !alt && !shift {
            if keyval == gdk::Key::n || keyval == gdk::Key::N {
                self.actions_panel.move_selection(1);
                return glib::Propagation::Stop;
            }
            if keyval == gdk::Key::p || keyval == gdk::Key::P {
                self.actions_panel.move_selection(-1);
                return glib::Propagation::Stop;
            }
            if self.vim_navigation_keys {
                if keyval == gdk::Key::j || keyval == gdk::Key::J {
                    self.actions_panel.move_selection(1);
                    return glib::Propagation::Stop;
                }
                if keyval == gdk::Key::k || keyval == gdk::Key::K {
                    self.actions_panel.move_selection(-1);
                    return glib::Propagation::Stop;
                }
            }
        }
        match keyval {
            gdk::Key::Escape => {
                if self.actions_panel.is_in_sublist() {
                    let (title, kind) = self
                        .selected_row
                        .and_then(|i| self.block.as_ref()?.rows.get(i))
                        .map(|r| (r.title.clone(), r.kind_label().to_owned()))
                        .unwrap_or_default();
                    self.actions_panel.return_to_actions(&title, &kind);
                } else {
                    self.close_actions();
                }
                glib::Propagation::Stop
            }
            gdk::Key::BackSpace
                if self.actions_panel.is_in_sublist()
                    && self.actions_panel.filter_entry.text().is_empty() =>
            {
                let (title, kind) = self
                    .selected_row
                    .and_then(|i| self.block.as_ref()?.rows.get(i))
                    .map(|r| (r.title.clone(), r.kind_label().to_owned()))
                    .unwrap_or_default();
                self.actions_panel.return_to_actions(&title, &kind);
                glib::Propagation::Stop
            }
            gdk::Key::Up | gdk::Key::KP_Up => {
                self.actions_panel.move_selection(-1);
                glib::Propagation::Stop
            }
            gdk::Key::Down | gdk::Key::KP_Down => {
                self.actions_panel.move_selection(1);
                glib::Propagation::Stop
            }
            gdk::Key::Return | gdk::Key::KP_Enter => {
                self.run_selected_action_panel_item();
                glib::Propagation::Stop
            }
            gdk::Key::Tab | gdk::Key::ISO_Left_Tab => glib::Propagation::Stop,
            _ => glib::Propagation::Proceed,
        }
    }
}
