//! Lazy in-RAM mirror and SQLite persistence service for first-party Markdown Notes and Tasks.
//!
//! Zero SQLite reads or RAM allocations happen at startup; the mirror loads on first access.
//! Nothing here logs note titles, note bodies, or task titles; counts only.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex};

use flash_search::fold;
use flash_store::{FlashNoteRow, FlashTaskRow, WriteOp, open_reader};
use tracing::debug;

use crate::clock::CoreClock;
use crate::devtools::random::{ByteSource, RandomStream};
use crate::error::Error;
use crate::notice::Notice;
use crate::search::Shared;
use crate::sync::lock;
use crate::writer::WriterHandle;

use super::parser::{
    build_notes_fts_query, civil_date_from_unix_ms, export_note_markdown, format_civil_date,
    is_valid_civil_date, parse_quick_task,
};
use super::{
    FlashNote, FlashTask, MAX_DUE_DATE_BYTES, MAX_NOTE_BODY_BYTES, MAX_NOTE_TITLE_BYTES, MAX_NOTES,
    MAX_RECORD_ID_BYTES, MAX_TASK_NOTES_BYTES, MAX_TASK_TITLE_BYTES, MAX_TASKS, NoteSaveInput,
    TaskPriority, TaskSaveInput,
};

/// Callback invoked after a local write to attach a sync mark and notify the cloud worker.
pub(crate) type SyncCommitHook =
    Arc<dyn Fn(Vec<WriteOp>, String) -> Result<(), Error> + Send + Sync>;

const RECORD_ID_BYTES: usize = 16;
const ID_DOMAIN: &[u8] = b"flash notes record id v1";

#[derive(Default)]
struct NotesMirror {
    loaded: bool,
    notes: HashMap<String, FlashNoteRow>,
    tasks: HashMap<String, FlashTaskRow>,
}

/// First-party local Markdown Notes and Tasks service.
pub struct NotesService {
    db_dir: PathBuf,
    writer: Mutex<Option<WriterHandle>>,
    clock: Arc<CoreClock>,
    random: Option<Arc<RandomStream>>,
    search: Arc<Shared>,
    sync_commit: Mutex<Option<SyncCommitHook>>,
    mirror: Mutex<NotesMirror>,
    id_seq: AtomicU64,
}

impl NotesService {
    /// Creates a lazy service with no startup disk I/O or RAM allocation.
    #[must_use]
    pub(crate) fn new(
        db_dir: PathBuf,
        writer: Option<WriterHandle>,
        clock: Arc<CoreClock>,
        random: Option<Arc<RandomStream>>,
        search: Arc<Shared>,
    ) -> Self {
        Self {
            db_dir,
            writer: Mutex::new(writer),
            clock,
            random,
            search,
            sync_commit: Mutex::new(None),
            mirror: Mutex::new(NotesMirror::default()),
            id_seq: AtomicU64::new(1),
        }
    }

    /// Attaches the core's writer handle once the database writer thread is running.
    pub(crate) fn set_writer(&self, writer: WriterHandle) {
        *lock(&self.writer) = Some(writer);
    }

    /// Attaches the sync-aware commit hook once the cloud/sync engine is constructed.
    pub(crate) fn set_sync_commit_hook(&self, hook: SyncCommitHook) {
        *lock(&self.sync_commit) = Some(hook);
    }

    /// Returns whether the mirror has been loaded from SQLite (used by lazy-init tests).
    #[cfg(test)]
    #[must_use]
    pub(crate) fn is_loaded(&self) -> bool {
        lock(&self.mirror).loaded
    }

    /// Lists all live notes ordered by pinned first, then `updated_at` descending.
    pub fn list_notes(&self) -> Result<Vec<FlashNote>, Error> {
        let mut guard = lock(&self.mirror);
        self.ensure_loaded(&mut guard)?;
        let mut out: Vec<FlashNote> = guard
            .notes
            .values()
            .filter(|r| r.deleted_at.is_none())
            .map(note_from_row)
            .collect();
        sort_notes(&mut out);
        Ok(out)
    }

