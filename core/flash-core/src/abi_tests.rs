use crate::abi::{
    self, ActionKind, BrowserTabsState, DecisionKind, EventKind, ExpandMode, KeyKind, Pick,
    PluginId, PluginState, RecordKind, Scope, SettingKind,
};

#[test]
fn numbers_are_fixed() {
    let kinds = [
        RecordKind::App,
        RecordKind::File,
        RecordKind::Command,
        RecordKind::Clip,
        RecordKind::Snippet,
        RecordKind::Calc,
        RecordKind::Quicklink,
        RecordKind::Dir,
        RecordKind::Plugin,
        RecordKind::PluginItem,
        RecordKind::Script,
        RecordKind::SettingsPane,
        RecordKind::AppleShortcut,
        RecordKind::Process,
        RecordKind::AudioDevice,
        RecordKind::Timer,
    ];
    let numbers: Vec<u16> = kinds.iter().map(|k| *k as u16).collect();
    assert_eq!(numbers, (0..=15).collect::<Vec<u16>>());
    assert_eq!(
        [
            PluginId::INVALID,
            PluginId::APPS,
            PluginId::FILES,
            PluginId::CLIPBOARD,
            PluginId::SNIPPETS,
            PluginId::COMMANDS,
            PluginId::CALCULATOR,
            PluginId::QUICKLINKS,
            PluginId::FALLBACKS,
            PluginId::EXTERNAL,
            PluginId::EXTERNAL_ROWS,
            PluginId::SETTINGS_PANES,
            PluginId::APPLE_SHORTCUTS,
            PluginId::PROCESSES,
            PluginId::AUDIO_DEVICES,
            PluginId::TIMERS,
            PluginId::TIMER_LIST,
            PluginId::TEXT,
            PluginId::WINDOWS,
            PluginId::DEVTOOLS,
            PluginId::OPEN_WINDOWS,
            PluginId::MENU_ITEMS,
            PluginId::TRANSLATE,
            PluginId::DEFINE,
            PluginId::CALC_HISTORY,
            PluginId::RESERVED_FIRST
        ],
        [
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
            24, 0x8000
        ]
    );
    assert_eq!(EventKind::Results as u32, 1);
    assert_eq!(EventKind::ResultsStale as u32, 2);
    assert_eq!(EventKind::SettingsChanged as u32, 3);
    assert_eq!(EventKind::Error as u32, 4);
    assert_eq!(EventKind::IndexProgress as u32, 5);
    assert_eq!(EventKind::ShortcutsDanglingChanged as u32, 6);
    assert_eq!(abi::SHORTCUTS_DANGLING_LEN, 16);
    assert_eq!(abi::ABI_VERSION, 1);
    let settings = [
        SettingKind::Bool,
        SettingKind::Integer,
        SettingKind::Float,
        SettingKind::String,
        SettingKind::StringList,
        SettingKind::StringMap,
        SettingKind::StringListMap,
    ];
    let numbers: Vec<u32> = settings.iter().map(|k| *k as u32).collect();
    assert_eq!(numbers, (0..=6).collect::<Vec<u32>>());
    let actions = [
        ActionKind::None,
        ActionKind::OpenApp,
        ActionKind::OpenFile,
        ActionKind::OpenUrl,
        ActionKind::CopyText,
        ActionKind::PasteText,
        ActionKind::System,
        ActionKind::ShowList,
        ActionKind::PasteClip,
        ActionKind::PasteCalcResult,
        ActionKind::RevealFile,
        ActionKind::FlashCommand,
        ActionKind::CopyClip,
        ActionKind::SearchList,
    ];
    let numbers: Vec<u32> = actions.iter().map(|k| *k as u32).collect();
    assert_eq!(numbers, (0..=13).collect::<Vec<u32>>());
    assert_eq!((Pick::Primary as u32, Pick::Alternate as u32), (0, 1));
    assert_eq!(PluginId::BROWSER_TABS, 49);
    assert_eq!(ActionKind::BrowserTab as u32, 60);
    assert_eq!(Scope::BrowserTabs as u32, 38);
    assert_eq!(RecordKind::Screenshot as u16, 42);
    assert_eq!(PluginId::SCREENSHOTS, 50);
    assert_eq!(ActionKind::PasteImage as u32, 61);
    assert_eq!(ActionKind::LatestScreenshot as u32, 62);
    assert_eq!(Scope::Screenshots as u32, 39);
}

