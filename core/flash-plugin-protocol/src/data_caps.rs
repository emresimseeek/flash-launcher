//! Protocol v1 Flash personal-data and utility-engine capability payloads (`permissions.data`).
//!
//! Pure serializable data types shared between the host, capability server, schema generator, and
//! TypeScript SDK. Read and write permissions are strictly separated so plugins ask only for what
//! they need. Passwords, raw keychain, keystroke listeners, and Box shell are never exposed.

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Least-privilege Flash personal-data and utility capability grants (`permissions.data`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub enum DataPermission {
    /// Read/search Flash local Markdown notes (`notes.list`, `notes.search`).
    #[serde(rename = "notes:read")]
    NotesRead,
    /// Create, update, or delete Flash local Markdown notes (`notes.save`, `notes.delete`).
    #[serde(rename = "notes:write")]
    NotesWrite,
    /// Read Flash local tasks (`tasks.list`).
    #[serde(rename = "tasks:read")]
    TasksRead,
    /// Create, update, toggle, or delete Flash local tasks (`tasks.save`, `tasks.toggle`, `tasks.delete`).
    #[serde(rename = "tasks:write")]
    TasksWrite,
    /// Read Flash quicklinks (`quicklinks.list`).
    #[serde(rename = "quicklinks:read")]
    QuicklinksRead,
    /// Add, update, or remove Flash quicklinks (`quicklinks.add`, `quicklinks.update`, `quicklinks.remove`).
    #[serde(rename = "quicklinks:write")]
    QuicklinksWrite,
    /// Read Flash snippets (`snippets.list`). Never receives keystrokes.
    #[serde(rename = "snippets:read")]
    SnippetsRead,
    /// Create new Flash snippets (`snippets.add`). Never overwrites or listens to keystrokes.
    #[serde(rename = "snippets:create")]
    SnippetsCreate,
    /// List active timers, pomodoro, and keep-awake (`timers.list`).
    #[serde(rename = "timers:read")]
    TimersRead,
    /// Start, pause, resume, stop, or skip timers (`timers.start`, `timers.edit`).
    #[serde(rename = "timers:write")]
    TimersWrite,
    /// Read connected calendars and cached events (`calendar.list`, `calendar.events`).
    #[serde(rename = "calendar:read")]
    CalendarRead,
    /// Create events in writable connected calendars (`calendar.create`).
    #[serde(rename = "calendar:write")]
    CalendarWrite,
    /// Read OS reminders (`reminders.list`, requires `[reminders] enabled`).
    #[serde(rename = "reminders:read")]
    RemindersRead,
    /// Create OS reminders (`reminders.create`, requires `[reminders] enabled`).
    #[serde(rename = "reminders:write")]
    RemindersWrite,
    /// Search OS contacts (`contacts.search`, requires `[contacts] enabled`).
    #[serde(rename = "contacts:read")]
    ContactsRead,
    /// List recent editor projects (`projects.list`).
    #[serde(rename = "projects:read")]
    ProjectsRead,
    /// List discovered local Git repositories and branches (`gitRepos.list`).
    #[serde(rename = "gitRepos:read")]
    GitReposRead,
    /// Built-in offline/cached utility engines (`util.qr`, `util.rates`, `util.calc`, `util.translate`, `util.define`).
    #[serde(rename = "util")]
    Util,
    /// Launch another plugin's command or a safe built-in command (`command.launch`).
    #[serde(rename = "commands:launch")]
    CommandsLaunch,
}

impl DataPermission {
    /// Canonical wire string as written in `plugin.json`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotesRead => "notes:read",
            Self::NotesWrite => "notes:write",
            Self::TasksRead => "tasks:read",
            Self::TasksWrite => "tasks:write",
            Self::QuicklinksRead => "quicklinks:read",
            Self::QuicklinksWrite => "quicklinks:write",
            Self::SnippetsRead => "snippets:read",
            Self::SnippetsCreate => "snippets:create",
            Self::TimersRead => "timers:read",
            Self::TimersWrite => "timers:write",
            Self::CalendarRead => "calendar:read",
            Self::CalendarWrite => "calendar:write",
            Self::RemindersRead => "reminders:read",
            Self::RemindersWrite => "reminders:write",
            Self::ContactsRead => "contacts:read",
            Self::ProjectsRead => "projects:read",
            Self::GitReposRead => "gitRepos:read",
            Self::Util => "util",
            Self::CommandsLaunch => "commands:launch",
        }
    }

    /// True for mutating or sensitive personal-data permissions highlighted with a warning in review.
    #[must_use]
    pub const fn is_warning(self) -> bool {
        matches!(
            self,
            Self::NotesWrite
                | Self::TasksWrite
                | Self::QuicklinksWrite
                | Self::SnippetsCreate
                | Self::TimersWrite
                | Self::CalendarWrite
                | Self::RemindersWrite
                | Self::ContactsRead
                | Self::CommandsLaunch
        )
    }
}

