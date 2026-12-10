//! Multi-File Basket / File Buffer plugin (`Scope::FileBuffer`, `PluginId::FILE_BUFFER`).
//!
//! Collects files and folders in RAM from `files`, `folder_browse`, `downloads`, `recent_files`,
//! `large_files`, and `file_selection` rows, then runs bulk operations purely in Rust:
//! - Batch Rename (`Scope::BatchRename`)
//! - Copy Paths
//! - Move All to Folder (`move <dir>`)
//! - Copy All to Folder (`copy <dir>`)
//! - Create Archive (`.zip`, pure-Rust stored ZIP writer)
//! - Clear Buffer / Remove individual items

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use flash_index::view::is_dir;
use flash_index::{DIR, PACKAGE};
use flash_search::{
    Candidate, DefaultMatcher, FoldedQuery, Hit, Matcher, NO_KEY, Pass, Query, Sink, Tier,
};

use super::buffer_state::{
    BufferAddOutcome, BufferToggleOutcome, FileBufferState, clean_path, is_protected_system_path,
    normalized_key,
};
use super::zip_writer::create_zip_archive;
use super::{FilesPlugin, FilesView};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{
    ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowActionKind, RowPlace, Shortcut,
};
use crate::sync::lock;

#[cfg(test)]
mod tests;
mod transfer;

use transfer::{copy_items_to_dir, move_items_to_dir};

const ACT_PREFIX: &str = "act:";
const ITEM_PREFIX: &str = "item:";
const MOVE_DEST_PREFIX: &str = "move:";
const COPY_DEST_PREFIX: &str = "copy:";
const MAX_FOLDER_SUGGESTIONS: usize = 30;

#[cfg(not(target_os = "windows"))]
const PATH_LIST_LINE_BREAK: &str = "\n";
#[cfg(target_os = "windows")]
const PATH_LIST_LINE_BREAK: &str = "\r\n";

/// Row action appended to file/folder rows (`Pick::Action4`) when the path is not yet buffered.
pub(crate) const ADD_TO_BUFFER_ACTION: RowAction =
    RowAction::activate_unkeyed(Pick::Action4, "Add to File Buffer", "Add to File Buffer");

/// Row action appended to file/folder rows (`Pick::Action4`) when the path is already buffered.
pub(crate) const REMOVE_FROM_BUFFER_ACTION: RowAction = RowAction::activate_unkeyed(
    Pick::Action4,
    "Remove from File Buffer",
    "Remove from File Buffer",
);

/// Row action appended to `FileSelectionPlugin` summary rows (`Pick::Action4`).
pub(crate) const ADD_ALL_TO_BUFFER_ACTION: RowAction = RowAction::activate_unkeyed(
    Pick::Action4,
    "Add All to File Buffer",
    "Add All to File Buffer",
);

const ACTION_ROW_ENTER: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Run Action",
    "Run Action",
)];

const MOVE_ROW_ENTER: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Move All Here",
    "Move All Here",
)];

const COPY_ROW_ENTER: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Copy All Here",
    "Copy All Here",
)];

#[cfg(not(target_os = "windows"))]
const REVEAL_TITLE: &str = "Reveal in Finder";
#[cfg(target_os = "windows")]
const REVEAL_TITLE: &str = "Show in Explorer";

const ITEM_ROW_ACTIONS: [RowAction; 4] = [
    RowAction::activate(Pick::Primary, ENTER, "Open", "Open"),
    RowAction::activate(Pick::Alternate, PRIMARY_ENTER, REVEAL_TITLE, REVEAL_TITLE),
    RowAction::activate_unkeyed(
        Pick::Action3,
        "Remove from File Buffer",
        "Remove from File Buffer",
    ),
    RowAction::other(RowActionKind::CopyPath, None, "Copy Path"),
];