#[test]
fn image_text_numbers_are_fixed() {
    assert_eq!(PluginId::CAPTURE, 51);
    assert_eq!(EventKind::ImageTextWanted as u32, 21);
    assert_eq!(crate::abi::ImageTextPurpose::ScreenArea as u32, 1);
    assert_eq!(crate::abi::ImageTextPurpose::Clip as u32, 2);
    assert_eq!(crate::abi::ImageTextPurpose::Screenshot as u32, 3);
    assert_eq!(
        crate::abi::ImageTextPurpose::from_u32(1),
        Some(crate::abi::ImageTextPurpose::ScreenArea)
    );
    assert_eq!(
        crate::abi::ImageTextPurpose::from_u32(2),
        Some(crate::abi::ImageTextPurpose::Clip)
    );
    assert_eq!(
        crate::abi::ImageTextPurpose::from_u32(3),
        Some(crate::abi::ImageTextPurpose::Screenshot)
    );
    assert_eq!(crate::abi::ImageTextPurpose::from_u32(0), None);
    assert_eq!(crate::abi::ImageTextPurpose::from_u32(4), None);
    assert_eq!(crate::abi::ImageTextLevel::Accurate as u32, 0);
    assert_eq!(crate::abi::ImageTextLevel::Fast as u32, 1);
    assert_eq!(
        crate::abi::ImageTextLevel::from_u32(0),
        Some(crate::abi::ImageTextLevel::Accurate)
    );
    assert_eq!(
        crate::abi::ImageTextLevel::from_u32(1),
        Some(crate::abi::ImageTextLevel::Fast)
    );
    assert_eq!(crate::abi::ImageTextLevel::from_u32(2), None);
    assert_eq!(crate::abi::ImageTextStatus::Read as u32, 1);
    assert_eq!(crate::abi::ImageTextStatus::NotRead as u32, 2);
    assert_eq!(
        crate::abi::ImageTextStatus::from_u32(1),
        Some(crate::abi::ImageTextStatus::Read)
    );
    assert_eq!(
        crate::abi::ImageTextStatus::from_u32(2),
        Some(crate::abi::ImageTextStatus::NotRead)
    );
    assert_eq!(crate::abi::ImageTextStatus::from_u32(3), None);
}

#[test]
fn contacts_numbers_are_fixed() {
    assert_eq!(RecordKind::Contact as u16, 44);
    assert_eq!(PluginId::CONTACTS, 53);
    assert_eq!(Scope::Contacts as u32, 41);
    assert_eq!(Scope::from_u32(40), Some(Scope::Calendar));
    assert_eq!(Scope::from_u32(41), Some(Scope::Contacts));
    assert_eq!(Scope::Reminders as u32, 42);
    assert_eq!(Scope::ReminderAdd as u32, 43);
    assert_eq!(Scope::AppNotes as u32, 44);
    assert_eq!(Scope::AppNoteCreate as u32, 45);
    assert_eq!(Scope::from_u32(44), Some(Scope::AppNotes));
    assert_eq!(Scope::from_u32(45), Some(Scope::AppNoteCreate));
    assert_eq!(Scope::from_u32(46), Some(Scope::Emoji));
    assert_eq!(Scope::from_u32(47), Some(Scope::Downloads));
    assert_eq!(Scope::from_u32(48), Some(Scope::RecentFiles));
}

#[test]
fn small_wins_numbers_are_fixed() {
    assert_eq!(RecordKind::Bang as u16, 48);
    assert_eq!(PluginId::BANGS, 59);
    assert_eq!(PluginId::RECENT_FILES, 60);
    assert_eq!(Scope::Downloads as u32, 47);
    assert_eq!(Scope::RecentFiles as u32, 48);
    assert_eq!(ActionKind::CleanKeyboard as u32, 75);
}