// ── Notes ───────────────────────────────────────────────────────────────────

/// One local Flash Markdown note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NoteInfo {
    /// Stable 32-char lowercase hex identifier.
    pub id: String,
    /// Display title.
    pub title: String,
    /// Markdown body.
    pub body: String,
    /// True when pinned.
    #[serde(default)]
    pub pinned: bool,
    /// Creation timestamp in Unix milliseconds.
    pub created_ms: i64,
    /// Last modification timestamp in Unix milliseconds.
    pub updated_ms: i64,
}

/// `notes.list` / `notes.search` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NotesListResult {
    /// Live notes ordered pinned first, then `updatedMs` descending.
    #[serde(default)]
    pub notes: Vec<NoteInfo>,
}

/// `notes.search` params.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NotesSearchParams {
    /// Search query text (at most 256 bytes).
    #[serde(default)]
    pub query: String,
    /// Maximum number of notes (1..=100, default 25).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// `notes.save` params (empty `id` creates a new note; non-empty updates existing).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NotesSaveParams {
    /// Existing note id to update, or omitted/empty to create a new note.
    #[serde(default)]
    pub id: String,
    /// Note title.
    pub title: String,
    /// Markdown body.
    #[serde(default)]
    pub body: String,
    /// Pinned state.
    #[serde(default)]
    pub pinned: bool,
}

/// `notes.save` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NotesSaveResult {
    /// The created or updated note.
    pub note: NoteInfo,
}

/// `notes.delete` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NotesDeleteParams {
    /// Note id to delete.
    pub id: String,
}

// ── Tasks ───────────────────────────────────────────────────────────────────

/// One local Flash task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TaskInfo {
    /// Stable 32-char lowercase hex identifier.
    pub id: String,
    /// Task title.
    pub title: String,
    /// Optional notes text.
    #[serde(default)]
    pub notes: String,
    /// Priority (`"none"`, `"low"`, `"medium"`, `"high"`).
    pub priority: String,
    /// Optional civil due date (`YYYY-MM-DD`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<String>,
    /// True when completed.
    #[serde(default)]
    pub completed: bool,
    /// Creation timestamp in Unix milliseconds.
    pub created_ms: i64,
    /// Last modification timestamp in Unix milliseconds.
    pub updated_ms: i64,
}

/// `tasks.list` params.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksListParams {
    /// Include completed tasks alongside open tasks.
    #[serde(default)]
    pub include_completed: bool,
}

/// `tasks.list` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksListResult {
    /// Matching local Flash tasks.
    #[serde(default)]
    pub tasks: Vec<TaskInfo>,
}

/// `tasks.save` params (empty `id` creates a new task).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksSaveParams {
    /// Existing task id, or omitted/empty to create a new task.
    #[serde(default)]
    pub id: String,
    /// Task title.
    pub title: String,
    /// Optional task notes.
    #[serde(default)]
    pub notes: String,
    /// Priority (`"none"`, `"low"`, `"medium"`, `"high"`).
    #[serde(default)]
    pub priority: String,
    /// Optional civil due date (`YYYY-MM-DD`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<String>,
    /// Completion state.
    #[serde(default)]
    pub completed: bool,
}