/// Converts a [`BufferToggleOutcome`] into a user-facing in-panel [`Action::ShowMessage`].
#[must_use]
pub(crate) fn toggle_outcome_action(outcome: BufferToggleOutcome) -> Action {
    let msg = match outcome {
        BufferToggleOutcome::Added(total) => format!(
            "Added to File Buffer ({total} {})",
            plural(total, "item", "items")
        ),
        BufferToggleOutcome::Removed(total) => {
            format!("Removed from File Buffer ({total} remaining)")
        }
        BufferToggleOutcome::Skipped(BufferAddOutcome::Missing) => {
            "Cannot add to File Buffer: file not found".to_owned()
        }
        BufferToggleOutcome::Skipped(BufferAddOutcome::Dataless) => {
            "Cannot add to File Buffer: cloud-only file not downloaded".to_owned()
        }
        BufferToggleOutcome::Skipped(BufferAddOutcome::Protected) => {
            "Cannot add protected system path to File Buffer".to_owned()
        }
        BufferToggleOutcome::Skipped(BufferAddOutcome::Full) => "File Buffer is full".to_owned(),
        BufferToggleOutcome::Skipped(BufferAddOutcome::Duplicate | BufferAddOutcome::Added) => {
            "Already in File Buffer".to_owned()
        }
    };
    Action::ShowMessage(msg)
}

/// Multi-File Buffer plugin (`Scope::FileBuffer`).
pub struct FileBufferPlugin {
    enabled: bool,
    buffer: Arc<FileBufferState>,
    files: Arc<FilesPlugin>,
}

impl std::fmt::Debug for FileBufferPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileBufferPlugin")
            .field("enabled", &self.enabled)
            .field("len", &self.buffer.len())
            .finish_non_exhaustive()
    }
}

impl FileBufferPlugin {
    /// Creates the File Buffer plugin sharing `buffer` and `files`.
    #[must_use]
    pub fn new(enabled: bool, buffer: Arc<FileBufferState>, files: Arc<FilesPlugin>) -> Self {
        Self {
            enabled,
            buffer,
            files,
        }
    }

    /// Returns the shared RAM-only buffer state.
    #[must_use]
    pub fn state(&self) -> &Arc<FileBufferState> {
        &self.buffer
    }
}

impl Plugin for FileBufferPlugin {
    fn id(&self) -> u16 {
        PluginId::FILE_BUFFER
    }