#[test]
fn pack16_a_numbers_are_fixed() {
    assert_eq!(RecordKind::GitRepo as u16, 51);
    assert_eq!(RecordKind::SshHost as u16, 52);
    assert_eq!(RecordKind::DevTester as u16, 53);
    assert_eq!(PluginId::FOLDER_BROWSE, 63);
    assert_eq!(PluginId::LARGE_FILES, 64);
    assert_eq!(PluginId::GIT_REPOS, 65);
    assert_eq!(PluginId::SSH_HOSTS, 66);
    assert_eq!(PluginId::DEV_TESTER, 67);
    assert_eq!(Scope::FolderBrowse as u32, 51);
    assert_eq!(Scope::LargeFiles as u32, 52);
    assert_eq!(Scope::GitRepos as u32, 53);
    assert_eq!(Scope::SshHosts as u32, 54);
    assert_eq!(Scope::DevTester as u32, 55);
    assert_eq!(Scope::from_u32(49), Some(Scope::FlashNotes));
    assert_eq!(Scope::from_u32(50), Some(Scope::FlashTasks));
    assert_eq!(Scope::from_u32(51), Some(Scope::FolderBrowse));
    assert_eq!(Scope::from_u32(55), Some(Scope::DevTester));
    assert_eq!(Scope::from_u32(56), Some(Scope::FileBuffer));
    assert_eq!(Scope::from_u32(57), Some(Scope::BatchRename));
    assert_eq!(Scope::from_u32(58), Some(Scope::Docker));
    assert_eq!(Scope::from_u32(59), Some(Scope::PasteStack));
    assert_eq!(Scope::from_u32(60), Some(Scope::Workspaces));
    assert_eq!(Scope::from_u32(61), Some(Scope::ShortcutCheatsheet));
    assert_eq!(Scope::from_u32(62), Some(Scope::Otp));
    assert_eq!(Scope::from_u32(63), Some(Scope::FloatingWebDocs));
    assert_eq!(Scope::from_u32(64), Some(Scope::HyperKey));
    assert_eq!(Scope::from_u32(65), Some(Scope::ImageTools));
    assert_eq!(Scope::from_u32(66), Some(Scope::DiskCacheHunter));
    assert_eq!(Scope::from_u32(67), Some(Scope::FileHash));
    assert_eq!(Scope::from_u32(68), Some(Scope::FolderRules));
    assert_eq!(Scope::from_u32(69), Some(Scope::LanDrop));
    assert_eq!(Scope::from_u32(70), Some(Scope::HostsProfiles));
    assert_eq!(Scope::from_u32(71), Some(Scope::EnvManager));
    assert_eq!(Scope::from_u32(72), Some(Scope::DuplicateFinder));
    assert_eq!(Scope::from_u32(73), Some(Scope::DesktopTidy));
    assert_eq!(Scope::from_u32(74), Some(Scope::StartupServices));
    assert_eq!(Scope::from_u32(75), Some(Scope::ArchiveInspector));
    assert_eq!(Scope::from_u32(76), Some(Scope::AppLeftovers));
    assert_eq!(Scope::from_u32(77), Some(Scope::CertInspector));
    assert_eq!(Scope::from_u32(78), Some(Scope::FolderTemplates));
    assert_eq!(Scope::from_u32(79), Some(Scope::PasswordAudit));
    assert_eq!(Scope::from_u32(80), Some(Scope::DirCompare));
    assert_eq!(Scope::from_u32(81), Some(Scope::GitignoreGen));
    assert_eq!(Scope::from_u32(82), Some(Scope::MarkdownTools));
    assert_eq!(Scope::from_u32(83), Some(Scope::SubnetCalc));
    assert_eq!(Scope::from_u32(84), Some(Scope::EnvDiff));
    assert_eq!(Scope::from_u32(85), Some(Scope::HttpInspector));
    assert_eq!(Scope::from_u32(86), None);
}

