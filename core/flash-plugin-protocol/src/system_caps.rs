//! Protocol v1 environment snapshot (`ctx.env`) and system / desktop capability payloads.
//!
//! Pure serializable data types shared between the host, capability server, schema generator, and
//! TypeScript SDK. No I/O and no threads live here.

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Least-privilege desktop & system capability permissions (`permissions.system`). Read and write
/// scopes are separated so plugins request only what they need.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub enum SystemPermission {
    /// List installed apps (`apps.list`) and, for local plugins only, open targets with an app during an action (`apps.openWith`).
    #[serde(rename = "apps")]
    Apps,
    /// Search Flash's indexed file metadata (`files.search`, never reads file contents).
    #[serde(rename = "fileIndex")]
    FileIndex,
    /// Read non-concealed clipboard history (`clipboard.history`) and clipboard image handles (`context.clipboardImage`).
    #[serde(rename = "clipboard")]
    Clipboard,
    /// Read the frontmost application (`context.frontApp`).
    #[serde(rename = "frontApp")]
    FrontApp,
    /// Read the active browser tab (`context.frontTab`).
    #[serde(rename = "frontTab")]
    FrontTab,
    /// Read selected files in Finder / Explorer as read-only `sel:N` handles (`context.fileSelection`).
    #[serde(rename = "fileSelection")]
    FileSelection,
    /// Read open browser tabs (`browsers.tabs`) and bookmarks (`browsers.bookmarks`).
    #[serde(rename = "browsers")]
    Browsers,
    /// List open desktop windows (`windows.list`).
    #[serde(rename = "windows")]
    Windows,
    /// Move or focus windows during an interactive action (`windows.place`, `windows.focus`).
    #[serde(rename = "windows:write")]
    WindowsWrite,
    /// List audio input/output devices (`audio.list`).
    #[serde(rename = "audio")]
    Audio,
    /// Switch the default audio device during an interactive action (`audio.set`).
    #[serde(rename = "audio:write")]
    AudioWrite,
    /// Read currently playing media metadata (`nowPlaying.get`).
    #[serde(rename = "nowPlaying")]
    NowPlaying,
    /// Control media playback during an interactive action (`nowPlaying.command`).
    #[serde(rename = "nowPlaying:write")]
    NowPlayingWrite,
    /// Open an OS file picker during an interactive action (`files.pick`).
    #[serde(rename = "filePicker")]
    FilePicker,
    /// Move handle-backed files (`sel:N`, `pick:N`, plugin files) to Trash during an action (`files.trash`).
    #[serde(rename = "trash")]
    Trash,
    /// Post rate-limited desktop notifications (max 3/min) (`notify.send`).
    #[serde(rename = "notify")]
    Notify,
}

impl SystemPermission {
    /// Canonical wire string for this permission.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Apps => "apps",
            Self::FileIndex => "fileIndex",
            Self::Clipboard => "clipboard",
            Self::FrontApp => "frontApp",
            Self::FrontTab => "frontTab",
            Self::FileSelection => "fileSelection",
            Self::Browsers => "browsers",
            Self::Windows => "windows",
            Self::WindowsWrite => "windows:write",
            Self::Audio => "audio",
            Self::AudioWrite => "audio:write",
            Self::NowPlaying => "nowPlaying",
            Self::NowPlayingWrite => "nowPlaying:write",
            Self::FilePicker => "filePicker",
            Self::Trash => "trash",
            Self::Notify => "notify",
        }
    }

    /// True for sensitive read or mutating permissions highlighted with a warning in review UI.
    #[must_use]
    pub const fn is_warning(self) -> bool {
        matches!(
            self,
            Self::FileIndex
                | Self::Clipboard
                | Self::FileSelection
                | Self::Browsers
                | Self::WindowsWrite
                | Self::AudioWrite
                | Self::NowPlayingWrite
                | Self::Trash
        )
    }
}

/// Live host environment snapshot delivered in `start.env` and `envChanged` notifications.
/// Requires no manifest permission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EnvInfo {
    /// Active UI theme (`"dark"` or `"light"`).
    pub theme: String,
    /// Active BCP-47 locale tag (for example `"en-US"` or `"tr-TR"`).
    pub locale: String,
    /// Active IANA timezone identifier (for example `"Europe/Istanbul"` or `"UTC"`).
    pub timezone: String,
    /// Active clock hour cycle (`"12h"` or `"24h"`).
    pub hour_cycle: String,
}

impl Default for EnvInfo {
    fn default() -> Self {
        Self {
            theme: "dark".to_owned(),
            locale: "en-US".to_owned(),
            timezone: "UTC".to_owned(),
            hour_cycle: "24h".to_owned(),
        }
    }
}

