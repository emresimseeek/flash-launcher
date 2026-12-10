//! `Scope::DirCompare` plugin implementation.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::engine::{
    CompareLimits, CompareReport, DiffEntry, DiffKind, compare_directories, format_bytes,
    format_diff_report, format_signed_bytes, parse_pair_query,
};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
use crate::sync::lock;

const SUMMARY_ID: &str = "dircmp:summary";
const ENTRY_PREFIX: &str = "dircmp:entry:";
const GUIDE_ID: &str = "dircmp:guide";

const SUMMARY_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Copy Folder Diff Report",
    "Copy Report",
)];

const ENTRY_ACTIONS: [RowAction; 4] = [
    RowAction::activate(
        Pick::Primary,
        ENTER,
        "Copy Folder Diff Report",
        "Copy Report",
    ),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Reveal Left File",
        "Reveal Left",
    ),
    RowAction::activate_unkeyed(Pick::Action3, "Reveal Right File", "Reveal Right"),
    RowAction::activate_unkeyed(Pick::Action4, "Copy Relative Path", "Copy Path"),
];

/// Shared state for `DirComparePlugin` with injectable folder pair for deterministic tests.
#[derive(Default)]
pub struct DirCompareState {
    default_pair: Mutex<Option<(PathBuf, PathBuf)>>,
    last_report: Mutex<Option<CompareReport>>,
}

impl std::fmt::Debug for DirCompareState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DirCompareState").finish_non_exhaustive()
    }
}

impl DirCompareState {
    /// Creates an empty state without a default pair.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Injects a default `(left, right)` folder pair used when the query is empty or a filter.
    pub fn set_default_pair(&self, left: PathBuf, right: PathBuf) {
        *lock(&self.default_pair) = Some((left, right));
    }

    fn default_pair(&self) -> Option<(PathBuf, PathBuf)> {
        lock(&self.default_pair).clone()
    }

    fn set_last_report(&self, report: CompareReport) {
        *lock(&self.last_report) = Some(report);
    }

    fn last_report(&self) -> Option<CompareReport> {
        lock(&self.last_report).clone()
    }

    fn find_entry(&self, rel_path: &str) -> Option<(CompareReport, DiffEntry)> {
        let report = self.last_report()?;
        let entry = report
            .entries
            .iter()
            .find(|e| e.rel_path == rel_path)?
            .clone();
        Some((report, entry))
    }
}

/// Built-in plugin exposing Pack-36 Folder Diff & BLAKE3 Content Compare.
pub struct DirComparePlugin {
    enabled: bool,
    state: Arc<DirCompareState>,
}

impl DirComparePlugin {
    /// Creates the plugin gated by `enabled`.
    #[must_use]
    pub const fn new(enabled: bool, state: Arc<DirCompareState>) -> Self {
        Self { enabled, state }
    }
}

impl Plugin for DirComparePlugin {
    fn id(&self) -> u16 {
        PluginId::DIR_COMPARE
    }

    fn name(&self) -> &'static str {
        "dir_compare"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::DirCompare
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::DirCompare
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == SUMMARY_ID {
            for action in &SUMMARY_ACTIONS {
                out.push(action.clone());
            }
        } else if stable_id.starts_with(ENTRY_PREFIX) {
            for action in &ENTRY_ACTIONS {
                out.push(action.clone());
            }
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(DirCompareView {
            state: Arc::clone(&self.state),
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument {
                what: "dir_compare",
            });
        }
        if stable_id == GUIDE_ID {
            return Ok(Action::CopyText(
                "Enter two folder paths separated by |: C:\\path\\left | C:\\path\\right"
                    .to_owned(),
            ));
        }
        if stable_id == SUMMARY_ID {
            let report = self.state.last_report().ok_or(Error::NotFound {
                what: "dir_compare_report",
            })?;
            return Ok(Action::CopyText(format_diff_report(&report)));
        }

        let rel = stable_id
            .strip_prefix(ENTRY_PREFIX)
            .ok_or(Error::NotFound {
                what: "dir_compare_entry",
            })?;
        let (report, entry) = self.state.find_entry(rel).ok_or(Error::NotFound {
            what: "dir_compare_entry",
        })?;
        match pick {
            Pick::Primary => Ok(Action::CopyText(format_diff_report(&report))),
            Pick::Alternate => {
                if let Some(left) = entry.left_path {
                    Ok(Action::RevealFile(left.to_string_lossy().into_owned()))
                } else {
                    Ok(Action::CopyText(entry.rel_path))
                }
            }
            Pick::Action3 => {
                if let Some(right) = entry.right_path {
                    Ok(Action::RevealFile(right.to_string_lossy().into_owned()))
                } else {
                    Ok(Action::CopyText(entry.rel_path))
                }
            }
            Pick::Action4 => Ok(Action::CopyText(entry.rel_path)),
            _ => Err(Error::InvalidArgument {
                what: "dir_compare_pick",
            }),
        }
    }
}

#[derive(Clone)]
struct PreparedDiffRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
}

struct DirCompareView {
    state: Arc<DirCompareState>,
    cached: Mutex<Option<(String, Vec<PreparedDiffRow>)>>,
}

