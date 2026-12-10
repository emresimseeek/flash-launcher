//! Capability requests and replies spoken over protocol 1.1.
//!
//! A plugin sends capability requests with a string id `"c<n>"` (n from 1 to `MAX_ID`).
//! Storage, cache and files are served on both local and box channels; `net.fetch` is box-only
//! and `apps.openWith` is local-only.

use std::fmt;

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::de;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::data_caps::DataPermission;
use crate::limits::MAX_ID;
use crate::manifest::SystemPermission;
use crate::message::{ErrorObject, JsonRpc};

/// A plugin-originated capability request id, `"c<n>"`, with n from 1 to `MAX_ID`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CapId(pub u64);

impl fmt::Display for CapId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "c{}", self.0)
    }
}

impl CapId {
    /// Parses `"c<n>"` with n from 1 to `MAX_ID` and no leading zeros.
    #[must_use]
    pub fn parse(text: &str) -> Option<CapId> {
        let digits = text.strip_prefix('c')?;
        if digits.is_empty()
            || digits.starts_with('0')
            || !digits.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let n: u64 = digits.parse().ok()?;
        (n <= MAX_ID).then_some(CapId(n))
    }
}

impl Serialize for CapId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for CapId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<CapId, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        CapId::parse(&text).ok_or_else(|| de::Error::custom("a capability id is \"c<n>\""))
    }
}

#[cfg(feature = "schema")]
impl JsonSchema for CapId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "CapId".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "string", "pattern": "^c[1-9][0-9]*$" })
    }
}

/// Which channel a plugin speaks on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelKind {
    /// A local process plugin (Node or native executable).
    Local,
    /// A sandboxed WebAssembly box plugin (`flash-box`).
    Box,
}

