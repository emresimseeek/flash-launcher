//! `Scope::DuplicateFinder` plugin implementation.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::scanner::{
    DuplicateScanReport, ScanLimits, default_scan_roots, delete_verified_duplicate, format_bytes,
    format_duplicate_report, scan_duplicates,
};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{
    ActionsOut, ENTER, PRIMARY_ENTER, ROW_ACTION_FLAG_DESTRUCTIVE, RowAction, RowPlace, Shortcut,
};
use crate::sync::lock;

const REPORT_ID: &str = "dup:report";
const EMPTY_ID: &str = "dup:empty";
const ORIG_PREFIX: &str = "dup:orig:";
const DUP_PREFIX: &str = "dup:copy:";

const REPORT_ACTIONS: [RowAction; 2] = [
    RowAction::activate(Pick::Primary, ENTER, "Copy Duplicate Report", "Copy Report"),
    RowAction::activate(Pick::Alternate, PRIMARY_ENTER, "Rescan Folders", "Rescan"),
];

const ORIGINAL_ACTIONS: [RowAction; 2] = [
    RowAction::activate(Pick::Primary, ENTER, "Reveal File", "Reveal"),
    RowAction::activate(Pick::Alternate, PRIMARY_ENTER, "Copy Path", "Copy Path"),
];

const DUPLICATE_ACTIONS: [RowAction; 3] = [
    RowAction::activate(Pick::Primary, ENTER, "Delete Duplicate", "Delete")
        .with_flags(ROW_ACTION_FLAG_DESTRUCTIVE),
    RowAction::activate(Pick::Alternate, PRIMARY_ENTER, "Reveal File", "Reveal"),
    RowAction::activate_unkeyed(Pick::Action3, "Copy Path", "Copy Path"),
];

/// Shared state for `DuplicateFinderPlugin` with injectable roots and cached scan report.
pub struct DuplicateFinderState {
    roots_override: Mutex<Option<Vec<PathBuf>>>,
    cached_report: Mutex<Option<DuplicateScanReport>>,
}

impl std::fmt::Debug for DuplicateFinderState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DuplicateFinderState")
            .finish_non_exhaustive()
    }
}

impl Default for DuplicateFinderState {
    fn default() -> Self {
        Self::new()
    }
}

impl DuplicateFinderState {
    /// Creates state scanning the default user directories unless overridden.
    #[must_use]
    pub fn new() -> Self {
        Self {
            roots_override: Mutex::new(None),
            cached_report: Mutex::new(None),
        }
    }

    /// Overrides the scan roots (used by tests and explicit folder scans) and clears any cached report.
    pub fn set_roots_override(&self, roots: Vec<PathBuf>) {
        *lock(&self.roots_override) = Some(roots);
        *lock(&self.cached_report) = None;
    }

    /// Clears cached scan results so the next query performs a fresh 3-stage scan.
    pub fn invalidate_cache(&self) {
        *lock(&self.cached_report) = None;
    }

    /// Returns a cached report for `roots`, or scans `roots` and caches the result. `None` when
    /// `is_cancelled` stopped the scan; nothing is cached then, so the next query scans again.
    #[must_use]
    pub fn report_for_roots(
        &self,
        roots: &[PathBuf],
        is_cancelled: &dyn Fn() -> bool,
    ) -> Option<DuplicateScanReport> {
        {
            let guard = lock(&self.cached_report);
            if let Some(existing) = guard.as_ref()
                && existing.roots == roots
            {
                return Some(existing.clone());
            }
        }
        let fresh = scan_duplicates(roots, ScanLimits::DEFAULT, is_cancelled)?;
        *lock(&self.cached_report) = Some(fresh.clone());
        Some(fresh)
    }

    fn resolve_roots_for_query(&self, raw_query: &str) -> (Vec<PathBuf>, String) {
        let trimmed = raw_query.trim();
        if let Some(dir) = parse_explicit_dir(trimmed) {
            return (vec![dir], String::new());
        }
        let configured = lock(&self.roots_override)
            .clone()
            .unwrap_or_else(default_scan_roots);
        (configured, trimmed.to_ascii_lowercase())
    }

    // Runs for a user's explicit pick, so only the scan caps bound it.
    fn current_report(&self) -> Result<DuplicateScanReport, Error> {
        if let Some(existing) = lock(&self.cached_report).clone() {
            return Ok(existing);
        }
        let roots = lock(&self.roots_override)
            .clone()
            .unwrap_or_else(default_scan_roots);
        self.report_for_roots(&roots, &|| false)
            .ok_or(Error::NotFound {
                what: "duplicate_report",
            })
    }
}

