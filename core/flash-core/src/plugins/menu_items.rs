//! Menu bar items of the frontmost app, held in RAM only while the Search Menu Items scope is
//! open. The app feeds a preorder snapshot at scope entry and sends an empty list on leave or hide.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, fold_into, search_keys};

use crate::abi::{
    MAX_APP_STRING_BYTES, MENU_ITEM_FLAG_CHECKED, MENU_ITEM_FLAG_DISABLED, MENU_ITEM_FLAG_SUBMENU,
    MENU_ITEM_FLAGS_MASK, MENU_ITEM_NO_PARENT, Pick, PluginId, RecordKind, Scope,
};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::row_actions::{ActionsOut, ENTER, RowAction, RowPlace};

/// Most menu item records accepted in one feed: covers the largest macOS app menu trees while
/// bounding one snapshot copy.
pub const MAX_MENU_ITEMS: usize = 4096;
/// Longest opaque menu item token in ASCII bytes: keeps item keys short and free of private titles.
pub const MAX_MENU_TOKEN: usize = 32;
/// Longest formatted shortcut text in UTF-8 bytes: well above any real modifier + key glyph string.
pub const MAX_MENU_SHORTCUT: usize = 64;
/// Maximum menu nesting depth (menu bar plus five nested submenus).
pub const MAX_MENU_DEPTH: usize = 6;
/// Longest title or path key routed through the fuzzy matcher; longer keys use substring matching
/// so frizbee's greedy path never allocates per matched item.
const MAX_FUZZY_KEY_BYTES: usize = 1024;
const CHUNK_CHECK: usize = 128;

const RUN_MENU_ITEM: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Run Menu Item", "Run Menu Item");

/// One menu item or submenu node fed by the app in preorder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItemRecord {
    /// Opaque app-assigned handle, 1 to [`MAX_MENU_TOKEN`] bytes of `[a-z0-9.]`.
    pub token: String,
    /// Menu item title; non-empty UTF-8.
    pub title: String,
    /// Display shortcut text (for example `"⇧⌘N"`); may be empty.
    pub shortcut: String,
    /// Index of an earlier `SUBMENU` record, or [`MENU_ITEM_NO_PARENT`] for a top-level menu.
    pub parent: u32,
    /// `MENU_ITEM_FLAG_*` bitmask.
    pub flags: u32,
}

/// Formats a menu item's parent chain as a breadcrumb subtitle (`"Edit › Find"`).
#[must_use]
pub fn format_menu_path(parents: &[&str]) -> String {
    parents.join(" \u{203a} ")
}

/// Formats a menu item's right-side accessory from its checked state and shortcut text.
#[must_use]
pub fn format_menu_accessory(checked: bool, shortcut: &str) -> String {
    if !checked {
        return shortcut.to_owned();
    }
    if shortcut.is_empty() {
        "\u{2713}".to_owned()
    } else {
        format!("\u{2713} {shortcut}")
    }
}

/// Validates a menu items feed before replacing the active view.
pub fn validate_menu_items(icon_key: &str, records: &[MenuItemRecord]) -> Result<(), Error> {
    if icon_key.len() > MAX_APP_STRING_BYTES {
        return Err(Error::InvalidArgument {
            what: "menu icon key too long",
        });
    }
    if records.len() > MAX_MENU_ITEMS {
        return Err(Error::InvalidArgument {
            what: "too many menu item records",
        });
    }
    let mut seen = HashSet::with_capacity(records.len());
    let mut depths: Vec<usize> = Vec::with_capacity(records.len());
    for (idx, rec) in records.iter().enumerate() {
        validate_record(rec, idx, records, &mut seen, &mut depths)?;
    }
    Ok(())
}

