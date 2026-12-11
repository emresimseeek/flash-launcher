//! The empty window's block: flash's own rows, then the pinned items, then suggestions.
//!
//! Built synchronously on the caller's thread from snapshots that are already in RAM (settings,
//! ranking, plugin views), so showing the empty window never waits for the disk or the search
//! thread. The block has the same layout as a search block and resolves through the same rules.

use std::collections::HashSet;
use std::sync::Arc;

use crate::error::Error;
use crate::plugin::{Plugin, PluginView, RowScratch};
use crate::plugins::commands::{SETTINGS, WHATS_NEW};
use crate::ranking::RankSnapshot;
use crate::results::{AlignedBytes, BlockBuilder, RecordIn};
use crate::root::RootRules;
use crate::row_actions::RowPlace;
use crate::search::LastBlock;
use crate::settings::{SettingsSnapshot, home_lists};

/// The plugins whose items may be pinned. Their items have stable ids and a row without a query.
pub(crate) const PINNABLE: [&str; 7] = [
    "apps",
    "commands",
    "quicklinks",
    "settings_panes",
    "apple_shortcuts",
    "terminals",
    "plugins",
];
/// The plugins the empty window suggests from; quicklinks and apple shortcuts are only ever pinned.
pub(crate) const SUGGESTED_FROM: [&str; 3] = ["apps", "commands", "settings_panes"];

/// Commands the empty window never suggests and outside links never target: a stray click or an
/// outside link must never end the session, lose data, or quit Flash, and the release-notes row
/// has its own place at the top. They can still be pinned on purpose.
pub(crate) const NEVER_SUGGESTED: [&str; 9] = [
    "commands:system.restart",
    "commands:system.shut_down",
    "commands:system.log_out",
    "commands:system.empty_trash",
    "commands:system.eject_all",
    "commands:flash.quit",
    "commands:flash.whats_new",
    "commands:files.selection",
    "commands:browser.current_tab",
];

/// Additional commands refused for outside `flash://` links even though they may be suggested:
/// they act on every running app at once.
pub(crate) const NEVER_LINKED: [&str; 1] = ["commands:system.quit_all_apps"];

/// Flash's own commands that fill the empty window after the suggestions, in this order. Left
/// out: the ones that lose data or end the session (Empty Trash, Restart, Shut Down, Log Out,
/// Eject All), Quit Flash, and What's New, which has its own row.
pub(crate) const FILL_COMMANDS: [&str; 8] = [
    "files.search",
    "clipboard.history",
    "flash.settings",
    "system.lock",
    "system.screen_saver",
    "system.sleep_displays",
    "system.sleep",
    "flash.reload_apps",
];

/// Most rows a request may ask the commands to fill the block up to.
pub const MAX_FILL_ROWS: u32 = 64;
/// Maximum rows shown in the Home `Recent` section when requested.
pub const RECENT_LIMIT: usize = 5;

/// One empty-window request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HomeRequest {
    /// Suggestions wanted, 1-12; 0 means `ui.suggestion_count`.
    pub suggestion_limit: u32,
    /// Put the release-notes row first.
    pub whats_new: bool,
    /// Add Flash's own commands until the block holds this many rows, at most 64; 0 adds none,
    /// which keeps the three-part block.
    pub fill_rows: u32,
    /// Include up to [`RECENT_LIMIT`] most recently launched items above `Suggested`.
    pub include_recent: bool,
}

/// How many rows each part of a home block has, in row order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HomeSections {
    /// Flash's own rows: the release notes, and on a cold start the settings row.
    pub flash_rows: u32,
    /// The pinned rows that follow.
    pub pinned: u32,
    /// The suggested rows that follow.
    pub suggested: u32,
    /// Flash's own command rows after the suggested ones.
    pub commands: u32,
    /// Store safety/staleness notices shown at the top of the home block.
    pub notices: u32,
    /// Calendar Up Next rows shown after store notices and flash rows, before pinned rows.
    pub upcoming: u32,
    /// Seconds until the Up Next section changes (next entry, start, or exit); 0 = never.
    pub upcoming_valid_s: u32,
    /// Most recently launched items shown right after `pinned` and before `suggested`.
    pub recent: u32,
}

impl HomeSections {
    /// The part row `row` of the block sits in; a row past the last part counts as the last part
    /// the block has (commands when it has any, else suggested).
    pub(crate) fn place_of(self, row: u32) -> RowPlace {
        if row < self.notices {
            return RowPlace::Flash;
        }
        let row = row - self.notices;
        if row < self.flash_rows {
            return RowPlace::Flash;
        }
        let row = row - self.flash_rows;
        if row < self.upcoming {
            return RowPlace::Flash;
        }
        let row = row - self.upcoming;
        if row < self.pinned {
            return RowPlace::Pinned;
        }
        let row = row - self.pinned;
        if row < self.recent + self.suggested || self.commands == 0 {
            RowPlace::Suggested
        } else {
            RowPlace::Commands
        }
    }
}