/// `tasks.save` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksSaveResult {
    /// The created or updated task.
    pub task: TaskInfo,
}

/// `tasks.toggle` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksToggleParams {
    /// Task id to toggle.
    pub id: String,
}

/// `tasks.toggle` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksToggleResult {
    /// New completion state after toggling.
    pub completed: bool,
}

/// `tasks.delete` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksDeleteParams {
    /// Task id to delete.
    pub id: String,
}

// ── Quicklinks ──────────────────────────────────────────────────────────────

/// One saved Flash quicklink.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct QuicklinkInfo {
    /// Numeric quicklink id.
    pub id: i64,
    /// Display name.
    pub name: String,
    /// URL template (may contain `{query}`).
    pub url_template: String,
}

/// `quicklinks.list` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct QuicklinksListResult {
    /// All quicklinks in id order.
    #[serde(default)]
    pub quicklinks: Vec<QuicklinkInfo>,
}

/// `quicklinks.add` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct QuicklinksAddParams {
    /// Quicklink name.
    pub name: String,
    /// Quicklink URL template.
    pub url_template: String,
}

/// `quicklinks.add` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct QuicklinksAddResult {
    /// Assigned quicklink id.
    pub id: i64,
}

/// `quicklinks.update` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct QuicklinksUpdateParams {
    /// Quicklink id to update.
    pub id: i64,
    /// Updated name.
    pub name: String,
    /// Updated URL template.
    pub url_template: String,
}

/// `quicklinks.remove` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct QuicklinksRemoveParams {
    /// Quicklink id to remove.
    pub id: i64,
}

// ── Snippets ────────────────────────────────────────────────────────────────

/// One saved Flash snippet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SnippetInfo {
    /// Numeric snippet id.
    pub id: i64,
    /// Display name.
    pub name: String,
    /// Optional trigger keyword.
    #[serde(default)]
    pub keyword: String,
    /// Snippet body text.
    pub text: String,
}

/// `snippets.list` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SnippetsListResult {
    /// All snippets in id order.
    #[serde(default)]
    pub snippets: Vec<SnippetInfo>,
}

/// `snippets.add` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SnippetsAddParams {
    /// Snippet display name.
    pub name: String,
    /// Optional expansion keyword (empty for search-only snippet).
    #[serde(default)]
    pub keyword: String,
    /// Snippet body text.
    pub text: String,
}

/// `snippets.add` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SnippetsAddResult {
    /// Assigned snippet id.
    pub id: i64,
}

// ── Timers ──────────────────────────────────────────────────────────────────

/// One active timer, pomodoro, or keep-awake item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TimerInfo {
    /// Stable numeric id (decimal string so 64-bit ids stay exact in JS).
    pub id: String,
    /// Kind (`"timer"`, `"pomodoro"`, or `"keepAwake"`).
    pub kind: String,
    /// State (`"running"` or `"paused"`).
    pub state: String,
    /// Display title.
    pub title: String,
    /// Compact remaining text.
    pub short_text: String,
    /// Remaining duration in milliseconds.
    pub remaining_ms: i64,
    /// End timestamp in Unix milliseconds (0 for until-stopped keep-awake).
    pub ends_at_ms: i64,
}

/// `timers.list` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TimersListResult {
    /// Active timers, pomodoro, and keep-awake entries.
    #[serde(default)]
    pub timers: Vec<TimerInfo>,
}

/// `timers.start` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TimersStartParams {
    /// Countdown duration in milliseconds (1s..=24h).
    pub duration_ms: i64,
    /// Optional timer label.
    #[serde(default)]
    pub label: String,
}

/// `timers.start` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TimersStartResult {
    /// Assigned timer id (decimal string).
    pub id: String,
}

/// `timers.edit` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TimersEditParams {
    /// Timer id from `timers.list`.
    pub id: String,
    /// Action (`"pause"`, `"resume"`, `"stop"`, or `"skip"`).
    pub action: String,
}

