//! `Scope::EnvManager` plugin implementation.

use std::path::Path;
use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::inspect::{EnvVarEntry, PathAudit, audit_path_str, collect_env_vars};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
#[cfg(test)]
use crate::sync::lock;

const PATH_CLEAN_ID: &str = "path:clean";
const PATH_PREFIX: &str = "path:";
const ENV_PREFIX: &str = "env:";

const CLEAN_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Copy Clean Deduplicated PATH",
    "Copy Clean PATH",
)];

const PATH_ENTRY_ACTIONS: [RowAction; 2] = [
    RowAction::activate(Pick::Primary, ENTER, "Copy Path", "Copy Path"),
    RowAction::activate(Pick::Alternate, PRIMARY_ENTER, "Reveal Folder", "Reveal"),
];

const ENV_ACTIONS: [RowAction; 2] = [
    RowAction::activate(Pick::Primary, ENTER, "Copy Value", "Copy Value"),
    RowAction::activate(Pick::Alternate, PRIMARY_ENTER, "Copy Name", "Copy Name"),
];

#[cfg(test)]
#[derive(Clone)]
pub(crate) struct EnvSnapshotOverride {
    pub(crate) path_value: String,
    pub(crate) existing_dirs: Vec<String>,
    pub(crate) vars: Vec<(String, String)>,
}

/// Shared state for `EnvManagerPlugin` with deterministic test seam.
pub struct EnvManagerState {
    #[cfg(test)]
    override_snapshot: Mutex<Option<EnvSnapshotOverride>>,
    #[cfg(not(test))]
    _marker: Mutex<()>,
}

impl std::fmt::Debug for EnvManagerState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnvManagerState").finish_non_exhaustive()
    }
}

impl Default for EnvManagerState {
    fn default() -> Self {
        Self::new()
    }
}

impl EnvManagerState {
    /// Creates state reading live process `PATH` and `std::env::vars()`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            #[cfg(test)]
            override_snapshot: Mutex::new(None),
            #[cfg(not(test))]
            _marker: Mutex::new(()),
        }
    }

    #[cfg(test)]
    pub(crate) fn set_override(&self, snapshot: EnvSnapshotOverride) {
        *lock(&self.override_snapshot) = Some(snapshot);
    }

    #[cfg_attr(
        not(test),
        expect(
            clippy::unused_self,
            reason = "reads test override seam under #[cfg(test)]"
        )
    )]
    fn load_snapshot(&self) -> (PathAudit, Vec<EnvVarEntry>) {
        #[cfg(test)]
        if let Some(ov) = lock(&self.override_snapshot).clone() {
            let audit = audit_path_str(&ov.path_value, |p| {
                let s = p.to_string_lossy();
                ov.existing_dirs.iter().any(|d| d.eq_ignore_ascii_case(&s))
            });
            let vars = collect_env_vars(ov.vars);
            return (audit, vars);
        }

        let path_val = std::env::var("PATH").unwrap_or_default();
        let audit = audit_path_str(&path_val, Path::is_dir);
        let vars = collect_env_vars(std::env::vars());
        (audit, vars)
    }
}

/// Environment Variables & PATH Inspector plugin answering in `Scope::EnvManager`.
pub struct EnvManagerPlugin {
    enabled: bool,
    state: Arc<EnvManagerState>,
}

impl std::fmt::Debug for EnvManagerPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnvManagerPlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl EnvManagerPlugin {
    /// Creates a new `EnvManagerPlugin`.
    #[must_use]
    pub fn new(enabled: bool, state: Arc<EnvManagerState>) -> Self {
        Self { enabled, state }
    }
}

impl Plugin for EnvManagerPlugin {
    fn id(&self) -> u16 {
        PluginId::ENV_MANAGER
    }