/// The capability methods a plugin may request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub enum CapMethod {
    /// HTTPS request to a declared host (box channel only).
    #[serde(rename = "net.fetch")]
    NetFetch,
    /// Read one durable storage value.
    #[serde(rename = "storage.get")]
    StorageGet,
    /// Write one durable storage value.
    #[serde(rename = "storage.set")]
    StorageSet,
    /// Delete one durable storage key.
    #[serde(rename = "storage.delete")]
    StorageDelete,
    /// List all durable storage keys.
    #[serde(rename = "storage.keys")]
    StorageKeys,
    /// Read one evictable cache value.
    #[serde(rename = "cache.get")]
    CacheGet,
    /// Write one evictable cache value.
    #[serde(rename = "cache.set")]
    CacheSet,
    /// Delete one evictable cache key.
    #[serde(rename = "cache.delete")]
    CacheDelete,
    /// Clear the evictable cache.
    #[serde(rename = "cache.clear")]
    CacheClear,
    /// Read a file inside the plugin's own folder.
    #[serde(rename = "files.read")]
    FilesRead,
    /// Write or append a file inside the plugin's own folder.
    #[serde(rename = "files.write")]
    FilesWrite,
    /// Delete a file inside the plugin's own folder.
    #[serde(rename = "files.delete")]
    FilesDelete,
    /// List entries in a directory inside the plugin's own folder.
    #[serde(rename = "files.list")]
    FilesList,
    /// Read the plugin's current OAuth access token (both local and box channels).
    #[serde(rename = "auth.token")]
    AuthToken,
    /// Measured HTTPS transfer (`net.transfer`), requiring `permissions.measure: true`.
    #[serde(rename = "net.transfer")]
    NetTransfer,
    /// List installed apps (`permissions.system: ["apps"]`).
    #[serde(rename = "apps.list")]
    AppsList,
    /// Open a handle or URL in a specific app (`permissions.system: ["apps"]`, interactive).
    #[serde(rename = "apps.openWith")]
    AppsOpenWith,
    /// Search Flash's indexed file metadata (`permissions.system: ["fileIndex"]`).
    #[serde(rename = "files.search")]
    FilesSearch,
    /// Open an OS file picker (`permissions.system: ["filePicker"]`, interactive).
    #[serde(rename = "files.pick")]
    FilesPick,
    /// Move a handle-backed file to Trash (`permissions.system: ["trash"]`, interactive).
    #[serde(rename = "files.trash")]
    FilesTrash,
    /// Query clipboard history (`permissions.system: ["clipboard"]`).
    #[serde(rename = "clipboard.history")]
    ClipboardHistory,
    /// Read the frontmost application (`permissions.system: ["frontApp"]`).
    #[serde(rename = "context.frontApp")]
    ContextFrontApp,
    /// Read the active browser tab (`permissions.system: ["frontTab"]`).
    #[serde(rename = "context.frontTab")]
    ContextFrontTab,
    /// Read Finder / Explorer selected files as `sel:N` handles (`permissions.system: ["fileSelection"]`).
    #[serde(rename = "context.fileSelection")]
    ContextFileSelection,
    /// Read the current clipboard image as a `clip:img` handle (`permissions.system: ["clipboard"]`).
    #[serde(rename = "context.clipboardImage")]
    ContextClipboardImage,
    /// List open browser tabs (`permissions.system: ["browsers"]`).
    #[serde(rename = "browsers.tabs")]
    BrowsersTabs,
    /// Search browser bookmarks (`permissions.system: ["browsers"]`).
    #[serde(rename = "browsers.bookmarks")]
    BrowsersBookmarks,
    /// List open desktop windows (`permissions.system: ["windows"]`).
    #[serde(rename = "windows.list")]
    WindowsList,
    /// Place/resize a window (`permissions.system: ["windows:write"]`, interactive).
    #[serde(rename = "windows.place")]
    WindowsPlace,
    /// Focus/activate a window (`permissions.system: ["windows:write"]`, interactive).
    #[serde(rename = "windows.focus")]
    WindowsFocus,
    /// Read active media playback metadata (`permissions.system: ["nowPlaying"]`).
    #[serde(rename = "nowPlaying.get")]
    NowPlayingGet,
    /// Control media playback (`permissions.system: ["nowPlaying:write"]`, interactive).
    #[serde(rename = "nowPlaying.command")]
    NowPlayingCommand,
    /// List audio input/output devices (`permissions.system: ["audio"]`).
    #[serde(rename = "audio.list")]
    AudioList,
    /// Switch default audio device (`permissions.system: ["audio:write"]`, interactive).
    #[serde(rename = "audio.set")]
    AudioSet,
    /// Post a rate-limited desktop notification (`permissions.system: ["notify"]`).
    #[serde(rename = "notify.send")]
    NotifySend,
    /// List Flash local Markdown notes (`permissions.data: ["notes:read"]`).
    #[serde(rename = "notes.list")]
    NotesList,
    /// Search Flash local Markdown notes (`permissions.data: ["notes:read"]`).
    #[serde(rename = "notes.search")]
    NotesSearch,
    /// Create or update a Flash local Markdown note (`permissions.data: ["notes:write"]`).
    #[serde(rename = "notes.save")]
    NotesSave,
    /// Delete a Flash local Markdown note (`permissions.data: ["notes:write"]`).
    #[serde(rename = "notes.delete")]
    NotesDelete,
    /// List Flash local tasks (`permissions.data: ["tasks:read"]`).
    #[serde(rename = "tasks.list")]
    TasksList,
    /// Create or update a Flash local task (`permissions.data: ["tasks:write"]`).
    #[serde(rename = "tasks.save")]
    TasksSave,
    /// Toggle completion of a Flash local task (`permissions.data: ["tasks:write"]`).
    #[serde(rename = "tasks.toggle")]
    TasksToggle,
    /// Delete a Flash local task (`permissions.data: ["tasks:write"]`).
    #[serde(rename = "tasks.delete")]
    TasksDelete,
    /// List Flash quicklinks (`permissions.data: ["quicklinks:read"]`).
    #[serde(rename = "quicklinks.list")]
    QuicklinksList,
    /// Add a Flash quicklink (`permissions.data: ["quicklinks:write"]`).
    #[serde(rename = "quicklinks.add")]
    QuicklinksAdd,
    /// Update a Flash quicklink (`permissions.data: ["quicklinks:write"]`).
    #[serde(rename = "quicklinks.update")]
    QuicklinksUpdate,
    /// Remove a Flash quicklink (`permissions.data: ["quicklinks:write"]`).
    #[serde(rename = "quicklinks.remove")]
    QuicklinksRemove,
    /// List Flash snippets (`permissions.data: ["snippets:read"]`).
    #[serde(rename = "snippets.list")]
    SnippetsList,
    /// Create a new Flash snippet (`permissions.data: ["snippets:create"]`).
    #[serde(rename = "snippets.add")]
    SnippetsAdd,
    /// List active timers, pomodoro, and keep-awake (`permissions.data: ["timers:read"]`).
    #[serde(rename = "timers.list")]
    TimersList,
    /// Start a countdown timer (`permissions.data: ["timers:write"]`).
    #[serde(rename = "timers.start")]
    TimersStart,
    /// Pause, resume, stop, or skip a timer (`permissions.data: ["timers:write"]`).
    #[serde(rename = "timers.edit")]
    TimersEdit,
    /// List connected calendars (`permissions.data: ["calendar:read"]`).
    #[serde(rename = "calendar.list")]
    CalendarList,
    /// List cached calendar events (`permissions.data: ["calendar:read"]`).
    #[serde(rename = "calendar.events")]
    CalendarEvents,
    /// Create an event in a writable connected calendar (`permissions.data: ["calendar:write"]`).
    #[serde(rename = "calendar.create")]
    CalendarCreate,
    /// List OS reminders (`permissions.data: ["reminders:read"]`).
    #[serde(rename = "reminders.list")]
    RemindersList,
    /// Create an OS reminder (`permissions.data: ["reminders:write"]`).
    #[serde(rename = "reminders.create")]
    RemindersCreate,
    /// Search OS contacts (`permissions.data: ["contacts:read"]`).
    #[serde(rename = "contacts.search")]
    ContactsSearch,
    /// List recent editor projects (`permissions.data: ["projects:read"]`).
    #[serde(rename = "projects.list")]
    ProjectsList,
    /// List discovered local Git repositories (`permissions.data: ["gitRepos:read"]`).
    #[serde(rename = "gitRepos.list")]
    GitReposList,
    /// Encode text into a QR matrix & SVG (`permissions.data: ["util"]`).
    #[serde(rename = "util.qr")]
    UtilQr,
    /// Read cached currency/crypto conversion rate (`permissions.data: ["util"]`).
    #[serde(rename = "util.rates")]
    UtilRates,
    /// Evaluate an expression using Flash's calculator (`permissions.data: ["util"]`).
    #[serde(rename = "util.calc")]
    UtilCalc,
    /// Translate text via OS/host lookup (`permissions.data: ["util"]`).
    #[serde(rename = "util.translate")]
    UtilTranslate,
    /// Define a word via OS/host dictionary (`permissions.data: ["util"]`).
    #[serde(rename = "util.define")]
    UtilDefine,
    /// Update live subtitle metadata for one of this plugin's own commands.
    #[serde(rename = "command.updateMetadata")]
    CommandUpdateMetadata,
    /// Launch a command in this plugin, another plugin, or Flash core.
    #[serde(rename = "command.launch")]
    CommandLaunch,
}

