//! Batch Rename plugin (`Scope::BatchRename`, `PluginId::BATCH_RENAME`).
//!
//! Operates purely in Rust (`#![forbid(unsafe_code)]`) on the items held in [`FileBufferState`],
//! backed by [`super::batch_rename_engine`] for parsing, conflict verification, and atomic
//! two-phase renaming with single-step Undo.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::batch_rename_engine::verify_rename_pairs;
pub use super::batch_rename_engine::{
    RenamePlan, RenamePreviewItem, RenameRule, apply_rule_to_name, execute_two_phase_rename,
    parse_rename_rule, plan_batch_rename, validate_target_filename,
};
use super::buffer_plugin::{abbreviate_home, file_name_of, plural};
use super::buffer_state::FileBufferState;
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, ENTER, RowAction, RowPlace, Shortcut};
use crate::sync::lock;

const APPLY_PREFIX: &str = "apply:";
const PRESET_PREFIX: &str = "preset:";
const UNDO_ID: &str = "undo";
const OPEN_BUFFER_ID: &str = "open_buffer";
const PREVIEW_PREFIX: &str = "preview:";

const APPLY_ACTION: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Apply Batch Rename",
    "Apply Batch Rename",
)];

const UNDO_ACTION: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Undo Last Batch Rename",
    "Undo Last Batch Rename",
)];

const PRESET_ACTION: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Use Rule",
    "Use Rule",
)];

const OPEN_BUFFER_ACTION: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Open File Buffer",
    "Open File Buffer",
)];

/// Batch Rename plugin (`Scope::BatchRename`).
pub struct BatchRenamePlugin {
    enabled: bool,
    buffer: Arc<FileBufferState>,
    home: Option<PathBuf>,
}

impl std::fmt::Debug for BatchRenamePlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BatchRenamePlugin")
            .field("enabled", &self.enabled)
            .field("buffered", &self.buffer.len())
            .finish_non_exhaustive()
    }
}

impl BatchRenamePlugin {
    /// Creates the Batch Rename plugin backed by `buffer`.
    #[must_use]
    pub fn new(enabled: bool, buffer: Arc<FileBufferState>, home: Option<PathBuf>) -> Self {
        Self {
            enabled,
            buffer,
            home,
        }
    }
}

impl Plugin for BatchRenamePlugin {
    fn id(&self) -> u16 {
        PluginId::BATCH_RENAME
    }

    fn name(&self) -> &'static str {
        "batch_rename"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::BatchRename
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::BatchRename
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(BatchRenameView {
            items: self.buffer.snapshot(),
            undo_count: self.buffer.undo_count(),
            home: self.home.clone(),
            cached: Mutex::new(None),
        })
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let slice: &[RowAction] = if stable_id.starts_with(APPLY_PREFIX) {
            &APPLY_ACTION
        } else if stable_id == UNDO_ID {
            &UNDO_ACTION
        } else if stable_id.starts_with(PRESET_PREFIX) {
            &PRESET_ACTION
        } else if stable_id == OPEN_BUFFER_ID {
            &OPEN_BUFFER_ACTION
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
                what: "batch_rename",
            });
        }
        if pick != Pick::Primary {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        if stable_id == OPEN_BUFFER_ID {
            return Ok(Action::ShowList("file_buffer".to_owned()));
        }
        if stable_id == UNDO_ID {
            return Ok(self.execute_undo());
        }
        if let Some(preset) = stable_id.strip_prefix(PRESET_PREFIX) {
            return Ok(Action::SetQuery(preset.to_owned()));
        }
        if let Some(rule_query) = stable_id.strip_prefix(APPLY_PREFIX) {
            return Ok(self.execute_apply(rule_query));
        }
        if stable_id.starts_with(PREVIEW_PREFIX) {
            return Ok(Action::ShowMessage(
                "Select the top Apply row to run Batch Rename".to_owned(),
            ));
        }
        Err(Error::NotFound {
            what: "batch_rename_item",
        })
    }
}