#[test]
fn pack16_g_numbers_are_fixed() {
    assert_eq!(PluginId::IMAGE_TOOLS, 77);
    assert_eq!(Scope::ImageTools as u32, 65);
    assert_eq!(Scope::from_u32(65), Some(Scope::ImageTools));
    assert_eq!(Scope::MAX_CODE, 85);
}

#[test]
fn pack36_b_numbers_are_fixed() {
    assert_eq!(PluginId::FOLDER_RULES, 80);
    assert_eq!(PluginId::LAN_DROP, 81);
    assert_eq!(Scope::FolderRules as u32, 68);
    assert_eq!(Scope::LanDrop as u32, 69);
    assert_eq!(Scope::from_u32(68), Some(Scope::FolderRules));
    assert_eq!(Scope::from_u32(69), Some(Scope::LanDrop));
    assert_eq!(Scope::MAX_CODE, 85);
}

#[test]
fn pack36_c_numbers_are_fixed() {
    assert_eq!(PluginId::HOSTS_PROFILES, 82);
    assert_eq!(PluginId::ENV_MANAGER, 83);
    assert_eq!(Scope::HostsProfiles as u32, 70);
    assert_eq!(Scope::EnvManager as u32, 71);
    assert_eq!(Scope::from_u32(70), Some(Scope::HostsProfiles));
    assert_eq!(Scope::from_u32(71), Some(Scope::EnvManager));
    assert_eq!(Scope::MAX_CODE, 85);
}

#[test]
fn pack30_a_numbers_are_fixed() {
    assert_eq!(PluginId::DUPLICATE_FINDER, 84);
    assert_eq!(PluginId::DESKTOP_TIDY, 85);
    assert_eq!(Scope::DuplicateFinder as u32, 72);
    assert_eq!(Scope::DesktopTidy as u32, 73);
    assert_eq!(Scope::from_u32(72), Some(Scope::DuplicateFinder));
    assert_eq!(Scope::from_u32(73), Some(Scope::DesktopTidy));
}

#[test]
fn pack36_d_numbers_are_fixed() {
    assert_eq!(PluginId::STARTUP_SERVICES, 86);
    assert_eq!(PluginId::ARCHIVE_INSPECTOR, 87);
    assert_eq!(Scope::StartupServices as u32, 74);
    assert_eq!(Scope::ArchiveInspector as u32, 75);
    assert_eq!(Scope::from_u32(74), Some(Scope::StartupServices));
    assert_eq!(Scope::from_u32(75), Some(Scope::ArchiveInspector));
    assert_eq!(Scope::MAX_CODE, 85);
}

#[test]
fn pack16_c_numbers_are_fixed() {
    assert_eq!(PluginId::DOCKER, 70);
    assert_eq!(PluginId::PASTE_STACK, 71);
    assert_eq!(Scope::Docker as u32, 58);
    assert_eq!(Scope::PasteStack as u32, 59);
    assert_eq!(Scope::from_u32(58), Some(Scope::Docker));
    assert_eq!(Scope::from_u32(59), Some(Scope::PasteStack));
}

#[test]
fn pack16_b_numbers_are_fixed() {
    assert_eq!(PluginId::FILE_BUFFER, 68);
    assert_eq!(PluginId::BATCH_RENAME, 69);
    assert_eq!(Scope::FileBuffer as u32, 56);
    assert_eq!(Scope::BatchRename as u32, 57);
    assert_eq!(Scope::from_u32(56), Some(Scope::FileBuffer));
    assert_eq!(Scope::from_u32(57), Some(Scope::BatchRename));
}

#[test]
fn pack16_d_numbers_are_fixed() {
    assert_eq!(PluginId::WORKSPACES, 72);
    assert_eq!(Scope::Workspaces as u32, 60);
    assert_eq!(Scope::from_u32(60), Some(Scope::Workspaces));
}

#[test]
fn pack16_e_numbers_are_fixed() {
    assert_eq!(PluginId::SHORTCUT_CHEATSHEET, 73);
    assert_eq!(PluginId::OTP, 74);
    assert_eq!(Scope::ShortcutCheatsheet as u32, 61);
    assert_eq!(Scope::Otp as u32, 62);
    assert_eq!(Scope::from_u32(61), Some(Scope::ShortcutCheatsheet));
    assert_eq!(Scope::from_u32(62), Some(Scope::Otp));
}

