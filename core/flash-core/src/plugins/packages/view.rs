//! Immutable catalog and search views for [`super::PackagesPlugin`].

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use crate::abi::{Pick, PluginId, RecordKind};
use crate::plugin::{PluginView, Row, RowInput, RowScratch};
use crate::row_actions::{
    ADD_ALIAS, ActionSpec, COPY_NAME, ENTER, PRIMARY_ENTER, RowAction, SET_HOTKEY,
};

use super::parse::{InstalledFact, OutdatedFact};

pub(super) const SLOT_STATUS: u32 = u32::MAX;
pub(super) const SLOT_LOG_BASE: u32 = u32::MAX - 16;
pub(super) const SLOT_ROOT_SEARCH: u32 = 0;
pub(super) const SLOT_ROOT_UPGRADE_ALL: u32 = 1;

pub(super) const ROOT_SEARCH_ACTIONS: [ActionSpec; 4] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Search Homebrew",
        "Search Homebrew",
    )),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
    ActionSpec::Fixed(COPY_NAME),
];

pub(super) const ROOT_UPGRADE_ACTIONS_WITH_TERM: [ActionSpec; 5] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Upgrade All",
        "Upgrade All",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Run in Terminal",
        "Run in Terminal",
    )),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
    ActionSpec::Fixed(COPY_NAME),
];

pub(super) const ROOT_UPGRADE_ACTIONS_NO_TERM: [ActionSpec; 4] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Upgrade All",
        "Upgrade All",
    )),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
    ActionSpec::Fixed(COPY_NAME),
];

pub(super) const PKG_INSTALL_WITH_TERM: [ActionSpec; 3] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Install",
        "Install",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Install in Terminal",
        "Install in Terminal",
    )),
    ActionSpec::Fixed(COPY_NAME),
];

pub(super) const PKG_INSTALL_NO_TERM: [ActionSpec; 2] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Install",
        "Install",
    )),
    ActionSpec::Fixed(COPY_NAME),
];

pub(super) const PKG_UPGRADE_WITH_TERM: [ActionSpec; 3] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Upgrade",
        "Upgrade",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Upgrade in Terminal",
        "Upgrade in Terminal",
    )),
    ActionSpec::Fixed(COPY_NAME),
];

pub(super) const PKG_UPGRADE_NO_TERM: [ActionSpec; 2] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Upgrade",
        "Upgrade",
    )),
    ActionSpec::Fixed(COPY_NAME),
];

pub(super) const LINUX_ROOT_SEARCH_ACTIONS: [ActionSpec; 4] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Search Packages",
        "Search Packages",
    )),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
    ActionSpec::Fixed(COPY_NAME),
];

pub(super) const LINUX_ROOT_UPGRADE_ACTIONS: [ActionSpec; 4] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Upgrade All in Terminal",
        "Upgrade All in Terminal",
    )),
    ActionSpec::Fixed(ADD_ALIAS),
    ActionSpec::Fixed(SET_HOTKEY),
    ActionSpec::Fixed(COPY_NAME),
];

pub(super) const LINUX_PKG_INSTALL: [ActionSpec; 3] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Install in Terminal",
        "Install in Terminal",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Show Package Details",
        "Details",
    )),
    ActionSpec::Fixed(COPY_NAME),
];

pub(super) const LINUX_PKG_UPGRADE: [ActionSpec; 3] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Upgrade in Terminal",
        "Upgrade in Terminal",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Remove in Terminal",
        "Remove",
    )),
    ActionSpec::Fixed(COPY_NAME),
];

pub(super) const LINUX_PKG_INSTALLED: [ActionSpec; 3] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Show Package Details",
        "Details",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Remove in Terminal",
        "Remove",
    )),
    ActionSpec::Fixed(COPY_NAME),
];