impl CapMethod {
    /// Parses a wire method name into a [`CapMethod`].
    #[must_use]
    pub fn parse(name: &str) -> Option<CapMethod> {
        match name {
            "net.fetch" => Some(CapMethod::NetFetch),
            "storage.get" => Some(CapMethod::StorageGet),
            "storage.set" => Some(CapMethod::StorageSet),
            "storage.delete" => Some(CapMethod::StorageDelete),
            "storage.keys" => Some(CapMethod::StorageKeys),
            "cache.get" => Some(CapMethod::CacheGet),
            "cache.set" => Some(CapMethod::CacheSet),
            "cache.delete" => Some(CapMethod::CacheDelete),
            "cache.clear" => Some(CapMethod::CacheClear),
            "files.read" => Some(CapMethod::FilesRead),
            "files.write" => Some(CapMethod::FilesWrite),
            "files.delete" => Some(CapMethod::FilesDelete),
            "files.list" => Some(CapMethod::FilesList),
            "auth.token" => Some(CapMethod::AuthToken),
            "net.transfer" => Some(CapMethod::NetTransfer),
            "apps.list" => Some(CapMethod::AppsList),
            "apps.openWith" => Some(CapMethod::AppsOpenWith),
            "files.search" => Some(CapMethod::FilesSearch),
            "files.pick" => Some(CapMethod::FilesPick),
            "files.trash" => Some(CapMethod::FilesTrash),
            "clipboard.history" => Some(CapMethod::ClipboardHistory),
            "context.frontApp" => Some(CapMethod::ContextFrontApp),
            "context.frontTab" => Some(CapMethod::ContextFrontTab),
            "context.fileSelection" => Some(CapMethod::ContextFileSelection),
            "context.clipboardImage" => Some(CapMethod::ContextClipboardImage),
            "browsers.tabs" => Some(CapMethod::BrowsersTabs),
            "browsers.bookmarks" => Some(CapMethod::BrowsersBookmarks),
            "windows.list" => Some(CapMethod::WindowsList),
            "windows.place" => Some(CapMethod::WindowsPlace),
            "windows.focus" => Some(CapMethod::WindowsFocus),
            "nowPlaying.get" => Some(CapMethod::NowPlayingGet),
            "nowPlaying.command" => Some(CapMethod::NowPlayingCommand),
            "audio.list" => Some(CapMethod::AudioList),
            "audio.set" => Some(CapMethod::AudioSet),
            "notify.send" => Some(CapMethod::NotifySend),
            "notes.list" => Some(CapMethod::NotesList),
            "notes.search" => Some(CapMethod::NotesSearch),
            "notes.save" => Some(CapMethod::NotesSave),
            "notes.delete" => Some(CapMethod::NotesDelete),
            "tasks.list" => Some(CapMethod::TasksList),
            "tasks.save" => Some(CapMethod::TasksSave),
            "tasks.toggle" => Some(CapMethod::TasksToggle),
            "tasks.delete" => Some(CapMethod::TasksDelete),
            "quicklinks.list" => Some(CapMethod::QuicklinksList),
            "quicklinks.add" => Some(CapMethod::QuicklinksAdd),
            "quicklinks.update" => Some(CapMethod::QuicklinksUpdate),
            "quicklinks.remove" => Some(CapMethod::QuicklinksRemove),
            "snippets.list" => Some(CapMethod::SnippetsList),
            "snippets.add" => Some(CapMethod::SnippetsAdd),
            "timers.list" => Some(CapMethod::TimersList),
            "timers.start" => Some(CapMethod::TimersStart),
            "timers.edit" => Some(CapMethod::TimersEdit),
            "calendar.list" => Some(CapMethod::CalendarList),
            "calendar.events" => Some(CapMethod::CalendarEvents),
            "calendar.create" => Some(CapMethod::CalendarCreate),
            "reminders.list" => Some(CapMethod::RemindersList),
            "reminders.create" => Some(CapMethod::RemindersCreate),
            "contacts.search" => Some(CapMethod::ContactsSearch),
            "projects.list" => Some(CapMethod::ProjectsList),
            "gitRepos.list" => Some(CapMethod::GitReposList),
            "util.qr" => Some(CapMethod::UtilQr),
            "util.rates" => Some(CapMethod::UtilRates),
            "util.calc" => Some(CapMethod::UtilCalc),
            "util.translate" => Some(CapMethod::UtilTranslate),
            "util.define" => Some(CapMethod::UtilDefine),
            "command.updateMetadata" => Some(CapMethod::CommandUpdateMetadata),
            "command.launch" => Some(CapMethod::CommandLaunch),
            _ => None,
        }
    }