#[test]
fn emoji_numbers_are_fixed() {
    assert_eq!(RecordKind::Emoji as u16, 47);
    assert_eq!(PluginId::EMOJI, 58);
    assert_eq!(Scope::Emoji as u32, 46);
    assert_eq!(Scope::from_u32(46), Some(Scope::Emoji));
}

#[test]
fn app_notes_numbers_are_fixed() {
    assert_eq!(RecordKind::AppNote as u16, 46);
    assert_eq!(PluginId::APP_NOTES, 56);
    assert_eq!(PluginId::APP_NOTES_TAIL, 57);
    assert_eq!(Scope::AppNotes as u32, 44);
    assert_eq!(Scope::AppNoteCreate as u32, 45);
    assert_eq!(ActionKind::ShowAppNote as u32, 73);
    assert_eq!(ActionKind::CreateAppNote as u32, 74);
}

#[test]
fn reminders_numbers_are_fixed() {
    assert_eq!(RecordKind::Reminder as u16, 45);
    assert_eq!(PluginId::REMINDERS, 54);
    assert_eq!(PluginId::REMINDERS_TAIL, 55);
    assert_eq!(Scope::Reminders as u32, 42);
    assert_eq!(Scope::ReminderAdd as u32, 43);
    assert_eq!(ActionKind::CompleteReminder as u32, 70);
    assert_eq!(ActionKind::ReopenReminder as u32, 71);
    assert_eq!(ActionKind::AddReminder as u32, 72);
}

#[test]
fn scope_and_key_numbers_are_fixed() {
    assert_eq!(
        [
            Scope::Root as u32,
            Scope::Clipboard as u32,
            Scope::Files as u32,
            Scope::Plugin as u32,
            Scope::Processes as u32,
            Scope::AudioOutput as u32,
            Scope::AudioInput as u32,
            Scope::Timers as u32,
            Scope::Text as u32,
            Scope::OpenWindows as u32,
            Scope::MenuItems as u32,
            Scope::Translate as u32,
            Scope::Define as u32,
            Scope::Calculator as u32,
        ],
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]
    );
    assert_eq!(RecordKind::Window as u16, 19);
    assert_eq!(RecordKind::MenuItem as u16, 20);
    assert_eq!(ActionKind::FocusWindow as u32, 31);
    assert_eq!(ActionKind::PasteSnippet as u32, 32);
    assert_eq!(ActionKind::CopySnippet as u32, 33);
    assert_eq!(ActionKind::PressMenuItem as u32, 34);
    let keys = [
        KeyKind::Char,
        KeyKind::Backspace,
        KeyKind::Enter,
        KeyKind::Other,
    ];
    let numbers: Vec<u32> = keys.iter().map(|k| *k as u32).collect();
    assert_eq!(numbers, (1..=4).collect::<Vec<u32>>());
    assert_eq!(
        (
            DecisionKind::None as u32,
            DecisionKind::Expand as u32,
            DecisionKind::ExpandTemplate as u32
        ),
        (0, 1, 2)
    );
    assert_eq!(
        (
            ExpandMode::None as u32,
            ExpandMode::Type as u32,
            ExpandMode::Paste as u32
        ),
        (0, 1, 2)
    );
}

#[test]
fn text_numbers_are_fixed() {
    assert_eq!(RecordKind::TextAction as u16, 16);
    assert_eq!(PluginId::TEXT, 17);
    assert_eq!(Scope::Text as u32, 8);
    assert_eq!(
        (
            abi::TextSource::Selection as u32,
            abi::TextSource::ClipboardHistory as u32
        ),
        (1, 2)
    );
    assert_eq!(abi::TEXT_INPUT_MAX_BYTES, 1_048_576);
    assert_eq!(abi::TEXT_INPUT_FLAG_TURKISH, 1);
    assert_eq!(abi::TEXT_INPUT_FLAG_NOT_EDITABLE, 2);
}

