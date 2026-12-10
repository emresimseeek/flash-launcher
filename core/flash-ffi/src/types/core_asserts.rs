//! Compile-time ABI layout and enum-value parity assertions for `types::core`.

use super::core::{
    FLASH_CONFIG_BOX_HELPER_END, FLASH_CONFIG_FLAGS_END, FLASH_CONFIG_FLAGS2_END,
    FLASH_CONFIG_HOST_SERVICES_END, FLASH_CONFIG_RANDOM_KEY_END, FLASH_CONFIG_SEPARATOR_END,
    FLASH_CONFIG_V1_SIZE, FLASH_CONFIG_V2_SIZE, FLASH_PLUGIN_APP_LEFTOVERS,
    FLASH_PLUGIN_APPLE_SHORTCUTS, FLASH_PLUGIN_ARCHIVE_INSPECTOR, FLASH_PLUGIN_BANGS,
    FLASH_PLUGIN_BATCH_RENAME, FLASH_PLUGIN_BITWARDEN, FLASH_PLUGIN_BROWSER_TABS,
    FLASH_PLUGIN_CALC_HISTORY, FLASH_PLUGIN_CALENDAR, FLASH_PLUGIN_CERT_INSPECTOR,
    FLASH_PLUGIN_DEFINE, FLASH_PLUGIN_DESKTOP_TIDY, FLASH_PLUGIN_DEV_TESTER, FLASH_PLUGIN_DEVTOOLS,
    FLASH_PLUGIN_DIR_COMPARE, FLASH_PLUGIN_DISK_CACHE_HUNTER, FLASH_PLUGIN_DOCKER,
    FLASH_PLUGIN_DUPLICATE_FINDER, FLASH_PLUGIN_ENV_DIFF, FLASH_PLUGIN_ENV_MANAGER,
    FLASH_PLUGIN_EXTERNAL, FLASH_PLUGIN_EXTERNAL_PAGE_ROWS, FLASH_PLUGIN_EXTERNAL_ROWS,
    FLASH_PLUGIN_FALLBACKS, FLASH_PLUGIN_FILE_BUFFER, FLASH_PLUGIN_FILE_HASH,
    FLASH_PLUGIN_FILE_SELECTION, FLASH_PLUGIN_FLOATING_WEB_DOCS, FLASH_PLUGIN_FOLDER_BROWSE,
    FLASH_PLUGIN_FOLDER_RULES, FLASH_PLUGIN_FOLDER_TEMPLATES, FLASH_PLUGIN_FRONT_TAB,
    FLASH_PLUGIN_GIT_REPOS, FLASH_PLUGIN_GITIGNORE_GEN, FLASH_PLUGIN_HOSTS_PROFILES,
    FLASH_PLUGIN_HTTP_INSPECTOR, FLASH_PLUGIN_HYPER_KEY, FLASH_PLUGIN_IMAGE_TOOLS,
    FLASH_PLUGIN_LAN_DROP, FLASH_PLUGIN_LARGE_FILES, FLASH_PLUGIN_MARKDOWN_TOOLS,
    FLASH_PLUGIN_MENU_ITEMS, FLASH_PLUGIN_NOW_PLAYING, FLASH_PLUGIN_OBSIDIAN,
    FLASH_PLUGIN_OBSIDIAN_TAIL, FLASH_PLUGIN_ONEPASSWORD, FLASH_PLUGIN_OPEN_WINDOWS,
    FLASH_PLUGIN_OTP, FLASH_PLUGIN_PACKAGES, FLASH_PLUGIN_PASSWORD_AUDIT, FLASH_PLUGIN_PASTE_STACK,
    FLASH_PLUGIN_PROJECTS, FLASH_PLUGIN_PUBLIC_IP, FLASH_PLUGIN_RECENT_FILES,
    FLASH_PLUGIN_SETTINGS_PANES, FLASH_PLUGIN_SHELL, FLASH_PLUGIN_SHORTCUT_CHEATSHEET,
    FLASH_PLUGIN_SSH_HOSTS, FLASH_PLUGIN_STARTUP_SERVICES, FLASH_PLUGIN_SUBNET_CALC,
    FLASH_PLUGIN_TERMINALS, FLASH_PLUGIN_TEXT, FLASH_PLUGIN_TRANSLATE, FLASH_PLUGIN_WAVE3_FIRST,
    FLASH_PLUGIN_WEB_HISTORY, FLASH_PLUGIN_WINDOWS, FLASH_PLUGIN_WORKSPACES,
    FLASH_TEXT_INPUT_FLAG_NOT_EDITABLE, FLASH_TEXT_INPUT_FLAG_TURKISH, FLASH_TEXT_INPUT_MAX_BYTES,
    FlashConfig, FlashEventKind, FlashRecordKind, FlashResultHeader,
};