    /// Wire method name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            CapMethod::NetFetch => "net.fetch",
            CapMethod::StorageGet => "storage.get",
            CapMethod::StorageSet => "storage.set",
            CapMethod::StorageDelete => "storage.delete",
            CapMethod::StorageKeys => "storage.keys",
            CapMethod::CacheGet => "cache.get",
            CapMethod::CacheSet => "cache.set",
            CapMethod::CacheDelete => "cache.delete",
            CapMethod::CacheClear => "cache.clear",
            CapMethod::FilesRead => "files.read",
            CapMethod::FilesWrite => "files.write",
            CapMethod::FilesDelete => "files.delete",
            CapMethod::FilesList => "files.list",
            CapMethod::AuthToken => "auth.token",
            CapMethod::NetTransfer => "net.transfer",
            CapMethod::AppsList => "apps.list",
            CapMethod::AppsOpenWith => "apps.openWith",
            CapMethod::FilesSearch => "files.search",
            CapMethod::FilesPick => "files.pick",
            CapMethod::FilesTrash => "files.trash",
            CapMethod::ClipboardHistory => "clipboard.history",
            CapMethod::ContextFrontApp => "context.frontApp",
            CapMethod::ContextFrontTab => "context.frontTab",
            CapMethod::ContextFileSelection => "context.fileSelection",
            CapMethod::ContextClipboardImage => "context.clipboardImage",
            CapMethod::BrowsersTabs => "browsers.tabs",
            CapMethod::BrowsersBookmarks => "browsers.bookmarks",
            CapMethod::WindowsList => "windows.list",
            CapMethod::WindowsPlace => "windows.place",
            CapMethod::WindowsFocus => "windows.focus",
            CapMethod::NowPlayingGet => "nowPlaying.get",
            CapMethod::NowPlayingCommand => "nowPlaying.command",
            CapMethod::AudioList => "audio.list",
            CapMethod::AudioSet => "audio.set",
            CapMethod::NotifySend => "notify.send",
            CapMethod::NotesList => "notes.list",
            CapMethod::NotesSearch => "notes.search",
            CapMethod::NotesSave => "notes.save",
            CapMethod::NotesDelete => "notes.delete",
            CapMethod::TasksList => "tasks.list",
            CapMethod::TasksSave => "tasks.save",
            CapMethod::TasksToggle => "tasks.toggle",
            CapMethod::TasksDelete => "tasks.delete",
            CapMethod::QuicklinksList => "quicklinks.list",
            CapMethod::QuicklinksAdd => "quicklinks.add",
            CapMethod::QuicklinksUpdate => "quicklinks.update",
            CapMethod::QuicklinksRemove => "quicklinks.remove",
            CapMethod::SnippetsList => "snippets.list",
            CapMethod::SnippetsAdd => "snippets.add",
            CapMethod::TimersList => "timers.list",
            CapMethod::TimersStart => "timers.start",
            CapMethod::TimersEdit => "timers.edit",
            CapMethod::CalendarList => "calendar.list",
            CapMethod::CalendarEvents => "calendar.events",
            CapMethod::CalendarCreate => "calendar.create",
            CapMethod::RemindersList => "reminders.list",
            CapMethod::RemindersCreate => "reminders.create",
            CapMethod::ContactsSearch => "contacts.search",
            CapMethod::ProjectsList => "projects.list",
            CapMethod::GitReposList => "gitRepos.list",
            CapMethod::UtilQr => "util.qr",
            CapMethod::UtilRates => "util.rates",
            CapMethod::UtilCalc => "util.calc",
            CapMethod::UtilTranslate => "util.translate",
            CapMethod::UtilDefine => "util.define",
            CapMethod::CommandUpdateMetadata => "command.updateMetadata",
            CapMethod::CommandLaunch => "command.launch",
        }
    }

    /// Returns the `permissions.system` permission required by `self`, or `None` for non-system caps.
    #[must_use]
    pub const fn required_system_permission(self) -> Option<SystemPermission> {
        match self {
            Self::AppsList | Self::AppsOpenWith => Some(SystemPermission::Apps),
            Self::FilesSearch => Some(SystemPermission::FileIndex),
            Self::FilesPick => Some(SystemPermission::FilePicker),
            Self::FilesTrash => Some(SystemPermission::Trash),
            Self::ClipboardHistory | Self::ContextClipboardImage => {
                Some(SystemPermission::Clipboard)
            }
            Self::ContextFrontApp => Some(SystemPermission::FrontApp),
            Self::ContextFrontTab => Some(SystemPermission::FrontTab),
            Self::ContextFileSelection => Some(SystemPermission::FileSelection),
            Self::BrowsersTabs | Self::BrowsersBookmarks => Some(SystemPermission::Browsers),
            Self::WindowsList => Some(SystemPermission::Windows),
            Self::WindowsPlace | Self::WindowsFocus => Some(SystemPermission::WindowsWrite),
            Self::NowPlayingGet => Some(SystemPermission::NowPlaying),
            Self::NowPlayingCommand => Some(SystemPermission::NowPlayingWrite),
            Self::AudioList => Some(SystemPermission::Audio),
            Self::AudioSet => Some(SystemPermission::AudioWrite),
            Self::NotifySend => Some(SystemPermission::Notify),
            _ => None,
        }
    }

    /// Returns the `permissions.data` permission required by `self`, or `None` for non-data caps.
    #[must_use]
    pub const fn required_data_permission(self) -> Option<DataPermission> {
        match self {
            Self::NotesList | Self::NotesSearch => Some(DataPermission::NotesRead),
            Self::NotesSave | Self::NotesDelete => Some(DataPermission::NotesWrite),
            Self::TasksList => Some(DataPermission::TasksRead),
            Self::TasksSave | Self::TasksToggle | Self::TasksDelete => {
                Some(DataPermission::TasksWrite)
            }
            Self::QuicklinksList => Some(DataPermission::QuicklinksRead),
            Self::QuicklinksAdd | Self::QuicklinksUpdate | Self::QuicklinksRemove => {
                Some(DataPermission::QuicklinksWrite)
            }
            Self::SnippetsList => Some(DataPermission::SnippetsRead),
            Self::SnippetsAdd => Some(DataPermission::SnippetsCreate),
            Self::TimersList => Some(DataPermission::TimersRead),
            Self::TimersStart | Self::TimersEdit => Some(DataPermission::TimersWrite),
            Self::CalendarList | Self::CalendarEvents => Some(DataPermission::CalendarRead),
            Self::CalendarCreate => Some(DataPermission::CalendarWrite),
            Self::RemindersList => Some(DataPermission::RemindersRead),
            Self::RemindersCreate => Some(DataPermission::RemindersWrite),
            Self::ContactsSearch => Some(DataPermission::ContactsRead),
            Self::ProjectsList => Some(DataPermission::ProjectsRead),
            Self::GitReposList => Some(DataPermission::GitReposRead),
            Self::UtilQr
            | Self::UtilRates
            | Self::UtilCalc
            | Self::UtilTranslate
            | Self::UtilDefine => Some(DataPermission::Util),
            _ => None,
        }
    }

    /// True when this capability mutates desktop state, user data, or opens OS UI and must run
    /// only during an active user interaction (never from a background `menuBar` poll).
    #[must_use]
    pub const fn requires_interactive(self) -> bool {
        matches!(
            self,
            Self::AppsOpenWith
                | Self::FilesPick
                | Self::FilesTrash
                | Self::WindowsPlace
                | Self::WindowsFocus
                | Self::NowPlayingCommand
                | Self::AudioSet
                | Self::NotesSave
                | Self::NotesDelete
                | Self::TasksSave
                | Self::TasksToggle
                | Self::TasksDelete
                | Self::QuicklinksAdd
                | Self::QuicklinksUpdate
                | Self::QuicklinksRemove
                | Self::SnippetsAdd
                | Self::TimersStart
                | Self::TimersEdit
                | Self::CalendarCreate
                | Self::RemindersCreate
                | Self::CommandLaunch
        )
    }

    /// True for M5 command lifecycle capabilities (`command.updateMetadata`, `command.launch`).
    #[must_use]
    pub const fn is_command_cap(self) -> bool {
        matches!(self, Self::CommandUpdateMetadata | Self::CommandLaunch)
    }

    /// True when this capability is served by the Core / OS capability provider.
    #[must_use]
    pub const fn is_system_cap(self) -> bool {
        self.required_system_permission().is_some()
            || self.required_data_permission().is_some()
            || self.is_command_cap()
    }

    /// Whether `self` is served on `channel`.
    #[must_use]
    pub const fn allowed_on(self, channel: ChannelKind) -> bool {
        match self {
            CapMethod::NetFetch => matches!(channel, ChannelKind::Box),
            // Handing a target to a chosen app lets a sandboxed plugin start any program on the
            // host with a file it wrote itself, which is the escape the box exists to prevent.
            CapMethod::AppsOpenWith => matches!(channel, ChannelKind::Local),
            _ => true,
        }
    }
}