/// One installed application returned by `apps.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    /// Stable app identifier (bundle id on macOS, AUMID on Windows).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Launch target (app bundle path on macOS, AUMID on Windows).
    pub path: String,
}

/// `apps.list` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AppsListResult {
    /// Installed applications known to Flash.
    #[serde(default)]
    pub apps: Vec<AppInfo>,
}

/// `apps.openWith` params (interactive action required).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AppsOpenWithParams {
    /// Target handle (`sel:<n>`, `pick:<n>`, plugin file path) or `https://` URL.
    pub target: String,
    /// Stable application identifier from `apps.list`.
    pub app_id: String,
}

/// `files.search` params (metadata-only index query).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FilesSearchParams {
    /// Search query text (at most 256 bytes).
    #[serde(default)]
    pub query: String,
    /// Maximum number of results (1..=100, default 25).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// One indexed file or folder entry returned by `files.search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct IndexedFileInfo {
    /// File or folder name.
    pub name: String,
    /// Full path (only exposed when permitted; never reads file contents).
    pub path: String,
    /// `"file"` or `"dir"`.
    pub kind: String,
    /// Byte size (0 for folders).
    pub size_bytes: u64,
    /// Last modification timestamp in Unix milliseconds.
    pub modified_ms: i64,
}

/// `files.search` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FilesSearchResult {
    /// Matching non-hidden, non-blocked indexed entries.
    #[serde(default)]
    pub files: Vec<IndexedFileInfo>,
}

/// One temporary read-only file handle (`sel:1..N`, `pick:1..N`, `clip:<id>`, `clip:img`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FileHandleInfo {
    /// Read-only capability reference passed to `ctx.files.read(ref)` or `ctx.upload`.
    #[serde(rename = "ref")]
    pub ref_id: String,
    /// File display name (basename only).
    pub name: String,
    /// Regular file size in bytes.
    pub size_bytes: u64,
    /// Optional detected MIME type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// Optional absolute path (provided on Local channel only; omitted for Box plugins).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// `files.pick` params (interactive OS file picker).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FilesPickParams {
    /// Allow selecting multiple files (capped at 16).
    #[serde(default)]
    pub multiple: bool,
    /// Allow selecting directories (Local channel only).
    #[serde(default)]
    pub directories: bool,
    /// Optional lowercase file extension filters without leading dot (e.g. `["png", "pdf"]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extensions: Vec<String>,
    /// Optional picker title / prompt (at most 128 bytes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
}

/// `files.pick` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FilesPickResult {
    /// True when the user dismissed the picker without selecting files.
    #[serde(default)]
    pub cancelled: bool,
    /// Selected read-only file handles (`pick:1..N`).
    #[serde(default)]
    pub files: Vec<FileHandleInfo>,
}

/// `files.trash` params (moves a handle-backed file to the OS Trash / Recycle Bin).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FilesTrashParams {
    /// Handle reference (`sel:<n>`, `pick:<n>`, or relative plugin data path).
    #[serde(rename = "ref")]
    pub ref_id: String,
}

/// `clipboard.history` params.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ClipboardHistoryParams {
    /// Optional substring search query (at most 256 bytes).
    #[serde(default)]
    pub query: String,
    /// Maximum number of entries (1..=50, default 20).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// One clipboard history entry returned by `clipboard.history`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ClipItemInfo {
    /// Stable hex hash identifier of the clip.
    pub id: String,
    /// Entry kind (`"text"`, `"link"`, `"image"`, `"files"`, `"color"`).
    pub kind: String,
    /// Single-line title or preview.
    pub title: String,
    /// Optional plain-text content (at most 4 KiB).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// True when pinned by the user.
    #[serde(default)]
    pub pinned: bool,
    /// Last used Unix timestamp in milliseconds.
    pub last_used_ms: i64,
    /// Optional read-only image handle (`clip:<id>`) for image clips.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_ref: Option<String>,
}

/// `clipboard.history` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ClipboardHistoryResult {
    /// Recent non-concealed clipboard entries, newest first.
    #[serde(default)]
    pub items: Vec<ClipItemInfo>,
}

/// Active frontmost application info returned by `context.frontApp`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FrontAppInfo {
    /// Bundle id on macOS or AUMID/executable id on Windows.
    pub id: String,
    /// Localized display name.
    pub name: String,
    /// OS process identifier.
    pub pid: u32,
}

/// `context.frontApp` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FrontAppResult {
    /// Frontmost application prior to Flash opening, or `null` when unavailable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<FrontAppInfo>,
}