// A 40-byte v1 config must still end right where `decimal_separator` starts.
const _: () = assert!(std::mem::offset_of!(FlashConfig, decimal_separator) == FLASH_CONFIG_V1_SIZE);
const _: () =
    assert!(FLASH_CONFIG_SEPARATOR_END == FLASH_CONFIG_V1_SIZE + std::mem::size_of::<u32>());
const _: () = assert!(FLASH_CONFIG_V2_SIZE >= FLASH_CONFIG_SEPARATOR_END);
const _: () = assert!(std::mem::offset_of!(FlashConfig, flags) == FLASH_CONFIG_V2_SIZE);
const _: () = assert!(std::mem::offset_of!(FlashConfig, box_helper) == FLASH_CONFIG_FLAGS_END);
const _: () = assert!(std::mem::offset_of!(FlashConfig, random_key) == FLASH_CONFIG_BOX_HELPER_END);
const _: () =
    assert!(std::mem::offset_of!(FlashConfig, host_services) == FLASH_CONFIG_RANDOM_KEY_END);
const _: () = assert!(std::mem::offset_of!(FlashConfig, flags2) == FLASH_CONFIG_HOST_SERVICES_END);
const _: () = assert!(std::mem::size_of::<FlashConfig>() == FLASH_CONFIG_FLAGS2_END);
const _: () = assert!(std::mem::align_of::<FlashConfig>() == 8);
const _: () = assert!(FLASH_PLUGIN_FALLBACKS == flash_core::abi::PluginId::FALLBACKS);
const _: () = assert!(FLASH_PLUGIN_EXTERNAL == flash_core::abi::PluginId::EXTERNAL);
const _: () = assert!(FLASH_PLUGIN_EXTERNAL_ROWS == flash_core::abi::PluginId::EXTERNAL_ROWS);
const _: () =
    assert!(FLASH_PLUGIN_EXTERNAL_PAGE_ROWS == flash_core::abi::PluginId::EXTERNAL_PAGE_ROWS);
const _: () = assert!(FLASH_PLUGIN_FILE_SELECTION == flash_core::abi::PluginId::FILE_SELECTION);
const _: () = assert!(FLASH_PLUGIN_WEB_HISTORY == flash_core::abi::PluginId::WEB_HISTORY);
const _: () = assert!(FLASH_PLUGIN_BROWSER_TABS == flash_core::abi::PluginId::BROWSER_TABS);
const _: () = assert!(FLASH_PLUGIN_CALENDAR == flash_core::abi::PluginId::CALENDAR);
const _: () = assert!(
    FlashRecordKind::CalendarEvent as u16 == flash_core::abi::RecordKind::CalendarEvent as u16
);
const _: () = assert!(
    FlashEventKind::CalendarChanged as u32 == flash_core::abi::EventKind::CalendarChanged as u32
);
const _: () = assert!(FLASH_PLUGIN_PUBLIC_IP == flash_core::abi::PluginId::PUBLIC_IP);
const _: () = assert!(FLASH_PLUGIN_FRONT_TAB == flash_core::abi::PluginId::FRONT_TAB);
const _: () = assert!(FlashRecordKind::Tab as u16 == flash_core::abi::RecordKind::Tab as u16);
const _: () = assert!(FLASH_PLUGIN_NOW_PLAYING == flash_core::abi::PluginId::NOW_PLAYING);
const _: () = assert!(FlashRecordKind::Track as u16 == flash_core::abi::RecordKind::Track as u16);
const _: () = assert!(FLASH_PLUGIN_SETTINGS_PANES == flash_core::abi::PluginId::SETTINGS_PANES);
const _: () = assert!(FLASH_PLUGIN_APPLE_SHORTCUTS == flash_core::abi::PluginId::APPLE_SHORTCUTS);
const _: () = assert!(FLASH_PLUGIN_TEXT == flash_core::abi::PluginId::TEXT);
const _: () = assert!(FLASH_PLUGIN_WINDOWS == flash_core::abi::PluginId::WINDOWS);
const _: () = assert!(FLASH_PLUGIN_DEVTOOLS == flash_core::abi::PluginId::DEVTOOLS);
const _: () = assert!(FlashRecordKind::Color as u16 == flash_core::abi::RecordKind::Color as u16);
const _: () =
    assert!(FlashRecordKind::Generator as u16 == flash_core::abi::RecordKind::Generator as u16);