/// Built-in plugin answering in `Scope::DuplicateFinder`.
pub struct DuplicateFinderPlugin {
    enabled: bool,
    state: Arc<DuplicateFinderState>,
}

impl std::fmt::Debug for DuplicateFinderPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DuplicateFinderPlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl DuplicateFinderPlugin {
    /// Creates the plugin backed by `state`.
    #[must_use]
    pub fn new(enabled: bool, state: Arc<DuplicateFinderState>) -> Self {
        Self { enabled, state }
    }
}

impl Plugin for DuplicateFinderPlugin {
    fn id(&self) -> u16 {
        PluginId::DUPLICATE_FINDER
    }

    fn name(&self) -> &'static str {
        "duplicate_finder"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::DuplicateFinder
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::DuplicateFinder
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let list: &[RowAction] = if stable_id == REPORT_ID || stable_id == EMPTY_ID {
            &REPORT_ACTIONS
        } else if stable_id.starts_with(ORIG_PREFIX) {
            &ORIGINAL_ACTIONS
        } else if stable_id.starts_with(DUP_PREFIX) {
            &DUPLICATE_ACTIONS
        } else {
            return;
        };
        for action in list {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(DuplicateFinderView {
            state: Arc::clone(&self.state),
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument {
                what: "duplicate_finder",
            });
        }
        if stable_id == REPORT_ID || stable_id == EMPTY_ID {
            return match pick {
                Pick::Primary => {
                    let report = self.state.current_report()?;
                    Ok(Action::CopyText(format_duplicate_report(&report)))
                }
                Pick::Alternate => {
                    self.state.invalidate_cache();
                    let report = self.state.current_report()?;
                    Ok(Action::ShowMessage(format!(
                        "Scanned {} files: {} duplicates ({} reclaimable)",
                        report.files_scanned,
                        report.total_duplicates,
                        format_bytes(report.total_reclaimable_bytes),
                    )))
                }
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }

        if let Some(payload) = stable_id.strip_prefix(ORIG_PREFIX) {
            let (_, path_str) = split_hash_and_path(payload)?;
            return match pick {
                Pick::Primary => Ok(Action::RevealFile(path_str.to_owned())),
                Pick::Alternate => Ok(Action::CopyText(path_str.to_owned())),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }

        if let Some(payload) = stable_id.strip_prefix(DUP_PREFIX) {
            let (hash_hex, path_str) = split_hash_and_path(payload)?;
            return match pick {
                Pick::Primary => {
                    let report = self.state.current_report()?;
                    let Some(group) = report.groups.iter().find(|g| g.hash_hex == hash_hex) else {
                        return Err(Error::NotFound {
                            what: "duplicate_group",
                        });
                    };
                    let freed = delete_verified_duplicate(group, Path::new(path_str))?;
                    self.state.invalidate_cache();
                    Ok(Action::ShowMessage(format!(
                        "Deleted duplicate (freed {})",
                        format_bytes(freed),
                    )))
                }
                Pick::Alternate => Ok(Action::RevealFile(path_str.to_owned())),
                Pick::Action3 => Ok(Action::CopyText(path_str.to_owned())),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }

        Err(Error::NotFound {
            what: "duplicate_finder",
        })
    }
}

#[derive(Clone)]
pub(super) struct PreparedDupRow {
    stable_id: String,
    title: String,
    pub(super) subtitle: String,
    pub(super) accessory: String,
}

struct DuplicateFinderView {
    state: Arc<DuplicateFinderState>,
    cached: Mutex<Option<(String, Vec<PreparedDupRow>)>>,
}

impl DuplicateFinderView {
    fn rows_for_query(
        &self,
        raw: &str,
        is_cancelled: &dyn Fn() -> bool,
    ) -> Option<Vec<PreparedDupRow>> {
        {
            let guard = lock(&self.cached);
            if let Some((prev_q, rows)) = guard.as_ref()
                && prev_q == raw
            {
                return Some(rows.clone());
            }
        }
        let (roots, filter) = self.state.resolve_roots_for_query(raw);
        let report = self.state.report_for_roots(&roots, is_cancelled)?;
        let rows = build_rows(&report, &filter);
        *lock(&self.cached) = Some((raw.to_owned(), rows.clone()));
        Some(rows)
    }

    /// The row `search` prepared for `raw`; a row never starts a scan of its own.
    fn cached_row(&self, raw: &str, slot: u32) -> Option<PreparedDupRow> {
        let guard = lock(&self.cached);
        let (prev_q, rows) = guard.as_ref()?;
        if prev_q != raw {
            return None;
        }
        rows.get(slot as usize).cloned()
    }
}

impl PluginView for DuplicateFinderView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        // The scan walks and hashes on the search thread. Only a newer query or closing stops it:
        // the per-plugin time budget would cut every scan short, so a scope could never finish.
        let Some(rows) = self.rows_for_query(q.raw, &|| out.superseded()) else {
            return;
        };
        let cap = out.capacity();
        for (idx, row) in rows.iter().take(cap).enumerate() {
            out.push(Hit {
                plugin: PluginId::DUPLICATE_FINDER,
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
        let item = self.cached_row(input.raw, hit.slot)?;
        scratch.title.clone_from(&item.title);
        scratch.subtitle.clone_from(&item.subtitle);
        scratch.accessory.clone_from(&item.accessory);
        "files.duplicate_finder".clone_into(&mut scratch.icon_key);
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

/// Said on the first row when a cap ended the scan, so a partial result never reads as complete.
const PARTIAL_SCAN_NOTE: &str = " (stopped at a safety limit, results are partial)";

pub(super) fn build_rows(report: &DuplicateScanReport, filter: &str) -> Vec<PreparedDupRow> {
    let mut rows = Vec::new();
    let partial_note = if report.truncated {
        PARTIAL_SCAN_NOTE
    } else {
        ""
    };
    if report.groups.is_empty() {
        rows.push(PreparedDupRow {
            stable_id: EMPTY_ID.to_owned(),
            title: "No duplicate files found".to_owned(),
            subtitle: format!(
                "Scanned {} files across {} folder(s){partial_note}",
                report.files_scanned,
                report.roots.len(),
            ),
            accessory: if report.truncated { "Partial" } else { "Clean" }.to_owned(),
        });
        return rows;
    }

    let summary_row = PreparedDupRow {
        stable_id: REPORT_ID.to_owned(),
        title: format!(
            "Copy Duplicate Report ({} duplicates, {} reclaimable)",
            report.total_duplicates,
            format_bytes(report.total_reclaimable_bytes),
        ),
        subtitle: format!(
            "{} groups across {} scanned files{partial_note} · Enter copy report · Cmd+Enter rescan",
            report.groups.len(),
            report.files_scanned,
        ),
        accessory: format_bytes(report.total_reclaimable_bytes),
    };
    if filter.is_empty() || matches_filter(&summary_row, filter) {
        rows.push(summary_row);
    }

    for group in &report.groups {
        let short_hash: String = group.hash_hex.chars().take(10).collect();
        let size_str = format_bytes(group.size);
        for file in &group.files {
            let path_str = file.path.to_string_lossy();
            let file_name = file
                .path
                .file_name()
                .map_or_else(|| path_str.to_string(), |n| n.to_string_lossy().to_string());
            let parent = file
                .path
                .parent()
                .and_then(|p| p.file_name())
                .map_or_else(String::new, |n| n.to_string_lossy().to_string());

            let row = if file.is_original {
                PreparedDupRow {
                    stable_id: format!("{ORIG_PREFIX}{}\n{path_str}", group.hash_hex),
                    title: format!("[Original] {file_name}"),
                    subtitle: format!("{size_str} · {parent} · blake3:{short_hash} · protected"),
                    accessory: "Original".to_owned(),
                }
            } else {
                PreparedDupRow {
                    stable_id: format!("{DUP_PREFIX}{}\n{path_str}", group.hash_hex),
                    title: format!("[Duplicate] {file_name}"),
                    subtitle: format!("Save {size_str} · {parent} · blake3:{short_hash}"),
                    accessory: format!("Save {size_str}"),
                }
            };
            if filter.is_empty() || matches_filter(&row, filter) {
                rows.push(row);
            }
        }
    }

    rows
}

fn matches_filter(row: &PreparedDupRow, filter: &str) -> bool {
    let title = row.title.to_ascii_lowercase();
    let sub = row.subtitle.to_ascii_lowercase();
    let acc = row.accessory.to_ascii_lowercase();
    filter
        .split_whitespace()
        .all(|w| title.contains(w) || sub.contains(w) || acc.contains(w))
}

fn split_hash_and_path(payload: &str) -> Result<(&str, &str), Error> {
    payload.split_once('\n').ok_or(Error::InvalidArgument {
        what: "duplicate_payload",
    })
}

fn parse_explicit_dir(trimmed: &str) -> Option<PathBuf> {
    if trimmed.is_empty() {
        return None;
    }
    let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
        PathBuf::from(home).join(rest)
    } else if trimmed == "~" {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
        PathBuf::from(home)
    } else {
        PathBuf::from(trimmed)
    };
    if expanded.is_absolute() && expanded.is_dir() {
        Some(expanded)
    } else {
        None
    }
}
