//! `Scope::AppLeftovers` plugin implementation.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::scanner::{
    AppDataEntry, AppDataRoot, AppLeftoverReport, default_app_data_roots,
    default_installed_app_names, format_bytes, format_leftover_report, scan_app_leftovers,
};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
use crate::sync::lock;

const REPORT_ID: &str = "leftovers:report";
const RESCAN_ID: &str = "leftovers:rescan";
const ITEM_PREFIX: &str = "leftovers:dir:";

const REPORT_ACTIONS: [RowAction; 2] = [
    RowAction::activate(Pick::Primary, ENTER, "Copy Leftover Report", "Copy Report"),
    RowAction::activate(Pick::Alternate, PRIMARY_ENTER, "Rescan App Data", "Rescan"),
];

const ITEM_ACTIONS: [RowAction; 4] = [
    RowAction::activate(Pick::Primary, ENTER, "Reveal Folder", "Reveal"),
    RowAction::activate(Pick::Alternate, PRIMARY_ENTER, "Copy Path", "Copy Path"),
    RowAction::activate_unkeyed(Pick::Action3, "Copy Leftover Report", "Copy Report"),
    RowAction::activate_unkeyed(Pick::Action4, "Rescan App Data", "Rescan"),
];

/// Shared state for `AppLeftoversPlugin` with injectable roots/installed apps for tests.
pub struct AppLeftoversState {
    roots_override: Mutex<Option<Vec<AppDataRoot>>>,
    installed_override: Mutex<Option<HashSet<String>>>,
    cached_report: Mutex<Option<AppLeftoverReport>>,
}

impl std::fmt::Debug for AppLeftoversState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppLeftoversState").finish_non_exhaustive()
    }
}

impl Default for AppLeftoversState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppLeftoversState {
    /// Creates state inspecting default OS app data folders unless overridden.
    #[must_use]
    pub fn new() -> Self {
        Self {
            roots_override: Mutex::new(None),
            installed_override: Mutex::new(None),
            cached_report: Mutex::new(None),
        }
    }

    /// Injects deterministic roots and installed app names for cross-platform tests.
    pub fn set_test_overrides(&self, roots: Vec<AppDataRoot>, installed_apps: HashSet<String>) {
        *lock(&self.roots_override) = Some(roots);
        *lock(&self.installed_override) = Some(installed_apps);
        *lock(&self.cached_report) = None;
    }

    /// Clears cached scan results so the next query performs a fresh scan.
    pub fn invalidate_cache(&self) {
        *lock(&self.cached_report) = None;
    }

    /// Returns cached report or runs a fresh read-only bounded scan.
    #[must_use]
    pub fn current_report(&self) -> AppLeftoverReport {
        {
            let guard = lock(&self.cached_report);
            if let Some(existing) = guard.as_ref() {
                return existing.clone();
            }
        }
        let roots = lock(&self.roots_override)
            .clone()
            .unwrap_or_else(default_app_data_roots);
        let installed = lock(&self.installed_override)
            .clone()
            .unwrap_or_else(default_installed_app_names);
        let fresh = scan_app_leftovers(&roots, &installed);
        *lock(&self.cached_report) = Some(fresh.clone());
        fresh
    }
}

/// Built-in plugin exposing Pack-36 #22 App Leftover & Data Inspector.
pub struct AppLeftoversPlugin {
    enabled: bool,
    state: Arc<AppLeftoversState>,
}

impl AppLeftoversPlugin {
    /// Creates the plugin backed by `state`.
    #[must_use]
    pub fn new(enabled: bool, state: Arc<AppLeftoversState>) -> Self {
        Self { enabled, state }
    }
}

impl Plugin for AppLeftoversPlugin {
    fn id(&self) -> u16 {
        PluginId::APP_LEFTOVERS
    }

