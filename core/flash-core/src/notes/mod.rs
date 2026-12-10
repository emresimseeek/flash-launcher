//! First-party floating Markdown Notes and local Flash Tasks/Todo service, search plugins,
//! quick-add parser, Markdown exporter, and list-block serializers.
//!
//! Nothing here logs note titles, note bodies, task titles, or export paths; counts and kinds only.

pub mod list_block;
pub mod parser;
pub mod plugins;
pub mod service;
#[cfg(test)]
mod tests;

pub use list_block::{NOTE_RECORD_LEN, TASK_RECORD_LEN, notes_block, tasks_block};
pub use parser::{
    ParsedQuickTask, build_notes_fts_query, civil_date_from_unix_ms, export_note_markdown,
    is_valid_civil_date, parse_quick_task,
};
pub use plugins::{FlashNotesPlugin, FlashTasksPlugin};
pub use service::NotesService;

/// Maximum UTF-8 bytes in a note title.
pub const MAX_NOTE_TITLE_BYTES: usize = 512;
/// Maximum UTF-8 bytes in a note Markdown body (256 KiB).
pub const MAX_NOTE_BODY_BYTES: usize = 262_144;
/// Maximum UTF-8 bytes in a task title.
pub const MAX_TASK_TITLE_BYTES: usize = 512;
/// Maximum UTF-8 bytes in a task's optional notes field (16 KiB).
pub const MAX_TASK_NOTES_BYTES: usize = 16_384;
/// Maximum UTF-8 bytes in a civil due date string (`YYYY-MM-DD`).
pub const MAX_DUE_DATE_BYTES: usize = 10;
/// Maximum UTF-8 bytes in a note or task id.
pub const MAX_RECORD_ID_BYTES: usize = 64;
/// Maximum number of live local notes per database.
pub const MAX_NOTES: usize = 10_000;
/// Maximum number of live local tasks per database.
pub const MAX_TASKS: usize = 10_000;

/// Note flag bit: note is pinned to the top of the list.
pub const NOTE_FLAG_PINNED: u32 = 1;
/// All valid `FlashNoteInput.flags` bits.
pub const NOTE_FLAGS_MASK: u32 = NOTE_FLAG_PINNED;

/// Task flag bit: task is completed.
pub const TASK_FLAG_COMPLETED: u32 = 1;
/// All valid `FlashTaskInput.flags` bits.
pub const TASK_FLAGS_MASK: u32 = TASK_FLAG_COMPLETED;

/// `flash_tasks_list` flag bit: include completed tasks alongside active tasks.
pub const TASKS_LIST_FLAG_INCLUDE_COMPLETED: u32 = 1;
/// All valid `flash_tasks_list` flag bits.
pub const TASKS_LIST_FLAGS_MASK: u32 = TASKS_LIST_FLAG_INCLUDE_COMPLETED;

/// Priority level of a local Flash task. Append-only wire numbers.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum TaskPriority {
    /// No explicit priority.
    #[default]
    None = 0,
    /// Low priority (`!low`, `p3`).
    Low = 1,
    /// Medium priority (`!med`, `p2`).
    Medium = 2,
    /// High priority (`!high`, `p1`).
    High = 3,
}

impl TaskPriority {
    /// Converts a wire u32 into a priority level.
    #[must_use]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::Low),
            2 => Some(Self::Medium),
            3 => Some(Self::High),
            _ => None,
        }
    }

    /// Short human-readable label for row accessories.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }
}

/// One live local Markdown note.
#[derive(Clone, PartialEq, Eq)]
pub struct FlashNote {
    /// 32-char lowercase hex identifier.
    pub id: String,
    /// Display title.
    pub title: String,
    /// Markdown body.
    pub body: String,
    /// True when pinned to the top.
    pub pinned: bool,
    /// Creation time in Unix ms.
    pub created_at: i64,
    /// Last modification time in Unix ms.
    pub updated_at: i64,
}

impl std::fmt::Debug for FlashNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FlashNote")
            .field("id", &self.id)
            .field("pinned", &self.pinned)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .field("title_len", &self.title.len())
            .field("body_len", &self.body.len())
            .finish_non_exhaustive()
    }
}

/// One live local Flash task.
#[derive(Clone, PartialEq, Eq)]
pub struct FlashTask {
    /// 32-char lowercase hex identifier.
    pub id: String,
    /// Task title.
    pub title: String,
    /// Optional notes text.
    pub notes: String,
    /// Priority level.
    pub priority: TaskPriority,
    /// Optional civil due date (`YYYY-MM-DD`), or empty.
    pub due_date: String,
    /// True when completed.
    pub completed: bool,
    /// Completion timestamp in Unix ms, or 0 when incomplete.
    pub completed_at: i64,
    /// Creation time in Unix ms.
    pub created_at: i64,
    /// Last modification time in Unix ms.
    pub updated_at: i64,
}

impl std::fmt::Debug for FlashTask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FlashTask")
            .field("id", &self.id)
            .field("priority", &self.priority)
            .field("due_date", &self.due_date)
            .field("completed", &self.completed)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .finish_non_exhaustive()
    }
}

/// Borrowed input for creating or updating a note.
#[derive(Clone, Copy)]
pub struct NoteSaveInput<'a> {
    /// Empty to create a new note; non-empty to update an existing note.
    pub id: &'a str,
    /// Note title.
    pub title: &'a str,
    /// Markdown body text.
    pub body: &'a str,
    /// Whether the note is pinned.
    pub pinned: bool,
}

impl std::fmt::Debug for NoteSaveInput<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NoteSaveInput")
            .field("id_len", &self.id.len())
            .field("title_len", &self.title.len())
            .field("body_len", &self.body.len())
            .field("pinned", &self.pinned)
            .finish_non_exhaustive()
    }
}

/// Borrowed input for creating or updating a task.
#[derive(Clone, Copy)]
pub struct TaskSaveInput<'a> {
    /// Empty to create a new task; non-empty to update an existing task.
    pub id: &'a str,
    /// Task title.
    pub title: &'a str,
    /// Optional task notes.
    pub notes: &'a str,
    /// Task priority level.
    pub priority: TaskPriority,
    /// Optional civil due date (`YYYY-MM-DD`), or empty.
    pub due_date: &'a str,
    /// Whether the task is completed.
    pub completed: bool,
}

impl std::fmt::Debug for TaskSaveInput<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaskSaveInput")
            .field("id_len", &self.id.len())
            .field("title_len", &self.title.len())
            .field("notes_len", &self.notes.len())
            .field("priority", &self.priority)
            .field("due_date", &self.due_date)
            .field("completed", &self.completed)
            .finish_non_exhaustive()
    }
}