/// One pre-rendered Up Next row supplied to `home::build`.
#[derive(Debug, Clone)]
pub(crate) struct OwnedUpNextRow {
    pub(crate) stable_id: String,
    pub(crate) title: String,
    pub(crate) subtitle: String,
    pub(crate) icon_key: String,
}

/// What one build reads; nothing here can reach the disk.
pub(crate) struct HomeInput<'a> {
    /// The plugin registry, in registry order.
    pub(crate) plugins: &'a [Arc<dyn Plugin>],
    /// The effective settings.
    pub(crate) settings: &'a SettingsSnapshot,
    /// The ranking mirror.
    pub(crate) ranking: &'a RankSnapshot,
    /// The effective `[root]` rules (disabled items are skipped in every section).
    pub(crate) root_rules: &'a RootRules,
    /// Optional store notice rows shown first when undismissed notices exist.
    pub(crate) store_notices: &'a [crate::store::OwnedStoreRow],
    /// Optional calendar Up Next rows shown before pinned rows.
    pub(crate) upcoming_rows: &'a [OwnedUpNextRow],
    /// Seconds until the Up Next rows expire (`0` = never).
    pub(crate) upcoming_valid_s: u32,
}

#[cfg(test)]
impl<'a> HomeInput<'a> {
    pub(crate) fn basic(
        plugins: &'a [Arc<dyn Plugin>],
        settings: &'a SettingsSnapshot,
        ranking: &'a RankSnapshot,
        root_rules: &'a RootRules,
    ) -> Self {
        Self {
            plugins,
            settings,
            ranking,
            root_rules,
            store_notices: &[],
            upcoming_rows: &[],
            upcoming_valid_s: 0,
        }
    }
}

/// A plugin that can appear in the empty window, with its view pinned for this build.
struct Source {
    name: &'static str,
    id: u16,
    view: Arc<dyn PluginView>,
}

/// A suggestion candidate; `rank` orders them, best first.
#[derive(Debug, Clone, Copy)]
struct Candidate<'a> {
    stamp: f64,
    source: usize,
    name: &'a str,
    id: &'a str,
    slot: u32,
}

impl Candidate<'_> {
    // Stamp order is frecency order at any time: the frecency value is a monotone function of
    // the stamp. Ties go to the item key's bytes so the order never depends on hash order.
    fn better_than(&self, other: &Candidate<'_>) -> bool {
        match other.stamp.total_cmp(&self.stamp) {
            std::cmp::Ordering::Less => true,
            std::cmp::Ordering::Greater => false,
            std::cmp::Ordering::Equal => {
                key_bytes(self.name, self.id).lt(key_bytes(other.name, other.id))
            }
        }
    }
}

// The bytes of the item key `name:id` without building it.
fn key_bytes<'a>(name: &'a str, id: &'a str) -> impl Iterator<Item = u8> + 'a {
    name.bytes().chain(std::iter::once(b':')).chain(id.bytes())
}

fn is_key(item_key: &str, name: &str, id: &str) -> bool {
    item_key
        .strip_prefix(name)
        .and_then(|rest| rest.strip_prefix(':'))
        == Some(id)
}

// The pins that can be shown now, in pin order.
fn pinned_rows(
    sources: &[Source],
    pins: &[&str],
    whats_new: bool,
    rules: &RootRules,
) -> Vec<(usize, u32)> {
    let mut rows = Vec::with_capacity(pins.len());
    for key in pins {
        if rules.is_disabled(key) {
            continue;
        }
        let Some((name, id)) = key.split_once(':') else {
            continue;
        };
        // A hand-written key of a plugin that cannot be pinned stays in the file and is skipped.
        let Some(s) = sources.iter().position(|s| s.name == name) else {
            continue;
        };
        // Already shown at the top; one key never appears twice in a block.
        if whats_new && name == "commands" && id == WHATS_NEW {
            continue;
        }
        if let Some(slot) = sources[s].view.slot_of(id) {
            rows.push((s, slot));
        }
    }
    rows
}

