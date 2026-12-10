//! Plugin trust, settings, and state ABI numbers shared with the C bridge. Append-only.

/// An installed plugin's state in the plugin list. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluginState {
    /// Approved and on; runs when needed.
    Ready = 0,
    /// Turned off by the user.
    Off = 1,
    /// Stopped after three crashes in five minutes; turning it on again retries.
    Crashed = 2,
    /// The folder differs from the pinned hash; approving it again updates the pin.
    Changed = 3,
    /// plugin.json is missing, broken or refused.
    Invalid = 4,
    /// A Node plugin, and no Node.js was found.
    NoNode = 5,
    /// Node.js older than 24.12 was found.
    OldNode = 6,
    /// Its plugin API is newer than this Flash's.
    NeedsNewerFlash = 7,
    /// It names no program for this OS.
    NoBuildForOs = 8,
    /// Another folder with the same plugin id came first.
    Duplicate = 9,
    /// Its plugin.json was not read yet.
    Loading = 10,
    /// Its WebAssembly code is being compiled; a `PluginsChanged` follows.
    Preparing = 11,
    /// The plugin sandbox helper is not available.
    NoBox = 12,
    /// A required setting has no value; Enter answers `OpenPluginSettings`.
    NeedsSetup = 13,
    /// `platforms` leaves out this OS; `detail` says which OS it is for.
    OtherOs = 14,
    /// Its files are being fetched and verified from the store.
    Downloading = 15,
    /// The store revoked this plugin for safety; it never runs.
    Revoked = 16,
    /// A Create Plugin dev folder failed to start in developer mode; detail holds the error's first line.
    StartFailed = 17,
}

/// The plugin list's flag for a plugin with a live process.
pub const PLUGIN_FLAG_RUNNING: u32 = 1;

/// The plugin list's flag for a script folder rather than a plugin.
pub const PLUGIN_FLAG_SCRIPTS: u32 = 2;

/// The plugin list's flag for a WebAssembly box package.
pub const PLUGIN_FLAG_BOX: u32 = 4;

/// The plugin list's flag for a plugin installed from a git URL into Flash's own folder.
pub const PLUGIN_FLAG_GIT: u32 = 8;

/// The plugin list's flag for a plugin installed from the Flash Store.
pub const PLUGIN_FLAG_STORE: u32 = 16;

/// The plugin list's flag for a plugin whose manifest declares `menuBar`.
pub const PLUGIN_FLAG_MENU_BAR: u32 = 32;

/// The plugin list's flag for a plugin whose menu-bar / tray item is turned on.
pub const PLUGIN_FLAG_MENU_BAR_ON: u32 = 64;

/// The plugin list's flag for a plugin whose manifest declares `permissions.input` with `"selection"`.
pub const PLUGIN_FLAG_INPUT_SELECTION: u32 = 128;

/// The plugin list's flag for a plugin whose manifest declares `permissions.input` with `"clipboard"`.
pub const PLUGIN_FLAG_INPUT_CLIPBOARD: u32 = 256;

/// The plugin list's flag for a plugin allowed to receive invoke-time input (`[plugins] input`).
pub const PLUGIN_FLAG_INPUT_ALLOWED: u32 = 512;

/// The plugin list's flag for a folder created by Create Plugin (`[plugins] dev`).
pub const PLUGIN_FLAG_DEV: u32 = 1024;

/// The plugin list's flag for a plugin whose manifest declares an `oauth` sign-in block.
pub const PLUGIN_FLAG_SIGN_IN: u32 = 2048;

/// The plugin list's flag for a plugin that opts into Zero-Enter instant `<keyword><space>` entry.
pub const PLUGIN_FLAG_INSTANT: u32 = 4096;

/// The plugin list's flag for a plugin requesting the responsive `studio` window preset.
pub const PLUGIN_FLAG_WINDOW_STUDIO: u32 = 8192;

/// The plugin list's flag for a plugin requesting the responsive `browser` window preset.
pub const PLUGIN_FLAG_WINDOW_BROWSER: u32 = 16384;

/// Maximum UTF-8 bytes a plugin's invoke-time input may hold (256 KiB).
pub const PLUGIN_INPUT_MAX_BYTES: usize = 262_144;

/// Origin of a `PluginAction` event: a row or page in the launcher scope.
pub const PLUGIN_ACTION_ORIGIN_SCOPE: u32 = 0;

/// Origin of a `PluginAction` event: a menu item in the plugin's menu-bar / tray menu.
pub const PLUGIN_ACTION_ORIGIN_MENU: u32 = 1;

/// Kind of one record in a `FLASH_LIST_KIND_PLUGIN_MENU` list block. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MenuItemKind {
    /// Record 0 only: status title, tooltip, and optional template icon path.
    Head = 1,
    /// Interactive or disabled menu item.
    Item = 2,
    /// Non-interactive section header.
    Section = 3,
    /// Visual separator line.
    Separator = 4,
    /// Submenu item; its child items follow with `depth = 1`.
    Submenu = 5,
}