    /// Searches live notes using SQLite FTS5 plus a folded substring pass for Unicode/Turkish
    /// coverage, capped at `limit`.
    pub fn search_notes(&self, query: &str, limit: usize) -> Result<Vec<FlashNote>, Error> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            let mut all = self.list_notes()?;
            all.truncate(limit);
            return Ok(all);
        }
        let mut guard = lock(&self.mirror);
        self.ensure_loaded(&mut guard)?;

        let mut seen = HashSet::new();
        let mut out = Vec::new();
        if let Some(fts_q) = build_notes_fts_query(trimmed)
            && let Ok(reader) = open_reader(&self.db_dir)
            && let Ok(ids) = reader.search_flash_notes_fts(&fts_q, limit)
        {
            for id in ids {
                if let Some(row) = guard.notes.get(&id)
                    && row.deleted_at.is_none()
                    && seen.insert(id)
                {
                    out.push(note_from_row(row));
                }
            }
        }

        let needle = fold(trimmed);
        if !needle.is_empty() && out.len() < limit {
            let mut extra: Vec<FlashNote> = guard
                .notes
                .values()
                .filter(|r| r.deleted_at.is_none() && !seen.contains(&r.id))
                .filter(|r| fold(&r.title).contains(&needle) || fold(&r.body).contains(&needle))
                .map(note_from_row)
                .collect();
            sort_notes(&mut extra);
            for note in extra {
                if out.len() >= limit {
                    break;
                }
                out.push(note);
            }
        }
        Ok(out)
    }

    /// Creates a new note (when `input.id` is empty) or updates an existing live note.
    pub fn save_note(&self, input: NoteSaveInput<'_>) -> Result<FlashNote, Error> {
        validate_note_input(input)?;
        let now_ms = self.clock.now_ms();
        let row = {
            let mut guard = lock(&self.mirror);
            self.ensure_loaded(&mut guard)?;
            let is_create = input.id.is_empty();
            if is_create {
                let live = guard
                    .notes
                    .values()
                    .filter(|r| r.deleted_at.is_none())
                    .count();
                if live >= MAX_NOTES {
                    return Err(Error::InvalidArgument {
                        what: "too many notes",
                    });
                }
                FlashNoteRow {
                    id: self.next_record_id(),
                    title: input.title.trim().to_owned(),
                    body: input.body.to_owned(),
                    pinned: input.pinned,
                    created_at: now_ms,
                    updated_at: now_ms,
                    deleted_at: None,
                }
            } else {
                let existing = guard
                    .notes
                    .get(input.id)
                    .filter(|r| r.deleted_at.is_none())
                    .ok_or(Error::NotFound { what: "note" })?;
                FlashNoteRow {
                    id: existing.id.clone(),
                    title: input.title.trim().to_owned(),
                    body: input.body.to_owned(),
                    pinned: input.pinned,
                    created_at: existing.created_at,
                    updated_at: now_ms,
                    deleted_at: None,
                }
            }
        };

        let sync_key = format!("note/{}", row.id);
        self.commit_local(vec![WriteOp::FlashNotePut(row.clone())], sync_key)?;

        let saved = note_from_row(&row);
        lock(&self.mirror).notes.insert(row.id.clone(), row);
        self.notify_changed();
        debug!(target: "flash::notes", "note saved");
        Ok(saved)
    }

    /// Toggles the pinned flag of a live note and returns its new pinned state.
    pub fn toggle_note_pin(&self, id: &str) -> Result<bool, Error> {
        validate_id(id, "note id")?;
        let now_ms = self.clock.now_ms();
        let updated = {
            let mut guard = lock(&self.mirror);
            self.ensure_loaded(&mut guard)?;
            let existing = guard
                .notes
                .get(id)
                .filter(|r| r.deleted_at.is_none())
                .ok_or(Error::NotFound { what: "note" })?;
            let mut next = existing.clone();
            next.pinned = !next.pinned;
            next.updated_at = now_ms;
            next
        };
        let pinned = updated.pinned;
        let sync_key = format!("note/{}", updated.id);
        self.commit_local(vec![WriteOp::FlashNotePut(updated.clone())], sync_key)?;
        lock(&self.mirror).notes.insert(updated.id.clone(), updated);
        self.notify_changed();
        Ok(pinned)
    }

    /// Soft-deletes a live note, keeping its tombstone for encrypted account sync.
    pub fn delete_note(&self, id: &str) -> Result<(), Error> {
        validate_id(id, "note id")?;
        let now_ms = self.clock.now_ms();
        {
            let mut guard = lock(&self.mirror);
            self.ensure_loaded(&mut guard)?;
            let exists = guard.notes.get(id).is_some_and(|r| r.deleted_at.is_none());
            if !exists {
                return Err(Error::NotFound { what: "note" });
            }
        }
        let sync_key = format!("note/{id}");
        self.commit_local(
            vec![WriteOp::FlashNoteSoftDelete {
                id: id.to_owned(),
                deleted_at: now_ms,
                updated_at: now_ms,
            }],
            sync_key,
        )?;
        if let Some(row) = lock(&self.mirror).notes.get_mut(id) {
            row.deleted_at = Some(now_ms);
            row.updated_at = now_ms;
        }
        self.notify_changed();
        debug!(target: "flash::notes", "note deleted");
        Ok(())
    }

    /// Formats one live note as YAML frontmatter + Markdown text.
    pub fn export_note_md(&self, id: &str) -> Result<String, Error> {
        validate_id(id, "note id")?;
        let mut guard = lock(&self.mirror);
        self.ensure_loaded(&mut guard)?;
        let row = guard
            .notes
            .get(id)
            .filter(|r| r.deleted_at.is_none())
            .ok_or(Error::NotFound { what: "note" })?;
        Ok(export_note_markdown(&note_from_row(row)))
    }

    /// Lists live tasks; when `include_completed` is false, only active incomplete tasks return.
    pub fn list_tasks(&self, include_completed: bool) -> Result<Vec<FlashTask>, Error> {
        let mut guard = lock(&self.mirror);
        self.ensure_loaded(&mut guard)?;
        let today = format_civil_date(civil_date_from_unix_ms(self.clock.now_ms()));
        let mut out: Vec<FlashTask> = guard
            .tasks
            .values()
            .filter(|r| r.deleted_at.is_none() && (include_completed || !r.completed))
            .map(task_from_row)
            .collect();
        sort_tasks(&mut out, &today);
        Ok(out)
    }

    /// Searches live tasks (both active and completed) by folded title/notes/due-date substring.
    pub fn search_tasks(&self, query: &str, limit: usize) -> Result<Vec<FlashTask>, Error> {
        let needle = fold(query.trim());
        let mut tasks = self.list_tasks(!needle.is_empty())?;
        if !needle.is_empty() {
            tasks.retain(|t| {
                fold(&t.title).contains(&needle)
                    || fold(&t.notes).contains(&needle)
                    || t.due_date.contains(query.trim())
            });
        }
        tasks.truncate(limit);
        Ok(tasks)
    }

    /// Creates a new task (when `input.id` is empty) or updates an existing live task.
    pub fn save_task(&self, input: TaskSaveInput<'_>) -> Result<FlashTask, Error> {
        validate_task_input(input)?;
        let now_ms = self.clock.now_ms();
        let row = {
            let mut guard = lock(&self.mirror);
            self.ensure_loaded(&mut guard)?;
            if input.id.is_empty() {
                let live = guard
                    .tasks
                    .values()
                    .filter(|r| r.deleted_at.is_none())
                    .count();
                if live >= MAX_TASKS {
                    return Err(Error::InvalidArgument {
                        what: "too many tasks",
                    });
                }
                FlashTaskRow {
                    id: self.next_record_id(),
                    title: input.title.trim().to_owned(),
                    notes: input.notes.to_owned(),
                    priority: input.priority as u32,
                    due_date: input.due_date.trim().to_owned(),
                    completed: input.completed,
                    completed_at: input.completed.then_some(now_ms),
                    created_at: now_ms,
                    updated_at: now_ms,
                    deleted_at: None,
                }
            } else {
                let existing = guard
                    .tasks
                    .get(input.id)
                    .filter(|r| r.deleted_at.is_none())
                    .ok_or(Error::NotFound { what: "task" })?;
                let completed_at = if input.completed {
                    existing.completed_at.or(Some(now_ms))
                } else {
                    None
                };
                FlashTaskRow {
                    id: existing.id.clone(),
                    title: input.title.trim().to_owned(),
                    notes: input.notes.to_owned(),
                    priority: input.priority as u32,
                    due_date: input.due_date.trim().to_owned(),
                    completed: input.completed,
                    completed_at,
                    created_at: existing.created_at,
                    updated_at: now_ms,
                    deleted_at: None,
                }
            }
        };

        let sync_key = format!("task/{}", row.id);
        self.commit_local(vec![WriteOp::FlashTaskPut(row.clone())], sync_key)?;

        let saved = task_from_row(&row);
        lock(&self.mirror).tasks.insert(row.id.clone(), row);
        self.notify_changed();
        debug!(target: "flash::notes", "task saved");
        Ok(saved)
    }

    /// Parses one-line quick-add input (`"buy milk !high tomorrow"`) and saves the task.
    pub fn quick_add_task(&self, raw: &str) -> Result<FlashTask, Error> {
        let today = civil_date_from_unix_ms(self.clock.now_ms());
        let parsed = parse_quick_task(raw, today);
        if parsed.title.is_empty() {
            return Err(Error::InvalidArgument { what: "task title" });
        }
        self.save_task(TaskSaveInput {
            id: "",
            title: &parsed.title,
            notes: "",
            priority: parsed.priority,
            due_date: &parsed.due_date,
            completed: false,
        })
    }

    /// Toggles a live task's completion status and returns its new completion state.
    pub fn toggle_task(&self, id: &str) -> Result<bool, Error> {
        validate_id(id, "task id")?;
        let now_ms = self.clock.now_ms();
        let updated = {
            let mut guard = lock(&self.mirror);
            self.ensure_loaded(&mut guard)?;
            let existing = guard
                .tasks
                .get(id)
                .filter(|r| r.deleted_at.is_none())
                .ok_or(Error::NotFound { what: "task" })?;
            let mut next = existing.clone();
            next.completed = !next.completed;
            next.completed_at = next.completed.then_some(now_ms);
            next.updated_at = now_ms;
            next
        };
        let completed = updated.completed;
        let sync_key = format!("task/{}", updated.id);
        self.commit_local(vec![WriteOp::FlashTaskPut(updated.clone())], sync_key)?;
        lock(&self.mirror).tasks.insert(updated.id.clone(), updated);
        self.notify_changed();
        Ok(completed)
    }

    /// Updates a live task's priority.
    pub fn set_task_priority(&self, id: &str, priority: TaskPriority) -> Result<(), Error> {
        validate_id(id, "task id")?;
        let now_ms = self.clock.now_ms();
        let updated = {
            let mut guard = lock(&self.mirror);
            self.ensure_loaded(&mut guard)?;
            let existing = guard
                .tasks
                .get(id)
                .filter(|r| r.deleted_at.is_none())
                .ok_or(Error::NotFound { what: "task" })?;
            let mut next = existing.clone();
            next.priority = priority as u32;
            next.updated_at = now_ms;
            next
        };
        let sync_key = format!("task/{}", updated.id);
        self.commit_local(vec![WriteOp::FlashTaskPut(updated.clone())], sync_key)?;
        lock(&self.mirror).tasks.insert(updated.id.clone(), updated);
        self.notify_changed();
        Ok(())
    }

    /// Soft-deletes a live task, preserving its tombstone for encrypted account sync.
    pub fn delete_task(&self, id: &str) -> Result<(), Error> {
        validate_id(id, "task id")?;
        let now_ms = self.clock.now_ms();
        {
            let mut guard = lock(&self.mirror);
            self.ensure_loaded(&mut guard)?;
            let exists = guard.tasks.get(id).is_some_and(|r| r.deleted_at.is_none());
            if !exists {
                return Err(Error::NotFound { what: "task" });
            }
        }
        let sync_key = format!("task/{id}");
        self.commit_local(
            vec![WriteOp::FlashTaskSoftDelete {
                id: id.to_owned(),
                deleted_at: now_ms,
                updated_at: now_ms,
            }],
            sync_key,
        )?;
        if let Some(row) = lock(&self.mirror).tasks.get_mut(id) {
            row.deleted_at = Some(now_ms);
            row.updated_at = now_ms;
        }
        self.notify_changed();
        debug!(target: "flash::notes", "task deleted");
        Ok(())
    }

    /// Returns a snapshot of all stored note rows (live and tombstones) for the sync engine.
    pub(crate) fn sync_note_rows(&self) -> Result<Vec<FlashNoteRow>, Error> {
        let mut guard = lock(&self.mirror);
        self.ensure_loaded(&mut guard)?;
        Ok(guard.notes.values().cloned().collect())
    }

    /// Returns a snapshot of all stored task rows (live and tombstones) for the sync engine.
    pub(crate) fn sync_task_rows(&self) -> Result<Vec<FlashTaskRow>, Error> {
        let mut guard = lock(&self.mirror);
        self.ensure_loaded(&mut guard)?;
        Ok(guard.tasks.values().cloned().collect())
    }

    /// Applies one pulled remote note with echo suppression (no pending mark emitted).
    pub(crate) fn sync_apply_note<F>(&self, row: FlashNoteRow, commit: F) -> Result<(), Error>
    where
        F: FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    {
        validate_id(&row.id, "note id")?;
        if row.deleted_at.is_none() {
            validate_note_input(NoteSaveInput {
                id: &row.id,
                title: &row.title,
                body: &row.body,
                pinned: row.pinned,
            })?;
        }
        {
            let mut guard = lock(&self.mirror);
            self.ensure_loaded(&mut guard)?;
            let is_new_live = row.deleted_at.is_none()
                && guard
                    .notes
                    .get(&row.id)
                    .is_none_or(|r| r.deleted_at.is_some());
            if is_new_live {
                let live = guard
                    .notes
                    .values()
                    .filter(|r| r.deleted_at.is_none())
                    .count();
                if live >= MAX_NOTES {
                    return Err(Error::InvalidArgument {
                        what: "too many notes",
                    });
                }
            }
        }
        commit(vec![WriteOp::FlashNotePut(row.clone())])?;
        lock(&self.mirror).notes.insert(row.id.clone(), row);
        self.notify_changed();
        Ok(())
    }

    /// Applies a remote note deletion tombstone with echo suppression.
    pub(crate) fn sync_delete_note<F>(
        &self,
        id: &str,
        deleted_at_ms: i64,
        commit: F,
    ) -> Result<(), Error>
    where
        F: FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    {
        let existing = {
            let mut guard = lock(&self.mirror);
            self.ensure_loaded(&mut guard)?;
            guard.notes.get(id).cloned()
        };
        let Some(mut row) = existing else {
            return Ok(());
        };
        if row.deleted_at.is_some() {
            return Ok(());
        }
        commit(vec![WriteOp::FlashNoteSoftDelete {
            id: id.to_owned(),
            deleted_at: deleted_at_ms,
            updated_at: deleted_at_ms,
        }])?;
        row.deleted_at = Some(deleted_at_ms);
        row.updated_at = deleted_at_ms;
        lock(&self.mirror).notes.insert(row.id.clone(), row);
        self.notify_changed();
        Ok(())
    }

    /// Applies one pulled remote task with echo suppression (no pending mark emitted).
    pub(crate) fn sync_apply_task<F>(&self, row: FlashTaskRow, commit: F) -> Result<(), Error>
    where
        F: FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    {
        validate_id(&row.id, "task id")?;
        if row.deleted_at.is_none() {
            let priority = TaskPriority::from_u32(row.priority).ok_or(Error::InvalidArgument {
                what: "task priority",
            })?;
            validate_task_input(TaskSaveInput {
                id: &row.id,
                title: &row.title,
                notes: &row.notes,
                priority,
                due_date: &row.due_date,
                completed: row.completed,
            })?;
        }
        {
            let mut guard = lock(&self.mirror);
            self.ensure_loaded(&mut guard)?;
            let is_new_live = row.deleted_at.is_none()
                && guard
                    .tasks
                    .get(&row.id)
                    .is_none_or(|r| r.deleted_at.is_some());
            if is_new_live {
                let live = guard
                    .tasks
                    .values()
                    .filter(|r| r.deleted_at.is_none())
                    .count();
                if live >= MAX_TASKS {
                    return Err(Error::InvalidArgument {
                        what: "too many tasks",
                    });
                }
            }
        }
        commit(vec![WriteOp::FlashTaskPut(row.clone())])?;
        lock(&self.mirror).tasks.insert(row.id.clone(), row);
        self.notify_changed();
        Ok(())
    }

    /// Applies a remote task deletion tombstone with echo suppression.
    pub(crate) fn sync_delete_task<F>(
        &self,
        id: &str,
        deleted_at_ms: i64,
        commit: F,
    ) -> Result<(), Error>
    where
        F: FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    {
        let existing = {
            let mut guard = lock(&self.mirror);
            self.ensure_loaded(&mut guard)?;
            guard.tasks.get(id).cloned()
        };
        let Some(mut row) = existing else {
            return Ok(());
        };
        if row.deleted_at.is_some() {
            return Ok(());
        }
        commit(vec![WriteOp::FlashTaskSoftDelete {
            id: id.to_owned(),
            deleted_at: deleted_at_ms,
            updated_at: deleted_at_ms,
        }])?;
        row.deleted_at = Some(deleted_at_ms);
        row.updated_at = deleted_at_ms;
        lock(&self.mirror).tasks.insert(row.id.clone(), row);
        self.notify_changed();
        Ok(())
    }

    /// Current UTC civil date string (`YYYY-MM-DD`) from the core clock.
    #[must_use]
    pub(crate) fn today_str(&self) -> String {
        format_civil_date(civil_date_from_unix_ms(self.clock.now_ms()))
    }

    fn ensure_loaded(&self, mirror: &mut NotesMirror) -> Result<(), Error> {
        if mirror.loaded {
            return Ok(());
        }
        let reader = open_reader(&self.db_dir)?;
        for row in reader.load_flash_notes(true)? {
            mirror.notes.insert(row.id.clone(), row);
        }
        for row in reader.load_flash_tasks(true)? {
            mirror.tasks.insert(row.id.clone(), row);
        }
        mirror.loaded = true;
        debug!(
            target: "flash::notes",
            notes = mirror.notes.len(),
            tasks = mirror.tasks.len(),
            "loaded notes and tasks mirror"
        );
        Ok(())
    }

    fn commit_local(&self, ops: Vec<WriteOp>, sync_key: String) -> Result<(), Error> {
        let hook = lock(&self.sync_commit).clone();
        if let Some(commit) = hook {
            commit(ops, sync_key)
        } else if let Some(writer) = lock(&self.writer).clone() {
            writer.commit(ops)
        } else {
            Err(Error::ShuttingDown)
        }
    }

    fn notify_changed(&self) {
        self.search.mark_stale();
        self.search.post(Notice::NotesChanged);
    }

    fn next_record_id(&self) -> String {
        let mut bytes = [0u8; RECORD_ID_BYTES];
        if let Some(random) = &self.random {
            random.made_reader().fill(&mut bytes);
        } else {
            let seq = self.id_seq.fetch_add(1, AtomicOrdering::Relaxed);
            let now = self.clock.now_ms();
            let mut hasher = blake3::Hasher::new();
            hasher.update(ID_DOMAIN);
            hasher.update(&now.to_le_bytes());
            hasher.update(&seq.to_le_bytes());
            let hash = hasher.finalize();
            bytes.copy_from_slice(&hash.as_bytes()[..RECORD_ID_BYTES]);
        }
        let mut out = String::with_capacity(RECORD_ID_BYTES * 2);
        for b in bytes {
            let _ = write!(out, "{b:02x}");
        }
        out
    }
}

