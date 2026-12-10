//! C ABI types for first-party local Markdown Notes (`Scope::FlashNotes`) and Flash Tasks
//! (`Scope::FlashTasks`).

use super::core::{FlashEventKind, FlashRecordKind, FlashTextRef};
use super::lists::FlashListKind;
use super::search::{FlashActionKind, FlashScope};
use super::status::FlashStr;

/// Built-in plugin id for first-party Markdown Notes (`FLASH_SCOPE_FLASH_NOTES`).
pub const FLASH_PLUGIN_FLASH_NOTES: u16 = 61;
/// Built-in plugin id for first-party Flash Tasks (`FLASH_SCOPE_FLASH_TASKS`).
pub const FLASH_PLUGIN_FLASH_TASKS: u16 = 62;

/// Note flag bit: note is pinned to the top of the list.
pub const FLASH_NOTE_FLAG_PINNED: u32 = 1;
/// Task flag bit: task is completed.
pub const FLASH_TASK_FLAG_COMPLETED: u32 = 1;
/// `flash_tasks_list` flag bit: include completed tasks alongside active tasks.
pub const FLASH_TASKS_LIST_FLAG_INCLUDE_COMPLETED: u32 = 1;

/// Size of `FlashNoteInput` v1 (56 bytes); smaller `struct_size` values are rejected.
pub const FLASH_NOTE_INPUT_V1_SIZE: u32 = 56;
/// Size of `FlashTaskInput` v1 (80 bytes); smaller `struct_size` values are rejected.
pub const FLASH_TASK_INPUT_V1_SIZE: u32 = 80;

/// Priority level of a local Flash task. Append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashTaskPriority {
    /// No explicit priority.
    None = 0,
    /// Low priority.
    Low = 1,
    /// Medium priority.
    Medium = 2,
    /// High priority.
    High = 3,
}

/// One note record in a `FLASH_LIST_KIND_FLASH_NOTES` block (48 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashNoteRecord {
    /// Creation timestamp in Unix milliseconds.
    pub created_at: i64,
    /// Last modification timestamp in Unix milliseconds.
    pub updated_at: i64,
    /// `FLASH_NOTE_FLAG_*` bitmask.
    pub flags: u32,
    /// Reserved for future use; always 0.
    pub reserved: u32,
    /// 32-char lowercase hex identifier, UTF-8.
    pub id: FlashTextRef,
    /// Note display title, UTF-8.
    pub title: FlashTextRef,
    /// Markdown body, UTF-8.
    pub body: FlashTextRef,
}

/// Input struct passed to `flash_notes_save`, 56 bytes, align 8.
///
/// Fields are only ever appended after `struct_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashNoteInput {
    /// Bytes the caller filled (`sizeof(FlashNoteInput)`); must be at least
    /// `FLASH_NOTE_INPUT_V1_SIZE`.
    pub struct_size: u32,
    /// `FLASH_NOTE_FLAG_*` bitmask; unknown bits are `FLASH_STATUS_INVALID_ARGUMENT`.
    pub flags: u32,
    /// Empty to create a new note; non-empty id to update an existing live note.
    pub id: FlashStr,
    /// Note title, UTF-8, up to 512 bytes.
    pub title: FlashStr,
    /// Note Markdown body, UTF-8, up to 256 KiB.
    pub body: FlashStr,
}

/// One task record in a `FLASH_LIST_KIND_FLASH_TASKS` block (64 bytes, align 8).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashTaskRecord {
    /// Creation timestamp in Unix milliseconds.
    pub created_at: i64,
    /// Last modification timestamp in Unix milliseconds.
    pub updated_at: i64,
    /// Completion timestamp in Unix milliseconds, or 0 when incomplete.
    pub completed_at: i64,
    /// A `FlashTaskPriority` value (`0..=3`).
    pub priority: u32,
    /// `FLASH_TASK_FLAG_*` bitmask.
    pub flags: u32,
    /// 32-char lowercase hex identifier, UTF-8.
    pub id: FlashTextRef,
    /// Task title, UTF-8.
    pub title: FlashTextRef,
    /// Optional task notes, UTF-8.
    pub notes: FlashTextRef,
    /// Optional civil due date (`YYYY-MM-DD`), UTF-8, or empty.
    pub due_date: FlashTextRef,
}