/// Params of a plugin-to-Flash `cancel` notification for an in-flight capability request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct CapCancelParams {
    /// The capability request id to cancel.
    pub id: CapId,
}

/// Encoding applied to a file part in `net.fetch` `bodyParts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum BodyPartEncoding {
    /// Stream raw file bytes.
    #[default]
    Raw,
    /// Stream RFC 4648 base64 with padding.
    Base64,
}

/// One part of a streamed `net.fetch` `bodyParts` request body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(untagged)]
pub enum BodyPart {
    /// UTF-8 text bytes streamed inline.
    Text {
        /// Text content.
        text: String,
    },
    /// Byte range streamed from an attachment reference (`att:<n>`) or files path.
    File {
        /// Attachment reference or relative files path.
        file: String,
        /// Optional starting byte offset (default 0).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        offset: Option<u64>,
        /// Optional byte length (default to end of file).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        length: Option<u64>,
        /// Optional encoding (`"raw"` or `"base64"`, default `"raw"`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        encoding: Option<BodyPartEncoding>,
    },
}

/// `net.fetch` request params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NetFetchParams {
    /// HTTP method (`GET`, `HEAD`, `POST`, `PUT`, `PATCH`, `DELETE`).
    pub method: String,
    /// HTTPS URL matching a declared host.
    pub url: String,
    /// Request headers as `[name, value]` pairs.
    #[serde(default)]
    pub headers: Vec<[String; 2]>,
    /// Optional request body encoded as standard base64 (exclusive with `bodyParts`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Optional streamed request body parts mixing text and file/attachment ranges (exclusive with `body`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_parts: Option<Vec<BodyPart>>,
    /// Optional relative files path; when set, the response body is written there instead of
    /// returned inline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_to: Option<String>,
}

