//! Bounded size constants and bitflags re-exported by `crate::abi`.

/// Bitmask for an open window record: the window is minimized to the Dock or taskbar.
pub const OPEN_WINDOW_FLAG_MINIMIZED: u32 = 1;
/// Bitmask for an open window record: the owning app is hidden (macOS).
pub const OPEN_WINDOW_FLAG_APP_HIDDEN: u32 = 2;
/// Bitmask for an open window record: the window can be minimized.
pub const OPEN_WINDOW_FLAG_CAN_MINIMIZE: u32 = 4;
/// Bitmask for an open window record: the window can be closed.
pub const OPEN_WINDOW_FLAG_CAN_CLOSE: u32 = 8;
/// Bitmask for an open window record: the window has a full-screen button (macOS).
pub const OPEN_WINDOW_FLAG_CAN_FULL_SCREEN: u32 = 16;
/// Bitmask for an open window record: the window can be maximized (Windows).
pub const OPEN_WINDOW_FLAG_CAN_MAXIMIZE: u32 = 32;
/// Bitmask for an open window record: the owning app can be hidden (macOS).
pub const OPEN_WINDOW_FLAG_CAN_HIDE_APP: u32 = 64;
/// Bitmask for an open window record: the window is currently in full screen by frame (macOS).
pub const OPEN_WINDOW_FLAG_FULL_SCREEN: u32 = 128;
/// All defined bits of an open window record's `flags`.
pub const OPEN_WINDOW_FLAGS_MASK: u32 = OPEN_WINDOW_FLAG_MINIMIZED
    | OPEN_WINDOW_FLAG_APP_HIDDEN
    | OPEN_WINDOW_FLAG_CAN_MINIMIZE
    | OPEN_WINDOW_FLAG_CAN_CLOSE
    | OPEN_WINDOW_FLAG_CAN_FULL_SCREEN
    | OPEN_WINDOW_FLAG_CAN_MAXIMIZE
    | OPEN_WINDOW_FLAG_CAN_HIDE_APP
    | OPEN_WINDOW_FLAG_FULL_SCREEN;

/// Sentinel parent index for a top-level menu bar item.
pub const MENU_ITEM_NO_PARENT: u32 = 0xFFFF_FFFF;
/// Bitmask for a menu item record: opens a submenu (path step, never emitted as a row).
pub const MENU_ITEM_FLAG_SUBMENU: u32 = 1;
/// Bitmask for a menu item record: currently checked.
pub const MENU_ITEM_FLAG_CHECKED: u32 = 2;
/// Bitmask for a menu item record: disabled when the menu tree was read.
pub const MENU_ITEM_FLAG_DISABLED: u32 = 4;
/// All defined bits of a menu item record's `flags`.
pub const MENU_ITEM_FLAGS_MASK: u32 =
    MENU_ITEM_FLAG_SUBMENU | MENU_ITEM_FLAG_CHECKED | MENU_ITEM_FLAG_DISABLED;

/// Most file-selection records accepted in one feed: bounds one copy when Select All is used in a
/// large folder, and the app refuses larger selections rather than silently acting on a subset.
pub const FILE_SELECTION_MAX_ITEMS: usize = 1000;
/// Bitmask for a file-selection record: the item is a folder.
pub const FILE_SELECTION_FLAG_DIR: u32 = 1;
/// Bitmask for a file-selection record: on macOS, a bundle the file manager shows as one item.
pub const FILE_SELECTION_FLAG_PACKAGE: u32 = 2;
/// Bitmask for a file-selection record: nothing was selected, so this sole record is the window's
/// current folder.
pub const FILE_SELECTION_FLAG_CURRENT_FOLDER: u32 = 4;
/// All defined bits of a file-selection record's `flags`.
pub const FILE_SELECTION_FLAGS_MASK: u32 =
    FILE_SELECTION_FLAG_DIR | FILE_SELECTION_FLAG_PACKAGE | FILE_SELECTION_FLAG_CURRENT_FOLDER;

/// Rows a search returns when the request asks for 0: covers one launcher page with scroll room.
pub const DEFAULT_LIMIT: u32 = 50;
/// Most rows one search may ask for: bounds per-query sink and block allocation.
pub const MAX_LIMIT: u32 = 50;
/// `offset + limit` may not pass this: keeps deep pagination bounded in memory and time.
pub const MAX_WINDOW: u32 = 500;
/// Longest query text in UTF-8 bytes: caps keystroke folding and keeps frizbee out of its greedy path.
pub const MAX_QUERY_BYTES: usize = 1024;
/// Longest query text in a plugin scope whose current reply asked for multiline input: the plugin
/// protocol promises it, and only the plugin gets the bytes past [`MAX_QUERY_BYTES`].
pub const MAX_MULTILINE_QUERY_BYTES: usize =
    flash_plugin_protocol::limits::QUERY_TEXT_MULTILINE_BYTES;
/// Longest string in an app record, in UTF-8 bytes: matches standard path and identifier limits.
pub const MAX_APP_STRING_BYTES: usize = 4096;
/// Most alt names one app record may carry: keeps app key sets compact.
pub const MAX_ALT_NAMES: usize = 32;
/// Longest setting key path (`section.key`) in UTF-8 bytes: setting names are short ASCII identifiers.
pub const MAX_SETTING_KEY_BYTES: usize = 256;
/// Longest setting value fragment in UTF-8 bytes: prevents oversized config writes through the API.
pub const MAX_SETTING_VALUE_BYTES: usize = 64 * 1024;