    fn name(&self) -> &'static str {
        "env_manager"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::EnvManager
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::EnvManager
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let list: &[RowAction] = if stable_id == PATH_CLEAN_ID {
            &CLEAN_ACTIONS
        } else if stable_id.starts_with(PATH_PREFIX) {
            &PATH_ENTRY_ACTIONS
        } else if stable_id.starts_with(ENV_PREFIX) {
            &ENV_ACTIONS
        } else {
            return;
        };
        for action in list {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(EnvManagerView::build(&self.state))
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound {
                what: "env_manager",
            });
        }
        let (audit, vars) = self.state.load_snapshot();
        if stable_id == PATH_CLEAN_ID {
            return match pick {
                Pick::Primary => Ok(Action::CopyText(audit.clean_path)),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }
        if let Some(idx_str) = stable_id.strip_prefix(PATH_PREFIX) {
            let index: usize = idx_str
                .parse()
                .map_err(|_| Error::NotFound { what: "path_entry" })?;
            let entry = audit
                .entries
                .into_iter()
                .find(|e| e.index == index)
                .ok_or(Error::NotFound { what: "path_entry" })?;
            return match pick {
                Pick::Primary => Ok(Action::CopyText(entry.raw)),
                Pick::Alternate => Ok(Action::RevealFile(entry.raw)),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }
        if let Some(var_name) = stable_id.strip_prefix(ENV_PREFIX) {
            let entry = vars
                .into_iter()
                .find(|v| v.name == var_name)
                .ok_or(Error::NotFound { what: "env_var" })?;
            return match pick {
                Pick::Primary => {
                    if entry.sensitive {
                        Ok(Action::CopyConcealed(entry.value))
                    } else {
                        Ok(Action::CopyText(entry.value))
                    }
                }
                Pick::Alternate => Ok(Action::CopyText(entry.name)),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }
        Err(Error::NotFound {
            what: "env_manager",
        })
    }
}

#[derive(Clone)]
struct PreparedEnvRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
}

struct EnvManagerView {
    rows: Vec<PreparedEnvRow>,
}

impl EnvManagerView {
    fn build(state: &EnvManagerState) -> Self {
        let (audit, vars) = state.load_snapshot();
        let mut rows = Vec::with_capacity(1 + audit.entries.len() + vars.len());

        rows.push(PreparedEnvRow {
            stable_id: PATH_CLEAN_ID.to_owned(),
            title: "Copy Clean Deduplicated PATH".to_owned(),
            subtitle: format!(
                "{} valid · {} duplicate · {} missing",
                audit.valid_count, audit.duplicate_count, audit.missing_count
            ),
            accessory: "PATH".to_owned(),
        });

        for entry in audit.entries {
            let label = entry.status.label();
            rows.push(PreparedEnvRow {
                stable_id: format!("{PATH_PREFIX}{}", entry.index),
                title: entry.raw,
                subtitle: format!("PATH #{} · {label}", entry.index + 1),
                accessory: label.to_owned(),
            });
        }

        for var in vars {
            // Never expose raw value for sensitive keys; always use masked display.
            let display_value = var.display_value();
            rows.push(PreparedEnvRow {
                stable_id: format!("{ENV_PREFIX}{}", var.name),
                title: var.name,
                subtitle: display_value,
                accessory: if var.sensitive { "Masked" } else { "Env" }.to_owned(),
            });
        }

        Self { rows }
    }

    fn matches_query(row: &PreparedEnvRow, folded: &str) -> bool {
        if folded.is_empty() {
            return true;
        }
        let t = row.title.to_ascii_lowercase();
        let s = row.subtitle.to_ascii_lowercase();
        folded
            .split_whitespace()
            .all(|w| t.contains(w) || s.contains(w))
    }
}

impl PluginView for EnvManagerView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let folded = q.folded.text();
        let cap = out.capacity();
        let mut emitted = 0usize;
        for (idx, row) in self.rows.iter().enumerate() {
            if emitted >= cap {
                break;
            }
            if !Self::matches_query(row, folded) {
                continue;
            }
            out.push(Hit {
                plugin: PluginId::ENV_MANAGER,
                slot: u32::try_from(idx).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                key: "",
                tier: if folded.is_empty() {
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
            emitted += 1;
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let item = self.rows.get(hit.slot as usize)?;
        scratch.title.clone_from(&item.title);
        scratch.subtitle.clone_from(&item.subtitle);
        scratch.accessory.clone_from(&item.accessory);
        "dev.env_manager".clone_into(&mut scratch.icon_key);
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
