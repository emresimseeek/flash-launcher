//! `Scope::DesktopTidy` plugin implementation.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::engine::{
    TidyPlan, apply_desktop_tidy, compact_summary_line, default_desktop_dir, format_plan_preview,
    load_undo_record, plan_desktop_tidy, undo_last_tidy,
};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::plugins::duplicate_finder::scanner::format_bytes;
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
use crate::sync::lock;

const APPLY_ID: &str = "tidy:apply";
const UNDO_ID: &str = "tidy:undo";
const CLEAN_ID: &str = "tidy:clean";
const CAT_PREFIX: &str = "tidy:cat:";
const MOVE_PREFIX: &str = "tidy:move:";

const APPLY_ACTIONS: [RowAction; 2] = [
    RowAction::activate(Pick::Primary, ENTER, "Apply Desktop Tidy", "Tidy Now"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Dry-Run Preview",
        "Copy Preview",
    ),
];

const UNDO_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Undo Last Tidy",
    "Undo",
)];

const PREVIEW_ACTIONS: [RowAction; 2] = [
    RowAction::activate(Pick::Primary, ENTER, "Reveal File", "Reveal"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Destination Path",
        "Copy Path",
    ),
];

const INFO_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Copy Dry-Run Preview",
    "Copy Preview",
)];

/// Shared state for `DesktopTidyPlugin` with injectable Desktop directory for tests.
pub struct DesktopTidyState {
    data_dir: PathBuf,
    desktop_override: Mutex<Option<PathBuf>>,
}

impl std::fmt::Debug for DesktopTidyState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DesktopTidyState").finish_non_exhaustive()
    }
}

impl DesktopTidyState {
    /// Creates state storing its atomic undo manifest inside `data_dir`.
    #[must_use]
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            desktop_override: Mutex::new(None),
        }
    }

    /// Overrides the Desktop directory (used by tests).
    pub fn set_desktop_override(&self, dir: PathBuf) {
        *lock(&self.desktop_override) = Some(dir);
    }

    /// Resolves the target Desktop directory (override first, then default Desktop).
    #[must_use]
    pub fn desktop_dir(&self) -> Option<PathBuf> {
        lock(&self.desktop_override)
            .clone()
            .or_else(default_desktop_dir)
    }

    /// Returns the undo storage directory (`CoreConfig.data_dir`).
    #[must_use]
    pub fn data_dir(&self) -> &PathBuf {
        &self.data_dir
    }
}

/// Built-in plugin answering in `Scope::DesktopTidy`.
pub struct DesktopTidyPlugin {
    enabled: bool,
    state: Arc<DesktopTidyState>,
}

impl std::fmt::Debug for DesktopTidyPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DesktopTidyPlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl DesktopTidyPlugin {
    /// Creates the plugin backed by `state`.
    #[must_use]
    pub fn new(enabled: bool, state: Arc<DesktopTidyState>) -> Self {
        Self { enabled, state }
    }
}

impl Plugin for DesktopTidyPlugin {
    fn id(&self) -> u16 {
        PluginId::DESKTOP_TIDY
    }