#[test]
fn plugin_numbers_are_fixed() {
    assert_eq!(
        [
            ActionKind::OpenPlugin as u32,
            ActionKind::SetQuery as u32,
            ActionKind::Pending as u32,
            ActionKind::ShowMessage as u32,
            ActionKind::CopyImage as u32,
            ActionKind::CopyFile as u32,
            ActionKind::PasteClipPlain as u32,
            ActionKind::RunProgram as u32,
            ActionKind::QuitProcess as u32,
            ActionKind::ForceQuitProcess as u32,
            ActionKind::SetAudioDevice as u32,
            ActionKind::TimersChanged as u32,
            ActionKind::Window as u32,
            ActionKind::WindowLayout as u32,
            ActionKind::CopyConcealed as u32,
            ActionKind::PickColor as u32,
            ActionKind::PasteResult as u32,
        ],
        [
            14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30
        ]
    );
    assert_eq!(EventKind::PluginAction as u32, 7);
    assert_eq!(EventKind::PluginsChanged as u32, 8);
    assert_eq!(EventKind::ProgramDone as u32, 9);
    assert_eq!(PluginId::SETTINGS_PANES, 11);
    assert_eq!(PluginId::APPLE_SHORTCUTS, 12);
    assert_eq!(RecordKind::SettingsPane as u16, 11);
    assert_eq!(RecordKind::AppleShortcut as u16, 12);
    assert_eq!(RecordKind::Color as u16, 17);
    assert_eq!(RecordKind::Generator as u16, 18);
    let states = [
        PluginState::Ready,
        PluginState::Off,
        PluginState::Crashed,
        PluginState::Changed,
        PluginState::Invalid,
        PluginState::NoNode,
        PluginState::OldNode,
        PluginState::NeedsNewerFlash,
        PluginState::NoBuildForOs,
        PluginState::Duplicate,
        PluginState::Loading,
        PluginState::Preparing,
        PluginState::NoBox,
    ];
    let numbers: Vec<u32> = states.iter().map(|s| *s as u32).collect();
    assert_eq!(numbers, (0..=12).collect::<Vec<u32>>());
    assert_eq!(abi::PLUGIN_FLAG_RUNNING, 1);
    assert_eq!(abi::PLUGIN_FLAG_SCRIPTS, 2);
    assert_eq!(abi::PLUGIN_FLAG_BOX, 4);
    let picks = [
        Pick::Primary,
        Pick::Alternate,
        Pick::Action3,
        Pick::Action4,
        Pick::Action5,
        Pick::Action6,
        Pick::Action7,
        Pick::Action8,
        Pick::PlainText,
    ];
    let numbers: Vec<u32> = picks.iter().map(|p| *p as u32).collect();
    assert_eq!(numbers, (0..=8).collect::<Vec<u32>>());
    assert_eq!(
        (
            abi::CLIP_KINDS_TEXT,
            abi::CLIP_KINDS_IMAGE,
            abi::CLIP_KINDS_FILES,
        ),
        (1, 2, 4)
    );
}