impl DirCompareView {
    fn rows_for_query(
        &self,
        raw: &str,
        is_cancelled: &dyn Fn() -> bool,
    ) -> Option<Vec<PreparedDiffRow>> {
        {
            let guard = lock(&self.cached);
            if let Some((prev_q, rows)) = guard.as_ref()
                && prev_q == raw
            {
                return Some(rows.clone());
            }
        }
        let rows = self.build_rows(raw.trim(), is_cancelled)?;
        *lock(&self.cached) = Some((raw.to_owned(), rows.clone()));
        Some(rows)
    }

    /// The row `search` prepared for `raw`; a row never starts a comparison of its own.
    fn cached_row(&self, raw: &str, slot: u32) -> Option<PreparedDiffRow> {
        let guard = lock(&self.cached);
        let (prev_q, rows) = guard.as_ref()?;
        if prev_q != raw {
            return None;
        }
        rows.get(slot as usize).cloned()
    }

    fn build_rows(
        &self,
        trimmed: &str,
        is_cancelled: &dyn Fn() -> bool,
    ) -> Option<Vec<PreparedDiffRow>> {
        let pair = parse_pair_query(trimmed).or_else(|| self.state.default_pair());
        let Some((left, right)) = pair else {
            return Some(vec![guide_row(
                "Enter two folder paths: left_dir | right_dir",
                "Read-only BLAKE3 content diff (skips .git, node_modules, target)",
            )]);
        };

        let report = match compare_directories(&left, &right, CompareLimits::DEFAULT, is_cancelled)
        {
            Ok(Some(rep)) => {
                self.state.set_last_report(rep.clone());
                rep
            }
            Ok(None) => return None,
            Err(err) => {
                return Some(vec![guide_row("Unable to compare folders", &err)]);
            }
        };

        let mut rows = Vec::with_capacity(report.entries.len() + 1);
        rows.push(PreparedDiffRow {
            stable_id: SUMMARY_ID.to_owned(),
            title: format!(
                "{} modified \u{00B7} {} left \u{00B7} {} right \u{00B7} {} identical",
                report.modified_count,
                report.only_left_count,
                report.only_right_count,
                report.identical_count,
            ),
            subtitle: format!(
                "Delta {} \u{00B7} Copy Folder Diff Report",
                format_signed_bytes(report.total_byte_delta()),
            ),
            // A comparison a cap ended early must not read as complete.
            accessory: if report.truncated {
                "Partial"
            } else {
                "Summary"
            }
            .to_owned(),
        });

        let filter = if trimmed.contains('|') {
            String::new()
        } else {
            trimmed.to_ascii_lowercase()
        };

        for entry in &report.entries {
            if !filter.is_empty()
                && !entry.rel_path.to_ascii_lowercase().contains(&filter)
                && !entry.kind.label().to_ascii_lowercase().contains(&filter)
            {
                continue;
            }
            rows.push(PreparedDiffRow {
                stable_id: format!("{ENTRY_PREFIX}{}", entry.rel_path),
                title: entry.rel_path.clone(),
                subtitle: format_entry_subtitle(entry),
                accessory: entry.kind.label().to_owned(),
            });
        }
        Some(rows)
    }
}

impl PluginView for DirCompareView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        // The comparison walks and hashes on the search thread. Only a newer query or closing
        // stops it: the per-plugin time budget would cut every comparison short.
        let Some(rows) = self.rows_for_query(q.raw, &|| out.superseded()) else {
            return;
        };
        let cap = out.capacity();
        for (idx, row) in rows.iter().take(cap).enumerate() {
            out.push(Hit {
                plugin: PluginId::DIR_COMPARE,
                slot: u32::try_from(idx).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                key: "",
                tier: if idx == 0 {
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
        let item = self.cached_row(input.raw, hit.slot)?;
        scratch.title.clone_from(&item.title);
        scratch.subtitle.clone_from(&item.subtitle);
        scratch.accessory.clone_from(&item.accessory);
        "files.dir_compare".clone_into(&mut scratch.icon_key);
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

fn guide_row(title: &str, subtitle: &str) -> PreparedDiffRow {
    PreparedDiffRow {
        stable_id: GUIDE_ID.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        accessory: "Guide".to_owned(),
    }
}

fn format_entry_subtitle(entry: &DiffEntry) -> String {
    match entry.kind {
        DiffKind::OnlyLeft => format!(
            "{} \u{00B7} {}",
            entry.kind.label(),
            format_bytes(entry.left_size.unwrap_or(0)),
        ),
        DiffKind::OnlyRight => format!(
            "{} \u{00B7} {}",
            entry.kind.label(),
            format_bytes(entry.right_size.unwrap_or(0)),
        ),
        DiffKind::Modified => format!(
            "{} \u{00B7} {} -> {} ({})",
            entry.kind.label(),
            format_bytes(entry.left_size.unwrap_or(0)),
            format_bytes(entry.right_size.unwrap_or(0)),
            format_signed_bytes(entry.byte_delta()),
        ),
        DiffKind::Identical => format!(
            "{} \u{00B7} {} (BLAKE3 verified)",
            entry.kind.label(),
            format_bytes(entry.left_size.unwrap_or(0)),
        ),
    }
}
