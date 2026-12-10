//! App Shortcut Cheatsheet plugin (`Scope::ShortcutCheatsheet`, `PluginId::SHORTCUT_CHEATSHEET`).
//!
//! Consumes the same menu-bar feed as `MenuItemsPlugin` (zero new C exports, zero new OS
//! permissions), filters to enabled leaf items that declare a keyboard shortcut, groups them by
//! top-level menu in preorder, and matches queries against titles, menu paths, raw shortcut glyphs,
//! and human-readable modifier aliases.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, fold_into, search_keys};

use crate::abi::{
    MENU_ITEM_FLAG_CHECKED, MENU_ITEM_FLAG_DISABLED, MENU_ITEM_FLAG_SUBMENU, MENU_ITEM_NO_PARENT,
    Pick, PluginId, RecordKind, Scope,
};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::plugins::menu_items::{MenuItemRecord, format_menu_accessory, format_menu_path};
use crate::row_actions::{ActionsOut, ENTER, RowAction, RowPlace, Shortcut, ShortcutKey};

const MAX_FUZZY_KEY_BYTES: usize = 1024;
const CHUNK_CHECK: usize = 128;

const PRIMARY_ENTER: Shortcut = Shortcut::primary(ShortcutKey::Enter, 0);

const RUN_MENU_ITEM: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Run Menu Item", "Run Menu Item");
const COPY_SHORTCUT: RowAction = RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Copy Shortcut",
    "Copy Shortcut",
);

/// Built-in plugin exposing keyboard shortcuts of the frontmost application.
pub struct ShortcutCheatsheetPlugin {
    enabled: bool,
    view: ArcSwap<CheatsheetView>,
    write: Mutex<()>,
}

impl std::fmt::Debug for ShortcutCheatsheetPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShortcutCheatsheetPlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl ShortcutCheatsheetPlugin {
    /// Creates an empty cheatsheet plugin gated by `enabled`.
    #[must_use]
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            view: ArcSwap::from_pointee(CheatsheetView::empty()),
            write: Mutex::new(()),
        }
    }

    /// Replaces the current cheatsheet snapshot from a validated menu-items feed.
    ///
    /// Returns `true` when the filtered shortcut snapshot changed.
    pub fn set(&self, icon_key: &str, records: &[MenuItemRecord]) -> bool {
        if !self.enabled {
            return false;
        }
        let Ok(_guard) = self.write.lock() else {
            return false;
        };
        let next = CheatsheetView::from_records(icon_key, records);
        let cur = self.view.load();
        if cur.icon_key == next.icon_key && cur.entries == next.entries {
            return false;
        }
        self.view.store(Arc::new(next));
        true
    }

    /// Clears the held snapshot when leaving the cheatsheet scope.
    pub fn leave_scope(&self) {
        let Ok(_guard) = self.write.lock() else {
            return;
        };
        let cur = self.view.load();
        if !cur.entries.is_empty() || !cur.icon_key.is_empty() {
            self.view.store(Arc::new(CheatsheetView::empty()));
        }
    }
}

impl Plugin for ShortcutCheatsheetPlugin {
    fn id(&self) -> u16 {
        PluginId::SHORTCUT_CHEATSHEET
    }