// The up-to-`wanted` most recently launched items across pinnable plugins, newest first.
fn recent_rows(
    sources: &[Source],
    ranking: &RankSnapshot,
    pins: &[&str],
    hidden: &[&str],
    whats_new: bool,
    rules: &RootRules,
    wanted: usize,
) -> Vec<(usize, u32)> {
    let mut rows = Vec::with_capacity(wanted);
    if wanted == 0 {
        return rows;
    }
    let hidden_set: HashSet<(&str, &str)> =
        hidden.iter().filter_map(|k| k.split_once(':')).collect();
    for key in ranking.recent() {
        if rows.len() >= wanted {
            break;
        }
        let Some((name, id)) = key.split_once(':') else {
            continue;
        };
        if hidden_set.contains(&(name, id))
            || pins.iter().any(|k| is_key(k, name, id))
            || NEVER_SUGGESTED.iter().any(|k| is_key(k, name, id))
            || rules.is_disabled_pair(name, id)
            || (whats_new && name == "commands" && id == WHATS_NEW)
        {
            continue;
        }
        let Some(s) = sources.iter().position(|s| s.name == name) else {
            continue;
        };
        if let Some(slot) = sources[s].view.slot_of(id)
            && !rows.contains(&(s, slot))
        {
            rows.push((s, slot));
        }
    }
    rows
}

// The `wanted` best suggestions, best first: a small sorted list kept at its size while the
// stamps stream past, so the cost is one pass over the stamps and no sort of all of them.
fn suggested_rows<'a>(
    sources: &[Source],
    ranking: &'a RankSnapshot,
    pins: &[&str],
    hidden: &[&str],
    excluded: &[(usize, u32)],
    rules: &RootRules,
    wanted: usize,
) -> Vec<Candidate<'a>> {
    let mut top: Vec<Candidate<'a>> = Vec::with_capacity(wanted + 1);
    if wanted == 0 {
        return top;
    }
    let hidden: HashSet<(&str, &str)> = hidden.iter().filter_map(|k| k.split_once(':')).collect();
    for name in SUGGESTED_FROM {
        let (Some(s), Some(stamps)) = (
            sources.iter().position(|s| s.name == name),
            ranking.frecency_of(name),
        ) else {
            continue;
        };
        let view = &sources[s].view;
        for (id, stamp) in stamps {
            let id: &str = id;
            if hidden.contains(&(name, id))
                || pins.iter().any(|k| is_key(k, name, id))
                || NEVER_SUGGESTED.iter().any(|k| is_key(k, name, id))
                || rules.is_disabled_pair(name, id)
            {
                continue;
            }
            let Some(slot) = view.slot_of(id) else {
                continue;
            };
            if excluded.contains(&(s, slot)) {
                continue;
            }
            let candidate = Candidate {
                stamp: *stamp,
                source: s,
                name,
                id,
                slot,
            };
            if top.len() == wanted && !top.last().is_some_and(|w| candidate.better_than(w)) {
                continue;
            }
            let at = top
                .iter()
                .position(|c| candidate.better_than(c))
                .unwrap_or(top.len());
            top.insert(at, candidate);
            top.truncate(wanted);
        }
    }
    top
}

