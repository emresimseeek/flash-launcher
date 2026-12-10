//! C-compatible types for front-app and file-selection feeds.

use crate::types::FlashStr;

/// Most file-selection records accepted in one `flash_file_selection_set` feed.
pub const FLASH_FILE_SELECTION_MAX_ITEMS: usize = 1000;
/// `FlashFileSelectionRecord.flags` bit: the item is a folder.
pub const FLASH_FILE_SELECTION_FLAG_DIR: u32 = 1;
/// `FlashFileSelectionRecord.flags` bit: macOS, a bundle the file manager shows as one item.
pub const FLASH_FILE_SELECTION_FLAG_PACKAGE: u32 = 2;
/// `FlashFileSelectionRecord.flags` bit: nothing was selected, so this sole record is the window's
/// current folder.
pub const FLASH_FILE_SELECTION_FLAG_CURRENT_FOLDER: u32 = 4;

/// One selected file or folder fed to `flash_file_selection_set`, 24 bytes, align 8; readers
/// stride by `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashFileSelectionRecord {
    /// Absolute path in the OS spelling, UTF-8, 1..=4096 bytes, no NUL.
    pub path: FlashStr,
    /// `FLASH_FILE_SELECTION_FLAG_*` bits, followed by 4 bytes of trailing padding.
    pub flags: u32,
}

const _: () = assert!(std::mem::size_of::<FlashFileSelectionRecord>() == 24);
const _: () = assert!(std::mem::align_of::<FlashFileSelectionRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashFileSelectionRecord, path) == 0);
const _: () = assert!(std::mem::offset_of!(FlashFileSelectionRecord, flags) == 16);

const _: () = assert!(FLASH_FILE_SELECTION_MAX_ITEMS == flash_core::abi::FILE_SELECTION_MAX_ITEMS);
const _: () = assert!(FLASH_FILE_SELECTION_FLAG_DIR == flash_core::abi::FILE_SELECTION_FLAG_DIR);
const _: () =
    assert!(FLASH_FILE_SELECTION_FLAG_PACKAGE == flash_core::abi::FILE_SELECTION_FLAG_PACKAGE);
const _: () = assert!(
    FLASH_FILE_SELECTION_FLAG_CURRENT_FOLDER == flash_core::abi::FILE_SELECTION_FLAG_CURRENT_FOLDER
);

/// Longest URL a browser tab record may hold in UTF-8 bytes.
pub const FLASH_TAB_URL_MAX_BYTES: usize = 65_536;
/// `FlashTabRecord.flags` bit: the tab's browser has a reading list Flash can add to.
pub const FLASH_TAB_FLAG_CAN_READING_LIST: u32 = 1;

/// Active browser tab fed to `flash_front_tab_set`, 56 bytes, align 8; readers stride by
/// `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashTabRecord {
    /// Tab title, UTF-8, 0..=4096 bytes, no NUL; may be empty.
    pub title: FlashStr,
    /// Tab URL, UTF-8, 1..=`FLASH_TAB_URL_MAX_BYTES` bytes, no NUL.
    pub url: FlashStr,
    /// Browser icon key (bundle identifier on macOS), UTF-8, 0..=4096 bytes; may be empty.
    pub icon_key: FlashStr,
    /// `FLASH_TAB_FLAG_*` bits, followed by 4 bytes of trailing padding.
    pub flags: u32,
}

const _: () = assert!(std::mem::size_of::<FlashTabRecord>() == 56);
const _: () = assert!(std::mem::align_of::<FlashTabRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashTabRecord, title) == 0);
const _: () = assert!(std::mem::offset_of!(FlashTabRecord, url) == 16);
const _: () = assert!(std::mem::offset_of!(FlashTabRecord, icon_key) == 32);
const _: () = assert!(std::mem::offset_of!(FlashTabRecord, flags) == 48);

const _: () = assert!(FLASH_TAB_URL_MAX_BYTES == flash_core::abi::TAB_URL_MAX_BYTES);
const _: () =
    assert!(FLASH_TAB_FLAG_CAN_READING_LIST == flash_core::abi::TAB_FLAG_CAN_READING_LIST);

/// Most track records accepted in one `flash_now_playing_set` feed.
pub const FLASH_NOW_PLAYING_MAX_TRACKS: usize = 16;
/// `FlashTrackRecord.flags` bit: playing now; clear means paused.
pub const FLASH_TRACK_FLAG_PLAYING: u32 = 1;
/// `FlashTrackRecord.flags` bit: the player can mark the track as a favorite.
pub const FLASH_TRACK_FLAG_CAN_FAVORITE: u32 = 2;
/// `FlashTrackRecord.flags` bit: the track is currently marked as a favorite.
pub const FLASH_TRACK_FLAG_FAVORITED: u32 = 4;

/// One playing or paused track fed to `flash_now_playing_set`, 104 bytes, align 8; readers stride
/// by `record_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashTrackRecord {
    /// App-owned player handle: 1..=32 ASCII bytes of `[a-z0-9.]`, unique within a feed.
    pub token: FlashStr,
    /// Track title, UTF-8, 0..=4096 bytes, no NUL; empty displays as `"Unknown Track"`.
    pub title: FlashStr,
    /// Artist name, UTF-8, 0..=4096 bytes, no NUL; may be empty.
    pub artist: FlashStr,
    /// Album name, UTF-8, 0..=4096 bytes, no NUL; may be empty.
    pub album: FlashStr,
    /// Player display name (e.g. `"Music"`, `"Spotify"`), UTF-8, 1..=4096 bytes, no NUL.
    pub app_name: FlashStr,
    /// Player icon key (bundle identifier on macOS, AUMID on Windows), UTF-8, 0..=4096 bytes.
    pub icon_key: FlashStr,
    /// `FLASH_TRACK_FLAG_*` bits, followed by 4 bytes of trailing padding.
    pub flags: u32,
}

const _: () = assert!(std::mem::size_of::<FlashTrackRecord>() == 104);
const _: () = assert!(std::mem::align_of::<FlashTrackRecord>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashTrackRecord, token) == 0);
const _: () = assert!(std::mem::offset_of!(FlashTrackRecord, title) == 16);
const _: () = assert!(std::mem::offset_of!(FlashTrackRecord, artist) == 32);
const _: () = assert!(std::mem::offset_of!(FlashTrackRecord, album) == 48);
const _: () = assert!(std::mem::offset_of!(FlashTrackRecord, app_name) == 64);
const _: () = assert!(std::mem::offset_of!(FlashTrackRecord, icon_key) == 80);
const _: () = assert!(std::mem::offset_of!(FlashTrackRecord, flags) == 96);

const _: () = assert!(FLASH_NOW_PLAYING_MAX_TRACKS == flash_core::abi::NOW_PLAYING_MAX_TRACKS);
const _: () = assert!(FLASH_TRACK_FLAG_PLAYING == flash_core::abi::TRACK_FLAG_PLAYING);
const _: () = assert!(FLASH_TRACK_FLAG_CAN_FAVORITE == flash_core::abi::TRACK_FLAG_CAN_FAVORITE);
const _: () = assert!(FLASH_TRACK_FLAG_FAVORITED == flash_core::abi::TRACK_FLAG_FAVORITED);