fn validate_record<'a>(
    rec: &'a MenuItemRecord,
    idx: usize,
    records: &[MenuItemRecord],
    seen: &mut HashSet<&'a str>,
    depths: &mut Vec<usize>,
) -> Result<(), Error> {
    if rec.token.is_empty()
        || rec.token.len() > MAX_MENU_TOKEN
        || !rec
            .token
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.')
    {
        return Err(Error::InvalidArgument {
            what: "invalid menu item token",
        });
    }
    if !seen.insert(rec.token.as_str()) {
        return Err(Error::InvalidArgument {
            what: "duplicate menu item token",
        });
    }
    if rec.title.is_empty() || rec.title.len() > MAX_APP_STRING_BYTES {
        return Err(Error::InvalidArgument {
            what: "menu item title empty or too long",
        });
    }
    if rec.shortcut.len() > MAX_MENU_SHORTCUT {
        return Err(Error::InvalidArgument {
            what: "menu item shortcut too long",
        });
    }
    if rec.flags & !MENU_ITEM_FLAGS_MASK != 0 {
        return Err(Error::InvalidArgument {
            what: "unknown menu item flag bit",
        });
    }
    let depth = if rec.parent == MENU_ITEM_NO_PARENT {
        1
    } else {
        let p = rec.parent as usize;
        if p >= idx {
            return Err(Error::InvalidArgument {
                what: "menu item parent must reference an earlier record",
            });
        }
        if records[p].flags & MENU_ITEM_FLAG_SUBMENU == 0 {
            return Err(Error::InvalidArgument {
                what: "menu item parent must be a submenu",
            });
        }
        depths[p] + 1
    };
    if depth > MAX_MENU_DEPTH {
        return Err(Error::InvalidArgument {
            what: "menu item exceeds maximum depth",
        });
    }
    depths.push(depth);
    Ok(())
}

#[derive(Debug)]
struct MenuEntry {
    token: String,
    title: String,
    subtitle: String,
    accessory: String,
}

#[derive(Debug)]
struct LongMenuEntry {
    slot: u32,
    folded_title: Box<str>,
    folded_path: Box<str>,
}

#[derive(Debug, Default)]
struct MenuItemsView {
    icon_key: String,
    raw: Vec<MenuItemRecord>,
    entries: Vec<MenuEntry>,
    keys: KeySet,
    long_titles: Vec<LongMenuEntry>,
    by_id: HashMap<Box<str>, u32>,
}

impl MenuItemsView {
    fn build(icon_key: String, records: Vec<MenuItemRecord>) -> MenuItemsView {
        let mut builder = KeySet::builder();
        let mut entries = Vec::new();
        let mut long_titles = Vec::new();
        let mut by_id = HashMap::new();
        let mut fold_buf = String::new();
        let mut parent_chain: Vec<&str> = Vec::with_capacity(MAX_MENU_DEPTH);

        for rec in &records {
            if rec.flags & (MENU_ITEM_FLAG_SUBMENU | MENU_ITEM_FLAG_DISABLED) != 0 {
                continue;
            }
            collect_parents(rec.parent, &records, &mut parent_chain);
            let subtitle = format_menu_path(&parent_chain);
            let accessory =
                format_menu_accessory(rec.flags & MENU_ITEM_FLAG_CHECKED != 0, &rec.shortcut);
            let mut path_and_title = String::new();
            for p in &parent_chain {
                if !path_and_title.is_empty() {
                    path_and_title.push(' ');
                }
                path_and_title.push_str(p);
            }
            if !path_and_title.is_empty() {
                path_and_title.push(' ');
                path_and_title.push_str(&rec.title);
            }

            let slot = u32::try_from(entries.len()).unwrap_or(u32::MAX);
            if rec.title.len() > MAX_FUZZY_KEY_BYTES || path_and_title.len() > MAX_FUZZY_KEY_BYTES {
                builder.push_item("", &[]);
                fold_into(&rec.title, &mut fold_buf);
                let folded_title = fold_buf.clone().into_boxed_str();
                fold_into(&path_and_title, &mut fold_buf);
                let folded_path = fold_buf.clone().into_boxed_str();
                long_titles.push(LongMenuEntry {
                    slot,
                    folded_title,
                    folded_path,
                });
            } else if path_and_title.is_empty() {
                builder.push_item(&rec.title, &[]);
            } else {
                builder.push_item(&rec.title, &[path_and_title.as_str()]);
            }

            by_id.insert(rec.token.clone().into_boxed_str(), slot);
            entries.push(MenuEntry {
                token: rec.token.clone(),
                title: rec.title.clone(),
                subtitle,
                accessory,
            });
        }

        MenuItemsView {
            icon_key,
            raw: records,
            entries,
            keys: builder.build(),
            long_titles,
            by_id,
        }
    }
}