/// `net.fetch` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct NetFetchResult {
    /// HTTP status code.
    pub status: u16,
    /// Final URL after any redirects.
    pub url: String,
    /// Response headers as `[name, value]` pairs.
    pub headers: Vec<[String; 2]>,
    /// Base64-encoded response body; absent when `saveTo` was used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Byte length of the response body.
    pub size: usize,
}

/// Transfer direction for `net.transfer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum NetTransferDirection {
    /// Download via `GET` and discard body chunks.
    Download,
    /// Upload zero bytes via `POST`.
    Upload,
}

/// `net.transfer` request params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NetTransferParams {
    /// Target HTTPS URL (declared host, port 443, no redirects followed).
    pub url: String,
    /// Transfer direction (`"download"` or `"upload"`).
    pub direction: NetTransferDirection,
    /// Requested payload bytes (`0..=TRANSFER_BYTES_MAX`).
    pub bytes: u64,
    /// Soft wall-clock deadline in milliseconds (`1..=NET_TOTAL_MS`).
    pub max_ms: u32,
}

/// `net.transfer` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NetTransferResult {
    /// HTTP status code (or `0` when stopped at `maxMs` mid-upload before response headers).
    pub status: u16,
    /// Payload bytes actually transferred before completion or `maxMs` cutoff.
    pub bytes: u64,
    /// Elapsed milliseconds to response headers (3 decimal places).
    pub first_byte_ms: f64,
    /// Total elapsed milliseconds to completion or `maxMs` cutoff (3 decimal places).
    pub total_ms: f64,
    /// True when the transfer stopped cleanly at `maxMs`.
    pub stopped_at_max_ms: bool,
    /// Raw joined `Server-Timing` response headers up to 1 KiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_timing: Option<String>,
}

