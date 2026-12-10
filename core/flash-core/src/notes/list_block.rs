//! Binary list-block serializers for `ListKind::FlashNotes` (`FlashNoteRecord`) and
//! `ListKind::FlashTasks` (`FlashTaskRecord`).

use crate::error::Error;
use crate::lists::{ListBuilder, ListKind};
use crate::results::AlignedBytes;

use super::{FlashNote, FlashTask, NOTE_FLAG_PINNED, TASK_FLAG_COMPLETED};

/// Bytes in a `FlashNoteRecord` (48 bytes, align 8).
pub const NOTE_RECORD_LEN: usize = 48;

/// Bytes in a `FlashTaskRecord` (64 bytes, align 8).
pub const TASK_RECORD_LEN: usize = 64;

/// Serializes `notes` into a `ListKind::FlashNotes` block.
pub fn notes_block(notes: &[FlashNote]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::FlashNotes, NOTE_RECORD_LEN);
    for note in notes {
        b.push_bytes(&note.created_at.to_le_bytes());
        b.push_bytes(&note.updated_at.to_le_bytes());
        let flags = if note.pinned { NOTE_FLAG_PINNED } else { 0 };
        b.u32(flags);
        b.u32(0);
        b.text(&note.id)?;
        b.text(&note.title)?;
        b.text(&note.body)?;
        b.end_record()?;
    }
    b.finish()
}

/// Serializes `tasks` into a `ListKind::FlashTasks` block.
pub fn tasks_block(tasks: &[FlashTask]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::FlashTasks, TASK_RECORD_LEN);
    for task in tasks {
        b.push_bytes(&task.created_at.to_le_bytes());
        b.push_bytes(&task.updated_at.to_le_bytes());
        b.push_bytes(&task.completed_at.to_le_bytes());
        b.u32(task.priority as u32);
        let flags = if task.completed {
            TASK_FLAG_COMPLETED
        } else {
            0
        };
        b.u32(flags);
        b.text(&task.id)?;
        b.text(&task.title)?;
        b.text(&task.notes)?;
        b.text(&task.due_date)?;
        b.end_record()?;
    }
    b.finish()
}