fn collect_parents<'a>(mut parent: u32, records: &'a [MenuItemRecord], out: &mut Vec<&'a str>) {
    out.clear();
    while parent != MENU_ITEM_NO_PARENT {
        let p = &records[parent as usize];
        out.push(p.title.as_str());
        parent = p.parent;
    }
    out.reverse();
}

fn contains_all_words(haystack: &str, query_folded: &str) -> bool {
    query_folded
        .split_whitespace()
        .all(|word| haystack.contains(word))
}

impl PluginView for MenuItemsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() {
            let cap = out.capacity();
            for (slot, _entry) in (0_u32..).zip(&self.entries).take(cap) {
                if (slot as usize).is_multiple_of(CHUNK_CHECK) && out.cancelled() {
                    return;
                }
                out.push(Hit {
                    plugin: PluginId::MENU_ITEMS,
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
        search_keys(&self.keys, PluginId::MENU_ITEMS, q, out);
        for item in &self.long_titles {
            if out.cancelled() {
                return;
            }
            if contains_all_words(&item.folded_title, q.folded.text()) {
                out.push(Hit {
                    plugin: PluginId::MENU_ITEMS,
                    slot: item.slot,
                    key_index: self.keys.title_key(item.slot),
                    key: "",
                    tier: Tier::Substring,
                    score: u16::MAX,
                    title_len: u16::try_from(self.entries[item.slot as usize].title.len())
                        .unwrap_or(u16::MAX),
                    pick: f64::NEG_INFINITY,
                    frecency: f64::NEG_INFINITY,
                    exactness: 1,
                });
            } else if !item.folded_path.is_empty()
                && contains_all_words(&item.folded_path, q.folded.text())
            {
                out.push(Hit {
                    plugin: PluginId::MENU_ITEMS,
                    slot: item.slot,
                    key_index: NO_KEY,
                    key: "",
                    tier: Tier::Substring,
                    score: u16::MAX / 2,
                    title_len: u16::try_from(self.entries[item.slot as usize].title.len())
                        .unwrap_or(u16::MAX),
                    pick: f64::NEG_INFINITY,
                    frecency: f64::NEG_INFINITY,
                    exactness: 0,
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
            title: &entry.title,
            subtitle: &entry.subtitle,
            icon_key: &self.icon_key,
            accessory: &entry.accessory,
            stable_id: &entry.token,
            title_is_key: hit.key_index == self.keys.title_key(hit.slot),
            arg: &entry.token,
        })
    }
}

/// Menu items plugin answering in [`Scope::MenuItems`].
pub struct MenuItemsPlugin {
    current: ArcSwap<MenuItemsView>,
    write: Mutex<()>,
}

impl MenuItemsPlugin {
    /// Creates an empty menu-items plugin.
    #[must_use]
    pub fn new() -> MenuItemsPlugin {
        MenuItemsPlugin {
            current: ArcSwap::from_pointee(MenuItemsView::default()),
            write: Mutex::new(()),
        }
    }

    /// Replaces the current menu snapshot; returns `true` when the list changed (including
    /// emptying a non-empty list) and `false` when nothing changed.
    pub fn set(&self, icon_key: String, records: Vec<MenuItemRecord>) -> Result<bool, Error> {
        validate_menu_items(&icon_key, &records)?;
        let _guard = crate::sync::lock(&self.write);
        let cur = self.current.load();
        if records.is_empty() && cur.raw.is_empty() {
            return Ok(false);
        }
        if cur.icon_key == icon_key && cur.raw == records {
            return Ok(false);
        }
        let view = if records.is_empty() {
            MenuItemsView::default()
        } else {
            MenuItemsView::build(icon_key, records)
        };
        self.current.store(Arc::new(view));
        Ok(true)
    }
}

impl Default for MenuItemsPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for MenuItemsPlugin {
    fn id(&self) -> u16 {
        PluginId::MENU_ITEMS
    }

    fn name(&self) -> &'static str {
        "menu_items"
    }

    fn scope(&self) -> Scope {
        Scope::MenuItems
    }

    fn source_title(&self) -> Option<&'static str> {
        None
    }

    fn learns(&self) -> bool {
        false
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.current.load_full()
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        let view = self.current.load();
        if !view.by_id.contains_key(stable_id) {
            return Err(Error::NotFound {
                what: "that menu item is no longer in the list",
            });
        }
        match pick {
            Pick::Primary => Ok(Action::PressMenuItem(stable_id.to_owned())),
            _ => Err(Error::InvalidArgument {
                what: "unsupported pick for menu item row",
            }),
        }
    }

    fn row_actions(&self, _stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        out.push(RUN_MENU_ITEM);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_MENU_ITEMS, MenuItemRecord, MenuItemsPlugin, format_menu_accessory, format_menu_path,
    };
    use crate::abi::{
        MENU_ITEM_FLAG_CHECKED, MENU_ITEM_FLAG_DISABLED, MENU_ITEM_FLAG_SUBMENU,
        MENU_ITEM_NO_PARENT, Pick, RecordKind,
    };
    use crate::action::Action;
    use crate::error::Error;
    use crate::plugin::{Plugin, RowInput, RowScratch};
    use crate::row_actions::{ActionsOut, RowActionKind, RowPlace};
    use flash_search::{Boosts, CHUNK, DefaultMatcher, FoldedQuery, Matcher, Query, Sink};

    fn sub(token: &str, title: &str, parent: u32) -> MenuItemRecord {
        MenuItemRecord {
            token: token.to_owned(),
            title: title.to_owned(),
            shortcut: String::new(),
            parent,
            flags: MENU_ITEM_FLAG_SUBMENU,
        }
    }

    fn leaf(token: &str, title: &str, parent: u32, shortcut: &str, flags: u32) -> MenuItemRecord {
        MenuItemRecord {
            token: token.to_owned(),
            title: title.to_owned(),
            shortcut: shortcut.to_owned(),
            parent,
            flags,
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    struct RowOut {
        token: String,
        title: String,
        subtitle: String,
        accessory: String,
        icon_key: String,
    }

    fn search(plugin: &MenuItemsPlugin, raw: &str) -> Vec<RowOut> {
        let view = plugin.view();
        let mut folded = FoldedQuery::new();
        folded.set(raw);
        let mut matcher = DefaultMatcher::default();
        matcher.prepare(&folded);
        let mut candidates = Vec::new();
        let boosts = Boosts::default();
        let mut q = Query {
            raw,
            folded: &folded,
            matcher: &mut matcher,
            candidates: &mut candidates,
            chunk: CHUNK,
            boosts: &boosts,
        };
        let mut sink = Sink::new(50);
        view.search(&mut q, &mut sink);
        let input = RowInput {
            raw,
            folded: &folded,
            query_no: 1,
        };
        let mut scratch = RowScratch::default();
        sink.finish()
            .iter()
            .filter_map(|h| {
                scratch.clear();
                let row = view.row(h, &input, &mut scratch)?;
                assert_eq!(row.kind, RecordKind::MenuItem);
                Some(RowOut {
                    token: row.stable_id.to_owned(),
                    title: row.title.to_owned(),
                    subtitle: row.subtitle.to_owned(),
                    accessory: row.accessory.to_owned(),
                    icon_key: row.icon_key.to_owned(),
                })
            })
            .collect()
    }

    #[test]
    fn the_feed_replaces_and_empties() {
        let plugin = MenuItemsPlugin::new();
        assert!(
            plugin
                .set(
                    "com.apple.TextEdit".to_owned(),
                    vec![
                        sub("m0", "File", MENU_ITEM_NO_PARENT),
                        leaf("m1", "New", 0, "⌘N", 0),
                    ],
                )
                .unwrap()
        );
        assert_eq!(search(&plugin, "").len(), 1);
        assert!(
            !plugin
                .set(
                    "com.apple.TextEdit".to_owned(),
                    vec![
                        sub("m0", "File", MENU_ITEM_NO_PARENT),
                        leaf("m1", "New", 0, "⌘N", 0),
                    ],
                )
                .unwrap()
        );
        assert!(plugin.set(String::new(), Vec::new()).unwrap());
        assert_eq!(search(&plugin, "").len(), 0);
        assert!(!plugin.set(String::new(), Vec::new()).unwrap());
    }

    #[test]
    fn a_bad_feed_is_refused_and_keeps_the_list() {
        let plugin = MenuItemsPlugin::new();
        let valid = vec![
            sub("m0", "Edit", MENU_ITEM_NO_PARENT),
            leaf("m1", "Copy", 0, "⌘C", 0),
        ];
        plugin.set("com.example.app".to_owned(), valid).unwrap();

        let over_cap: Vec<MenuItemRecord> = (0..=MAX_MENU_ITEMS)
            .map(|i| leaf(&format!("m{i}"), "Item", MENU_ITEM_NO_PARENT, "", 0))
            .collect();
        assert!(matches!(
            plugin.set(String::new(), over_cap),
            Err(Error::InvalidArgument { .. })
        ));
        assert!(matches!(
            plugin.set(
                String::new(),
                vec![leaf("M1", "Upper", MENU_ITEM_NO_PARENT, "", 0)]
            ),
            Err(Error::InvalidArgument { .. })
        ));
        assert!(matches!(
            plugin.set(
                String::new(),
                vec![
                    leaf("m1", "A", MENU_ITEM_NO_PARENT, "", 0),
                    leaf("m1", "B", MENU_ITEM_NO_PARENT, "", 0),
                ]
            ),
            Err(Error::InvalidArgument { .. })
        ));
        assert!(matches!(
            plugin.set(String::new(), vec![leaf("m1", "Child", 0, "", 0)]),
            Err(Error::InvalidArgument { .. })
        ));
        assert!(matches!(
            plugin.set(
                String::new(),
                vec![
                    leaf("m0", "Leaf", MENU_ITEM_NO_PARENT, "", 0),
                    leaf("m1", "UnderLeaf", 0, "", 0),
                ]
            ),
            Err(Error::InvalidArgument { .. })
        ));
        let depth_seven = vec![
            sub("m0", "Level1", MENU_ITEM_NO_PARENT),
            sub("m1", "Level2", 0),
            sub("m2", "Level3", 1),
            sub("m3", "Level4", 2),
            sub("m4", "Level5", 3),
            sub("m5", "Level6", 4),
            leaf("m6", "Level7", 5, "", 0),
        ];
        assert!(matches!(
            plugin.set(String::new(), depth_seven),
            Err(Error::InvalidArgument { .. })
        ));
        assert!(matches!(
            plugin.set(
                String::new(),
                vec![leaf("m0", "", MENU_ITEM_NO_PARENT, "", 0)]
            ),
            Err(Error::InvalidArgument { .. })
        ));
        assert!(matches!(
            plugin.set(
                String::new(),
                vec![leaf("m0", "A", MENU_ITEM_NO_PARENT, &"x".repeat(65), 0)]
            ),
            Err(Error::InvalidArgument { .. })
        ));
        assert!(matches!(
            plugin.set(
                String::new(),
                vec![leaf("m0", "A", MENU_ITEM_NO_PARENT, "", 8)]
            ),
            Err(Error::InvalidArgument { .. })
        ));
        let rows = search(&plugin, "");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].token, "m1");
    }

    #[test]
    fn submenus_are_path_steps_not_rows() {
        let plugin = MenuItemsPlugin::new();
        plugin
            .set(
                "com.apple.Safari".to_owned(),
                vec![
                    sub("m0", "File", MENU_ITEM_NO_PARENT),
                    sub("m1", "Share", 0),
                    leaf("m2", "Mail", 1, "", 0),
                ],
            )
            .unwrap();
        let rows = search(&plugin, "");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].token, "m2");
        assert_eq!(rows[0].title, "Mail");
        assert_eq!(rows[0].icon_key, "com.apple.Safari");
    }