/// `storage.get` and `storage.delete` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct StorageKeyParams {
    /// Key name, 1-256 UTF-8 bytes.
    pub key: String,
}

/// `storage.set` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct StorageSetParams {
    /// Key name, 1-256 UTF-8 bytes.
    pub key: String,
    /// UTF-8 string value, at most 512 KiB.
    pub value: String,
}

/// `storage.get` and `cache.get` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct ValueResult {
    /// Value if present, else `null`.
    pub value: Option<String>,
}

/// `storage.keys` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct KeysResult {
    /// All stored keys in sorted order.
    pub keys: Vec<String>,
}

/// `cache.get` and `cache.delete` params.
pub type CacheKeyParams = StorageKeyParams;
/// `cache.set` params.
pub type CacheSetParams = StorageSetParams;

/// `files.read` and `files.delete` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct FilesPathParams {
    /// Relative path inside the plugin's folder, or an in-flight attachment reference (`att:<n>`).
    pub path: String,
    /// Optional starting byte offset for `files.read`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
    /// Optional byte length for `files.read` (at most `CAP_REPLY_BODY_BYTES`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<u64>,
}

/// `files.read` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct FilesReadResult {
    /// File contents encoded as standard base64.
    pub body: String,
}

/// `files.write` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct FilesWriteParams {
    /// Relative path inside the plugin's folder.
    pub path: String,
    /// Bytes to write encoded as standard base64.
    pub body: String,
    /// When true, append to an existing file instead of replacing it.
    #[serde(default)]
    pub append: bool,
}

/// `files.write` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct FilesWriteResult {
    /// Resulting file size in bytes.
    pub size: u64,
}

/// `files.list` params.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct FilesListParams {
    /// Relative subdirectory inside the plugin's folder; empty or omitted means the root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
}