    fn name(&self) -> &'static str {
        "file_buffer"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::FileBuffer
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::FileBuffer
    }

    fn view(&self) -> Arc<dyn PluginView> {
        let shared = self.files.shared();
        Arc::new(FileBufferView {
            items: self.buffer.snapshot(),
            undo_count: self.buffer.undo_count(),
            files_view: shared.view.load_full(),
            home: shared.home.clone(),
            cached: Mutex::new(None),
        })
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let slice: &[RowAction] = if stable_id.starts_with(ACT_PREFIX) {
            &ACTION_ROW_ENTER
        } else if stable_id.starts_with(MOVE_DEST_PREFIX) {
            &MOVE_ROW_ENTER
        } else if stable_id.starts_with(COPY_DEST_PREFIX) {
            &COPY_ROW_ENTER
        } else if stable_id.starts_with(ITEM_PREFIX) {
            &ITEM_ROW_ACTIONS
        } else {
            return;
        };
        for action in slice {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound {
                what: "file_buffer",
            });
        }
        if let Some(act) = stable_id.strip_prefix(ACT_PREFIX) {
            if pick != Pick::Primary {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            return self.activate_bulk_action(act);
        }
        if let Some(dest) = stable_id.strip_prefix(MOVE_DEST_PREFIX) {
            if pick != Pick::Primary {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            return Ok(self.execute_move_to(Path::new(dest)));
        }
        if let Some(dest) = stable_id.strip_prefix(COPY_DEST_PREFIX) {
            if pick != Pick::Primary {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            return Ok(self.execute_copy_to(Path::new(dest)));
        }
        if let Some(raw_path) = stable_id.strip_prefix(ITEM_PREFIX) {
            let path = PathBuf::from(raw_path);
            if !self.buffer.contains(&path) {
                return Err(Error::NotFound {
                    what: "file_buffer_item",
                });
            }
            return match pick {
                Pick::Primary => Ok(Action::OpenFile(raw_path.to_owned())),
                Pick::Alternate => Ok(Action::RevealFile(raw_path.to_owned())),
                Pick::Action3 | Pick::Action4 => {
                    let _ = self.buffer.remove_path(&path);
                    let remaining = self.buffer.len();
                    Ok(Action::ShowMessage(format!(
                        "Removed from File Buffer ({remaining} remaining)"
                    )))
                }
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }
        Err(Error::NotFound {
            what: "file_buffer_item",
        })
    }
}

impl FileBufferPlugin {
    fn activate_bulk_action(&self, act: &str) -> Result<Action, Error> {
        let items = self.buffer.snapshot();
        match act {
            "empty_hint" => Ok(Action::ShowList("files".to_owned())),
            "batch_rename" => Ok(Action::ShowList("batch_rename".to_owned())),
            "copy_paths" => {
                if items.is_empty() {
                    return Ok(Action::ShowMessage("File Buffer is empty".to_owned()));
                }
                let joined = items
                    .iter()
                    .map(|p| p.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(PATH_LIST_LINE_BREAK);
                Ok(Action::CopyText(joined))
            }
            "move_to" => Ok(Action::SetQuery("move ".to_owned())),
            "copy_to" => Ok(Action::SetQuery("copy ".to_owned())),
            "archive_zip" => {
                if items.is_empty() {
                    return Ok(Action::ShowMessage("File Buffer is empty".to_owned()));
                }
                match create_zip_archive(&items, None) {
                    Ok(summary) => Ok(Action::RevealFile(
                        summary.path.to_string_lossy().into_owned(),
                    )),
                    Err(err) => Ok(Action::ShowMessage(format!("Archive failed: {err}"))),
                }
            }
            "clear" => {
                let count = self.buffer.clear();
                Ok(Action::ShowMessage(format!(
                    "Cleared File Buffer ({count} {})",
                    plural(count, "item", "items")
                )))
            }
            _ => Err(Error::NotFound {
                what: "file_buffer_action",
            }),
        }
    }

    fn execute_move_to(&self, dest_dir: &Path) -> Action {
        let items = self.buffer.snapshot();
        match move_items_to_dir(&items, dest_dir) {
            Ok(moves) => {
                let count = moves.len();
                self.buffer.update_moved_paths(&moves);
                let folder = file_name_of(dest_dir);
                Action::ShowMessage(format!(
                    "Moved {count} {} to {folder}",
                    plural(count, "item", "items")
                ))
            }
            Err(msg) => Action::ShowMessage(format!("Move blocked: {msg}")),
        }
    }

    fn execute_copy_to(&self, dest_dir: &Path) -> Action {
        let items = self.buffer.snapshot();
        match copy_items_to_dir(&items, dest_dir) {
            Ok(count) => {
                let folder = file_name_of(dest_dir);
                Action::ShowMessage(format!(
                    "Copied {count} {} to {folder}",
                    plural(count, "item", "items")
                ))
            }
            Err(msg) => Action::ShowMessage(format!("Copy blocked: {msg}")),
        }
    }
}

#[derive(Clone)]
struct PreparedRow {
    stable_id: String,
    kind: RecordKind,
    title: String,
    subtitle: String,
    icon_key: String,
    accessory: String,
    tier: Tier,
    score: u16,
}

struct FileBufferView {
    items: Vec<PathBuf>,
    undo_count: usize,
    files_view: Arc<FilesView>,
    home: Option<PathBuf>,
    cached: Mutex<Option<(String, Vec<PreparedRow>)>>,
}

#[derive(Clone, Copy)]
enum TransferMode {
    Move,
    Copy,
}

impl FileBufferView {
    fn evaluate(&self, raw: &str, out_cancel: Option<&Sink<'_>>) -> Vec<PreparedRow> {
        let trimmed = raw.trim_start();
        if let Some(rest) = strip_prefix_ignore_ascii_case(trimmed, "move ") {
            return self.folder_picker_rows(TransferMode::Move, rest, out_cancel);
        }
        if let Some(rest) = strip_prefix_ignore_ascii_case(trimmed, "copy ") {
            return self.folder_picker_rows(TransferMode::Copy, rest, out_cancel);
        }
        if self.items.is_empty() {
            return self.empty_rows();
        }
        self.populated_rows(trimmed)
    }

    fn empty_rows(&self) -> Vec<PreparedRow> {
        let mut rows = Vec::with_capacity(2);
        if self.undo_count > 0 {
            rows.push(PreparedRow {
                stable_id: "act:batch_rename".to_owned(),
                kind: RecordKind::Command,
                title: format!(
                    "Undo Last Batch Rename ({} {})",
                    self.undo_count,
                    plural(self.undo_count, "file", "files")
                ),
                subtitle: "Open Batch Rename to undo the previous rename".to_owned(),
                icon_key: "files.batch_rename".to_owned(),
                accessory: "Batch Rename".to_owned(),
                tier: Tier::Exact,
                score: u16::MAX,
            });
        }
        rows.push(PreparedRow {
            stable_id: "act:empty_hint".to_owned(),
            kind: RecordKind::Command,
            title: "File Buffer is empty".to_owned(),
            subtitle:
                "Use 'Add to File Buffer' from Files, Browse Folders, Downloads, or Selection"
                    .to_owned(),
            icon_key: "files.buffer".to_owned(),
            accessory: "0 items".to_owned(),
            tier: Tier::Exact,
            score: u16::MAX - 1,
        });
        rows
    }

    fn populated_rows(&self, filter: &str) -> Vec<PreparedRow> {
        let mut folded = FoldedQuery::new();
        let mut matcher = DefaultMatcher::new();
        let has_filter = !filter.is_empty();
        if has_filter {
            folded.set(filter);
            matcher.prepare(&folded);
        }
        let mut cand_buf = Vec::with_capacity(1);
        let mut rows = Vec::with_capacity(6 + self.items.len());
        self.push_bulk_action_rows(has_filter, &mut matcher, &mut cand_buf, &mut rows);
        self.push_buffered_item_rows(has_filter, &mut matcher, &mut cand_buf, &mut rows);
        rows
    }

    fn push_bulk_action_rows(
        &self,
        has_filter: bool,
        matcher: &mut DefaultMatcher,
        cand_buf: &mut Vec<Candidate>,
        rows: &mut Vec<PreparedRow>,
    ) {
        let count = self.items.len();
        let unit = plural(count, "item", "items");
        let count_badge = format!("{count} {unit}");
        let rename_title = format!("Batch Rename {count} {unit}\u{2026}");
        let copy_paths_title = if count == 1 {
            "Copy Path".to_owned()
        } else {
            format!("Copy {count} Paths")
        };
        let clear_title = format!("Clear File Buffer ({count} {unit})");
        let bulk_actions: [(&str, &str, &str, &str); 6] = [
            (
                "act:batch_rename",
                &rename_title,
                "Open Batch Rename with template, find/replace, or regex preview",
                "files.batch_rename",
            ),
            (
                "act:copy_paths",
                &copy_paths_title,
                "Copy every buffered path to the clipboard",
                "files.buffer",
            ),
            (
                "act:move_to",
                "Move All to Folder\u{2026}",
                "Type a destination folder name or path (move <dir>)",
                "files.buffer",
            ),
            (
                "act:copy_to",
                "Copy All to Folder\u{2026}",
                "Type a destination folder name or path (copy <dir>)",
                "files.buffer",
            ),
            (
                "act:archive_zip",
                "Create Archive (.zip)",
                "Create Archive.zip beside the first buffered item",
                "files.buffer",
            ),
            (
                "act:clear",
                &clear_title,
                "Remove all items from the RAM-only buffer",
                "files.buffer",
            ),
        ];
        for (idx, (id, title, subtitle, icon_key)) in bulk_actions.iter().enumerate() {
            let score = if has_filter {
                let lower = title.to_lowercase();
                cand_buf.clear();
                matcher.match_batch(&[lower.as_str()], 0, Pass::Exact, cand_buf);
                let Some(c) = cand_buf.first() else {
                    continue;
                };
                c.score.saturating_add(1_000)
            } else {
                u16::MAX.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX))
            };
            rows.push(PreparedRow {
                stable_id: (*id).to_owned(),
                kind: RecordKind::Command,
                title: (*title).to_owned(),
                subtitle: (*subtitle).to_owned(),
                icon_key: (*icon_key).to_owned(),
                accessory: count_badge.clone(),
                tier: Tier::Exact,
                score,
            });
        }
    }

    fn push_buffered_item_rows(
        &self,
        has_filter: bool,
        matcher: &mut DefaultMatcher,
        cand_buf: &mut Vec<Candidate>,
        rows: &mut Vec<PreparedRow>,
    ) {
        for (idx, path) in self.items.iter().enumerate() {
            let name = file_name_of(path);
            let score = if has_filter {
                let lower = name.to_lowercase();
                cand_buf.clear();
                matcher.match_batch(&[lower.as_str()], 0, Pass::Exact, cand_buf);
                let Some(c) = cand_buf.first() else {
                    continue;
                };
                c.score
            } else {
                (u16::MAX - 100).saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX))
            };
            let path_str = path.to_string_lossy().into_owned();
            let is_directory = fs::symlink_metadata(path).is_ok_and(|m| m.is_dir());
            let parent = path.parent().unwrap_or(path);
            rows.push(PreparedRow {
                stable_id: format!("{ITEM_PREFIX}{path_str}"),
                kind: if is_directory {
                    RecordKind::Dir
                } else {
                    RecordKind::File
                },
                title: name,
                subtitle: abbreviate_home(parent, self.home.as_deref()),
                icon_key: path_str,
                accessory: if is_directory { "Folder" } else { "Buffered" }.to_owned(),
                tier: Tier::Prefix,
                score,
            });
        }
    }

    fn folder_picker_rows(
        &self,
        mode: TransferMode,
        filter: &str,
        out_cancel: Option<&Sink<'_>>,
    ) -> Vec<PreparedRow> {
        if self.items.is_empty() {
            return vec![PreparedRow {
                stable_id: "act:empty_hint".to_owned(),
                kind: RecordKind::Command,
                title: "File Buffer is empty".to_owned(),
                subtitle: "Add files first before moving or copying".to_owned(),
                icon_key: "files.buffer".to_owned(),
                accessory: String::new(),
                tier: Tier::Exact,
                score: u16::MAX,
            }];
        }
        let dirs = self.resolve_target_dirs(filter, out_cancel);
        let prefix = match mode {
            TransferMode::Move => MOVE_DEST_PREFIX,
            TransferMode::Copy => COPY_DEST_PREFIX,
        };
        let verb = match mode {
            TransferMode::Move => "Move",
            TransferMode::Copy => "Copy",
        };
        let count = self.items.len();
        let unit = plural(count, "item", "items");
        dirs.into_iter()
            .enumerate()
            .map(|(idx, dir)| {
                let dir_str = dir.to_string_lossy().into_owned();
                let name = file_name_of(&dir);
                PreparedRow {
                    stable_id: format!("{prefix}{dir_str}"),
                    kind: RecordKind::Dir,
                    title: format!("{verb} {count} {unit} to {name}"),
                    subtitle: abbreviate_home(&dir, self.home.as_deref()),
                    icon_key: dir_str,
                    accessory: verb.to_owned(),
                    tier: Tier::Exact,
                    score: u16::MAX.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX)),
                }
            })
            .collect()
    }

    fn resolve_target_dirs(&self, filter: &str, out_cancel: Option<&Sink<'_>>) -> Vec<PathBuf> {
        let mut results = Vec::new();
        let mut seen = HashSet::new();
        let trimmed = filter.trim();

        if let Some(explicit) = expand_typed_dir(trimmed, self.home.as_deref())
            && !is_protected_system_path(&explicit)
            && explicit.is_dir()
        {
            let cleaned = clean_path(&explicit);
            if seen.insert(normalized_key(&cleaned)) {
                results.push(cleaned);
            }
        }

        let index = &self.files_view.index;
        if index.is_empty() {
            return results;
        }
        let mut folded = FoldedQuery::new();
        let mut matcher = DefaultMatcher::new();
        let has_filter = !trimmed.is_empty();
        if has_filter {
            folded.set(trimmed);
            matcher.prepare(&folded);
        }
        let mut cand_buf: Vec<Candidate> = Vec::with_capacity(1);
        let mut scratch = String::new();
        let mut scored: Vec<(u16, PathBuf)> = Vec::new();
        for id in 0..index.len() {
            if id.trailing_zeros() >= 11 && out_cancel.is_some_and(Sink::cancelled) {
                break;
            }
            if !index.is_alive(id) {
                continue;
            }
            let flags = index.flags(id);
            if flags & DIR == 0 || !is_dir(flags) || flags & PACKAGE != 0 {
                continue;
            }
            if self.files_view.hidden_roots != 0
                && self
                    .files_view
                    .hidden
                    .as_ref()
                    .is_some_and(|h| h.contains(id))
            {
                continue;
            }
            let score = if has_filter {
                let target = index.folded(id).unwrap_or_else(|| index.name(id));
                cand_buf.clear();
                matcher.match_batch(&[target], 0, Pass::Exact, &mut cand_buf);
                let Some(cand) = cand_buf.first() else {
                    continue;
                };
                cand.score
            } else {
                500
            };
            scratch.clear();
            index.path_into(id, &mut scratch);
            let p = clean_path(Path::new(&scratch));
            if is_protected_system_path(&p) {
                continue;
            }
            scored.push((score, p));
            if !has_filter && scored.len() >= MAX_FOLDER_SUGGESTIONS * 2 {
                break;
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        for (_, dir) in scored {
            if results.len() >= MAX_FOLDER_SUGGESTIONS {
                break;
            }
            if seen.insert(normalized_key(&dir)) {
                results.push(dir);
            }
        }
        results
    }
}

impl PluginView for FileBufferView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let mut guard = lock(&self.cached);
        let rows = match guard.as_ref() {
            Some((cached_raw, rows)) if cached_raw == q.raw => rows,
            _ => {
                let evaluated = self.evaluate(q.raw, Some(out));
                &guard.insert((q.raw.to_owned(), evaluated)).1
            }
        };
        for (idx, row) in rows.iter().enumerate() {
            out.push(Hit {
                plugin: PluginId::FILE_BUFFER,
                slot: u32::try_from(idx).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                key: "",
                tier: row.tier,
                score: row.score,
                title_len: u16::try_from(row.title.len()).unwrap_or(u16::MAX),
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let mut guard = lock(&self.cached);
        if guard
            .as_ref()
            .is_none_or(|(cached_raw, _)| cached_raw != input.raw)
        {
            let evaluated = self.evaluate(input.raw, None);
            *guard = Some((input.raw.to_owned(), evaluated));
        }
        let item = guard.as_ref()?.1.get(hit.slot as usize)?.clone();
        drop(guard);
        scratch.title = item.title;
        scratch.subtitle = item.subtitle;
        scratch.icon_key = item.icon_key;
        scratch.accessory = item.accessory;
        scratch.stable_id = item.stable_id;
        Some(Row {
            kind: item.kind,
            title: &scratch.title,
            subtitle: &scratch.subtitle,
            icon_key: &scratch.icon_key,
            accessory: &scratch.accessory,
            stable_id: &scratch.stable_id,
            title_is_key: false,
            arg: "",
        })
    }
}

fn expand_typed_dir(raw: &str, home: Option<&Path>) -> Option<PathBuf> {
    if raw.is_empty() {
        return None;
    }
    if raw == "~" {
        return home.map(Path::to_path_buf);
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        return home.map(|h| h.join(rest));
    }
    let p = Path::new(raw);
    p.is_absolute().then(|| p.to_path_buf())
}

fn strip_prefix_ignore_ascii_case<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    if input.len() < prefix.len() || !input.is_char_boundary(prefix.len()) {
        return None;
    }
    let (head, tail) = input.split_at(prefix.len());
    head.eq_ignore_ascii_case(prefix).then_some(tail)
}

pub(super) fn file_name_of(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |n| n.to_string_lossy().into_owned(),
    )
}

pub(super) fn abbreviate_home(path: &Path, home: Option<&Path>) -> String {
    if let Some(home_dir) = home
        && let Ok(rel) = path.strip_prefix(home_dir)
    {
        let rel_str = rel.to_string_lossy();
        if rel_str.is_empty() {
            return "~".to_owned();
        }
        let sep = std::path::MAIN_SEPARATOR;
        return format!("~{sep}{rel_str}");
    }
    path.to_string_lossy().into_owned()
}

pub(super) fn plural<'a>(count: usize, one: &'a str, many: &'a str) -> &'a str {
    if count == 1 { one } else { many }
}