    #[test]
    fn the_subtitle_is_the_path() {
        assert_eq!(format_menu_path(&["Edit", "Find"]), "Edit \u{203a} Find");
        assert_eq!(
            format_menu_path(&["Format", "Font", "Bold"]),
            "Format \u{203a} Font \u{203a} Bold"
        );
        let plugin = MenuItemsPlugin::new();
        plugin
            .set(
                String::new(),
                vec![
                    sub("m0", "Edit", MENU_ITEM_NO_PARENT),
                    sub("m1", "Find", 0),
                    leaf("m2", "Find\u{2026}", 1, "⌘F", 0),
                    sub("m3", "Format", MENU_ITEM_NO_PARENT),
                    sub("m4", "Font", 3),
                    leaf("m5", "Bold", 4, "⌘B", 0),
                ],
            )
            .unwrap();
        let rows = search(&plugin, "");
        assert_eq!(rows[0].subtitle, "Edit \u{203a} Find");
        assert_eq!(rows[1].subtitle, "Format \u{203a} Font");
    }

    #[test]
    fn a_checked_item_shows_a_check_before_its_shortcut() {
        assert_eq!(format_menu_accessory(true, "⇧⌘H"), "\u{2713} ⇧⌘H");
        assert_eq!(format_menu_accessory(true, ""), "\u{2713}");
        assert_eq!(format_menu_accessory(false, "⌘F"), "⌘F");
        assert_eq!(format_menu_accessory(false, ""), "");
        let plugin = MenuItemsPlugin::new();
        plugin
            .set(
                String::new(),
                vec![
                    sub("m0", "View", MENU_ITEM_NO_PARENT),
                    leaf("m1", "Show Hidden", 0, "⇧⌘H", MENU_ITEM_FLAG_CHECKED),
                    leaf("m2", "Wrap Text", 0, "", MENU_ITEM_FLAG_CHECKED),
                ],
            )
            .unwrap();
        let rows = search(&plugin, "");
        assert_eq!(rows[0].accessory, "\u{2713} ⇧⌘H");
        assert_eq!(rows[1].accessory, "\u{2713}");
    }