fn note_from_row(row: &FlashNoteRow) -> FlashNote {
    FlashNote {
        id: row.id.clone(),
        title: row.title.clone(),
        body: row.body.clone(),
        pinned: row.pinned,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

fn task_from_row(row: &FlashTaskRow) -> FlashTask {
    FlashTask {
        id: row.id.clone(),
        title: row.title.clone(),
        notes: row.notes.clone(),
        priority: TaskPriority::from_u32(row.priority).unwrap_or(TaskPriority::None),
        due_date: row.due_date.clone(),
        completed: row.completed,
        completed_at: row.completed_at.unwrap_or(0),
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

fn sort_notes(notes: &mut [FlashNote]) {
    notes.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
            .then_with(|| a.id.cmp(&b.id))
    });
}

fn task_bucket(task: &FlashTask, today: &str) -> u8 {
    if task.completed {
        return 4;
    }
    if task.due_date.is_empty() {
        return 3;
    }
    match task.due_date.as_str().cmp(today) {
        Ordering::Less => 0,    // Overdue
        Ordering::Equal => 1,   // Today
        Ordering::Greater => 2, // Upcoming
    }
}

fn sort_tasks(tasks: &mut [FlashTask], today: &str) {
    tasks.sort_by(|a, b| {
        task_bucket(a, today)
            .cmp(&task_bucket(b, today))
            .then_with(|| {
                if a.completed && b.completed {
                    b.completed_at.cmp(&a.completed_at)
                } else {
                    a.due_date
                        .cmp(&b.due_date)
                        .then_with(|| b.priority.cmp(&a.priority))
                        .then_with(|| b.updated_at.cmp(&a.updated_at))
                }
            })
            .then_with(|| a.id.cmp(&b.id))
    });
}

fn validate_id(id: &str, what: &'static str) -> Result<(), Error> {
    if id.is_empty() || id.len() > MAX_RECORD_ID_BYTES || id.chars().any(char::is_control) {
        return Err(Error::InvalidArgument { what });
    }
    Ok(())
}

fn validate_note_input(input: NoteSaveInput<'_>) -> Result<(), Error> {
    if !input.id.is_empty() {
        validate_id(input.id, "note id")?;
    }
    if input.title.len() > MAX_NOTE_TITLE_BYTES || has_disallowed_line_control(input.title) {
        return Err(Error::InvalidArgument { what: "note title" });
    }
    if input.body.len() > MAX_NOTE_BODY_BYTES || has_disallowed_body_control(input.body) {
        return Err(Error::InvalidArgument { what: "note body" });
    }
    if input.title.trim().is_empty() && input.body.trim().is_empty() {
        return Err(Error::InvalidArgument { what: "note title" });
    }
    Ok(())
}

fn validate_task_input(input: TaskSaveInput<'_>) -> Result<(), Error> {
    if !input.id.is_empty() {
        validate_id(input.id, "task id")?;
    }
    let title = input.title.trim();
    if title.is_empty()
        || input.title.len() > MAX_TASK_TITLE_BYTES
        || has_disallowed_line_control(input.title)
    {
        return Err(Error::InvalidArgument { what: "task title" });
    }
    if input.notes.len() > MAX_TASK_NOTES_BYTES || has_disallowed_body_control(input.notes) {
        return Err(Error::InvalidArgument { what: "task notes" });
    }
    let due = input.due_date.trim();
    if !due.is_empty() && (due.len() > MAX_DUE_DATE_BYTES || !is_valid_civil_date(due)) {
        return Err(Error::InvalidArgument { what: "due date" });
    }
    Ok(())
}

fn has_disallowed_line_control(s: &str) -> bool {
    s.chars().any(char::is_control)
}

fn has_disallowed_body_control(s: &str) -> bool {
    s.chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}