pub(super) fn write_row_actions(
    cat: &PackagesCatalog,
    stable_id: &str,
    can_term: bool,
    out: &mut crate::row_actions::ActionsOut,
) {
    if stable_id == "brew.search" {
        if cfg!(target_os = "linux") {
            out.extend(&LINUX_ROOT_SEARCH_ACTIONS);
        } else {
            out.extend(&ROOT_SEARCH_ACTIONS);
        }
        return;
    }
    if stable_id == "brew.upgrade_all" {
        if cfg!(target_os = "linux") {
            out.extend(&LINUX_ROOT_UPGRADE_ACTIONS);
        } else if can_term {
            out.extend(&ROOT_UPGRADE_ACTIONS_WITH_TERM);
        } else {
            out.extend(&ROOT_UPGRADE_ACTIONS_NO_TERM);
        }
        return;
    }
    if stable_id == "brew.status" {
        return;
    }
    let (is_cask, name) = if let Some(n) = stable_id.strip_prefix("brew.formula.") {
        (false, n)
    } else if let Some(n) = stable_id.strip_prefix("brew.cask.") {
        (true, n)
    } else {
        return;
    };
    let Some(&idx) = cat.index_by_name.get(&(is_cask, name.to_owned())) else {
        return;
    };
    let item = &cat.items[idx];
    if cfg!(target_os = "linux") {
        if item.is_outdated() {
            out.extend(&LINUX_PKG_UPGRADE);
        } else if !item.is_installed() {
            out.extend(&LINUX_PKG_INSTALL);
        } else {
            out.extend(&LINUX_PKG_INSTALLED);
        }
        return;
    }
    if item.is_outdated() {
        if can_term {
            out.extend(&PKG_UPGRADE_WITH_TERM);
        } else {
            out.extend(&PKG_UPGRADE_NO_TERM);
        }
    } else if !item.is_installed() {
        if can_term {
            out.extend(&PKG_INSTALL_WITH_TERM);
        } else {
            out.extend(&PKG_INSTALL_NO_TERM);
        }
    } else {
        out.extend(&PKG_UP_TO_DATE);
    }
}

pub(super) const PKG_UP_TO_DATE: [ActionSpec; 2] = [
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open on formulae.brew.sh",
        "Open on formulae.brew.sh",
    )),
    ActionSpec::Fixed(COPY_NAME),
];

/// One entry in the loaded packages catalog.
#[derive(Debug, Clone)]
pub struct CatalogItem {
    /// True for cask, false for formula.
    pub is_cask: bool,
    /// Package name or token.
    pub name: String,
    /// Full name for display when different.
    pub full_name: String,
    /// Installed description (empty if not installed).
    pub desc: String,
    /// Installed version (empty if not installed).
    pub installed_version: String,
    /// Available version if outdated (empty otherwise).
    pub available_version: String,
}

impl CatalogItem {
    pub(super) fn write_stable_id(&self, out: &mut String) {
        out.clear();
        if self.is_cask {
            out.push_str("brew.cask.");
        } else {
            out.push_str("brew.formula.");
        }
        out.push_str(&self.name);
    }

    pub(super) fn is_installed(&self) -> bool {
        !self.installed_version.is_empty()
    }

    pub(super) fn is_outdated(&self) -> bool {
        !self.available_version.is_empty()
    }
}

/// Immutable snapshot of the packages scope catalog.
pub struct PackagesCatalog {
    /// True once names (`formulae` + `casks`) have been loaded.
    pub names_loaded: bool,
    /// True once installed + outdated facts have been loaded.
    pub facts_loaded: bool,
    /// Non-empty when a part failed to load.
    pub gap_message: Option<String>,
    /// All packages in the catalog.
    pub items: Vec<CatalogItem>,
    /// Indices of outdated packages, sorted by name.
    pub outdated_indices: Vec<usize>,
    /// Indices of installed (non-outdated) packages, sorted by name.
    pub installed_indices: Vec<usize>,
    /// Fast lookup from `(is_cask, name)` to index in `items`.
    pub index_by_name: HashMap<(bool, String), usize>,
    /// Search keys aligned with `items`.
    pub keys: KeySet,
}