/// Builds one home block for `query_no` into `builder` and records its item keys in `last`.
/// The block number is left 0; the caller numbers it when it keeps the block.
pub(crate) fn build(
    input: &HomeInput<'_>,
    req: HomeRequest,
    query_no: u64,
    builder: &mut BlockBuilder,
    last: &mut LastBlock,
) -> Result<(AlignedBytes, HomeSections), Error> {
    if req.fill_rows > MAX_FILL_ROWS {
        return Err(Error::InvalidArgument { what: "fill_rows" });
    }
    let sources: Vec<Source> = input
        .plugins
        .iter()
        .filter(|p| PINNABLE.contains(&p.name()))
        .map(|p| Source {
            name: p.name(),
            id: p.id(),
            view: p.view(),
        })
        .collect();
    let commands = sources.iter().position(|s| s.name == "commands");
    let (pins, hidden) = home_lists(input.settings);

    let mut flash_rows: Vec<(usize, u32)> = Vec::with_capacity(2);
    if req.whats_new
        && let Some(c) = commands
        && let Some(slot) = sources[c].view.slot_of(WHATS_NEW)
    {
        flash_rows.push((c, slot));
    }
    let pinned = pinned_rows(&sources, &pins, req.whats_new, input.root_rules);
    let ui = input.settings.ui();
    let recent = if req.include_recent && ui.suggestions {
        recent_rows(
            &sources,
            input.ranking,
            &pins,
            &hidden,
            req.whats_new,
            input.root_rules,
            RECENT_LIMIT,
        )
    } else {
        Vec::new()
    };
    let wanted = if !ui.suggestions {
        0
    } else if req.suggestion_limit == 0 {
        ui.suggestion_count
    } else {
        req.suggestion_limit as usize
    };
    let top = suggested_rows(
        &sources,
        input.ranking,
        &pins,
        &hidden,
        &recent,
        input.root_rules,
        wanted,
    );
    // A cold start: nothing to show yet, so the one row that leads somewhere useful.
    if pinned.is_empty()
        && recent.is_empty()
        && top.is_empty()
        && let Some(c) = commands
        && let Some(slot) = sources[c].view.slot_of(SETTINGS)
    {
        flash_rows.push((c, slot));
    }
    let suggested: Vec<(usize, u32)> = top.iter().map(|c| (c.source, c.slot)).collect();
    let shown = flash_rows.len() + pinned.len() + recent.len() + suggested.len();
    let mut fill: Vec<(usize, u32)> = Vec::new();
    if let Some(c) = commands {
        let room = (req.fill_rows as usize).saturating_sub(shown);
        let taken = |slot: u32| {
            [&flash_rows, &pinned, &recent, &suggested]
                .iter()
                .any(|part| part.contains(&(c, slot)))
        };
        fill.extend(
            FILL_COMMANDS
                .iter()
                .filter(|id| !input.root_rules.is_disabled_pair("commands", id))
                .filter_map(|id| sources[c].view.slot_of(id))
                .filter(|&slot| !taken(slot))
                .take(room)
                .map(|slot| (c, slot)),
        );
    }

    builder.begin(query_no, 0);
    last.reset(query_no, 0, false, "", "");
    let mut scratch = RowScratch::default();
    let notices = write_store_notices(input.store_notices, builder, last)?;
    let flash_written = write_rows(&sources, &flash_rows, builder, last, &mut scratch)?;
    let upcoming = write_upcoming_rows(input.upcoming_rows, builder, last)?;
    let sections = HomeSections {
        flash_rows: flash_written,
        pinned: write_rows(&sources, &pinned, builder, last, &mut scratch)?,
        recent: write_rows(&sources, &recent, builder, last, &mut scratch)?,
        suggested: write_rows(&sources, &suggested, builder, last, &mut scratch)?,
        commands: write_rows(&sources, &fill, builder, last, &mut scratch)?,
        notices,
        upcoming,
        upcoming_valid_s: input.upcoming_valid_s,
    };
    last.set_home(sections);
    Ok((builder.finish()?, sections))
}

fn write_store_notices(
    rows: &[crate::store::OwnedStoreRow],
    builder: &mut BlockBuilder,
    last: &mut LastBlock,
) -> Result<u32, Error> {
    let mut written = 0u32;
    for (idx, row) in rows.iter().enumerate() {
        builder.push(&RecordIn {
            slot: u32::try_from(idx).unwrap_or(0),
            plugin: crate::abi::PluginId::STORE,
            kind: row.kind,
            score: 0.0,
            title: &row.title,
            subtitle: &row.subtitle,
            icon_key: &row.icon_key,
            matches: &[],
            accessory: &row.accessory,
        })?;
        last.push("store", &row.stable_id, &row.stable_id);
        written += 1;
    }
    Ok(written)
}

fn write_upcoming_rows(
    rows: &[OwnedUpNextRow],
    builder: &mut BlockBuilder,
    last: &mut LastBlock,
) -> Result<u32, Error> {
    let mut written = 0u32;
    for (idx, row) in rows.iter().enumerate() {
        builder.push(&RecordIn {
            slot: u32::try_from(idx).unwrap_or(0),
            plugin: crate::abi::PluginId::CALENDAR,
            kind: crate::abi::RecordKind::CalendarEvent,
            score: 0.0,
            title: &row.title,
            subtitle: &row.subtitle,
            icon_key: &row.icon_key,
            matches: &[],
            accessory: "",
        })?;
        last.push(
            "calendar",
            &row.stable_id,
            crate::plugins::calendar::CALENDAR_ROOT_ARG,
        );
        written += 1;
    }
    Ok(written)
}

// Writes the rows of one part and returns how many made it into the block.
fn write_rows(
    sources: &[Source],
    rows: &[(usize, u32)],
    builder: &mut BlockBuilder,
    last: &mut LastBlock,
    scratch: &mut RowScratch,
) -> Result<u32, Error> {
    let mut written = 0;
    for &(s, slot) in rows {
        let source = &sources[s];
        scratch.clear();
        let Some(row) = source.view.item_row(slot, scratch) else {
            continue;
        };
        builder.push(&RecordIn {
            slot,
            plugin: source.id,
            kind: row.kind,
            score: 0.0,
            title: row.title,
            subtitle: row.subtitle,
            icon_key: row.icon_key,
            matches: &[],
            accessory: row.accessory,
        })?;
        last.push(source.name, row.stable_id, row.arg);
        written += 1;
    }
    Ok(written)
}