fn assert_scopes_from_u32() {
    let scopes = [
        Scope::Root,
        Scope::Clipboard,
        Scope::Files,
        Scope::Plugin,
        Scope::Processes,
        Scope::AudioOutput,
        Scope::AudioInput,
        Scope::Timers,
        Scope::Text,
        Scope::OpenWindows,
        Scope::MenuItems,
        Scope::Translate,
        Scope::Define,
        Scope::Calculator,
        Scope::Projects,
        Scope::Obsidian,
        Scope::Output,
        Scope::Packages,
        Scope::OnePassword,
        Scope::Bitwarden,
        Scope::Snippets,
        Scope::Quicklinks,
        Scope::Monitor,
        Scope::IpAddresses,
        Scope::SpeedTest,
        Scope::Bluetooth,
        Scope::Wifi,
        Scope::Store,
        Scope::StoreSource,
        Scope::StorePublish,
        Scope::PluginPage,
        Scope::FileSelection,
        Scope::PluginTemplates,
        Scope::FrontTab,
        Scope::NowPlaying,
        Scope::BrowserHistory,
        Scope::Bookmarks,
        Scope::WebHistory,
        Scope::BrowserTabs,
        Scope::Screenshots,
        Scope::Calendar,
        Scope::Contacts,
        Scope::Reminders,
        Scope::ReminderAdd,
        Scope::AppNotes,
        Scope::AppNoteCreate,
        Scope::Emoji,
        Scope::Downloads,
        Scope::RecentFiles,
        Scope::FlashNotes,
        Scope::FlashTasks,
        Scope::FolderBrowse,
        Scope::LargeFiles,
        Scope::GitRepos,
        Scope::SshHosts,
        Scope::DevTester,
        Scope::FileBuffer,
        Scope::BatchRename,
        Scope::Docker,
        Scope::PasteStack,
        Scope::Workspaces,
    ];
    for (i, want) in scopes.into_iter().enumerate() {
        assert_eq!(Scope::from_u32(u32::try_from(i).unwrap()), Some(want));
    }
    assert_eq!(Scope::from_u32(61), Some(Scope::ShortcutCheatsheet));
    assert_eq!(Scope::from_u32(62), Some(Scope::Otp));
    assert_eq!(Scope::from_u32(63), Some(Scope::FloatingWebDocs));
    assert_eq!(Scope::from_u32(64), Some(Scope::HyperKey));
    assert_eq!(Scope::from_u32(65), Some(Scope::ImageTools));
    assert_eq!(Scope::from_u32(66), Some(Scope::DiskCacheHunter));
    assert_eq!(Scope::from_u32(67), Some(Scope::FileHash));
    assert_eq!(Scope::from_u32(68), Some(Scope::FolderRules));
    assert_eq!(Scope::from_u32(69), Some(Scope::LanDrop));
    assert_eq!(Scope::from_u32(70), Some(Scope::HostsProfiles));
    assert_eq!(Scope::from_u32(71), Some(Scope::EnvManager));
    assert_eq!(Scope::from_u32(72), Some(Scope::DuplicateFinder));
    assert_eq!(Scope::from_u32(73), Some(Scope::DesktopTidy));
    assert_eq!(Scope::from_u32(74), Some(Scope::StartupServices));
    assert_eq!(Scope::from_u32(75), Some(Scope::ArchiveInspector));
    assert_eq!(Scope::from_u32(76), Some(Scope::AppLeftovers));
    assert_eq!(Scope::from_u32(77), Some(Scope::CertInspector));
    assert_eq!(Scope::from_u32(78), Some(Scope::FolderTemplates));
    assert_eq!(Scope::from_u32(79), Some(Scope::PasswordAudit));
    assert_eq!(Scope::from_u32(80), Some(Scope::DirCompare));
    assert_eq!(Scope::from_u32(81), Some(Scope::GitignoreGen));
    assert_eq!(Scope::from_u32(82), Some(Scope::MarkdownTools));
    assert_eq!(Scope::from_u32(83), Some(Scope::SubnetCalc));
    assert_eq!(Scope::from_u32(84), Some(Scope::EnvDiff));
    assert_eq!(Scope::from_u32(85), Some(Scope::HttpInspector));
    assert_eq!(Scope::from_u32(86), None);
    assert_eq!(RecordKind::Bang as u16, 48);
    assert_eq!(PluginId::BANGS, 59);
    assert_eq!(PluginId::RECENT_FILES, 60);
    assert_eq!(ActionKind::CleanKeyboard as u32, 75);
}