    fn name(&self) -> &'static str {
        "desktop_tidy"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::DesktopTidy
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::DesktopTidy
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let list: &[RowAction] = if stable_id == APPLY_ID {
            &APPLY_ACTIONS
        } else if stable_id == UNDO_ID {
            &UNDO_ACTIONS
        } else if stable_id.starts_with(MOVE_PREFIX) {
            &PREVIEW_ACTIONS
        } else if stable_id == CLEAN_ID || stable_id.starts_with(CAT_PREFIX) {
            &INFO_ACTIONS
        } else {
            return;
        };
        for action in list {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(DesktopTidyView {
            state: Arc::clone(&self.state),
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument {
                what: "desktop_tidy",
            });
        }
        if stable_id == APPLY_ID {
            let desktop = self.state.desktop_dir().ok_or(Error::NotFound {
                what: "desktop_dir",
            })?;
            return match pick {
                Pick::Primary => {
                    let outcome = apply_desktop_tidy(&desktop, self.state.data_dir())?;
                    Ok(Action::ShowMessage(format!(
                        "Tidied {} files ({}) into category folders",
                        outcome.moved,
                        format_bytes(outcome.total_bytes),
                    )))
                }
                Pick::Alternate => {
                    let plan = plan_desktop_tidy(&desktop)?;
                    Ok(Action::CopyText(format_plan_preview(&plan)))
                }
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }

        if stable_id == UNDO_ID {
            return match pick {
                Pick::Primary => {
                    let outcome = undo_last_tidy(self.state.data_dir())?;
                    Ok(Action::ShowMessage(format!(
                        "Restored {} files to Desktop ({} skipped)",
                        outcome.restored, outcome.skipped_missing,
                    )))
                }
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }

        if stable_id == CLEAN_ID || stable_id.starts_with(CAT_PREFIX) {
            let desktop = self.state.desktop_dir().ok_or(Error::NotFound {
                what: "desktop_dir",
            })?;
            let plan = plan_desktop_tidy(&desktop)?;
            return Ok(Action::CopyText(format_plan_preview(&plan)));
        }

        if let Some(payload) = stable_id.strip_prefix(MOVE_PREFIX) {
            let (src, dst) = payload.split_once('\n').ok_or(Error::InvalidArgument {
                what: "desktop_tidy_move",
            })?;
            return match pick {
                Pick::Primary => Ok(Action::RevealFile(src.to_owned())),
                Pick::Alternate => Ok(Action::CopyText(dst.to_owned())),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }

        Err(Error::NotFound {
            what: "desktop_tidy",
        })
    }
}

#[derive(Clone)]
struct PreparedTidyRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
}

struct DesktopTidyView {
    state: Arc<DesktopTidyState>,
    cached: Mutex<Option<(String, Vec<PreparedTidyRow>)>>,
}

impl DesktopTidyView {
    fn rows_for_query(&self, raw: &str) -> Vec<PreparedTidyRow> {
        {
            let guard = lock(&self.cached);
            if let Some((prev_q, rows)) = guard.as_ref()
                && prev_q == raw
            {
                return rows.clone();
            }
        }
        let filter = raw.trim().to_ascii_lowercase();
        let undo_count = load_undo_record(self.state.data_dir()).map_or(0, |r| r.moves.len());
        let plan = self
            .state
            .desktop_dir()
            .and_then(|dir| plan_desktop_tidy(&dir).ok());
        let rows = build_rows(plan.as_ref(), undo_count, &filter);
        *lock(&self.cached) = Some((raw.to_owned(), rows.clone()));
        rows
    }
}

impl PluginView for DesktopTidyView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let rows = self.rows_for_query(q.raw);
        let cap = out.capacity();
        for (idx, row) in rows.iter().take(cap).enumerate() {
            out.push(Hit {
                plugin: PluginId::DESKTOP_TIDY,
                slot: u32::try_from(idx).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                key: "",
                tier: if q.folded.text().is_empty() {
                    Tier::Exact
                } else {
                    Tier::Substring
                },
                score: u16::MAX.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX)),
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
        let rows = self.rows_for_query(input.raw);
        let item = rows.get(hit.slot as usize)?;
        scratch.title.clone_from(&item.title);
        scratch.subtitle.clone_from(&item.subtitle);
        scratch.accessory.clone_from(&item.accessory);
        "files.desktop_tidy".clone_into(&mut scratch.icon_key);
        scratch.stable_id.clone_from(&item.stable_id);

        Some(Row {
            kind: RecordKind::Command,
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

fn build_rows(plan: Option<&TidyPlan>, undo_count: usize, filter: &str) -> Vec<PreparedTidyRow> {
    let mut rows = Vec::new();

    if let Some(plan) = plan {
        if plan.moves.is_empty() {
            let clean_row = PreparedTidyRow {
                stable_id: CLEAN_ID.to_owned(),
                title: "Desktop is already tidy".to_owned(),
                subtitle: format!(
                    "0 loose top-level files ({} protected items untouched)",
                    plan.skipped_protected,
                ),
                accessory: "Clean".to_owned(),
            };
            if filter.is_empty() || matches_filter(&clean_row, filter) {
                rows.push(clean_row);
            }
        } else {
            let apply_row = PreparedTidyRow {
                stable_id: APPLY_ID.to_owned(),
                title: format!(
                    "Apply Desktop Tidy ({} files into {} folders)",
                    plan.moves.len(),
                    plan.summaries.len(),
                ),
                subtitle: compact_summary_line(plan),
                accessory: "Dry-Run Ready".to_owned(),
            };
            if filter.is_empty() || matches_filter(&apply_row, filter) {
                rows.push(apply_row);
            }
        }
    } else {
        rows.push(PreparedTidyRow {
            stable_id: CLEAN_ID.to_owned(),
            title: "Desktop folder not found".to_owned(),
            subtitle: "No readable Desktop directory was detected".to_owned(),
            accessory: "Unavailable".to_owned(),
        });
    }

    if undo_count > 0 {
        let undo_row = PreparedTidyRow {
            stable_id: UNDO_ID.to_owned(),
            title: format!("Undo Last Tidy ({undo_count} files)"),
            subtitle: "Restore files moved by the most recent Desktop Tidy".to_owned(),
            accessory: "Undo".to_owned(),
        };
        if filter.is_empty() || matches_filter(&undo_row, filter) {
            rows.push(undo_row);
        }
    }

    if let Some(plan) = plan {
        for summary in &plan.summaries {
            let folder = summary.category.folder_name();
            let row = PreparedTidyRow {
                stable_id: format!("{CAT_PREFIX}{folder}"),
                title: format!("{} {folder} -> Desktop/{folder}", summary.count),
                subtitle: format!("Dry-run preview · {}", format_bytes(summary.total_bytes)),
                accessory: folder.to_owned(),
            };
            if filter.is_empty() || matches_filter(&row, filter) {
                rows.push(row);
            }
        }

        for mv in &plan.moves {
            let folder = mv.category.folder_name();
            let dest_name = mv
                .to
                .file_name()
                .map_or_else(|| mv.file_name.clone(), |n| n.to_string_lossy().to_string());
            let row = PreparedTidyRow {
                stable_id: format!(
                    "{MOVE_PREFIX}{}\n{}",
                    mv.from.to_string_lossy(),
                    mv.to.to_string_lossy(),
                ),
                title: format!("{} -> {folder}/{dest_name}", mv.file_name),
                subtitle: format!("Dry-run move · {}", format_bytes(mv.size)),
                accessory: folder.to_owned(),
            };
            if filter.is_empty() || matches_filter(&row, filter) {
                rows.push(row);
            }
        }
    }

    rows
}

fn matches_filter(row: &PreparedTidyRow, filter: &str) -> bool {
    let title = row.title.to_ascii_lowercase();
    let sub = row.subtitle.to_ascii_lowercase();
    let acc = row.accessory.to_ascii_lowercase();
    filter
        .split_whitespace()
        .all(|w| title.contains(w) || sub.contains(w) || acc.contains(w))
}