impl BatchRenamePlugin {
    fn execute_apply(&self, rule_query: &str) -> Action {
        let items = self.buffer.snapshot();
        if items.is_empty() {
            return Action::ShowMessage("File Buffer is empty".to_owned());
        }
        let rule = match parse_rename_rule(rule_query) {
            Ok(rule) => rule,
            Err(msg) => return Action::ShowMessage(format!("Invalid rule: {msg}")),
        };
        let plan = plan_batch_rename(&items, &rule);
        if let Some(conflict) = plan.first_conflict {
            return Action::ShowMessage(format!("Rename blocked: {conflict}"));
        }
        let pairs: Vec<(PathBuf, PathBuf)> = plan
            .items
            .into_iter()
            .filter(|item| item.changes)
            .map(|item| (item.src, item.dst))
            .collect();
        if pairs.is_empty() {
            return Action::ShowMessage("No filenames changed".to_owned());
        }
        match execute_two_phase_rename(&pairs) {
            Ok(()) => {
                let count = pairs.len();
                self.buffer.record_batch_rename(&pairs);
                Action::ShowMessage(format!(
                    "Renamed {count} {}",
                    plural(count, "file", "files")
                ))
            }
            Err(err) => Action::ShowMessage(format!("Rename failed (rolled back): {err}")),
        }
    }

