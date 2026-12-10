//! C-compatible types for M3 plugin system capabilities (`FLASH_CONFIG_FLAG2_PLUGIN_CORE_CAPS`),
//! asynchronous Core -> App -> Core OS RPC (`FLASH_EVENT_KIND_PLUGIN_HOST_CALL`), and live plugin
//! environment updates (`flash_plugin_env_set`).

use super::FlashStr;

/// Operation code carried by `FlashPluginHostCallEvent` (`FLASH_EVENT_KIND_PLUGIN_HOST_CALL`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashPluginHostOp {
    /// Read frontmost application info (`context.frontApp`).
    FrontApp = 1,
    /// Read active browser tab (`context.frontTab`).
    FrontTab = 2,
    /// Read Finder / File Explorer selected file paths (`context.fileSelection`).
    FileSelection = 3,
    /// Export current clipboard image to a temp PNG path (`context.clipboardImage`).
    ClipboardImage = 4,
    /// List open tabs across allowed browsers (`browsers.tabs`).
    BrowserTabs = 5,
    /// Search bookmarks across allowed browsers (`browsers.bookmarks`).
    BrowserBookmarks = 6,
    /// List open desktop windows (`windows.list`).
    WindowsList = 7,
    /// Move/resize a window (`windows.place`).
    WindowsPlace = 8,
    /// Focus a window (`windows.focus`).
    WindowsFocus = 9,
    /// Read currently playing media info (`nowPlaying.get`).
    NowPlayingGet = 10,
    /// Send a media playback command (`nowPlaying.command`).
    NowPlayingCommand = 11,
    /// List audio input/output devices (`audio.list`).
    AudioList = 12,
    /// Switch default audio device (`audio.set`).
    AudioSet = 13,
    /// Show OS file picker (`files.pick`).
    FilesPick = 14,
    /// Move a verified host path to Trash / Recycle Bin (`files.trash`).
    FilesTrash = 15,
    /// Open a verified target path or URL in a specific app (`apps.openWith`).
    AppsOpenWith = 16,
    /// Show a local desktop notification (`notify.send`).
    NotifySend = 17,
    /// List OS reminders (`reminders.list`).
    RemindersList = 18,
    /// Create an OS reminder (`reminders.create`).
    RemindersCreate = 19,
    /// Search OS contacts (`contacts.search`).
    ContactsSearch = 20,
    /// Translate text via OS translation / lookup service (`util.translate`).
    Translate = 21,
    /// Look up word definition via OS dictionary (`util.define`).
    DefineWord = 22,
}

const _: () =
    assert!(FlashPluginHostOp::FrontApp as u32 == flash_core::abi::PluginHostOp::FrontApp as u32);
const _: () = assert!(
    FlashPluginHostOp::DefineWord as u32 == flash_core::abi::PluginHostOp::DefineWord as u32
);

/// Reply status passed by the app to `flash_plugin_host_reply`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashPluginHostReplyStatus {
    /// Succeeded; `payload` holds UTF-8 JSON result.
    Ok = 0,
    /// Denied by OS permission or policy.
    Denied = 1,
    /// Target or OS service unavailable / not found.
    Unavailable = 2,
    /// Cancelled (for example user dismissed picker or shutdown).
    Cancelled = 3,
    /// Internal OS/app error.
    Error = 4,
}

const _: () = assert!(
    FlashPluginHostReplyStatus::Ok as u32 == flash_core::abi::PluginHostReplyStatus::Ok as u32
);
const _: () = assert!(
    FlashPluginHostReplyStatus::Error as u32
        == flash_core::abi::PluginHostReplyStatus::Error as u32
);

/// Borrowed payload for `FLASH_EVENT_KIND_PLUGIN_HOST_CALL`, 48 bytes, align 8.
/// Valid for the event callback only; the app copies needed strings before returning.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashPluginHostCallEvent {
    /// `sizeof(FlashPluginHostCallEvent)` (`48`).
    pub struct_size: u32,
    /// A `FlashPluginHostOp` value.
    pub op_kind: u32,
    /// Unique request id to pass back to `flash_plugin_host_reply`.
    pub req_id: u64,
    /// Calling plugin id (`author/name`), UTF-8, borrowed for the callback only.
    pub plugin_id: FlashStr,
    /// UTF-8 JSON arguments (`"{}"` when empty), borrowed for the callback only.
    pub payload: FlashStr,
}

const _: () = assert!(std::mem::size_of::<FlashPluginHostCallEvent>() == 48);
const _: () = assert!(std::mem::align_of::<FlashPluginHostCallEvent>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashPluginHostCallEvent, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashPluginHostCallEvent, op_kind) == 4);
const _: () = assert!(std::mem::offset_of!(FlashPluginHostCallEvent, req_id) == 8);
const _: () = assert!(std::mem::offset_of!(FlashPluginHostCallEvent, plugin_id) == 16);
const _: () = assert!(std::mem::offset_of!(FlashPluginHostCallEvent, payload) == 32);

/// Host environment snapshot passed to `flash_plugin_env_set`, 72 bytes, align 8.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashPluginEnv {
    /// `sizeof(FlashPluginEnv)` (`72`).
    pub struct_size: u32,
    /// Reserved for future use; must be `0`.
    pub reserved: u32,
    /// Active UI theme (`"dark"` or `"light"`).
    pub theme: FlashStr,
    /// Active BCP-47 locale tag (for example `"en-US"`).
    pub locale: FlashStr,
    /// Active IANA timezone identifier (for example `"Europe/Istanbul"`).
    pub timezone: FlashStr,
    /// Active clock hour cycle (`"12h"` or `"24h"`).
    pub hour_cycle: FlashStr,
}

const _: () = assert!(std::mem::size_of::<FlashPluginEnv>() == 72);
const _: () = assert!(std::mem::align_of::<FlashPluginEnv>() == 8);
const _: () = assert!(std::mem::offset_of!(FlashPluginEnv, struct_size) == 0);
const _: () = assert!(std::mem::offset_of!(FlashPluginEnv, reserved) == 4);
const _: () = assert!(std::mem::offset_of!(FlashPluginEnv, theme) == 8);
const _: () = assert!(std::mem::offset_of!(FlashPluginEnv, locale) == 24);
const _: () = assert!(std::mem::offset_of!(FlashPluginEnv, timezone) == 40);
const _: () = assert!(std::mem::offset_of!(FlashPluginEnv, hour_cycle) == 56);
