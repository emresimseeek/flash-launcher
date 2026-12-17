//! Background events delivered from the core to the app callback.

use std::sync::Arc;

use crate::abi::{ImageTextRequest, ProgramDone, SecretReady, VaultState};
use crate::action::Action;
use crate::cloud::AccountChange;
use crate::error::Error;
use crate::plugin::Expansion;
use crate::results::AlignedBytes;

/// Receives events pushed by the search thread (`RESULTS`, `RESULTS_STALE`, `SETTINGS_CHANGED`,
/// `ERROR`, `INDEX_PROGRESS`, `SHORTCUTS_DANGLING_CHANGED`).
pub type EventSink = Arc<dyn Fn(Event) + Send + Sync>;

/// Called with the effective `core.developer_mode` at start and on every change.
pub type DeveloperModeHook = Arc<dyn Fn(bool) + Send + Sync>;

/// Live toast or floating HUD payload delivered via [`Event::PluginToast`] (`api >= 1.12`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginToastPayload {
    /// Plugin id that emitted the toast or HUD.
    pub plugin: String,
    /// Optional client id so a newer toast replaces an existing toast in place.
    pub id: String,
    /// Style tag (`0 = Success`, `1 = Failure`, `2 = Animated`).
    pub style: u32,
    /// True for a floating HUD (shown even when the launcher is hidden); false for an in-launcher toast.
    pub is_hud: bool,
    /// Short heading.
    pub title: String,
    /// Optional secondary line (toasts only).
    pub message: String,
    /// Optional semantic token icon name.
    pub icon: String,
}

/// Something the core finished later than the call that caused it.
#[derive(Debug)]
pub enum Event {
    /// A finished 8-byte-aligned result block, owned by the receiver.
    Results(AlignedBytes),
    /// The data under the last search changed; the app re-runs it.
    ResultsStale,
    /// The settings of this section changed, by hand edit or `setting_set`.
    SettingsChanged(&'static str),
    /// A background error no call returned: database, config file, watcher.
    Error(Error),
    /// The file index's state or scan counts; borrowed by the receiver for the call.
    IndexProgress(crate::plugins::files::IndexStatus),
    /// The dangling-shortcut counts changed, or the first apps sync armed the report.
    ShortcutsDanglingChanged(crate::dangling::DanglingShortcuts),
    /// A plugin's `run` action asked the app to do `action`; performed only while that plugin's
    /// scope is shown (or always when `origin == PLUGIN_ACTION_ORIGIN_MENU`).
    PluginAction {
        /// The plugin id.
        plugin: String,
        /// What to do.
        action: Action,
        /// `PLUGIN_ACTION_ORIGIN_SCOPE` or `PLUGIN_ACTION_ORIGIN_MENU`.
        origin: u32,
    },
    /// The installed plugins or their states changed; the app re-reads the plugin list.
    PluginsChanged,
    /// A core-managed program run ended.
    ProgramDone(ProgramDone),
    /// A fetched password or one-time code is ready to copy or failed.
    SecretReady(SecretReady),
    /// Bitwarden's vault lock state or deadline changed.
    VaultState(VaultState),
    /// The Flash account state or record changed; re-read `account_snapshot`.
    AccountChanged(AccountChange),
    /// A plugin declaring secrets is about to spawn; the app should provide its secrets.
    PluginSecretsWanted(String),
    /// The account sync state, counts, or conflict list changed; re-read `sync_snapshot`.
    SyncChanged,
    /// Store rows, catalog, or notices changed; re-read shown empty window or Store scope.
    StoreChanged,
    /// One or more installed store plugins were revoked; post one local notification.
    StoreNotice(crate::abi::StoreNoticeEvent),
    /// A form page's errors, suggestions, or submitting state changed.
    PageState {
        /// The plugin id.
        plugin: String,
        /// The page number.
        page_no: u32,
    },
    /// A fetched plugin image is ready or refused.
    PluginImage {
        /// The plugin id.
        plugin: String,
        /// The image reference.
        image_ref: String,
    },
    /// A plugin's menu-bar item changed or was toggled; payload is the plugin id.
    PluginMenuChanged(String),
    /// A plugin's OAuth sign-in state changed; payload is the plugin id.
    OAuthChanged(String),
    /// The app should recognize text from the image named by the request.
    ImageTextWanted(ImageTextRequest),
    /// Calendar accounts, calendars, or cached events changed; `notices` carries one-shot flags.
    CalendarChanged {
        /// `CALENDAR_NOTICE_*` bitmask.
        notices: u32,
    },
    /// First-party local notes or tasks changed; open floating windows refresh.
    NotesChanged,
    /// A plugin system capability requested an asynchronous OS RPC call; answered via
    /// `Core::plugin_host_reply`.
    PluginHostCall(crate::abi::PluginHostCallRequest),
    /// A plugin emitted a live launcher toast or floating HUD (`api >= 1.12`).
    PluginToast(PluginToastPayload),
    /// Flash Focus session or categories changed; menu bar and settings refresh.
    FocusChanged,
    /// Offline Dictation history changed; open dictation views refresh.
    DictationChanged,
    /// Flash AI stream, chats, commands, models, or memories changed; open AI views refresh.
    AiChanged,
    /// Flash MCP Hub gateway, servers, clients, ACL, or live watch changed; open MCP views refresh.
    McpChanged,
    /// Flash Browser Extension bridge state, connected browsers, or Focus rules changed.
    BrowserBridgeChanged,
    /// Theme Studio, Root Widgets, Encrypted Backups, BYO-Folder Sync, or Cloud E2EE state changed.
    StudioChanged,
    /// Flash Agents projects, threads, runs, approvals, automations, or ambient presence changed.
    AgentsChanged,
}

/// What one typed key means for the app: almost always nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyDecision {
    /// Nothing to do.
    None,
    /// Erase and insert, as the expansion says.
    Expand(Expansion),
    /// Erase `erase` scalars, render `text` off the key thread, and insert the rendered text.
    ExpandTemplate {
        /// Chars to delete before the caret, in Unicode scalars.
        erase: u32,
        /// The unrendered template text, pinned until the next key.
        text: Arc<str>,
    },
    /// Erase and insert, as the expansion says, then re-emit the delimiter key.
    ExpandThenKey(Expansion),
    /// Erase `erase` scalars, render `text` off the key thread, insert it, then re-emit the
    /// delimiter key.
    ExpandTemplateThenKey {
        /// Chars to delete before the caret, in Unicode scalars.
        erase: u32,
        /// The unrendered template text, pinned until the next key.
        text: Arc<str>,
    },
    /// Prompt the user for `{argument}` values for `snippet_id`, then erase `erase` scalars and
    /// insert the rendered text.
    ExpandArguments {
        /// Chars to delete before the caret, in Unicode scalars.
        erase: u32,
        /// Stable id of the snippet (decimal id string), pinned until the next key.
        snippet_id: Arc<str>,
    },
    /// Prompt for `{argument}` values for `snippet_id`, then erase `erase` scalars, insert the
    /// rendered text, and re-emit the delimiter key.
    ExpandArgumentsThenKey {
        /// Chars to delete before the caret, in Unicode scalars.
        erase: u32,
        /// Stable id of the snippet (decimal id string), pinned until the next key.
        snippet_id: Arc<str>,
    },
}