    fn name(&self) -> &'static str {
        "app_leftovers"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::AppLeftovers
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::AppLeftovers
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let list: &[RowAction] = if stable_id == REPORT_ID || stable_id == RESCAN_ID {
            &REPORT_ACTIONS
        } else if stable_id.starts_with(ITEM_PREFIX) {
            &ITEM_ACTIONS
        } else {
            return;
        };
        for action in list {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(AppLeftoversView {
            state: Arc::clone(&self.state),
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument {
                what: "app_leftovers",
            });
        }
        if stable_id == REPORT_ID {
            return match pick {
                Pick::Primary => {
                    let report = self.state.current_report();
                    Ok(Action::CopyText(format_leftover_report(&report)))
                }
                Pick::Alternate => Ok(self.rescan_message()),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }
        if stable_id == RESCAN_ID {
            return match pick {
                Pick::Primary | Pick::Alternate => Ok(self.rescan_message()),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }
        if let Some(path_str) = stable_id.strip_prefix(ITEM_PREFIX) {
            return match pick {
                Pick::Primary => Ok(Action::RevealFile(path_str.to_owned())),
                Pick::Alternate => Ok(Action::CopyText(path_str.to_owned())),
                Pick::Action3 => {
                    let report = self.state.current_report();
                    Ok(Action::CopyText(format_leftover_report(&report)))
                }
                Pick::Action4 => Ok(self.rescan_message()),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }
        Err(Error::NotFound {
            what: "app_leftovers",
        })
    }
}

impl AppLeftoversPlugin {
    fn rescan_message(&self) -> Action {
        self.state.invalidate_cache();
        let report = self.state.current_report();
        Action::ShowMessage(format!(
            "Scanned {} app folders: {} orphaned ({})",
            report.entries.len(),
            report.orphaned_count,
            format_bytes(report.orphaned_bytes),
        ))
    }
}

#[derive(Clone)]
struct PreparedLeftoverRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
}

struct AppLeftoversView {
    state: Arc<AppLeftoversState>,
    cached: Mutex<Option<(String, Vec<PreparedLeftoverRow>)>>,
}

impl AppLeftoversView {
    fn rows_for_query(&self, raw: &str) -> Vec<PreparedLeftoverRow> {
        {
            let guard = lock(&self.cached);
            if let Some((prev_q, rows)) = guard.as_ref()
                && prev_q == raw
            {
                return rows.clone();
            }
        }
        let report = self.state.current_report();
        let rows = build_rows(&report, raw.trim());
        *lock(&self.cached) = Some((raw.to_owned(), rows.clone()));
        rows
    }
}

impl PluginView for AppLeftoversView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let rows = self.rows_for_query(q.raw);
        let cap = out.capacity();
        for (idx, row) in rows.iter().take(cap).enumerate() {
            out.push(Hit {
                plugin: PluginId::APP_LEFTOVERS,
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
        "files.app_leftovers".clone_into(&mut scratch.icon_key);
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

fn build_rows(report: &AppLeftoverReport, filter: &str) -> Vec<PreparedLeftoverRow> {
    let mut rows = Vec::new();
    let needle = filter.to_ascii_lowercase();

    rows.push(PreparedLeftoverRow {
        stable_id: REPORT_ID.to_owned(),
        title: format!(
            "Copy Leftover Report ({} orphaned · {})",
            report.orphaned_count,
            format_bytes(report.orphaned_bytes),
        ),
        subtitle: format!(
            "{} folders inspected read-only (zero silent deletion)",
            report.entries.len(),
        ),
        accessory: "Report".to_owned(),
    });

    for entry in &report.entries {
        if !matches_filter(entry, &needle) {
            continue;
        }
        rows.push(PreparedLeftoverRow {
            stable_id: format!("{ITEM_PREFIX}{}", entry.path.display()),
            title: entry.name.clone(),
            subtitle: format!(
                "{} · {} · {}",
                format_bytes(entry.size_bytes),
                entry.root_label,
                entry.path.display(),
            ),
            accessory: entry.status.badge().to_owned(),
        });
    }

    if rows.len() == 1 {
        rows.push(PreparedLeftoverRow {
            stable_id: RESCAN_ID.to_owned(),
            title: "Rescan App Data".to_owned(),
            subtitle: if needle.is_empty() {
                "No application data folders found".to_owned()
            } else {
                format!("No folders matched '{filter}'")
            },
            accessory: "Rescan".to_owned(),
        });
    }

    rows
}

fn matches_filter(entry: &AppDataEntry, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    entry.name.to_ascii_lowercase().contains(needle)
        || entry.root_label.to_ascii_lowercase().contains(needle)
        || entry.status.badge().to_ascii_lowercase().contains(needle)
}
