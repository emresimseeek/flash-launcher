//! `Scope::HostsProfiles` plugin implementation.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::parser::{
    HostsEntry, HostsProfile, default_hosts_path, load_profiles, merge_managed_block,
    parse_hosts_content, preview_diff_summary, read_hosts_file, render_managed_block,
};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
use crate::sync::lock;

const PROFILE_PREFIX: &str = "profile:";
const ENTRY_PREFIX: &str = "entry:";
const ERROR_ID: &str = "error:0";

const PROFILE_ACTIONS: [RowAction; 3] = [
    RowAction::activate(Pick::Primary, ENTER, "Copy Hosts Block", "Copy Block"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Merged Hosts",
        "Copy Merged",
    ),
    RowAction::activate_unkeyed(Pick::Action3, "Open Hosts Folder", "Open Folder"),
];

const ENTRY_ACTIONS: [RowAction; 3] = [
    RowAction::activate(Pick::Primary, ENTER, "Copy Hostname", "Copy Host"),
    RowAction::activate(Pick::Alternate, PRIMARY_ENTER, "Copy IP", "Copy IP"),
    RowAction::activate_unkeyed(Pick::Action3, "Open Hosts Folder", "Open Folder"),
];

const ERROR_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Open Hosts Folder",
    "Open Folder",
)];

/// Shared mutable state for `HostsProfilesPlugin`.
pub struct HostsProfilesState {
    data_dir: PathBuf,
    hosts_path: Mutex<PathBuf>,
    profiles: Mutex<Vec<HostsProfile>>,
}

impl std::fmt::Debug for HostsProfilesState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostsProfilesState").finish_non_exhaustive()
    }
}

impl HostsProfilesState {
    /// Creates state reading the OS hosts path and `hosts_profiles.json` in `data_dir`.
    #[must_use]
    pub fn new(data_dir: PathBuf) -> Self {
        let profiles = load_profiles(&data_dir);
        Self {
            data_dir,
            hosts_path: Mutex::new(default_hosts_path()),
            profiles: Mutex::new(profiles),
        }
    }

    /// Overrides the hosts file path (used by unit tests).
    #[cfg(test)]
    pub(crate) fn set_hosts_path(&self, path: PathBuf) {
        *lock(&self.hosts_path) = path;
    }

    /// Replaces in-memory profiles and persists them atomically to `hosts_profiles.json`.
    pub fn save_profiles(&self, profiles: Vec<HostsProfile>) -> std::io::Result<()> {
        super::parser::save_profiles_atomic(&self.data_dir, &profiles)?;
        *lock(&self.profiles) = profiles;
        Ok(())
    }

    fn current_hosts_path(&self) -> PathBuf {
        lock(&self.hosts_path).clone()
    }

    fn current_profiles(&self) -> Vec<HostsProfile> {
        lock(&self.profiles).clone()
    }

    fn hosts_folder(&self) -> String {
        let path = self.current_hosts_path();
        path.parent()
            .unwrap_or(path.as_path())
            .to_string_lossy()
            .into_owned()
    }

    fn read_hosts_and_profiles(&self) -> (String, Option<String>, Vec<HostsProfile>) {
        let path = self.current_hosts_path();
        let profiles = self.current_profiles();
        match read_hosts_file(&path) {
            Ok(text) => (text, None, profiles),
            Err(_) => (
                String::new(),
                Some("Could not read system hosts file".to_owned()),
                profiles,
            ),
        }
    }
}

/// Hosts & Local DNS Profiles plugin answering in `Scope::HostsProfiles`.
pub struct HostsProfilesPlugin {
    enabled: bool,
    state: Arc<HostsProfilesState>,
}

impl std::fmt::Debug for HostsProfilesPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostsProfilesPlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl HostsProfilesPlugin {
    /// Creates a new `HostsProfilesPlugin`.
    #[must_use]
    pub fn new(enabled: bool, state: Arc<HostsProfilesState>) -> Self {
        Self { enabled, state }
    }
}

impl Plugin for HostsProfilesPlugin {
    fn id(&self) -> u16 {
        PluginId::HOSTS_PROFILES
    }