impl PackagesCatalog {
    /// Builds an empty catalog.
    #[must_use]
    pub fn empty() -> Self {
        let mut builder = KeySet::builder();
        builder.short_queries_match_contiguously();
        Self {
            names_loaded: false,
            facts_loaded: false,
            gap_message: None,
            items: Vec::new(),
            outdated_indices: Vec::new(),
            installed_indices: Vec::new(),
            index_by_name: HashMap::new(),
            keys: builder.build(),
        }
    }

    /// Builds a catalog from parsed formulae/casks names and optional installed/outdated facts.
    #[must_use]
    pub fn build(
        formulae: &[String],
        casks: &[String],
        installed: &[InstalledFact],
        outdated: &[OutdatedFact],
        facts_loaded: bool,
        gap_message: Option<String>,
    ) -> Self {
        let mut items = Vec::with_capacity(formulae.len() + casks.len());
        let mut index_by_name = HashMap::with_capacity(formulae.len() + casks.len());

        for name in formulae {
            let idx = items.len();
            index_by_name.insert((false, name.clone()), idx);
            items.push(CatalogItem {
                is_cask: false,
                name: name.clone(),
                full_name: name.clone(),
                desc: String::new(),
                installed_version: String::new(),
                available_version: String::new(),
            });
        }
        for name in casks {
            let idx = items.len();
            index_by_name.insert((true, name.clone()), idx);
            items.push(CatalogItem {
                is_cask: true,
                name: name.clone(),
                full_name: name.clone(),
                desc: String::new(),
                installed_version: String::new(),
                available_version: String::new(),
            });
        }

        for fact in installed {
            if let Some(&idx) = index_by_name.get(&(fact.is_cask, fact.name.clone())) {
                let item = &mut items[idx];
                item.full_name.clone_from(&fact.full_name);
                item.desc.clone_from(&fact.desc);
                item.installed_version.clone_from(&fact.version);
            } else {
                let idx = items.len();
                index_by_name.insert((fact.is_cask, fact.name.clone()), idx);
                items.push(CatalogItem {
                    is_cask: fact.is_cask,
                    name: fact.name.clone(),
                    full_name: fact.full_name.clone(),
                    desc: fact.desc.clone(),
                    installed_version: fact.version.clone(),
                    available_version: String::new(),
                });
            }
        }

        for fact in outdated {
            if let Some(&idx) = index_by_name.get(&(fact.is_cask, fact.name.clone())) {
                let item = &mut items[idx];
                if item.installed_version.is_empty() {
                    item.installed_version.clone_from(&fact.installed_version);
                }
                item.available_version.clone_from(&fact.current_version);
            }
        }

        let mut builder = KeySet::builder();
        builder.short_queries_match_contiguously();
        let mut outdated_indices = Vec::new();
        let mut installed_indices = Vec::new();
        for (idx, item) in items.iter().enumerate() {
            builder.push_item(&item.full_name, &[]);
            if item.is_outdated() {
                outdated_indices.push(idx);
            } else if item.is_installed() {
                installed_indices.push(idx);
            }
        }
        outdated_indices.sort_by(|&a, &b| items[a].name.cmp(&items[b].name));
        installed_indices.sort_by(|&a, &b| items[a].name.cmp(&items[b].name));

        Self {
            names_loaded: true,
            facts_loaded,
            gap_message,
            items,
            outdated_indices,
            installed_indices,
            index_by_name,
            keys: builder.build(),
        }
    }
}

pub(super) struct PackagesRootView {
    active: bool,
    brew_found: bool,
    keys: KeySet,
}

impl PackagesRootView {
    pub(super) fn build(active: bool, brew_found: bool) -> Self {
        let mut builder = KeySet::builder();
        builder.short_queries_match_contiguously();
        if active {
            if cfg!(target_os = "linux") {
                builder.push_item("Search Packages", &["pacman", "AUR", "Install Package"]);
                builder.push_item("Upgrade All Packages", &["pacman -Syu", "Update System"]);
            } else {
                builder.push_item("Search Homebrew", &["Brew", "Homebrew", "Install Package"]);
                builder.push_item(
                    "Upgrade All Homebrew Packages",
                    &["Brew Upgrade All", "Update Homebrew"],
                );
            }
        }
        Self {
            active,
            brew_found,
            keys: builder.build(),
        }
    }
}