/// One browser tab returned by `context.frontTab` or `browsers.tabs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BrowserTabInfo {
    /// Stable tab identifier within the browser session.
    pub id: String,
    /// Page title.
    pub title: String,
    /// Page URL.
    pub url: String,
    /// Browser display name or id.
    pub browser: String,
    /// True when this tab is currently active in its window.
    #[serde(default)]
    pub active: bool,
}

/// `context.frontTab` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FrontTabResult {
    /// Active browser tab, or `null` when the front app is not a supported browser.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<BrowserTabInfo>,
}

/// `context.fileSelection` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FileSelectionResult {
    /// Read-only handles (`sel:1..N`) for the files currently selected in Finder / Explorer.
    #[serde(default)]
    pub files: Vec<FileHandleInfo>,
}

/// `context.clipboardImage` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ClipboardImageResult {
    /// Read-only handle (`clip:img`) when the clipboard currently holds an image, else `null`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<FileHandleInfo>,
}

/// `browsers.tabs` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BrowserTabsResult {
    /// Open tabs across allowed browsers.
    #[serde(default)]
    pub tabs: Vec<BrowserTabInfo>,
}

/// `browsers.bookmarks` params.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BrowserBookmarksParams {
    /// Optional search query (at most 256 bytes).
    #[serde(default)]
    pub query: String,
    /// Maximum number of bookmarks (1..=100, default 50).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// One browser bookmark entry returned by `browsers.bookmarks`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BrowserBookmarkInfo {
    /// Bookmark title.
    pub title: String,
    /// Bookmark URL.
    pub url: String,
    /// Optional folder path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Source browser name.
    pub browser: String,
}

/// `browsers.bookmarks` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BrowserBookmarksResult {
    /// Matching browser bookmarks.
    #[serde(default)]
    pub bookmarks: Vec<BrowserBookmarkInfo>,
}

/// One desktop window returned by `windows.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    /// Opaque OS window identifier.
    pub id: String,
    /// Window title.
    pub title: String,
    /// Owning application name.
    pub app_name: String,
    /// Owning application identifier.
    pub app_id: String,
    /// Owning OS process id.
    pub pid: u32,
    /// True when currently focused.
    #[serde(default)]
    pub focused: bool,
    /// True when minimized.
    #[serde(default)]
    pub minimized: bool,
}

/// `windows.list` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WindowsListResult {
    /// Open windows visible to Flash.
    #[serde(default)]
    pub windows: Vec<WindowInfo>,
}

/// `windows.place` params (interactive action required).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WindowPlaceParams {
    /// Opaque window id from `windows.list`.
    pub id: String,
    /// Named placement (`"leftHalf"`, `"rightHalf"`, `"topHalf"`, `"bottomHalf"`, `"maximize"`,
    /// `"center"`, `"firstThird"`, `"centerThird"`, `"lastThird"`).
    pub placement: String,
}

/// `windows.focus` params (interactive action required).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WindowFocusParams {
    /// Opaque window id from `windows.list`.
    pub id: String,
}

/// Currently playing media state returned by `nowPlaying.get`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NowPlayingInfo {
    /// Track title.
    pub title: String,
    /// Artist name.
    #[serde(default)]
    pub artist: String,
    /// Album name.
    #[serde(default)]
    pub album: String,
    /// Media player app name.
    #[serde(default)]
    pub app_name: String,
    /// True when actively playing (false when paused).
    #[serde(default)]
    pub is_playing: bool,
    /// Optional track duration in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_sec: Option<f64>,
    /// Optional playback position in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_sec: Option<f64>,
}

/// `nowPlaying.get` result.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NowPlayingResult {
    /// Active media session, or `null` when nothing is playing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playing: Option<NowPlayingInfo>,
}

/// `nowPlaying.command` params (interactive action required).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NowPlayingCommandParams {
    /// Media control command (`"playPause"`, `"next"`, `"previous"`).
    pub command: String,
}

/// One audio input or output device returned by `audio.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    /// Opaque OS audio device id.
    pub id: String,
    /// Human-readable device name.
    pub name: String,
    /// `"output"` or `"input"`.
    pub kind: String,
    /// True when currently the default device for its kind.
    #[serde(default)]
    pub is_default: bool,
}

/// `audio.list` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AudioListResult {
    /// Available audio input and output devices.
    #[serde(default)]
    pub devices: Vec<AudioDeviceInfo>,
}

/// `audio.set` params (interactive action required).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AudioSetParams {
    /// Opaque device id from `audio.list`.
    pub id: String,
    /// `"output"` or `"input"`.
    pub kind: String,
}

/// `notify.send` params (rate-limited to 3 per minute per plugin).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NotifySendParams {
    /// Notification title (1-128 UTF-8 bytes).
    pub title: String,
    /// Optional notification body (0-512 UTF-8 bytes).
    #[serde(default)]
    pub body: String,
}