    fn name(&self) -> &'static str {
        "hosts_profiles"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::HostsProfiles
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::HostsProfiles
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let list: &[RowAction] = if stable_id.starts_with(PROFILE_PREFIX) {
            &PROFILE_ACTIONS
        } else if stable_id.starts_with(ENTRY_PREFIX) {
            &ENTRY_ACTIONS
        } else if stable_id == ERROR_ID {
            &ERROR_ACTIONS
        } else {
            return;
        };
        for action in list {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(HostsProfilesView::build(&self.state))
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound {
                what: "hosts_profiles",
            });
        }
        let folder = self.state.hosts_folder();
        if stable_id == ERROR_ID {
            return Ok(Action::RevealFile(folder));
        }
        if pick == Pick::Action3 {
            return Ok(Action::RevealFile(folder));
        }

        let (hosts_text, _, profiles) = self.state.read_hosts_and_profiles();
        if let Some(profile_id) = stable_id.strip_prefix(PROFILE_PREFIX) {
            let profile = profiles
                .iter()
                .find(|p| p.id == profile_id)
                .ok_or(Error::NotFound {
                    what: "hosts_profile",
                })?;
            return match pick {
                Pick::Primary => Ok(Action::CopyText(render_managed_block(profile))),
                Pick::Alternate => Ok(Action::CopyText(merge_managed_block(&hosts_text, profile))),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }

        if let Some(line_str) = stable_id.strip_prefix(ENTRY_PREFIX) {
            let line_no: usize = line_str.parse().map_err(|_| Error::NotFound {
                what: "hosts_entry",
            })?;
            let entries = parse_hosts_content(&hosts_text);
            let entry =
                entries
                    .into_iter()
                    .find(|e| e.line_no == line_no)
                    .ok_or(Error::NotFound {
                        what: "hosts_entry",
                    })?;
            return match pick {
                Pick::Primary => Ok(Action::CopyText(
                    entry.hostnames.first().cloned().unwrap_or_default(),
                )),
                Pick::Alternate => Ok(Action::CopyText(entry.ip)),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }

        Err(Error::NotFound {
            what: "hosts_profiles",
        })
    }
}

#[derive(Clone)]
struct PreparedHostsRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
}

struct HostsProfilesView {
    rows: Vec<PreparedHostsRow>,
}

impl HostsProfilesView {
    fn build(state: &HostsProfilesState) -> Self {
        let (hosts_text, read_err, profiles) = state.read_hosts_and_profiles();
        let mut rows = Vec::new();

        for profile in &profiles {
            rows.push(PreparedHostsRow {
                stable_id: format!("{PROFILE_PREFIX}{}", profile.id),
                title: format!("{} (Profile)", profile.name),
                subtitle: preview_diff_summary(&hosts_text, profile),
                accessory: "Profile".to_owned(),
            });
        }

        if let Some(err_msg) = read_err {
            rows.push(PreparedHostsRow {
                stable_id: ERROR_ID.to_owned(),
                title: "System hosts file unavailable".to_owned(),
                subtitle: err_msg,
                accessory: "Hosts".to_owned(),
            });
        } else {
            let entries: Vec<HostsEntry> = parse_hosts_content(&hosts_text);
            for entry in entries {
                let state_tag = if entry.enabled { "Active" } else { "Disabled" };
                let subtitle = if entry.comment.is_empty() {
                    format!("{} · {state_tag}", entry.ip)
                } else {
                    format!("{} · {state_tag} · {}", entry.ip, entry.comment)
                };
                rows.push(PreparedHostsRow {
                    stable_id: format!("{ENTRY_PREFIX}{}", entry.line_no),
                    title: entry.hostnames.join(" "),
                    subtitle,
                    accessory: entry.ip,
                });
            }
        }

        Self { rows }
    }

    fn matches_query(row: &PreparedHostsRow, folded: &str) -> bool {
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

impl PluginView for HostsProfilesView {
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
                plugin: PluginId::HOSTS_PROFILES,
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
        "network.hosts".clone_into(&mut scratch.icon_key);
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
