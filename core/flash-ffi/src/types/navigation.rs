//! C-compatible types for navigation feeds (Switch Windows and Search Menu Items).

use crate::types::FlashStr;

/// `FlashOpenWindowRecord.flags` bit: the window is minimized to the Dock or taskbar.
pub const FLASH_OPEN_WINDOW_FLAG_MINIMIZED: u32 = 1;
/// `FlashOpenWindowRecord.flags` bit: macOS, the owning app is hidden.
pub const FLASH_OPEN_WINDOW_FLAG_APP_HIDDEN: u32 = 2;
/// `FlashOpenWindowRecord.flags` bit: the window can be minimized.
pub const FLASH_OPEN_WINDOW_FLAG_CAN_MINIMIZE: u32 = 4;
/// `FlashOpenWindowRecord.flags` bit: the window can be closed.
pub const FLASH_OPEN_WINDOW_FLAG_CAN_CLOSE: u32 = 8;
/// `FlashOpenWindowRecord.flags` bit: macOS, the window has a full-screen button.
pub const FLASH_OPEN_WINDOW_FLAG_CAN_FULL_SCREEN: u32 = 16;
/// `FlashOpenWindowRecord.flags` bit: Windows, the window can be maximized.
pub const FLASH_OPEN_WINDOW_FLAG_CAN_MAXIMIZE: u32 = 32;
/// `FlashOpenWindowRecord.flags` bit: macOS, the owning app can be hidden.
pub const FLASH_OPEN_WINDOW_FLAG_CAN_HIDE_APP: u32 = 64;
/// `FlashOpenWindowRecord.flags` bit: macOS, in full screen by frame (best effort).
pub const FLASH_OPEN_WINDOW_FLAG_FULL_SCREEN: u32 = 128;

/// One open window fed to `flash_open_windows_set`, 72 bytes, align 8; readers stride by
/// `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashOpenWindowRecord {
    /// Opaque handle assigned by the app: 1-32 ASCII bytes of `[a-z0-9.]`, unique in one feed.
    pub token: FlashStr,
    /// Window title, UTF-8; may be empty (the row then displays `app_name`).
    pub title: FlashStr,
    /// Owning application's display name, non-empty UTF-8.
    pub app_name: FlashStr,
    /// Owning application's icon key (bundle id on macOS), UTF-8; may be empty.
    pub icon_key: FlashStr,
    /// `FLASH_OPEN_WINDOW_FLAG_*` bits, followed by 4 bytes of trailing padding.
    pub flags: u32,
}

const _: () = assert!(std::mem::size_of::<FlashOpenWindowRecord>() == 72);
const _: () = assert!(std::mem::align_of::<FlashOpenWindowRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashOpenWindowRecord, token) == 0);
const _: () = assert!(std::mem::offset_of!(FlashOpenWindowRecord, title) == 16);
const _: () = assert!(std::mem::offset_of!(FlashOpenWindowRecord, app_name) == 32);
const _: () = assert!(std::mem::offset_of!(FlashOpenWindowRecord, icon_key) == 48);
const _: () = assert!(std::mem::offset_of!(FlashOpenWindowRecord, flags) == 64);

const _: () =
    assert!(FLASH_OPEN_WINDOW_FLAG_MINIMIZED == flash_core::abi::OPEN_WINDOW_FLAG_MINIMIZED);
const _: () =
    assert!(FLASH_OPEN_WINDOW_FLAG_APP_HIDDEN == flash_core::abi::OPEN_WINDOW_FLAG_APP_HIDDEN);
const _: () =
    assert!(FLASH_OPEN_WINDOW_FLAG_CAN_MINIMIZE == flash_core::abi::OPEN_WINDOW_FLAG_CAN_MINIMIZE);
const _: () =
    assert!(FLASH_OPEN_WINDOW_FLAG_CAN_CLOSE == flash_core::abi::OPEN_WINDOW_FLAG_CAN_CLOSE);
const _: () = assert!(
    FLASH_OPEN_WINDOW_FLAG_CAN_FULL_SCREEN == flash_core::abi::OPEN_WINDOW_FLAG_CAN_FULL_SCREEN
);
const _: () =
    assert!(FLASH_OPEN_WINDOW_FLAG_CAN_MAXIMIZE == flash_core::abi::OPEN_WINDOW_FLAG_CAN_MAXIMIZE);
const _: () =
    assert!(FLASH_OPEN_WINDOW_FLAG_CAN_HIDE_APP == flash_core::abi::OPEN_WINDOW_FLAG_CAN_HIDE_APP);
const _: () =
    assert!(FLASH_OPEN_WINDOW_FLAG_FULL_SCREEN == flash_core::abi::OPEN_WINDOW_FLAG_FULL_SCREEN);

/// Sentinel parent index for a top-level menu bar item in `FlashMenuItemRecord.parent`.
pub const FLASH_MENU_ITEM_NO_PARENT: u32 = 0xFFFF_FFFF;
/// `FlashMenuItemRecord.flags` bit: opens a submenu (path step, never emitted as a row).
pub const FLASH_MENU_ITEM_FLAG_SUBMENU: u32 = 1;
/// `FlashMenuItemRecord.flags` bit: shows a check mark.
pub const FLASH_MENU_ITEM_FLAG_CHECKED: u32 = 2;
/// `FlashMenuItemRecord.flags` bit: not enabled when the menus were read.
pub const FLASH_MENU_ITEM_FLAG_DISABLED: u32 = 4;

/// One menu item or submenu node fed to `flash_menu_items_set`, 56 bytes, align 8; readers stride
/// by `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashMenuItemRecord {
    /// Opaque handle assigned by the app: 1-32 ASCII bytes of `[a-z0-9.]`, unique in one feed.
    pub token: FlashStr,
    /// Non-empty menu item title, UTF-8.
    pub title: FlashStr,
    /// Display shortcut text (for example `"⇧⌘N"`), UTF-8; may be empty.
    pub shortcut: FlashStr,
    /// Index of an earlier `SUBMENU` record, or `FLASH_MENU_ITEM_NO_PARENT` for a top-level menu.
    pub parent: u32,
    /// `FLASH_MENU_ITEM_FLAG_*` bits.
    pub flags: u32,
}

const _: () = assert!(std::mem::size_of::<FlashMenuItemRecord>() == 56);
const _: () = assert!(std::mem::align_of::<FlashMenuItemRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashMenuItemRecord, token) == 0);
const _: () = assert!(std::mem::offset_of!(FlashMenuItemRecord, title) == 16);
const _: () = assert!(std::mem::offset_of!(FlashMenuItemRecord, shortcut) == 32);
const _: () = assert!(std::mem::offset_of!(FlashMenuItemRecord, parent) == 48);
const _: () = assert!(std::mem::offset_of!(FlashMenuItemRecord, flags) == 52);

const _: () = assert!(FLASH_MENU_ITEM_NO_PARENT == flash_core::abi::MENU_ITEM_NO_PARENT);
const _: () = assert!(FLASH_MENU_ITEM_FLAG_SUBMENU == flash_core::abi::MENU_ITEM_FLAG_SUBMENU);
const _: () = assert!(FLASH_MENU_ITEM_FLAG_CHECKED == flash_core::abi::MENU_ITEM_FLAG_CHECKED);
const _: () = assert!(FLASH_MENU_ITEM_FLAG_DISABLED == flash_core::abi::MENU_ITEM_FLAG_DISABLED);