impl PluginView for PackagesRootView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.active {
            search_keys(&self.keys, PluginId::PACKAGES, q, out);
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        if !self.active {
            return None;
        }
        let subtitle = if self.brew_found {
            ""
        } else if cfg!(target_os = "linux") {
            "pacman not found"
        } else {
            "Homebrew not found"
        };
        let title_is_key = hit.key_index == self.keys.title_key(hit.slot);
        match hit.slot {
            SLOT_ROOT_SEARCH => Some(Row {
                kind: RecordKind::Command,
                title: if cfg!(target_os = "linux") {
                    "Search Packages"
                } else {
                    "Search Homebrew"
                },
                subtitle,
                icon_key: "packages.search",
                accessory: "",
                stable_id: "brew.search",
                title_is_key,
                arg: "",
            }),
            SLOT_ROOT_UPGRADE_ALL => Some(Row {
                kind: RecordKind::Command,
                title: if cfg!(target_os = "linux") {
                    "Upgrade All Packages"
                } else {
                    "Upgrade All Homebrew Packages"
                },
                subtitle,
                icon_key: "packages.upgrade_all",
                accessory: "",
                stable_id: "brew.upgrade_all",
                title_is_key,
                arg: "",
            }),
            _ => None,
        }
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        if !self.active {
            return None;
        }
        match stable_id {
            "brew.search" => Some(SLOT_ROOT_SEARCH),
            "brew.upgrade_all" => Some(SLOT_ROOT_UPGRADE_ALL),
            _ => None,
        }
    }
}

pub(super) struct PackagesScopeView {
    pub(super) switch_on: bool,
    pub(super) brew_found: bool,
    pub(super) catalog: Arc<PackagesCatalog>,
    pub(super) busy_text: Option<String>,
    pub(super) live_lines: Vec<String>,
    pub(super) done_message: Option<String>,
}

fn pinned_pkg_hit(slot: u32, score: u16) -> Hit<'static> {
    Hit {
        plugin: PluginId::PACKAGES,
        slot,
        key_index: NO_KEY,
        key: "",
        tier: Tier::Pinned,
        score,
        title_len: 0,
        pick: f64::NEG_INFINITY,
        frecency: f64::NEG_INFINITY,
        exactness: 0,
    }
}