const _: () = assert!(FLASH_PLUGIN_OPEN_WINDOWS == flash_core::abi::PluginId::OPEN_WINDOWS);
const _: () = assert!(FlashRecordKind::Window as u16 == flash_core::abi::RecordKind::Window as u16);
const _: () = assert!(FLASH_PLUGIN_MENU_ITEMS == flash_core::abi::PluginId::MENU_ITEMS);
const _: () = assert!(FLASH_PLUGIN_CALC_HISTORY == flash_core::abi::PluginId::CALC_HISTORY);
const _: () =
    assert!(FlashRecordKind::MenuItem as u16 == flash_core::abi::RecordKind::MenuItem as u16);
const _: () = assert!(FLASH_PLUGIN_TRANSLATE == flash_core::abi::PluginId::TRANSLATE);
const _: () = assert!(FLASH_PLUGIN_DEFINE == flash_core::abi::PluginId::DEFINE);
const _: () = assert!(FLASH_PLUGIN_SHELL == flash_core::abi::PluginId::SHELL);
const _: () = assert!(FLASH_PLUGIN_TERMINALS == flash_core::abi::PluginId::TERMINALS);
const _: () = assert!(FLASH_PLUGIN_PACKAGES == flash_core::abi::PluginId::PACKAGES);
const _: () = assert!(FlashRecordKind::Lookup as u16 == flash_core::abi::RecordKind::Lookup as u16);
const _: () = assert!(FLASH_PLUGIN_PROJECTS == flash_core::abi::PluginId::PROJECTS);
const _: () = assert!(FLASH_PLUGIN_OBSIDIAN == flash_core::abi::PluginId::OBSIDIAN);
const _: () = assert!(FLASH_PLUGIN_OBSIDIAN_TAIL == flash_core::abi::PluginId::OBSIDIAN_TAIL);
const _: () =
    assert!(FlashRecordKind::Project as u16 == flash_core::abi::RecordKind::Project as u16);
const _: () = assert!(FlashRecordKind::Note as u16 == flash_core::abi::RecordKind::Note as u16);
const _: () =
    assert!(FlashRecordKind::OutputLine as u16 == flash_core::abi::RecordKind::OutputLine as u16);
const _: () =
    assert!(FlashRecordKind::Package as u16 == flash_core::abi::RecordKind::Package as u16);
const _: () = assert!(FLASH_PLUGIN_ONEPASSWORD == flash_core::abi::PluginId::ONEPASSWORD);
const _: () = assert!(FLASH_PLUGIN_BITWARDEN == flash_core::abi::PluginId::BITWARDEN);
const _: () = assert!(
    FlashRecordKind::PasswordItem as u16 == flash_core::abi::RecordKind::PasswordItem as u16
);
const _: () = assert!(FLASH_TEXT_INPUT_MAX_BYTES == flash_core::abi::TEXT_INPUT_MAX_BYTES);
const _: () = assert!(FLASH_TEXT_INPUT_FLAG_TURKISH == flash_core::abi::TEXT_INPUT_FLAG_TURKISH);
const _: () =
    assert!(FLASH_TEXT_INPUT_FLAG_NOT_EDITABLE == flash_core::abi::TEXT_INPUT_FLAG_NOT_EDITABLE);
const _: () = assert!(FLASH_PLUGIN_WAVE3_FIRST == flash_core::abi::PluginId::RESERVED_FIRST);
const _: () =
    assert!(FlashRecordKind::Contact as u16 == flash_core::abi::RecordKind::Contact as u16);
const _: () =
    assert!(FlashRecordKind::Reminder as u16 == flash_core::abi::RecordKind::Reminder as u16);
const _: () = assert!(FlashRecordKind::Bang as u16 == flash_core::abi::RecordKind::Bang as u16);
const _: () = assert!(FLASH_PLUGIN_BANGS == flash_core::abi::PluginId::BANGS);
const _: () = assert!(FLASH_PLUGIN_RECENT_FILES == flash_core::abi::PluginId::RECENT_FILES);
const _: () =
    assert!(FlashRecordKind::GitRepo as u16 == flash_core::abi::RecordKind::GitRepo as u16);
const _: () =
    assert!(FlashRecordKind::SshHost as u16 == flash_core::abi::RecordKind::SshHost as u16);
const _: () =
    assert!(FlashRecordKind::DevTester as u16 == flash_core::abi::RecordKind::DevTester as u16);