    #[test]
    fn browse_keeps_the_menu_order() {
        let plugin = MenuItemsPlugin::new();
        plugin
            .set(
                String::new(),
                vec![
                    sub("m0", "File", MENU_ITEM_NO_PARENT),
                    leaf("m1", "Zebra", 0, "", 0),
                    leaf("m2", "Alpha", 0, "", 0),
                    sub("m3", "Edit", MENU_ITEM_NO_PARENT),
                    leaf("m4", "Middle", 3, "", 0),
                ],
            )
            .unwrap();
        let tokens: Vec<String> = search(&plugin, "").into_iter().map(|r| r.token).collect();
        assert_eq!(tokens, vec!["m1", "m2", "m4"]);
    }

    #[test]
    fn edit_find_finds_find_through_its_path_and_title_beats_path() {
        let plugin = MenuItemsPlugin::new();
        plugin
            .set(
                String::new(),
                vec![
                    sub("m0", "Edit", MENU_ITEM_NO_PARENT),
                    sub("m1", "Find", 0),
                    leaf("m2", "Find\u{2026}", 1, "⌘F", 0),
                    leaf("m3", "Jump to Selection", 1, "⌘J", 0),
                ],
            )
            .unwrap();
        let by_path = search(&plugin, "edit find");
        assert_eq!(by_path[0].token, "m2");

        let by_title = search(&plugin, "find");
        assert_eq!(by_title[0].token, "m2");
    }