    fn execute_undo(&self) -> Action {
        let Some(pairs) = self.buffer.peek_undo() else {
            return Action::ShowMessage("Nothing to undo".to_owned());
        };
        if let Err(conflict) = verify_rename_pairs(&pairs) {
            return Action::ShowMessage(format!("Undo blocked: {conflict}"));
        }
        match execute_two_phase_rename(&pairs) {
            Ok(()) => {
                let count = pairs.len();
                self.buffer.commit_undo(&pairs);
                Action::ShowMessage(format!(
                    "Undid last batch rename ({count} {})",
                    plural(count, "file", "files")
                ))
            }
            Err(err) => Action::ShowMessage(format!("Undo failed (rolled back): {err}")),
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

struct BatchRenameView {
    items: Vec<PathBuf>,
    undo_count: usize,
    home: Option<PathBuf>,
    cached: Mutex<Option<(String, Vec<PreparedRow>)>>,
}

impl BatchRenameView {
    fn evaluate(&self, raw_in: &str) -> Vec<PreparedRow> {
        let raw = raw_in.trim();
        if raw.eq_ignore_ascii_case("undo") && self.undo_count > 0 {
            return vec![self.undo_row(u16::MAX)];
        }
        if raw.is_empty() {
            return self.empty_query_rows();
        }
        if self.items.is_empty() {
            return vec![PreparedRow {
                stable_id: OPEN_BUFFER_ID.to_owned(),
                kind: RecordKind::Command,
                title: "File Buffer is empty".to_owned(),
                subtitle: "Add files to the File Buffer to preview and apply this rename"
                    .to_owned(),
                icon_key: "files.buffer".to_owned(),
                accessory: "Open Buffer".to_owned(),
                tier: Tier::Exact,
                score: u16::MAX,
            }];
        }

        let rule = match parse_rename_rule(raw) {
            Ok(rule) => rule,
            Err(err_msg) => {
                return vec![PreparedRow {
                    stable_id: format!("{APPLY_PREFIX}{raw}"),
                    kind: RecordKind::Command,
                    title: "Invalid rename rule".to_owned(),
                    subtitle: err_msg,
                    icon_key: "files.batch_rename".to_owned(),
                    accessory: "Error".to_owned(),
                    tier: Tier::Exact,
                    score: u16::MAX,
                }];
            }
        };

        let plan = plan_batch_rename(&self.items, &rule);
        let (header_title, header_subtitle, header_acc) =
            if let Some(conflict) = &plan.first_conflict {
                (
                    "Rename blocked: conflict detected".to_owned(),
                    conflict.clone(),
                    "Blocked",
                )
            } else if plan.change_count == 0 {
                (
                    "No filenames would change".to_owned(),
                    "Adjust the template or pattern to rename buffered files".to_owned(),
                    "0 changes",
                )
            } else {
                let unit = plural(plan.change_count, "file", "files");
                (
                    format!("Apply Batch Rename ({} {unit})", plan.change_count),
                    "Two-phase atomic rename with single-step Undo".to_owned(),
                    "Ready",
                )
            };

        let mut rows = Vec::with_capacity(plan.items.len() + 1);
        rows.push(PreparedRow {
            stable_id: format!("{APPLY_PREFIX}{raw}"),
            kind: RecordKind::Command,
            title: header_title,
            subtitle: header_subtitle,
            icon_key: "files.batch_rename".to_owned(),
            accessory: header_acc.to_owned(),
            tier: Tier::Exact,
            score: u16::MAX,
        });

        for (idx, item) in plan.items.iter().enumerate() {
            let parent = item.src.parent().unwrap_or(&item.src);
            let subtitle = item
                .conflict
                .clone()
                .unwrap_or_else(|| abbreviate_home(parent, self.home.as_deref()));
            let accessory = if item.conflict.is_some() {
                "Conflict"
            } else if item.changes {
                "Rename"
            } else {
                "Unchanged"
            };
            let path_str = item.src.to_string_lossy().into_owned();
            rows.push(PreparedRow {
                stable_id: format!("{PREVIEW_PREFIX}{idx}"),
                kind: RecordKind::File,
                title: format!("{} \u{2192} {}", item.old_name, item.new_name),
                subtitle,
                icon_key: path_str,
                accessory: accessory.to_owned(),
                tier: Tier::Prefix,
                score: (u16::MAX - 1).saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX)),
            });
        }
        rows
    }

    fn empty_query_rows(&self) -> Vec<PreparedRow> {
        let mut rows = Vec::with_capacity(self.items.len() + 4);
        if self.undo_count > 0 {
            rows.push(self.undo_row(u16::MAX));
        }
        if self.items.is_empty() {
            rows.push(PreparedRow {
                stable_id: OPEN_BUFFER_ID.to_owned(),
                kind: RecordKind::Command,
                title: "File Buffer is empty".to_owned(),
                subtitle: "Add files to the File Buffer first, then reopen Batch Rename".to_owned(),
                icon_key: "files.buffer".to_owned(),
                accessory: "Open Buffer".to_owned(),
                tier: Tier::Exact,
                score: u16::MAX - 1,
            });
            return rows;
        }
        let presets: [(&str, &str, &str); 3] = [
            (
                "preset:{name}_{n:03}.{ext}",
                "Template: {name}_{n:03}.{ext}",
                "Placeholders: {name}, {ext}, {n}, {n:03}, {lower}, {upper}, {parent}",
            ),
            (
                "preset:s/ /_/g",
                "Find & Replace: s/old/new/g",
                "Replace text across buffered filenames (flags: g, i, 1)",
            ),
            (
                "preset:r/^(.+)\\.([^.]+)$/$1_v2.$2/",
                "Regex Replace: r/pattern/repl/",
                "Linear-time regex with $1..$16 capture groups (flags: g, i, 1)",
            ),
        ];
        for (idx, (id, title, subtitle)) in presets.iter().enumerate() {
            rows.push(PreparedRow {
                stable_id: (*id).to_owned(),
                kind: RecordKind::Command,
                title: (*title).to_owned(),
                subtitle: (*subtitle).to_owned(),
                icon_key: "files.batch_rename".to_owned(),
                accessory: "Preset".to_owned(),
                tier: Tier::Exact,
                score: (u16::MAX - 10).saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX)),
            });
        }
        for (idx, path) in self.items.iter().enumerate() {
            let path_str = path.to_string_lossy().into_owned();
            let parent = path.parent().unwrap_or(path);
            rows.push(PreparedRow {
                stable_id: format!("{PREVIEW_PREFIX}{idx}"),
                kind: RecordKind::File,
                title: file_name_of(path),
                subtitle: abbreviate_home(parent, self.home.as_deref()),
                icon_key: path_str,
                accessory: "Buffered".to_owned(),
                tier: Tier::Prefix,
                score: (u16::MAX - 100).saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX)),
            });
        }
        rows
    }

    fn undo_row(&self, score: u16) -> PreparedRow {
        PreparedRow {
            stable_id: UNDO_ID.to_owned(),
            kind: RecordKind::Command,
            title: format!(
                "Undo Last Batch Rename ({} {})",
                self.undo_count,
                plural(self.undo_count, "file", "files")
            ),
            subtitle: "Restore filenames from the previous batch rename".to_owned(),
            icon_key: "files.batch_rename".to_owned(),
            accessory: "Undo".to_owned(),
            tier: Tier::Exact,
            score,
        }
    }
}

impl PluginView for BatchRenameView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let mut guard = lock(&self.cached);
        let rows = match guard.as_ref() {
            Some((cached_raw, rows)) if cached_raw == q.raw => rows,
            _ => {
                let evaluated = self.evaluate(q.raw);
                &guard.insert((q.raw.to_owned(), evaluated)).1
            }
        };
        for (idx, row) in rows.iter().enumerate() {
            out.push(Hit {
                plugin: PluginId::BATCH_RENAME,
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
            let evaluated = self.evaluate(input.raw);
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