const _: () = assert!(FLASH_PLUGIN_FOLDER_BROWSE == flash_core::abi::PluginId::FOLDER_BROWSE);
const _: () = assert!(FLASH_PLUGIN_LARGE_FILES == flash_core::abi::PluginId::LARGE_FILES);
const _: () = assert!(FLASH_PLUGIN_GIT_REPOS == flash_core::abi::PluginId::GIT_REPOS);
const _: () = assert!(FLASH_PLUGIN_SSH_HOSTS == flash_core::abi::PluginId::SSH_HOSTS);
const _: () = assert!(FLASH_PLUGIN_DEV_TESTER == flash_core::abi::PluginId::DEV_TESTER);
const _: () = assert!(FLASH_PLUGIN_FILE_BUFFER == flash_core::abi::PluginId::FILE_BUFFER);
const _: () = assert!(FLASH_PLUGIN_BATCH_RENAME == flash_core::abi::PluginId::BATCH_RENAME);
const _: () = assert!(FLASH_PLUGIN_DOCKER == flash_core::abi::PluginId::DOCKER);
const _: () = assert!(FLASH_PLUGIN_PASTE_STACK == flash_core::abi::PluginId::PASTE_STACK);
const _: () = assert!(FLASH_PLUGIN_WORKSPACES == flash_core::abi::PluginId::WORKSPACES);
const _: () =
    assert!(FLASH_PLUGIN_SHORTCUT_CHEATSHEET == flash_core::abi::PluginId::SHORTCUT_CHEATSHEET);
const _: () = assert!(FLASH_PLUGIN_OTP == flash_core::abi::PluginId::OTP);
const _: () =
    assert!(FLASH_PLUGIN_FLOATING_WEB_DOCS == flash_core::abi::PluginId::FLOATING_WEB_DOCS);
const _: () = assert!(FLASH_PLUGIN_HYPER_KEY == flash_core::abi::PluginId::HYPER_KEY);
const _: () = assert!(FLASH_PLUGIN_IMAGE_TOOLS == flash_core::abi::PluginId::IMAGE_TOOLS);
const _: () =
    assert!(FLASH_PLUGIN_DISK_CACHE_HUNTER == flash_core::abi::PluginId::DISK_CACHE_HUNTER);
const _: () = assert!(FLASH_PLUGIN_FILE_HASH == flash_core::abi::PluginId::FILE_HASH);
const _: () = assert!(FLASH_PLUGIN_FOLDER_RULES == flash_core::abi::PluginId::FOLDER_RULES);
const _: () = assert!(FLASH_PLUGIN_LAN_DROP == flash_core::abi::PluginId::LAN_DROP);
const _: () = assert!(FLASH_PLUGIN_HOSTS_PROFILES == flash_core::abi::PluginId::HOSTS_PROFILES);
const _: () = assert!(FLASH_PLUGIN_ENV_MANAGER == flash_core::abi::PluginId::ENV_MANAGER);
const _: () = assert!(FLASH_PLUGIN_DUPLICATE_FINDER == flash_core::abi::PluginId::DUPLICATE_FINDER);
const _: () = assert!(FLASH_PLUGIN_DESKTOP_TIDY == flash_core::abi::PluginId::DESKTOP_TIDY);
const _: () = assert!(FLASH_PLUGIN_STARTUP_SERVICES == flash_core::abi::PluginId::STARTUP_SERVICES);
const _: () =
    assert!(FLASH_PLUGIN_ARCHIVE_INSPECTOR == flash_core::abi::PluginId::ARCHIVE_INSPECTOR);
const _: () = assert!(FLASH_PLUGIN_APP_LEFTOVERS == flash_core::abi::PluginId::APP_LEFTOVERS);
const _: () = assert!(FLASH_PLUGIN_CERT_INSPECTOR == flash_core::abi::PluginId::CERT_INSPECTOR);
const _: () = assert!(FLASH_PLUGIN_FOLDER_TEMPLATES == flash_core::abi::PluginId::FOLDER_TEMPLATES);
const _: () = assert!(FLASH_PLUGIN_PASSWORD_AUDIT == flash_core::abi::PluginId::PASSWORD_AUDIT);
const _: () = assert!(FLASH_PLUGIN_DIR_COMPARE == flash_core::abi::PluginId::DIR_COMPARE);
const _: () = assert!(FLASH_PLUGIN_GITIGNORE_GEN == flash_core::abi::PluginId::GITIGNORE_GEN);
const _: () = assert!(FLASH_PLUGIN_MARKDOWN_TOOLS == flash_core::abi::PluginId::MARKDOWN_TOOLS);
const _: () = assert!(FLASH_PLUGIN_SUBNET_CALC == flash_core::abi::PluginId::SUBNET_CALC);
const _: () = assert!(FLASH_PLUGIN_ENV_DIFF == flash_core::abi::PluginId::ENV_DIFF);
const _: () = assert!(FLASH_PLUGIN_HTTP_INSPECTOR == flash_core::abi::PluginId::HTTP_INSPECTOR);

const _: () = assert!(std::mem::offset_of!(FlashResultHeader, block_no) == 24);
const _: () = assert!(std::mem::size_of::<FlashResultHeader>() == flash_core::abi::HEADER_LEN);