/// Menu item record flag: the item is disabled.
pub const PLUGIN_MENU_ITEM_FLAG_DISABLED: u32 = 1;
/// Menu item record flag: the item displays a checkmark.
pub const PLUGIN_MENU_ITEM_FLAG_CHECKED: u32 = 2;

/// One menu item returned by `Core::plugin_menu`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginMenuItem {
    /// Record kind (`MenuItemKind`).
    pub kind: MenuItemKind,
    /// Nesting depth: 0 for top-level (and head), 1 for submenu children.
    pub depth: u32,
    /// `MENU_ITEM_FLAG_*` bits.
    pub flags: u32,
    /// Snapshot number this menu block was built from.
    pub snapshot: u32,
    /// Item title (or status title for `Head`).
    pub title: String,
    /// Optional subtitle (or tooltip for `Head`).
    pub subtitle: String,
    /// Optional absolute template icon path (`Head` only).
    pub icon_path: String,
}

/// Kind of a declared external plugin setting. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluginSettingKind {
    /// UTF-8 string up to 4 096 bytes.
    Text = 1,
    /// Secret string up to 2 560 bytes, kept in the OS keychain.
    Secret = 2,
    /// Finite JSON number.
    Number = 3,
    /// Boolean switch.
    Toggle = 4,
    /// One string from `choices`.
    Choice = 5,
}

impl PluginSettingKind {
    /// Converts from a protocol manifest setting kind.
    #[must_use]
    pub const fn from_protocol(kind: flash_plugin_protocol::manifest::SettingKind) -> Self {
        match kind {
            flash_plugin_protocol::manifest::SettingKind::Text => Self::Text,
            flash_plugin_protocol::manifest::SettingKind::Secret => Self::Secret,
            flash_plugin_protocol::manifest::SettingKind::Number => Self::Number,
            flash_plugin_protocol::manifest::SettingKind::Toggle => Self::Toggle,
            flash_plugin_protocol::manifest::SettingKind::Choice => Self::Choice,
        }
    }
}

/// Setting record flag: the manifest marks this setting required.
pub const PLUGIN_SETTING_FLAG_REQUIRED: u32 = 1;
/// Setting record flag: `config.toml` holds a valid stored value.
pub const PLUGIN_SETTING_FLAG_STORED: u32 = 2;
/// Setting record flag: required, with no valid stored value, default, or provided secret.
pub const PLUGIN_SETTING_FLAG_MISSING: u32 = 4;
/// Setting record flag: `config.toml` holds a value that failed validation (or a plain-text secret).
pub const PLUGIN_SETTING_FLAG_STORED_INVALID: u32 = 8;
/// Setting record flag: the core holds a secret value provided by the app.
pub const PLUGIN_SETTING_FLAG_SECRET_PROVIDED: u32 = 16;

/// One structured part of a plugin review dialog (`FLASH_LIST_KIND_PLUGIN_REVIEW`). Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReviewPart {
    /// Dialog title ("Install …?", "Approve changes to …?", "Update …?").
    Title = 1,
    /// Plugin identifier (`author/name` or `scripts/<slug>`).
    Id = 2,
    /// Plugin version.
    Version = 3,
    /// Plugin author.
    Author = 4,
    /// Plugin description.
    Description = 5,
    /// Plugin keyword.
    Keyword = 6,
    /// Plugin kind description.
    Kind = 7,
    /// Source folder or git URL + commit.
    Source = 8,
    /// File count and byte size summary.
    Size = 9,
    /// Honest plain-language statement of what this kind of plugin can do.
    RunsAs = 10,
    /// One declared network host.
    Network = 11,
    /// One declared folder (local plugins only).
    Folder = 12,
    /// One declared setting.
    Setting = 13,
    /// One script command.
    Script = 14,
    /// Supported OSes summary.
    Platforms = 15,
    /// Warning or informational note.
    Note = 16,
    /// Folder fingerprint (`blake3:<64 hex>`) passed back to `flash_plugin_approve`.
    Hash = 17,
    /// Confirm button label ("Install", "Approve Changes", "Update").
    Confirm = 18,
    /// Menu-bar / tray item declaration.
    MenuBar = 19,
    /// Invoke-time selected text or clipboard input permission.
    Input = 20,
    /// OAuth sign-in declaration ("Signs in to").
    SignIn = 21,
    /// Measured network transfer permission ("Measures").
    Measure = 22,
}

/// Review part flag: newly added compared to the prior approval record.
pub const REVIEW_FLAG_ADDED: u32 = 1;
/// Review part flag: removed compared to the prior approval record.
pub const REVIEW_FLAG_REMOVED: u32 = 2;
/// Review part flag: changed compared to the prior approval record.
pub const REVIEW_FLAG_CHANGED: u32 = 4;
/// Review part flag: warning note (for example a check warning).
pub const REVIEW_FLAG_WARNING: u32 = 8;