// ── Calendar ────────────────────────────────────────────────────────────────

/// One connected calendar source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CalendarSourceInfo {
    /// Numeric calendar id.
    pub id: u64,
    /// Account id.
    pub account_id: u64,
    /// Calendar display name.
    pub name: String,
    /// Hex color string.
    #[serde(default)]
    pub color_hex: String,
    /// True when shown in Flash.
    #[serde(default)]
    pub shown: bool,
    /// True when writable.
    #[serde(default)]
    pub writable: bool,
}

/// `calendar.list` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CalendarListResult {
    /// Calendars across connected accounts.
    #[serde(default)]
    pub calendars: Vec<CalendarSourceInfo>,
}

/// One cached calendar event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CalendarEventInfo {
    /// Stable event key.
    pub id: String,
    /// Owning calendar id.
    pub calendar_id: u64,
    /// Event title.
    pub title: String,
    /// Start timestamp in Unix milliseconds.
    pub start_ms: i64,
    /// End timestamp in Unix milliseconds.
    pub end_ms: i64,
    /// True for all-day events.
    #[serde(default)]
    pub all_day: bool,
    /// Optional location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// Optional meeting join URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join_url: Option<String>,
}

/// `calendar.events` params.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CalendarEventsParams {
    /// Optional start bound in Unix milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_ms: Option<i64>,
    /// Optional end bound in Unix milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_ms: Option<i64>,
}

/// `calendar.events` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CalendarEventsResult {
    /// Cached events ordered by start time.
    #[serde(default)]
    pub events: Vec<CalendarEventInfo>,
}

/// `calendar.create` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CalendarCreateParams {
    /// Target writable calendar id from `calendar.list` (0 picks default writable calendar).
    #[serde(default)]
    pub calendar_id: u64,
    /// Event title.
    pub title: String,
    /// Start timestamp in Unix milliseconds.
    pub start_ms: i64,
    /// End timestamp in Unix milliseconds.
    pub end_ms: i64,
    /// True for an all-day event.
    #[serde(default)]
    pub all_day: bool,
    /// Optional location.
    #[serde(default)]
    pub location: String,
    /// Optional notes / description.
    #[serde(default)]
    pub notes: String,
}

// ── Reminders & Contacts (OS RPC) ───────────────────────────────────────────

/// One OS reminder item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReminderInfo {
    /// Opaque reminder identifier.
    pub id: String,
    /// Reminder title.
    pub title: String,
    /// Reminder list name.
    #[serde(default)]
    pub list: String,
    /// True when completed.
    #[serde(default)]
    pub completed: bool,
    /// Optional due timestamp in Unix milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_ms: Option<i64>,
}

/// `reminders.list` params.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemindersListParams {
    /// Include completed reminders.
    #[serde(default)]
    pub include_completed: bool,
}

/// `reminders.list` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemindersListResult {
    /// Matching OS reminders.
    #[serde(default)]
    pub reminders: Vec<ReminderInfo>,
}

/// `reminders.create` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemindersCreateParams {
    /// Reminder title.
    pub title: String,
    /// Optional target list name.
    #[serde(default)]
    pub list: String,
    /// Optional notes text.
    #[serde(default)]
    pub notes: String,
    /// Optional due timestamp in Unix milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_ms: Option<i64>,
}

/// `reminders.create` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemindersCreateResult {
    /// Created reminder id when supplied by the OS.
    #[serde(default)]
    pub id: String,
}

/// One OS contact record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ContactInfo {
    /// Opaque contact identifier.
    pub id: String,
    /// Full display name.
    pub name: String,
    /// Optional company / organization name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub company: Option<String>,
    /// Email addresses.
    #[serde(default)]
    pub emails: Vec<String>,
    /// Phone numbers.
    #[serde(default)]
    pub phones: Vec<String>,
}