    #[test]
    fn disabled_items_are_left_out() {
        let plugin = MenuItemsPlugin::new();
        plugin
            .set(
                String::new(),
                vec![
                    sub("m0", "Edit", MENU_ITEM_NO_PARENT),
                    leaf("m1", "Paste", 0, "⌘V", MENU_ITEM_FLAG_DISABLED),
                    leaf("m2", "Select All", 0, "⌘A", 0),
                ],
            )
            .unwrap();
        let rows = search(&plugin, "");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].token, "m2");
    }

    #[test]
    fn primary_presses_with_the_token_and_unknown_is_not_found() {
        let plugin = MenuItemsPlugin::new();
        plugin
            .set(
                String::new(),
                vec![
                    sub("m0", "Edit", MENU_ITEM_NO_PARENT),
                    leaf("m1", "Select All", 0, "⌘A", 0),
                ],
            )
            .unwrap();
        assert_eq!(
            plugin.activate("m1", "m1", Pick::Primary).unwrap(),
            Action::PressMenuItem("m1".to_owned())
        );
        assert!(matches!(
            plugin.activate("m1", "m1", Pick::Alternate),
            Err(Error::InvalidArgument { .. })
        ));
        assert!(matches!(
            plugin.activate("m99", "m99", Pick::Primary),
            Err(Error::NotFound { .. })
        ));
        let mut out = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions("m1", RowPlace::Search, &mut out);
        let actions = out.finish();
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].kind, RowActionKind::Activate);
        assert_eq!(actions[0].title, "Run Menu Item");
    }

    #[test]
    fn a_long_title_is_matched_by_substring() {
        let plugin = MenuItemsPlugin::new();
        let long_title = format!("{} needle {}", "a".repeat(1200), "b".repeat(800));
        plugin
            .set(
                String::new(),
                vec![
                    sub("m0", "File", MENU_ITEM_NO_PARENT),
                    leaf("m1", &long_title, 0, "", 0),
                ],
            )
            .unwrap();
        let rows = search(&plugin, "needle");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].token, "m1");
    }

    #[test]
    fn the_scope_allocates_nothing_per_key() {
        let plugin = MenuItemsPlugin::new();
        let mut records = Vec::with_capacity(MAX_MENU_ITEMS);
        records.push(sub("m0", "Edit", MENU_ITEM_NO_PARENT));
        for i in 1..MAX_MENU_ITEMS {
            records.push(leaf(&format!("m{i}"), &format!("Find Item {i}"), 0, "", 0));
        }
        plugin
            .set("com.apple.TextEdit".to_owned(), records)
            .unwrap();
        let view = plugin.view();
        let mut folded = FoldedQuery::new();
        folded.set("find");
        let mut matcher = DefaultMatcher::default();
        matcher.prepare(&folded);
        let mut candidates = Vec::new();
        let boosts = Boosts::default();
        let mut sink = Sink::new(50);
        for _ in 0..3 {
            sink.clear();
            let mut q = Query {
                raw: "find",
                folded: &folded,
                matcher: &mut matcher,
                candidates: &mut candidates,
                chunk: CHUNK,
                boosts: &boosts,
            };
            view.search(&mut q, &mut sink);
            assert_ne!(sink.finish().len(), 0);
        }
    }

    #[test]
    fn an_emptying_feed_posts_stale() {
        let dir = flash_testkit::Scratch::new("core", "menu-items-stale");
        let (sink, rx) = crate::test_support::events::channel_sink();
        let core = crate::Core::new(crate::CoreConfig {
            data_dir: dir.path().to_path_buf(),
            events: Some(sink),
            menu_items: true,
            ..crate::CoreConfig::default()
        })
        .unwrap();
        core.set_menu_items(
            "com.apple.TextEdit".to_owned(),
            vec![
                sub("m0", "Edit", MENU_ITEM_NO_PARENT),
                leaf("m1", "Select All", 0, "⌘A", 0),
            ],
        )
        .unwrap();
        crate::test_support::wait::wait_for(&rx, |g| {
            matches!(g, crate::test_support::events::Got::Stale)
        });
        core.set_menu_items(String::new(), Vec::new()).unwrap();
        crate::test_support::wait::wait_for(&rx, |g| {
            matches!(g, crate::test_support::events::Got::Stale)
        });
    }

    #[test]
    fn the_scope_needs_its_bit() {
        let dir = flash_testkit::Scratch::new("core", "menu-items-scope-bit");
        let (sink, _rx) = crate::test_support::events::channel_sink();
        let core = crate::Core::new(crate::CoreConfig {
            data_dir: dir.path().to_path_buf(),
            events: Some(sink),
            ..crate::CoreConfig::default()
        })
        .unwrap();
        let req = crate::SearchRequest {
            text: "",
            scope: crate::abi::Scope::MenuItems,
            limit: 50,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        };
        assert!(matches!(
            core.search(&req),
            Err(Error::InvalidArgument { .. })
        ));
    }

    #[test]
    fn search_menu_items_command_needs_its_bit() {
        let dir_off = flash_testkit::Scratch::new("core", "menu-items-cmd-off");
        let (sink_off, rx_off) = crate::test_support::events::channel_sink();
        let core_off = crate::Core::new(crate::CoreConfig {
            data_dir: dir_off.path().to_path_buf(),
            events: Some(sink_off),
            ..crate::CoreConfig::default()
        })
        .unwrap();
        let q_off = core_off
            .search(&crate::test_support::query::req("search menu items"))
            .unwrap();
        let crate::test_support::events::Got::Results { rows: rows_off, .. } =
            crate::test_support::wait::wait_for(
                &rx_off,
                |g| matches!(g, crate::test_support::events::Got::Results { query_no, .. } if *query_no == q_off),
            )
        else {
            unreachable!()
        };
        assert!(!rows_off.iter().any(|r| r.title == "Search Menu Items"));

        let dir_on = flash_testkit::Scratch::new("core", "menu-items-cmd-on");
        let (sink_on, rx_on) = crate::test_support::events::channel_sink();
        let core_on = crate::Core::new(crate::CoreConfig {
            data_dir: dir_on.path().to_path_buf(),
            events: Some(sink_on),
            menu_items: true,
            ..crate::CoreConfig::default()
        })
        .unwrap();
        let q_on = core_on
            .search(&crate::test_support::query::req("search menu items"))
            .unwrap();
        let crate::test_support::events::Got::Results { rows: rows_on, .. } =
            crate::test_support::wait::wait_for(
                &rx_on,
                |g| matches!(g, crate::test_support::events::Got::Results { query_no, .. } if *query_no == q_on),
            )
        else {
            unreachable!()
        };
        assert_eq!(rows_on[0].title, "Search Menu Items");
    }

    #[test]
    fn menu_rows_never_learn() {
        let dir = flash_testkit::Scratch::new("core", "menu-items-no-learn");
        let (sink, rx) = crate::test_support::events::channel_sink();
        let core = crate::Core::new(crate::CoreConfig {
            data_dir: dir.path().to_path_buf(),
            events: Some(sink),
            menu_items: true,
            ..crate::CoreConfig::default()
        })
        .unwrap();
        core.set_menu_items(
            "com.apple.TextEdit".to_owned(),
            vec![
                sub("m0", "Edit", MENU_ITEM_NO_PARENT),
                leaf("m1", "Select All", 0, "⌘A", 0),
            ],
        )
        .unwrap();
        let q = core
            .search(&crate::SearchRequest {
                text: "select",
                scope: crate::abi::Scope::MenuItems,
                limit: 50,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .unwrap();
        let crate::test_support::events::Got::Results { block_no, .. } =
            crate::test_support::wait::wait_for(
                &rx,
                |g| matches!(g, crate::test_support::events::Got::Results { query_no, .. } if *query_no == q),
            )
        else {
            unreachable!()
        };
        assert_eq!(
            core.activate(q, block_no, 0, Pick::Primary).unwrap(),
            Action::PressMenuItem("m1".to_owned())
        );
        core.flush(std::time::Duration::from_secs(2)).unwrap();
        assert!(matches!(
            core.alias_add("menu_items:m1", "sel"),
            Err(Error::InvalidArgument { .. })
        ));
        assert!(matches!(
            core.hotkey_set("menu_items:m1", "Alt+Shift+M"),
            Err(Error::InvalidArgument { .. })
        ));
        assert!(matches!(
            core.pin_set("menu_items:m1", 0),
            Err(Error::InvalidArgument { .. })
        ));
    }
}
