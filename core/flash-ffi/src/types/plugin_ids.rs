//! Stable C ABI plugin IDs (`FLASH_PLUGIN_*`) and text input constants.

/// Never a valid plugin id.
pub const FLASH_PLUGIN_INVALID: u16 = 0;
/// Installed applications.
pub const FLASH_PLUGIN_APPS: u16 = 1;
/// The file index.
pub const FLASH_PLUGIN_FILES: u16 = 2;
/// Clipboard history.
pub const FLASH_PLUGIN_CLIPBOARD: u16 = 3;
/// Snippets.
pub const FLASH_PLUGIN_SNIPPETS: u16 = 4;
/// Commands.
pub const FLASH_PLUGIN_COMMANDS: u16 = 5;
/// The calculator.
pub const FLASH_PLUGIN_CALCULATOR: u16 = 6;
/// Quicklinks.
pub const FLASH_PLUGIN_QUICKLINKS: u16 = 7;
/// The fallback rows that end a root list ("Use … with"); only cores created with
/// `FLASH_CONFIG_FLAG_FALLBACKS` make them.
pub const FLASH_PLUGIN_FALLBACKS: u16 = 8;
/// The entry rows of installed local plugins in the root list.
pub const FLASH_PLUGIN_EXTERNAL: u16 = 9;
/// The rows an installed local plugin answered in its own scope.
pub const FLASH_PLUGIN_EXTERNAL_ROWS: u16 = 10;
/// System Settings panes (macOS) or Settings pages (Windows) as root rows.
pub const FLASH_PLUGIN_SETTINGS_PANES: u16 = 11;
/// Apple Shortcuts (macOS) as root rows.
pub const FLASH_PLUGIN_APPLE_SHORTCUTS: u16 = 12;
/// Running processes in the Kill Process scope.
pub const FLASH_PLUGIN_PROCESSES: u16 = 13;
/// Audio output and input devices in the Switch Audio scopes.
pub const FLASH_PLUGIN_AUDIO_DEVICES: u16 = 14;
/// Root rows for starting timers, pomodoro and keep awake.
pub const FLASH_PLUGIN_TIMERS: u16 = 15;
/// Active items in the Timers scope.
pub const FLASH_PLUGIN_TIMER_LIST: u16 = 16;
/// The text actions of `FLASH_SCOPE_TEXT`.
pub const FLASH_PLUGIN_TEXT: u16 = 17;
/// Window management commands and layouts.
pub const FLASH_PLUGIN_WINDOWS: u16 = 18;
/// Typed colours, random numbers, coin flips, dice rolls, and password generator.
pub const FLASH_PLUGIN_DEVTOOLS: u16 = 19;
/// Rows of the Switch Windows scope.
pub const FLASH_PLUGIN_OPEN_WINDOWS: u16 = 20;
/// Rows of the Search Menu Items scope.
pub const FLASH_PLUGIN_MENU_ITEMS: u16 = 21;
/// Row of the Translate scope (`FLASH_SCOPE_TRANSLATE`).
pub const FLASH_PLUGIN_TRANSLATE: u16 = 22;
/// Row of the Define Word scope (`FLASH_SCOPE_DEFINE`).
pub const FLASH_PLUGIN_DEFINE: u16 = 23;
/// Rows of the Calculator History scope.
pub const FLASH_PLUGIN_CALC_HISTORY: u16 = 24;
/// Recent projects of installed editors in `FLASH_SCOPE_PROJECTS`.
pub const FLASH_PLUGIN_PROJECTS: u16 = 25;
/// Obsidian vaults, daily notes, and notes in `FLASH_SCOPE_OBSIDIAN`.
pub const FLASH_PLUGIN_OBSIDIAN: u16 = 26;
/// Access and Create Note tail rows that end an Obsidian list; never learned, never a shortcut
/// target.
pub const FLASH_PLUGIN_OBSIDIAN_TAIL: u16 = 27;
/// Shell command rows (`> ...`) and live output lines (`FLASH_SCOPE_OUTPUT`).
pub const FLASH_PLUGIN_SHELL: u16 = 28;
/// New tabs, windows, launch configurations, and profiles of installed terminals.
pub const FLASH_PLUGIN_TERMINALS: u16 = 29;
/// Homebrew (macOS) or winget (Windows) package rows (`FLASH_SCOPE_PACKAGES`).
pub const FLASH_PLUGIN_PACKAGES: u16 = 30;
/// 1Password items and their entry command.
pub const FLASH_PLUGIN_ONEPASSWORD: u16 = 31;
/// Bitwarden items and its entry commands.
pub const FLASH_PLUGIN_BITWARDEN: u16 = 32;
/// Rows of the System Monitor scope (`FLASH_SCOPE_MONITOR`).
pub const FLASH_PLUGIN_MONITOR: u16 = 33;
/// Rows of the IP Address scope (`FLASH_SCOPE_IP_ADDRESSES`).
pub const FLASH_PLUGIN_IP_ADDRESSES: u16 = 34;
/// Rows of the Speed Test scope (`FLASH_SCOPE_SPEED_TEST`).
pub const FLASH_PLUGIN_SPEED_TEST: u16 = 35;
/// Rows of the Bluetooth Devices scope (`FLASH_SCOPE_BLUETOOTH`).
pub const FLASH_PLUGIN_BLUETOOTH: u16 = 36;
/// Rows of the Wi-Fi scope (`FLASH_SCOPE_WIFI`).
pub const FLASH_PLUGIN_WIFI: u16 = 37;
/// Rows of a plugin's pushed list page (`FLASH_SCOPE_PLUGIN_PAGE`).
pub const FLASH_PLUGIN_EXTERNAL_PAGE_ROWS: u16 = 39;
/// Rows of the file-selection scope (`FLASH_SCOPE_FILE_SELECTION`).
pub const FLASH_PLUGIN_FILE_SELECTION: u16 = 40;
/// Built-in plugin id for live public IPv4/IPv6 rows.
pub const FLASH_PLUGIN_PUBLIC_IP: u16 = 41;
/// Rows of the Create Plugin templates scope (`FLASH_SCOPE_PLUGIN_TEMPLATES`).
pub const FLASH_PLUGIN_TEMPLATES: u16 = 42;
/// Row of the current-tab scope (`FLASH_SCOPE_FRONT_TAB`).
pub const FLASH_PLUGIN_FRONT_TAB: u16 = 43;
/// Rows of the now-playing scope (`FLASH_SCOPE_NOW_PLAYING`).
pub const FLASH_PLUGIN_NOW_PLAYING: u16 = 44;
/// Pages visited in the user's browsers (`FLASH_SCOPE_BROWSER_HISTORY`).
pub const FLASH_PLUGIN_BROWSER_HISTORY: u16 = 45;
/// Bookmarks of the user's browsers (`FLASH_SCOPE_BOOKMARKS`).
pub const FLASH_PLUGIN_BOOKMARKS: u16 = 46;
/// Loading and access rows that end a browsers list; never learned, never a shortcut target.
pub const FLASH_PLUGIN_BROWSERS_TAIL: u16 = 47;
/// Rows of pages visited in Flash's web panel (`FLASH_SCOPE_WEB_HISTORY`).
pub const FLASH_PLUGIN_WEB_HISTORY: u16 = 48;
/// Open browser tabs across running macOS browsers (`FLASH_SCOPE_BROWSER_TABS`).
pub const FLASH_PLUGIN_BROWSER_TABS: u16 = 49;
/// Calendar events in Up Next and `FLASH_SCOPE_CALENDAR`.
pub const FLASH_PLUGIN_CALENDAR: u16 = 52;
/// Static Unicode emoji plugin (`FLASH_SCOPE_EMOJI`).
pub const FLASH_PLUGIN_EMOJI: u16 = 58;
/// Built-in and Quicklink-overridden `!bang` shortcuts (`FLASH_CONFIG_FLAG2_SMALL_WINS`).
pub const FLASH_PLUGIN_BANGS: u16 = 59;
/// Downloads and Recent Files views (`FLASH_SCOPE_DOWNLOADS`, `FLASH_SCOPE_RECENT_FILES`).
pub const FLASH_PLUGIN_RECENT_FILES: u16 = 60;
/// Hierarchical in-RAM folder drill-down (`FLASH_SCOPE_FOLDER_BROWSE`).
pub const FLASH_PLUGIN_FOLDER_BROWSE: u16 = 63;
/// In-RAM largest and oldest file hunter (`FLASH_SCOPE_LARGE_FILES`).
pub const FLASH_PLUGIN_LARGE_FILES: u16 = 64;
/// Local Git repositories and branch status (`FLASH_SCOPE_GIT_REPOS`).
pub const FLASH_PLUGIN_GIT_REPOS: u16 = 65;
/// SSH connections parsed from `~/.ssh/config` (`FLASH_SCOPE_SSH_HOSTS`).
pub const FLASH_PLUGIN_SSH_HOSTS: u16 = 66;
/// Offline Cron & Regex tester (`FLASH_SCOPE_DEV_TESTER`).
pub const FLASH_PLUGIN_DEV_TESTER: u16 = 67;
/// RAM-only multi-file buffer (`FLASH_SCOPE_FILE_BUFFER`).
pub const FLASH_PLUGIN_FILE_BUFFER: u16 = 68;
/// Live-preview batch renamer (`FLASH_SCOPE_BATCH_RENAME`).
pub const FLASH_PLUGIN_BATCH_RENAME: u16 = 69;
/// Local Docker container control (`FLASH_SCOPE_DOCKER`).
pub const FLASH_PLUGIN_DOCKER: u16 = 70;
/// RAM-only FIFO / LIFO paste stack (`FLASH_SCOPE_PASTE_STACK`).
pub const FLASH_PLUGIN_PASTE_STACK: u16 = 71;
/// Workspaces scene launcher (`FLASH_SCOPE_WORKSPACES`).
pub const FLASH_PLUGIN_WORKSPACES: u16 = 72;
/// Frontmost app keyboard shortcut cheatsheet (`FLASH_SCOPE_SHORTCUT_CHEATSHEET`).
pub const FLASH_PLUGIN_SHORTCUT_CHEATSHEET: u16 = 73;
/// Offline 2FA / TOTP generator and code extractor (`FLASH_SCOPE_OTP`).
pub const FLASH_PLUGIN_OTP: u16 = 74;
/// Pinned floating web documentation URLs (`FLASH_SCOPE_FLOATING_WEB_DOCS`).
pub const FLASH_PLUGIN_FLOATING_WEB_DOCS: u16 = 75;
/// Hyper Key chord-to-target mappings (`FLASH_SCOPE_HYPER_KEY`).
pub const FLASH_PLUGIN_HYPER_KEY: u16 = 76;
/// Fast Image Tools (`FLASH_SCOPE_IMAGE_TOOLS`).
pub const FLASH_PLUGIN_IMAGE_TOOLS: u16 = 77;
/// Disk Space Map & Dev Cache Hunter (`FLASH_SCOPE_DISK_CACHE_HUNTER`).
pub const FLASH_PLUGIN_DISK_CACHE_HUNTER: u16 = 78;
/// File Integrity & Hash Verifier (`FLASH_SCOPE_FILE_HASH`).
pub const FLASH_PLUGIN_FILE_HASH: u16 = 79;
/// Rule-based folder automation / Mini Hazel (`FLASH_SCOPE_FOLDER_RULES`).
pub const FLASH_PLUGIN_FOLDER_RULES: u16 = 80;
/// One-click LAN file share with PIN + QR (`FLASH_SCOPE_LAN_DROP`).
pub const FLASH_PLUGIN_LAN_DROP: u16 = 81;
/// Hosts & Local DNS Profiles (`FLASH_SCOPE_HOSTS_PROFILES`).
pub const FLASH_PLUGIN_HOSTS_PROFILES: u16 = 82;
/// Environment Variables & PATH Inspector (`FLASH_SCOPE_ENV_MANAGER`).
pub const FLASH_PLUGIN_ENV_MANAGER: u16 = 83;
/// Duplicate File & Photo Finder (`FLASH_SCOPE_DUPLICATE_FINDER`).
pub const FLASH_PLUGIN_DUPLICATE_FINDER: u16 = 84;
/// One-Click Desktop Tidy (`FLASH_SCOPE_DESKTOP_TIDY`).
pub const FLASH_PLUGIN_DESKTOP_TIDY: u16 = 85;
/// Startup & Background Services Inspector (`FLASH_SCOPE_STARTUP_SERVICES`).
pub const FLASH_PLUGIN_STARTUP_SERVICES: u16 = 86;
/// Universal Archive Inspector & Safe Extractor (`FLASH_SCOPE_ARCHIVE_INSPECTOR`).
pub const FLASH_PLUGIN_ARCHIVE_INSPECTOR: u16 = 87;
/// App Leftover & Data Inspector (`FLASH_SCOPE_APP_LEFTOVERS`).
pub const FLASH_PLUGIN_APP_LEFTOVERS: u16 = 88;
/// Local X.509 PEM/DER Certificate Inspector (`FLASH_SCOPE_CERT_INSPECTOR`).
pub const FLASH_PLUGIN_CERT_INSPECTOR: u16 = 89;
/// Project Folder Template Scaffolder (`FLASH_SCOPE_FOLDER_TEMPLATES`).
pub const FLASH_PLUGIN_FOLDER_TEMPLATES: u16 = 90;
/// Offline Password Strength & Entropy Auditor (`FLASH_SCOPE_PASSWORD_AUDIT`).
pub const FLASH_PLUGIN_PASSWORD_AUDIT: u16 = 91;
/// Folder Diff & BLAKE3 Content Compare (`FLASH_SCOPE_DIR_COMPARE`).
pub const FLASH_PLUGIN_DIR_COMPARE: u16 = 92;
/// Composable Offline `.gitignore` Generator & Matcher (`FLASH_SCOPE_GITIGNORE_GEN`).
pub const FLASH_PLUGIN_GITIGNORE_GEN: u16 = 93;
/// Offline Markdown Table/TOC/Links Formatter (`FLASH_SCOPE_MARKDOWN_TOOLS`).
pub const FLASH_PLUGIN_MARKDOWN_TOOLS: u16 = 94;
/// Offline IPv4/IPv6 CIDR Subnet Calculator (`FLASH_SCOPE_SUBNET_CALC`).
pub const FLASH_PLUGIN_SUBNET_CALC: u16 = 95;
/// Offline `.env` Diff & Template Validator (`FLASH_SCOPE_ENV_DIFF`).
pub const FLASH_PLUGIN_ENV_DIFF: u16 = 96;
/// Offline HTTP/cURL & Query-String Inspector (`FLASH_SCOPE_HTTP_INSPECTOR`).
pub const FLASH_PLUGIN_HTTP_INSPECTOR: u16 = 97;
/// The most UTF-8 bytes a text input may hold (1 MiB).
pub const FLASH_TEXT_INPUT_MAX_BYTES: usize = 1_048_576;
/// `flash_text_input_set` flag: the user prefers Turkish or Azerbaijani, so add the Turkish case
/// rows.
pub const FLASH_TEXT_INPUT_FLAG_TURKISH: u32 = 1;
/// `flash_text_input_set` flag: the selection cannot take a paste, so a transform's Primary action
/// copies instead of pasting.
pub const FLASH_TEXT_INPUT_FLAG_NOT_EDITABLE: u32 = 2;
/// First id reserved for future external plugins (through 0xFFFF); still reserved and unused:
/// local plugins' rows carry `FLASH_PLUGIN_EXTERNAL` or `FLASH_PLUGIN_EXTERNAL_ROWS`.
pub const FLASH_PLUGIN_WAVE3_FIRST: u16 = 0x8000;
