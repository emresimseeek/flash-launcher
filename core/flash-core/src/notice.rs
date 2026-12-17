//! Background notices.
//!
//! The writer and the config watcher never call the app. They post a notice into the search
//! slot, and the search thread fires it before its next query, the same place `ResultsStale`
//! fires. So every callback still runs on a core thread with no lock held, and after shutdown
//! has joined the search thread nothing can fire.

use crate::error::Error;

/// Most notices waiting at once; bounds the queue if the app stops draining callbacks.
pub(crate) const NOTICE_CAP: usize = 64;

/// Something the app should hear about that no call of its own returned.
#[derive(Debug)]
pub(crate) enum Notice {
    /// Settings of this section changed.
    SettingsChanged(&'static str),
    /// A background error: database, config or watcher.
    Error(Error),
    /// The file index's status. At most one waits: a newer one replaces it in place,
    /// so a long scan cannot push other notices out of the queue.
    IndexProgress(crate::plugins::files::IndexStatus),
    /// A plugin's `run` action asked the app to do this.
    PluginAction {
        /// The plugin id.
        plugin: String,
        /// What to do.
        action: crate::action::Action,
        /// `PLUGIN_ACTION_ORIGIN_SCOPE` or `PLUGIN_ACTION_ORIGIN_MENU`.
        origin: u32,
    },
    /// The installed plugins or their states changed. At most one waits: the app re-reads the
    /// whole list either way.
    PluginsChanged,
    /// A core-managed program run ended.
    ProgramDone(crate::abi::ProgramDone),
    /// A fetched secret is ready to copy or failed.
    SecretReady(crate::abi::SecretReady),
    /// Bitwarden's vault lock state or deadline changed.
    VaultState(crate::abi::VaultState),
    /// A plugin declaring secrets is about to spawn; the app should provide its secrets.
    PluginSecretsWanted(String),
    /// Store rows, catalog, or notices changed.
    StoreChanged,
    /// One or more store plugins were revoked; the app should post one local notification.
    StoreAlert(crate::abi::StoreNoticeEvent),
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
    /// A plugin's OAuth state changed; payload is the plugin id.
    OAuthChanged(String),
    /// The app should recognize text from the image named in the request.
    ImageTextWanted(crate::abi::ImageTextRequest),
    /// Calendar accounts, calendars, or cached events changed.
    CalendarChanged {
        /// `CALENDAR_NOTICE_*` bitmask.
        notices: u32,
    },
    /// First-party local notes or tasks changed.
    NotesChanged,
    /// Timers, pomodoro, or keep-awake state changed outside a direct activation (e.g. plugin API).
    TimersChanged,
    /// A plugin capability requested an asynchronous OS RPC call from the app.
    PluginHostCall(crate::abi::PluginHostCallRequest),
    /// A plugin emitted a live toast or floating HUD notification (`api >= 1.12`).
    PluginToast(crate::core::PluginToastPayload),
    /// Flash Focus session or categories changed.
    FocusChanged,
    /// Offline Dictation history changed.
    DictationChanged,
    /// Flash AI state or active stream changed.
    AiChanged,
    /// Flash MCP Hub state, servers, clients, ACL, or traffic watch changed.
    McpChanged,
    /// Flash Browser Extension bridge state, connections, or Focus rules changed.
    BrowserBridgeChanged,
    /// Theme Studio, Root Widgets, Encrypted Backups, BYO-Folder Sync, or Cloud E2EE state changed.
    StudioChanged,
    /// Flash Agents projects, threads, runs, approvals, automations, or ambient presence changed.
    AgentsChanged,
}
