//! `Scope::StartupServices` plugin implementation.

use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::scanner::{
    StartupEntry, StartupRoot, StartupScanReport, default_startup_roots, format_startup_report,
    scan_startup_roots,
};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
use crate::sync::lock;

const REPORT_ID: &str = "startup:report";
const RESCAN_ID: &str = "startup:rescan";
const ITEM_PREFIX: &str = "startup:item:";

const REPORT_ACTIONS: [RowAction; 2] = [
    RowAction::activate(Pick::Primary, ENTER, "Copy Startup Report", "Copy Report"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Rescan Startup Items",
        "Rescan",
    ),
];

const ITEM_ACTIONS: [RowAction; 4] = [
    RowAction::activate(Pick::Primary, ENTER, "Reveal File", "Reveal"),
    RowAction::activate(Pick::Alternate, PRIMARY_ENTER, "Copy Path", "Copy Path"),
    RowAction::activate_unkeyed(Pick::Action3, "Copy Startup Report", "Copy Report"),
    RowAction::activate_unkeyed(Pick::Action4, "Rescan Startup Items", "Rescan"),
];

/// Shared state for `StartupServicesPlugin` with injectable roots and cached read-only scan.
pub struct StartupServicesState {
    roots_override: Mutex<Option<Vec<StartupRoot>>>,
    cached_report: Mutex<Option<StartupScanReport>>,
}

impl std::fmt::Debug for StartupServicesState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StartupServicesState")
            .finish_non_exhaustive()
    }
}

impl Default for StartupServicesState {
    fn default() -> Self {
        Self::new()
    }
}

impl StartupServicesState {
    /// Creates state inspecting default OS startup locations unless overridden.
    #[must_use]
    pub fn new() -> Self {
        Self {
            roots_override: Mutex::new(None),
            cached_report: Mutex::new(None),
        }
    }

    /// Injects deterministic startup roots (used by tests) and clears cached entries.
    pub fn set_roots_override(&self, roots: Vec<StartupRoot>) {
        *lock(&self.roots_override) = Some(roots);
        *lock(&self.cached_report) = None;
    }

    /// Clears cached scan results so the next query performs a fresh read-only scan.
    pub fn invalidate_cache(&self) {
        *lock(&self.cached_report) = None;
    }

    /// Returns the cached report or performs a fresh read-only scan.
    #[must_use]
    pub fn current_report(&self) -> StartupScanReport {
        {
            let guard = lock(&self.cached_report);
            if let Some(existing) = guard.as_ref() {
                return existing.clone();
            }
        }
        let roots = lock(&self.roots_override)
            .clone()
            .unwrap_or_else(default_startup_roots);
        let fresh = scan_startup_roots(&roots);
        *lock(&self.cached_report) = Some(fresh.clone());
        fresh
    }
}

/// Built-in plugin exposing Pack-36 #23 Startup & Background Services Inspector.
pub struct StartupServicesPlugin {
    enabled: bool,
    state: Arc<StartupServicesState>,
}

impl StartupServicesPlugin {
    /// Creates the plugin backed by `state`.
    #[must_use]
    pub fn new(enabled: bool, state: Arc<StartupServicesState>) -> Self {
        Self { enabled, state }
    }
}

impl Plugin for StartupServicesPlugin {
    fn id(&self) -> u16 {
        PluginId::STARTUP_SERVICES
    }

    fn name(&self) -> &'static str {
        "startup_services"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::StartupServices
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::StartupServices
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
        Arc::new(StartupServicesView {
            state: Arc::clone(&self.state),
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument {
                what: "startup_services",
            });
        }
        if stable_id == REPORT_ID {
            return match pick {
                Pick::Primary => {
                    let report = self.state.current_report();
                    Ok(Action::CopyText(format_startup_report(&report)))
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
                    Ok(Action::CopyText(format_startup_report(&report)))
                }
                Pick::Action4 => Ok(self.rescan_message()),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }
        Err(Error::NotFound {
            what: "startup_services",
        })
    }
}

impl StartupServicesPlugin {
    fn rescan_message(&self) -> Action {
        self.state.invalidate_cache();
        let report = self.state.current_report();
        Action::ShowMessage(format!(
            "Found {} startup items (read-only)",
            report.entries.len(),
        ))
    }
}

#[derive(Clone)]
struct PreparedStartupRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
}

struct StartupServicesView {
    state: Arc<StartupServicesState>,
    cached: Mutex<Option<(String, Vec<PreparedStartupRow>)>>,
}

impl StartupServicesView {
    fn rows_for_query(&self, raw: &str) -> Vec<PreparedStartupRow> {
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

impl PluginView for StartupServicesView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let rows = self.rows_for_query(q.raw);
        let cap = out.capacity();
        for (idx, row) in rows.iter().take(cap).enumerate() {
            out.push(Hit {
                plugin: PluginId::STARTUP_SERVICES,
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
        "system.startup_services".clone_into(&mut scratch.icon_key);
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

fn build_rows(report: &StartupScanReport, filter: &str) -> Vec<PreparedStartupRow> {
    let mut rows = Vec::new();
    let needle = filter.to_ascii_lowercase();

    rows.push(PreparedStartupRow {
        stable_id: REPORT_ID.to_owned(),
        title: format!("Copy Startup Report ({} items)", report.entries.len()),
        subtitle: "Read-only inspection of login items and LaunchAgents".to_owned(),
        accessory: "Report".to_owned(),
    });

    for entry in &report.entries {
        if !matches_filter(entry, &needle) {
            continue;
        }
        let target = if entry.program.is_empty() {
            entry.path.display().to_string()
        } else {
            format!("{} · {}", entry.program, entry.path.display())
        };
        rows.push(PreparedStartupRow {
            stable_id: format!("{ITEM_PREFIX}{}", entry.path.display()),
            title: entry.label.clone(),
            subtitle: target,
            accessory: entry.status_badge().to_owned(),
        });
    }

    if rows.len() == 1 {
        rows.push(PreparedStartupRow {
            stable_id: RESCAN_ID.to_owned(),
            title: "Rescan Startup Items".to_owned(),
            subtitle: if needle.is_empty() {
                "No startup items found in inspected directories".to_owned()
            } else {
                format!("No startup items matched '{filter}'")
            },
            accessory: "Rescan".to_owned(),
        });
    }

    rows
}

fn matches_filter(entry: &StartupEntry, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    entry.label.to_ascii_lowercase().contains(needle)
        || entry.program.to_ascii_lowercase().contains(needle)
        || entry.kind.tag().to_ascii_lowercase().contains(needle)
        || entry
            .path
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains(needle)
}