#[test]
fn from_u32_rejects_unknown() {
    assert_eq!(Pick::from_u32(0), Some(Pick::Primary));
    assert_eq!(Pick::from_u32(1), Some(Pick::Alternate));
    assert_eq!(Pick::from_u32(2), Some(Pick::Action3));
    assert_eq!(Pick::from_u32(7), Some(Pick::Action8));
    assert_eq!(Pick::from_u32(8), Some(Pick::PlainText));
    assert_eq!(Pick::from_u32(9), Some(Pick::Username));
    assert_eq!(Pick::from_u32(10), Some(Pick::PasteRtf));
    assert_eq!(Pick::from_u32(11), Some(Pick::PasteHtml));
    assert_eq!(Pick::from_u32(12), Some(Pick::PasteHtmlSource));
    assert_eq!(Pick::from_u32(13), Some(Pick::PastePaths));
    assert_eq!(Pick::from_u32(14), Some(Pick::ImageText));
    assert_eq!(Pick::from_u32(15), None);
    assert_scopes_from_u32();
    assert_eq!(abi::ProjectSource::from_u32(0), None);
    assert_eq!(
        abi::ProjectSource::from_u32(1),
        Some(abi::ProjectSource::Xcode)
    );
    assert_eq!(abi::ProjectSource::from_u32(2), None);
    assert_eq!(abi::BookmarkSource::from_u32(0), None);
    assert_eq!(
        abi::BookmarkSource::from_u32(1),
        Some(abi::BookmarkSource::Safari)
    );
    assert_eq!(abi::BookmarkSource::from_u32(2), None);
    assert_eq!(BrowserTabsState::from_u32(0), None);
    assert_eq!(
        BrowserTabsState::from_u32(1),
        Some(BrowserTabsState::Listed)
    );
    assert_eq!(
        BrowserTabsState::from_u32(6),
        Some(BrowserTabsState::Failed)
    );
    assert_eq!(BrowserTabsState::from_u32(7), None);
    assert_eq!(abi::LookupKind::from_u32(0), None);
    assert_eq!(
        abi::LookupKind::from_u32(1),
        Some(abi::LookupKind::Translate)
    );
    assert_eq!(abi::LookupKind::from_u32(2), Some(abi::LookupKind::Define));
    assert_eq!(abi::LookupKind::from_u32(3), None);
    assert_eq!(abi::LookupStatus::from_u32(0), Some(abi::LookupStatus::Ok));
    assert_eq!(
        abi::LookupStatus::from_u32(7),
        Some(abi::LookupStatus::Failed)
    );
    assert_eq!(abi::LookupStatus::from_u32(8), None);
    assert_eq!(abi::TextSource::from_u32(0), None);
    assert_eq!(
        abi::TextSource::from_u32(1),
        Some(abi::TextSource::Selection)
    );
    assert_eq!(
        abi::TextSource::from_u32(2),
        Some(abi::TextSource::ClipboardHistory)
    );
    assert_eq!(abi::TextSource::from_u32(3), None);
    assert_eq!(KeyKind::from_u32(0), None);
    assert_eq!(KeyKind::from_u32(1), Some(KeyKind::Char));
    assert_eq!(KeyKind::from_u32(4), Some(KeyKind::Other));
    assert_eq!(KeyKind::from_u32(5), None);
    assert_eq!(DecisionKind::from_u32(0), Some(DecisionKind::None));
    assert_eq!(DecisionKind::from_u32(1), Some(DecisionKind::Expand));
    assert_eq!(
        DecisionKind::from_u32(2),
        Some(DecisionKind::ExpandTemplate)
    );
    assert_eq!(DecisionKind::from_u32(3), Some(DecisionKind::ExpandThenKey));
    assert_eq!(
        DecisionKind::from_u32(4),
        Some(DecisionKind::ExpandTemplateThenKey)
    );
    assert_eq!(
        DecisionKind::from_u32(5),
        Some(DecisionKind::ExpandArguments)
    );
    assert_eq!(
        DecisionKind::from_u32(6),
        Some(DecisionKind::ExpandArgumentsThenKey)
    );
    assert_eq!(DecisionKind::from_u32(7), None);
    assert_eq!(ExpandMode::from_u32(0), Some(ExpandMode::None));
    assert_eq!(ExpandMode::from_u32(1), Some(ExpandMode::Type));
    assert_eq!(ExpandMode::from_u32(2), Some(ExpandMode::Paste));
    assert_eq!(ExpandMode::from_u32(3), None);
}
