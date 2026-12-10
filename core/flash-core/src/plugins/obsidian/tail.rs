//! Tail plugin appending the blocked-vault access row and Create Note rows to `Scope::Obsidian`.

use std::sync::Arc;

use arc_swap::ArcSwap;
use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::plugins::projects::limits::MAX_CREATE_ROWS;
use crate::row_actions::{ActionsOut, RowPlace, Shortcut, shortcuts_of};

use super::uri::create_note_uri;
use super::{ACCESS_ACTIONS, ACCESS_STABLE_ID, CREATE_ACTIONS, LoadedVaultsSnapshot, VaultInfo};

/// Tail plugin appending the blocked-vault access row and Create Note rows to `Scope::Obsidian`.
///
/// Does not learn (`learns() = false`), so neither row can be aliased, hotkeyed, pinned, or
/// affect ranking.
pub struct ObsidianTailPlugin {
    flag_enabled: bool,
    loaded_vaults: Arc<ArcSwap<LoadedVaultsSnapshot>>,
}

impl ObsidianTailPlugin {
    /// Creates the tail plugin sharing the loaded vaults handle from [`super::ObsidianPlugin`].
    #[must_use]
    pub fn new(flag_enabled: bool, loaded_vaults: Arc<ArcSwap<LoadedVaultsSnapshot>>) -> Self {
        Self {
            flag_enabled,
            loaded_vaults,
        }
    }
}

struct ObsidianTailView {
    vaults: Arc<LoadedVaultsSnapshot>,
}

// Slot 0 = access row (when any vault is blocked); slots 1..=3 = Create Note for vaults[0..3].
const ACCESS_SLOT: u32 = 0;

impl PluginView for ObsidianTailView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let has_blocked = self.vaults.vaults.iter().any(|v| v.is_blocked);
        if has_blocked {
            out.push(Hit {
                plugin: PluginId::OBSIDIAN_TAIL,
                slot: ACCESS_SLOT,
                key_index: NO_KEY,
                key: "",
                tier: Tier::Exact,
                score: 100,
                title_len: 0,
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
        }
        if !q.raw.trim().is_empty() {
            let count = self.vaults.vaults.len().min(MAX_CREATE_ROWS);
            for i in 0..count {
                if let Ok(slot) = u32::try_from(i + 1) {
                    out.push(Hit {
                        plugin: PluginId::OBSIDIAN_TAIL,
                        slot,
                        key_index: NO_KEY,
                        key: "",
                        tier: Tier::Exact,
                        score: 50_u16.saturating_sub(u16::try_from(i).unwrap_or(0)),
                        title_len: 0,
                        pick: f64::NEG_INFINITY,
                        frecency: f64::NEG_INFINITY,
                        exactness: 0,
                    });
                }
            }
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        if hit.slot == ACCESS_SLOT {
            let blocked: Vec<&VaultInfo> =
                self.vaults.vaults.iter().filter(|v| v.is_blocked).collect();
            if blocked.is_empty() {
                return None;
            }
            scratch.title.clear();
            if blocked.len() == 1 {
                scratch.title.push_str("Flash may not read the notes in ");
                scratch.title.push_str(&blocked[0].name);
            } else {
                scratch.title.push_str("Flash may not read the notes in ");
                scratch.title.push_str(&blocked.len().to_string());
                scratch.title.push_str(" vaults");
            }
            return Some(Row {
                kind: RecordKind::Command,
                title: &scratch.title,
                subtitle: "",
                icon_key: "obsidian.access",
                accessory: "",
                stable_id: ACCESS_STABLE_ID,
                title_is_key: false,
                arg: "",
            });
        }

        let vault_idx = (hit.slot as usize).checked_sub(1)?;
        let vault = self.vaults.vaults.get(vault_idx)?;
        let trimmed = input.raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        scratch.title.clear();
        scratch.title.push_str("Create Note \u{201C}");
        scratch.title.push_str(trimmed);
        scratch.title.push('\u{201D}');
        scratch.stable_id.clear();
        scratch.stable_id.push_str("create/");
        scratch.stable_id.push_str(&vault.id);
        scratch.arg.clear();
        scratch.arg.push_str(trimmed);
        Some(Row {
            kind: RecordKind::Command,
            title: &scratch.title,
            subtitle: &vault.name,
            icon_key: "obsidian.create",
            accessory: "",
            stable_id: &scratch.stable_id,
            title_is_key: false,
            arg: &scratch.arg,
        })
    }
}

impl Plugin for ObsidianTailPlugin {
    fn id(&self) -> u16 {
        PluginId::OBSIDIAN_TAIL
    }

    fn name(&self) -> &'static str {
        "obsidian_tail"
    }

    fn scope(&self) -> Scope {
        Scope::Obsidian
    }

    fn tail(&self) -> bool {
        true
    }

    fn learns(&self) -> bool {
        false
    }

    fn runs_for(&self, scope: Scope, folded: &FoldedQuery) -> bool {
        if scope != Scope::Obsidian || !self.flag_enabled {
            return false;
        }
        let snap = self.loaded_vaults.load();
        if snap.vaults.is_empty() {
            return false;
        }
        !folded.is_empty() || snap.vaults.iter().any(|v| v.is_blocked)
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(ObsidianTailView {
            vaults: self.loaded_vaults.load_full(),
        })
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.flag_enabled {
            return Err(Error::NotFound {
                what: "obsidian_tail",
            });
        }
        if !matches!(pick, Pick::Primary | Pick::Alternate) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        if stable_id == ACCESS_STABLE_ID {
            return Ok(Action::FlashCommand("files_access".to_owned()));
        }
        if let Some(vault_id) = stable_id.strip_prefix("create/")
            && !vault_id.is_empty()
            && !vault_id.contains('/')
            && !arg.trim().is_empty()
        {
            return Ok(Action::OpenUrl(create_note_uri(vault_id, arg.trim())));
        }
        Err(Error::NotFound {
            what: "obsidian_tail",
        })
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == ACCESS_STABLE_ID {
            out.extend(&ACCESS_ACTIONS);
        } else {
            out.extend(&CREATE_ACTIONS);
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&CREATE_ACTIONS, out);
        shortcuts_of(&ACCESS_ACTIONS, out);
    }
}