/// `contacts.search` params.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ContactsSearchParams {
    /// Search query text (at most 256 bytes).
    #[serde(default)]
    pub query: String,
    /// Maximum contacts returned (1..=50, default 20).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// `contacts.search` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ContactsSearchResult {
    /// Matching OS contacts.
    #[serde(default)]
    pub contacts: Vec<ContactInfo>,
}

// ── Projects & Git Repos ────────────────────────────────────────────────────

/// One discovered editor project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    /// Project display name.
    pub name: String,
    /// Project folder path.
    pub path: String,
    /// Source editor name (e.g. `"VS Code"`, `"Cursor"`, `"Zed"`).
    pub editor: String,
}

/// `projects.list` params.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ProjectsListParams {
    /// Optional substring filter (at most 256 bytes).
    #[serde(default)]
    pub query: String,
    /// Maximum projects (1..=100, default 50).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// `projects.list` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ProjectsListResult {
    /// Matching non-blocked recent editor projects.
    #[serde(default)]
    pub projects: Vec<ProjectInfo>,
}

/// One discovered local Git repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GitRepoInfo {
    /// Repository folder name.
    pub name: String,
    /// Repository folder path.
    pub path: String,
    /// Active branch or detached HEAD short label.
    pub branch: String,
}

/// `gitRepos.list` params.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GitReposListParams {
    /// Optional substring filter (at most 256 bytes).
    #[serde(default)]
    pub query: String,
    /// Maximum repositories (1..=100, default 50).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// `gitRepos.list` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GitReposListResult {
    /// Matching non-blocked local Git repositories.
    #[serde(default)]
    pub repos: Vec<GitRepoInfo>,
}

// ── Utility Engines ─────────────────────────────────────────────────────────

/// `util.qr` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UtilQrParams {
    /// UTF-8 text to encode as a QR code (Level M).
    pub text: String,
}

/// `util.qr` result (pure Rust ISO/IEC 18004 encoder).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UtilQrResult {
    /// Matrix side length in modules (`21..=177`).
    pub size: u32,
    /// QR version (`1..=40`).
    pub version: u32,
    /// Row-major `'0'`/`'1'` module string (`size * size` bytes).
    pub modules: String,
    /// Ready-to-render standalone SVG markup.
    pub svg: String,
}

/// `util.rates` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UtilRatesParams {
    /// Source currency or coin code (e.g. `"USD"`, `"BTC"`).
    pub from: String,
    /// Target currency or coin code (e.g. `"EUR"`, `"TRY"`).
    pub to: String,
}

/// `util.rates` result (reads Flash's cached rates; never leaks any API key).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UtilRatesResult {
    /// Normalized source code.
    pub from: String,
    /// Normalized target code.
    pub to: String,
    /// Conversion factor (`1 from = rate to`), or `null` when unavailable in cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate: Option<f64>,
    /// Data source tag (`"identity"`, `"ecb"`, `"frankfurter"`, `"coingecko"`, or `"unavailable"`).
    pub source: String,
}

/// `util.calc` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UtilCalcParams {
    /// Expression to evaluate (math, units, bases, dates, timezones, currency).
    pub expr: String,
}

/// `util.calc` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UtilCalcResult {
    /// Formatted display string, or `null` if `expr` did not evaluate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<String>,
    /// Unformatted copy string, or `null` if `expr` did not evaluate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
}

/// `util.translate` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UtilTranslateParams {
    /// Text to translate (at most 2 048 bytes).
    pub text: String,
    /// Target BCP-47 language code (e.g. `"en"`, `"tr"`, `"de"`).
    pub to: String,
    /// Optional source BCP-47 language code (omitted = auto-detect).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

/// `util.translate` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UtilTranslateResult {
    /// Translated text, or `null` when unavailable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Optional detected source language code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_from: Option<String>,
}

/// `util.define` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UtilDefineParams {
    /// Word or short phrase to define (at most 128 bytes).
    pub word: String,
}

/// `util.define` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UtilDefineResult {
    /// Dictionary definition text, or `null` when not found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<String>,
}