impl PluginView for PackagesScopeView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if !self.switch_on || !self.brew_found {
            out.push(pinned_pkg_hit(SLOT_STATUS, u16::MAX));
            return;
        }
        if self.busy_text.is_some()
            || self.done_message.is_some()
            || !self.catalog.names_loaded
            || !self.catalog.facts_loaded
            || self.catalog.gap_message.is_some()
        {
            out.push(pinned_pkg_hit(SLOT_STATUS, u16::MAX));
        }
        if q.folded.is_empty() && (self.busy_text.is_some() || self.done_message.is_some()) {
            for i in 0..self.live_lines.len().min(8) {
                let slot = SLOT_LOG_BASE + u32::try_from(i).unwrap_or(0);
                let score = u16::MAX - 1 - u16::try_from(i).unwrap_or(0);
                out.push(pinned_pkg_hit(slot, score));
            }
        }
        if !self.catalog.names_loaded {
            return;
        }
        if q.folded.is_empty() {
            let mut score = u16::MAX - 16;
            for &idx in &self.catalog.outdated_indices {
                out.push(pinned_pkg_hit(
                    u32::try_from(idx).unwrap_or(u32::MAX - 1),
                    score,
                ));
                score = score.saturating_sub(1);
            }
            for &idx in &self.catalog.installed_indices {
                out.push(pinned_pkg_hit(
                    u32::try_from(idx).unwrap_or(u32::MAX - 1),
                    score,
                ));
                score = score.saturating_sub(1);
            }
        } else {
            let mut local = Sink::new(out.capacity().saturating_mul(4).max(256));
            search_keys(&self.catalog.keys, PluginId::PACKAGES, q, &mut local);
            for &hit in local.finish() {
                let installed = self
                    .catalog
                    .items
                    .get(hit.slot as usize)
                    .is_some_and(CatalogItem::is_installed);
                let mut adjusted = hit;
                // Preserve exactness and fuzzy score order while letting installed packages win ties.
                adjusted.frecency = f64::from(hit.exactness) * 131_072.0
                    + f64::from(hit.score) * 2.0
                    + f64::from(u8::from(installed));
                out.push(adjusted);
            }
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "maps status, live log, and catalog rows with OS-specific wording"
    )]
    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        if hit.slot == SLOT_STATUS {
            let (title, subtitle, accessory) = if !self.switch_on {
                (
                    if cfg!(target_os = "linux") {
                        "Packages are off. Turn them on in Settings > Integrations."
                    } else {
                        "Homebrew is off. Turn it on in Settings > Integrations."
                    },
                    "",
                    "",
                )
            } else if !self.brew_found {
                (
                    if cfg!(target_os = "linux") {
                        "pacman not found"
                    } else {
                        "Homebrew not found"
                    },
                    "",
                    "",
                )
            } else if let Some(busy) = &self.busy_text {
                let latest = self
                    .live_lines
                    .last()
                    .map_or("Waiting for brew output…", String::as_str);
                (busy.as_str(), latest, "Running…")
            } else if let Some(done) = &self.done_message {
                (
                    done.as_str(),
                    "Press Enter to refresh Homebrew status",
                    "Done",
                )
            } else if let Some(gap) = &self.catalog.gap_message {
                (gap.as_str(), "", "")
            } else if !self.catalog.names_loaded {
                (
                    if cfg!(target_os = "linux") {
                        "Loading pacman packages…"
                    } else {
                        "Loading Homebrew…"
                    },
                    "",
                    "",
                )
            } else {
                ("Loading installed packages…", "", "")
            };
            return Some(Row {
                kind: RecordKind::Command,
                title,
                subtitle,
                icon_key: "packages.search",
                accessory,
                stable_id: "brew.status",
                title_is_key: false,
                arg: "",
            });
        }
        if hit.slot >= SLOT_LOG_BASE && hit.slot < SLOT_STATUS {
            let idx = (hit.slot - SLOT_LOG_BASE) as usize;
            let line = self.live_lines.get(idx)?;
            scratch.stable_id.clear();
            let _ = write!(scratch.stable_id, "brew.log.{idx}");
            return Some(Row {
                kind: RecordKind::Command,
                title: line.as_str(),
                subtitle: "",
                icon_key: "packages.upgrade_all",
                accessory: "",
                stable_id: &scratch.stable_id,
                title_is_key: false,
                arg: "",
            });
        }
        let item = self.catalog.items.get(hit.slot as usize)?;
        item.write_stable_id(&mut scratch.stable_id);
        let subtitle = if !item.desc.is_empty() {
            item.desc.as_str()
        } else if cfg!(target_os = "linux") {
            if item.is_cask { "AUR" } else { "Package" }
        } else if item.is_cask {
            "Cask"
        } else {
            "Formula"
        };
        scratch.accessory.clear();
        if item.is_outdated() {
            scratch.accessory.push_str(&item.installed_version);
            scratch.accessory.push_str(" \u{2192} ");
            scratch.accessory.push_str(&item.available_version);
        } else if item.is_installed() {
            scratch.accessory.push_str(&item.installed_version);
        }
        Some(Row {
            kind: RecordKind::Package,
            title: &item.full_name,
            subtitle,
            icon_key: if item.is_cask {
                "packages.cask"
            } else {
                "packages.formula"
            },
            accessory: &scratch.accessory,
            stable_id: &scratch.stable_id,
            title_is_key: true,
            arg: "",
        })
    }
}