    fn name(&self) -> &'static str {
        "shortcut_cheatsheet"
    }

    fn scope(&self) -> Scope {
        Scope::ShortcutCheatsheet
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::ShortcutCheatsheet
    }

    fn runs_for(&self, scope: Scope, _folded: &flash_search::FoldedQuery) -> bool {
        self.enabled && scope == Scope::ShortcutCheatsheet
    }

    fn learns(&self) -> bool {
        false
    }

    fn allows_shortcut(&self, _stable_id: &str) -> bool {
        false
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.view.load_full()
    }

    fn row_actions(&self, _stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        out.push(RUN_MENU_ITEM);
        out.push(COPY_SHORTCUT);
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        let view = self.view.load();
        let Some(&slot) = view.by_id.get(stable_id) else {
            return Err(Error::NotFound {
                what: "shortcut_cheatsheet",
            });
        };
        let entry = &view.entries[slot as usize];
        match pick {
            Pick::Primary => Ok(Action::PressMenuItem(entry.token.clone())),
            Pick::Alternate => Ok(Action::CopyText(entry.shortcut.clone())),
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }

    fn scope_left(&self, scope: Scope) {
        if scope == Scope::ShortcutCheatsheet {
            self.leave_scope();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CheatsheetEntry {
    token: String,
    title: String,
    subtitle: String,
    shortcut: String,
    accessory: String,
}

struct LongEntry {
    slot: u32,
    folded_haystack: String,
}

struct CheatsheetView {
    icon_key: String,
    entries: Vec<CheatsheetEntry>,
    keys: KeySet,
    long_entries: Vec<LongEntry>,
    by_id: HashMap<Box<str>, u32>,
}

impl CheatsheetView {
    fn empty() -> Self {
        Self {
            icon_key: String::new(),
            entries: Vec::new(),
            keys: KeySet::builder().build(),
            long_entries: Vec::new(),
            by_id: HashMap::new(),
        }
    }

    fn from_records(icon_key: &str, records: &[MenuItemRecord]) -> Self {
        let mut entries = Vec::new();
        let mut builder = KeySet::builder();
        let mut long_entries = Vec::new();
        let mut by_id = HashMap::new();
        let mut parents: Vec<&str> = Vec::new();

        for rec in records {
            let is_submenu = rec.flags & MENU_ITEM_FLAG_SUBMENU != 0;
            let is_disabled = rec.flags & MENU_ITEM_FLAG_DISABLED != 0;
            let shortcut = rec.shortcut.trim();
            if is_submenu || is_disabled || shortcut.is_empty() {
                continue;
            }
            let Ok(slot) = u32::try_from(entries.len()) else {
                break;
            };
            collect_parents(rec.parent, records, &mut parents);
            let group = parents.first().copied().unwrap_or("App");
            let subtitle = if parents.is_empty() {
                group.to_owned()
            } else {
                format_menu_path(&parents)
            };
            let checked = rec.flags & MENU_ITEM_FLAG_CHECKED != 0;
            let accessory = format_menu_accessory(checked, shortcut);

            let shortcut_aliases = expand_shortcut_aliases(shortcut);
            let path_and_title = format!("{subtitle} {}", rec.title);
            let group_and_shortcut = format!("{group} {shortcut_aliases}");

            if rec.title.len() > MAX_FUZZY_KEY_BYTES
                || path_and_title.len() > MAX_FUZZY_KEY_BYTES
                || group_and_shortcut.len() > MAX_FUZZY_KEY_BYTES
            {
                builder.push_item("", &[]);
                let mut folded_haystack = String::new();
                fold_into(
                    &format!("{} {subtitle} {shortcut_aliases}", rec.title),
                    &mut folded_haystack,
                );
                long_entries.push(LongEntry {
                    slot,
                    folded_haystack,
                });
            } else {
                builder.push_item(
                    &rec.title,
                    &[
                        path_and_title.as_str(),
                        shortcut_aliases.as_str(),
                        group_and_shortcut.as_str(),
                    ],
                );
            }

            by_id.insert(rec.token.clone().into_boxed_str(), slot);
            entries.push(CheatsheetEntry {
                token: rec.token.clone(),
                title: rec.title.clone(),
                subtitle,
                shortcut: shortcut.to_owned(),
                accessory,
            });
        }

        Self {
            icon_key: icon_key.to_owned(),
            entries,
            keys: builder.build(),
            long_entries,
            by_id,
        }
    }
}

fn collect_parents<'a>(mut parent: u32, records: &'a [MenuItemRecord], out: &mut Vec<&'a str>) {
    out.clear();
    let mut guard = 0usize;
    while parent != MENU_ITEM_NO_PARENT && guard < 16 {
        let Some(node) = records.get(parent as usize) else {
            break;
        };
        out.push(node.title.as_str());
        parent = node.parent;
        guard += 1;
    }
    out.reverse();
}

/// Expands modifier and key symbols in `shortcut` into searchable ASCII aliases while keeping the
/// raw text so both `"⇧⌘P"` and `"shift cmd p"` match.
#[must_use]
pub(crate) fn expand_shortcut_aliases(shortcut: &str) -> String {
    let mut out = String::with_capacity(shortcut.len().saturating_mul(3) + 8);
    out.push_str(shortcut);
    for ch in shortcut.chars() {
        match ch {
            '\u{2318}' => out.push_str(" cmd command"),
            '\u{21e7}' => out.push_str(" shift"),
            '\u{2325}' => out.push_str(" opt option alt"),
            '\u{2303}' => out.push_str(" ctrl control"),
            '\u{21a9}' | '\u{21b5}' | '\u{23ce}' => out.push_str(" enter return"),
            '\u{232b}' => out.push_str(" backspace delete"),
            '\u{2326}' => out.push_str(" delete forwarddelete"),
            '\u{238b}' => out.push_str(" esc escape"),
            '\u{21e5}' => out.push_str(" tab"),
            '\u{2423}' => out.push_str(" space"),
            '\u{2191}' => out.push_str(" up"),
            '\u{2193}' => out.push_str(" down"),
            '\u{2190}' => out.push_str(" left"),
            '\u{2192}' => out.push_str(" right"),
            '+' | '-' => out.push(' '),
            other if !other.is_whitespace() => {
                out.push(' ');
                out.push(other);
            }
            _ => {}
        }
    }
    out
}

fn contains_all_words(haystack: &str, query_folded: &str) -> bool {
    query_folded
        .split_whitespace()
        .all(|word| haystack.contains(word))
}

impl PluginView for CheatsheetView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() {
            let cap = out.capacity();
            for (slot, _entry) in (0_u32..).zip(&self.entries).take(cap) {
                if (slot as usize).is_multiple_of(CHUNK_CHECK) && out.cancelled() {
                    return;
                }
                out.push(Hit {
                    plugin: PluginId::SHORTCUT_CHEATSHEET,
                    slot,
                    key_index: NO_KEY,
                    key: "",
                    tier: Tier::Exact,
                    score: u16::MAX.saturating_sub(u16::try_from(slot).unwrap_or(u16::MAX)),
                    title_len: 0,
                    pick: f64::NEG_INFINITY,
                    frecency: f64::NEG_INFINITY,
                    exactness: 0,
                });
            }
            return;
        }
        search_keys(&self.keys, PluginId::SHORTCUT_CHEATSHEET, q, out);
        for item in &self.long_entries {
            if out.cancelled() {
                return;
            }
            if contains_all_words(&item.folded_haystack, q.folded.text()) {
                out.push(Hit {
                    plugin: PluginId::SHORTCUT_CHEATSHEET,
                    slot: item.slot,
                    key_index: NO_KEY,
                    key: "",
                    tier: Tier::Substring,
                    score: u16::MAX,
                    title_len: u16::try_from(self.entries[item.slot as usize].title.len())
                        .unwrap_or(u16::MAX),
                    pick: f64::NEG_INFINITY,
                    frecency: f64::NEG_INFINITY,
                    exactness: 1,
                });
            }
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let entry = self.entries.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::MenuItem,
            title: entry.title.as_str(),
            subtitle: entry.subtitle.as_str(),
            icon_key: self.icon_key.as_str(),
            accessory: entry.accessory.as_str(),
            stable_id: entry.token.as_str(),
            title_is_key: hit.key_index == self.keys.title_key(hit.slot),
            arg: entry.token.as_str(),
        })
    }
}