/// Entry kind returned by `files.list`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum FileEntryKind {
    /// Regular file.
    File,
    /// Directory.
    Dir,
}

/// One entry returned by `files.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct FileEntry {
    /// Entry name.
    pub name: String,
    /// File or directory.
    pub kind: FileEntryKind,
    /// Byte size (0 for directories).
    pub size: u64,
}

/// `files.list` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct FilesListResult {
    /// Directory entries in sorted order.
    pub entries: Vec<FileEntry>,
}

/// `auth.token` capability request params.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct AuthTokenParams {
    /// When true, request a forced token refresh (rate-limited by the core).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<bool>,
}

/// `auth.token` capability result.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AuthTokenResult {
    /// Access token string.
    pub access_token: String,
    /// Expiry timestamp in Unix seconds; absent for long-lived tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    /// Granted scopes.
    #[serde(default)]
    pub scopes: Vec<String>,
}

impl fmt::Debug for AuthTokenResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthTokenResult")
            .field("access_token", &"***")
            .field("expires_at", &self.expires_at)
            .field("scopes", &"***")
            .finish()
    }
}

/// A capability reply sent from Flash back to the plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct CapResponse {
    /// `"2.0"`.
    pub jsonrpc: JsonRpc,
    /// The capability request id echoed back.
    pub id: CapId,
    /// Result payload when succeeded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Error object when failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorObject>,
}

impl CapResponse {
    /// Builds a success reply.
    #[must_use]
    pub fn ok(id: CapId, result: Value) -> CapResponse {
        CapResponse {
            jsonrpc: JsonRpc::V2,
            id,
            result: Some(result),
            error: None,
        }
    }

    /// Builds an error reply with a fixed message.
    #[must_use]
    pub fn err(id: CapId, code: i64, message: impl Into<String>) -> CapResponse {
        CapResponse {
            jsonrpc: JsonRpc::V2,
            id,
            result: None,
            error: Some(ErrorObject {
                code,
                message: message.into(),
                data: None,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cap_ids_parse_only_valid_shape() {
        assert_eq!(CapId::parse("c1"), Some(CapId(1)));
        assert_eq!(CapId::parse("c9007199254740991"), Some(CapId(MAX_ID)));
        for bad in [
            "c0",
            "c",
            "c01",
            "a1",
            "c1x",
            "c9007199254740992",
            "1",
            "c-1",
        ] {
            assert_eq!(CapId::parse(bad), None, "{bad}");
        }
        assert_eq!(CapId(42).to_string(), "c42");
    }

    #[test]
    fn channel_policy_restricts_net_fetch_to_box() {
        assert!(!CapMethod::NetFetch.allowed_on(ChannelKind::Local));
        assert!(CapMethod::NetFetch.allowed_on(ChannelKind::Box));
        assert!(CapMethod::NetTransfer.allowed_on(ChannelKind::Local));
        assert!(CapMethod::NetTransfer.allowed_on(ChannelKind::Box));
        assert!(CapMethod::StorageGet.allowed_on(ChannelKind::Local));
        assert!(CapMethod::CacheSet.allowed_on(ChannelKind::Local));
        assert!(CapMethod::FilesRead.allowed_on(ChannelKind::Local));
    }

    #[test]
    fn net_transfer_method_and_types_round_trip() {
        assert_eq!(
            CapMethod::parse("net.transfer"),
            Some(CapMethod::NetTransfer)
        );
        assert_eq!(CapMethod::NetTransfer.as_str(), "net.transfer");
        let params: NetTransferParams = serde_json::from_str(
            r#"{"url":"https://speed.example/down","direction":"download","bytes":100000,"maxMs":3000}"#,
        )
        .unwrap();
        assert_eq!(params.direction, NetTransferDirection::Download);
        assert_eq!(params.bytes, 100_000);
        assert_eq!(params.max_ms, 3000);
        let result = NetTransferResult {
            status: 200,
            bytes: 100_000,
            first_byte_ms: 12.345,
            total_ms: 56.789,
            stopped_at_max_ms: false,
            server_timing: Some("cfRequestDuration;dur=1.25".to_owned()),
        };
        let encoded = serde_json::to_string(&result).unwrap();
        assert!(encoded.contains("firstByteMs"));
        assert!(encoded.contains("stoppedAtMaxMs"));
        assert!(encoded.contains("serverTiming"));
        let decoded: NetTransferResult = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, result);
    }
}