/// Input struct passed to `flash_tasks_save`, 80 bytes, align 8.
///
/// Fields are only ever appended after `struct_size`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FlashTaskInput {
    /// Bytes the caller filled (`sizeof(FlashTaskInput)`); must be at least
    /// `FLASH_TASK_INPUT_V1_SIZE`.
    pub struct_size: u32,
    /// A `FlashTaskPriority` value (`0..=3`).
    pub priority: u32,
    /// `FLASH_TASK_FLAG_*` bitmask; unknown bits are `FLASH_STATUS_INVALID_ARGUMENT`.
    pub flags: u32,
    /// Reserved for future use; must be 0.
    pub reserved: u32,
    /// Empty to create a new task; non-empty id to update an existing live task.
    pub id: FlashStr,
    /// Task title, UTF-8, 1..=512 bytes.
    pub title: FlashStr,
    /// Optional task notes, UTF-8, up to 16 KiB.
    pub notes: FlashStr,
    /// Optional civil due date (`YYYY-MM-DD`), UTF-8, or empty.
    pub due_date: FlashStr,
}

const _: () = assert!(FLASH_PLUGIN_FLASH_NOTES == flash_core::abi::PluginId::FLASH_NOTES);
const _: () = assert!(FLASH_PLUGIN_FLASH_TASKS == flash_core::abi::PluginId::FLASH_TASKS);
const _: () =
    assert!(FlashRecordKind::FlashNote as u16 == flash_core::abi::RecordKind::FlashNote as u16);
const _: () =
    assert!(FlashRecordKind::FlashTask as u16 == flash_core::abi::RecordKind::FlashTask as u16);
const _: () = assert!(FlashScope::FlashNotes as u32 == flash_core::abi::Scope::FlashNotes as u32);
const _: () = assert!(FlashScope::FlashTasks as u32 == flash_core::abi::Scope::FlashTasks as u32);
const _: () = assert!(
    FlashActionKind::OpenFlashNotesWindow as u32
        == flash_core::abi::ActionKind::OpenFlashNotesWindow as u32
);
const _: () = assert!(
    FlashActionKind::QuickAddFlashTask as u32
        == flash_core::abi::ActionKind::QuickAddFlashTask as u32
);
const _: () =
    assert!(FlashEventKind::NotesChanged as u32 == flash_core::abi::EventKind::NotesChanged as u32);
const _: () =
    assert!(FlashListKind::FlashNotes as u32 == flash_core::lists::ListKind::FlashNotes as u32);
const _: () =
    assert!(FlashListKind::FlashTasks as u32 == flash_core::lists::ListKind::FlashTasks as u32);
const _: () = assert!(FLASH_NOTE_FLAG_PINNED == flash_core::notes::NOTE_FLAG_PINNED);
const _: () = assert!(FLASH_TASK_FLAG_COMPLETED == flash_core::notes::TASK_FLAG_COMPLETED);
const _: () = assert!(
    FLASH_TASKS_LIST_FLAG_INCLUDE_COMPLETED == flash_core::notes::TASKS_LIST_FLAG_INCLUDE_COMPLETED
);
const _: () = assert!(std::mem::size_of::<FlashNoteRecord>() == flash_core::notes::NOTE_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashNoteRecord>() == 8);
const _: () = assert!(std::mem::size_of::<FlashNoteInput>() == FLASH_NOTE_INPUT_V1_SIZE as usize);
const _: () = assert!(std::mem::align_of::<FlashNoteInput>() == 8);
const _: () = assert!(std::mem::size_of::<FlashTaskRecord>() == flash_core::notes::TASK_RECORD_LEN);
const _: () = assert!(std::mem::align_of::<FlashTaskRecord>() == 8);
const _: () = assert!(std::mem::size_of::<FlashTaskInput>() == FLASH_TASK_INPUT_V1_SIZE as usize);
const _: () = assert!(std::mem::align_of::<FlashTaskInput>() == 8);
