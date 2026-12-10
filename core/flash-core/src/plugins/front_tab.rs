//! Active browser tab of the frontmost browser, held in RAM only while the current-tab scope is
//! open. The app feeds a snapshot at scope entry and clears it when the scope closes or the panel
//! hides.

use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{FoldedQuery, Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use crate::abi::{
    MAX_APP_STRING_BYTES, Pick, PluginId, RecordKind, Scope, TAB_FLAG_CAN_READING_LIST,
    TAB_FLAGS_MASK, TAB_URL_MAX_BYTES,
};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{
    ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowActionKind, RowPlace, SHORTCUT_MOD_SHIFT,
    Shortcut, ShortcutKey, shortcuts_of_actions,
};

const COPY_URL: RowAction = RowAction::activate(Pick::Primary, ENTER, "Copy URL", "Copy URL");
const COPY_MARKDOWN: RowAction = RowAction::activate(
    Pick::Alternate,
    PRIMARY_ENTER,
    "Copy as Markdown Link",
    "Copy as Markdown Link",
);
const COPY_TITLE: RowAction = RowAction::other(
    RowActionKind::CopyName,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'C'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Copy Title",
);
const SAVE_AS_QUICKLINK: RowAction = RowAction::other(
    RowActionKind::SaveAsQuicklink,
    None,
    "Save as Quicklink\u{2026}",
);
const ADD_TO_READING_LIST: RowAction = RowAction::other(
    RowActionKind::AddToReadingList,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'D'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Add to Reading List",
);

const ALL_TAB_ACTIONS: [RowAction; 5] = [
    COPY_URL,
    COPY_MARKDOWN,
    COPY_TITLE,
    SAVE_AS_QUICKLINK,
    ADD_TO_READING_LIST,
];

/// Active browser tab fed by the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontTabRecord {
    /// Tab title; may be empty.
    pub title: String,
    /// Tab URL; 1..=`TAB_URL_MAX_BYTES` bytes.
    pub url: String,
    /// Browser icon key (bundle identifier on macOS); may be empty.
    pub icon_key: String,
    /// Bitmask of `TAB_FLAG_*` bits.
    pub flags: u32,
}

impl FrontTabRecord {
    fn can_reading_list(&self) -> bool {
        self.flags & TAB_FLAG_CAN_READING_LIST != 0
    }
}

/// Formats `[title](url)` so `CommonMark` parses the result as a single link.
///
/// Line breaks in the title collapse to a single space, `\`, `[`, and `]` are backslash-escaped,
/// and spaces, `(`, `)`, `<`, and `>` in the URL are percent-encoded. An empty title uses the URL
/// as the link text.
#[must_use]
pub fn markdown_link(title: &str, url: &str) -> String {
    let raw_title = if title.is_empty() { url } else { title };
    let mut out = String::with_capacity(raw_title.len() + url.len() + 8);
    out.push('[');
    let mut chars = raw_title.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    let _ = chars.next();
                }
                out.push(' ');
            }
            '\n' => out.push(' '),
            '\\' | '[' | ']' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out.push_str("](");
    for ch in url.chars() {
        match ch {
            ' ' => out.push_str("%20"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            _ => out.push(ch),
        }
    }
    out.push(')');
    out
}

fn validate_tab(tab: &FrontTabRecord) -> Result<(), Error> {
    if tab.title.len() > MAX_APP_STRING_BYTES || tab.title.as_bytes().contains(&0) {
        return Err(Error::InvalidArgument {
            what: "front_tab_title",
        });
    }
    if tab.url.is_empty() || tab.url.len() > TAB_URL_MAX_BYTES || tab.url.as_bytes().contains(&0) {
        return Err(Error::InvalidArgument {
            what: "front_tab_url",
        });
    }
    if tab.icon_key.len() > MAX_APP_STRING_BYTES || tab.icon_key.as_bytes().contains(&0) {
        return Err(Error::InvalidArgument {
            what: "front_tab_icon_key",
        });
    }
    if tab.flags & !TAB_FLAGS_MASK != 0 {
        return Err(Error::InvalidArgument {
            what: "front_tab_flags",
        });
    }
    Ok(())
}

struct TabEntry {
    title: String,
    display_title: String,
    url: String,
    icon_key: String,
    stable_id: String,
    can_reading_list: bool,
}

struct FrontTabView {
    generation: u64,
    entry: Option<TabEntry>,
    keys: KeySet,
}

impl Default for FrontTabView {
    fn default() -> Self {
        FrontTabView {
            generation: 0,
            entry: None,
            keys: KeySet::builder().build(),
        }
    }
}

impl FrontTabView {
    fn build(generation: u64, record: FrontTabRecord) -> Self {
        let can_reading_list = record.can_reading_list();
        let display_title = if record.title.is_empty() {
            record.url.clone()
        } else {
            record.title.clone()
        };
        let mut builder = KeySet::builder();
        if record.title.is_empty() {
            builder.push_item(&record.url, &[]);
        } else {
            builder.push_item(&record.title, &[record.url.as_str()]);
        }
        let stable_id = format!("{generation}.tab");
        FrontTabView {
            generation,
            entry: Some(TabEntry {
                title: record.title,
                display_title,
                url: record.url,
                icon_key: record.icon_key,
                stable_id,
                can_reading_list,
            }),
            keys: builder.build(),
        }
    }
}

/// Built-in plugin serving [`Scope::FrontTab`] from the RAM-only snapshot fed by the app.
pub struct FrontTabPlugin {
    view: ArcSwap<FrontTabView>,
    write_lock: Mutex<u64>,
    enabled: bool,
}

impl FrontTabPlugin {
    /// Creates an empty front-tab plugin.
    #[must_use]
    pub fn new(enabled: bool) -> Self {
        FrontTabPlugin {
            view: ArcSwap::from_pointee(FrontTabView::default()),
            write_lock: Mutex::new(0),
            enabled,
        }
    }

    /// Replaces or clears the held tab. Returns `true` when the snapshot changed (so the caller
    /// should post `ResultsStale`). Invalid records return an error and leave the held tab intact.
    ///
    /// # Errors
    /// Returns [`Error::InvalidArgument`] when any field fails validation.
    pub fn set_tab(&self, tab: Option<FrontTabRecord>) -> Result<bool, Error> {
        if let Some(ref record) = tab {
            validate_tab(record)?;
        }
        let mut gen_guard = crate::sync::lock(&self.write_lock);
        let prev_had_entry = self.view.load().entry.is_some();
        let Some(record) = tab else {
            if !prev_had_entry {
                return Ok(false);
            }
            *gen_guard = gen_guard.wrapping_add(1);
            self.view.store(Arc::new(FrontTabView {
                generation: *gen_guard,
                entry: None,
                keys: KeySet::builder().build(),
            }));
            return Ok(true);
        };
        *gen_guard = gen_guard.wrapping_add(1);
        let generation = *gen_guard;
        self.view
            .store(Arc::new(FrontTabView::build(generation, record)));
        Ok(true)
    }

    fn is_current_generation(view: &FrontTabView, stable_id: &str) -> bool {
        view.entry
            .as_ref()
            .is_some_and(|entry| entry.stable_id == stable_id && view.generation > 0)
    }
}

impl Plugin for FrontTabPlugin {
    fn id(&self) -> u16 {
        PluginId::FRONT_TAB
    }

    fn name(&self) -> &'static str {
        "front_tab"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::FrontTab
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        scope == Scope::FrontTab
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.view.load_full()
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        let view = self.view.load();
        if !Self::is_current_generation(&view, stable_id) {
            return Err(Error::NotFound { what: "front_tab" });
        }
        let Some(entry) = view.entry.as_ref() else {
            return Err(Error::NotFound { what: "front_tab" });
        };
        match pick {
            Pick::Primary => Ok(Action::CopyText(entry.url.clone())),
            Pick::Alternate => Ok(Action::CopyText(markdown_link(&entry.title, &entry.url))),
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let view = self.view.load();
        if !Self::is_current_generation(&view, stable_id) {
            return;
        }
        let Some(entry) = view.entry.as_ref() else {
            return;
        };
        out.push(COPY_URL);
        out.push(COPY_MARKDOWN);
        if !entry.title.is_empty() {
            out.push(COPY_TITLE);
        }
        out.push(SAVE_AS_QUICKLINK);
        if entry.can_reading_list {
            out.push(ADD_TO_READING_LIST);
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        if self.enabled {
            shortcuts_of_actions(&ALL_TAB_ACTIONS, out);
        }
    }
}

impl PluginView for FrontTabView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.entry.is_none() {
            return;
        }
        if q.folded.is_empty() {
            if out.capacity() == 0 || out.cancelled() {
                return;
            }
            out.push(Hit {
                plugin: PluginId::FRONT_TAB,
                slot: 0,
                key_index: NO_KEY,
                key: "",
                tier: Tier::Exact,
                score: u16::MAX,
                title_len: 0,
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
            return;
        }
        search_keys(&self.keys, PluginId::FRONT_TAB, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        if hit.slot != 0 {
            return None;
        }
        let entry = self.entry.as_ref()?;
        Some(Row {
            kind: RecordKind::Tab,
            title: &entry.display_title,
            subtitle: &entry.url,
            icon_key: &entry.icon_key,
            accessory: "",
            stable_id: &entry.stable_id,
            title_is_key: true,
            arg: "",
        })
    }
}

#[cfg(test)]
mod tests {
    use flash_search::{Boosts, DefaultMatcher, FoldedQuery, Matcher, Query, Sink};

    use super::{FrontTabPlugin, FrontTabRecord, markdown_link};
    use crate::abi::{
        MAX_APP_STRING_BYTES, Pick, RecordKind, TAB_FLAG_CAN_READING_LIST, TAB_URL_MAX_BYTES,
    };
    use crate::action::Action;
    use crate::error::Error;
    use crate::plugin::{Plugin, RowInput, RowScratch};
    use crate::row_actions::{
        ActionsOut, RowActionKind, RowPlace, SHORTCUT_MOD_PRIMARY, SHORTCUT_MOD_SHIFT, Shortcut,
        ShortcutKey,
    };

    #[test]
    fn markdown_link_cases() {
        assert_eq!(
            markdown_link("Example Page", "https://example.com/page"),
            "[Example Page](https://example.com/page)"
        );
        assert_eq!(
            markdown_link(r"A [bracket] \ test", "https://example.com"),
            r"[A \[bracket\] \\ test](https://example.com)"
        );
        assert_eq!(
            markdown_link(
                "Rust (programming language)",
                "https://en.wikipedia.org/wiki/Rust_(programming_language)"
            ),
            "[Rust (programming language)](https://en.wikipedia.org/wiki/Rust_%28programming_language%29)"
        );
        assert_eq!(
            markdown_link("Docs", "https://example.com/my page/<1>"),
            "[Docs](https://example.com/my%20page/%3C1%3E)"
        );
        assert_eq!(
            markdown_link("", "https://example.com/untitled"),
            "[https://example.com/untitled](https://example.com/untitled)"
        );
        assert_eq!(
            markdown_link("Line one\r\nLine two\nLine three", "https://example.com"),
            "[Line one Line two Line three](https://example.com)"
        );
    }

    #[test]
    fn the_tab_row_uses_the_url_when_untitled() {
        let plugin = FrontTabPlugin::new(true);
        assert!(
            plugin
                .set_tab(Some(FrontTabRecord {
                    title: String::new(),
                    url: "https://example.com/path".to_owned(),
                    icon_key: "com.apple.Safari".to_owned(),
                    flags: TAB_FLAG_CAN_READING_LIST,
                }))
                .unwrap()
        );
        let view = plugin.view();
        let mut folded = FoldedQuery::new();
        folded.set("");
        let mut matcher = DefaultMatcher::default();
        matcher.prepare(&folded);
        let mut candidates = Vec::new();
        let boosts = Boosts::default();
        let mut q = Query {
            raw: "",
            folded: &folded,
            matcher: &mut matcher,
            candidates: &mut candidates,
            chunk: 64,
            boosts: &boosts,
        };
        let mut sink = Sink::new(10);
        view.search(&mut q, &mut sink);
        let hits = sink.finish();
        assert_eq!(hits.len(), 1);
        let mut scratch = RowScratch::default();
        let input = RowInput {
            raw: "",
            folded: &folded,
            query_no: 1,
        };
        let row = view.row(&hits[0], &input, &mut scratch).unwrap();
        assert_eq!(row.kind, RecordKind::Tab);
        assert_eq!(row.title, "https://example.com/path");
        assert_eq!(row.subtitle, "https://example.com/path");
        assert_eq!(row.icon_key, "com.apple.Safari");
        assert_eq!(row.stable_id, "1.tab");
    }

    #[test]
    fn reading_list_follows_its_flag() {
        let plugin = FrontTabPlugin::new(true);
        plugin
            .set_tab(Some(FrontTabRecord {
                title: "Page".to_owned(),
                url: "https://example.com".to_owned(),
                icon_key: "com.apple.Safari".to_owned(),
                flags: TAB_FLAG_CAN_READING_LIST,
            }))
            .unwrap();
        let mut out = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions("1.tab", RowPlace::Search, &mut out);
        let safari_actions = out.finish();
        assert!(
            safari_actions
                .iter()
                .any(|a| a.kind == RowActionKind::AddToReadingList
                    && a.shortcut
                        == Some(Shortcut::primary(
                            ShortcutKey::Letter(b'D'),
                            SHORTCUT_MOD_SHIFT
                        )))
        );

        plugin
            .set_tab(Some(FrontTabRecord {
                title: "Page".to_owned(),
                url: "https://example.com".to_owned(),
                icon_key: "com.google.Chrome".to_owned(),
                flags: 0,
            }))
            .unwrap();
        let mut out = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions("2.tab", RowPlace::Search, &mut out);
        let chrome_actions = out.finish();
        assert!(
            !chrome_actions
                .iter()
                .any(|a| a.kind == RowActionKind::AddToReadingList)
        );
        // Stale generation returns no entries.
        let mut stale = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions("1.tab", RowPlace::Search, &mut stale);
        assert_eq!(stale.finish().len(), 0);
    }

    #[test]
    fn copy_title_needs_a_title() {
        let plugin = FrontTabPlugin::new(true);
        plugin
            .set_tab(Some(FrontTabRecord {
                title: String::new(),
                url: "https://example.com".to_owned(),
                icon_key: String::new(),
                flags: 0,
            }))
            .unwrap();
        let mut out = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions("1.tab", RowPlace::Search, &mut out);
        let untitled = out.finish();
        assert!(!untitled.iter().any(|a| a.kind == RowActionKind::CopyName));

        plugin
            .set_tab(Some(FrontTabRecord {
                title: "Has Title".to_owned(),
                url: "https://example.com".to_owned(),
                icon_key: String::new(),
                flags: 0,
            }))
            .unwrap();
        let mut out = ActionsOut::new(RowPlace::Search, false);
        plugin.row_actions("2.tab", RowPlace::Search, &mut out);
        let titled = out.finish();
        assert!(titled.iter().any(|a| {
            a.kind == RowActionKind::CopyName
                && a.title == "Copy Title"
                && a.shortcut
                    == Some(Shortcut {
                        key: ShortcutKey::Letter(b'C'),
                        mods: SHORTCUT_MOD_PRIMARY | SHORTCUT_MOD_SHIFT,
                    })
        }));
    }

    #[test]
    fn activation_copies_url_and_markdown_and_rejects_stale() {
        let plugin = FrontTabPlugin::new(true);
        plugin
            .set_tab(Some(FrontTabRecord {
                title: "Docs [v1]".to_owned(),
                url: "https://example.com/a (b)".to_owned(),
                icon_key: String::new(),
                flags: 0,
            }))
            .unwrap();
        assert_eq!(
            plugin.activate("1.tab", "", Pick::Primary).unwrap(),
            Action::CopyText("https://example.com/a (b)".to_owned())
        );
        assert_eq!(
            plugin.activate("1.tab", "", Pick::Alternate).unwrap(),
            Action::CopyText(r"[Docs \[v1\]](https://example.com/a%20%28b%29)".to_owned())
        );
        assert!(matches!(
            plugin.activate("1.tab", "", Pick::Action3),
            Err(Error::InvalidArgument { .. })
        ));
        assert!(matches!(
            plugin.activate("99.tab", "", Pick::Primary),
            Err(Error::NotFound { .. })
        ));
    }

    #[test]
    fn the_tab_feed_refuses_invalid_inputs_and_preserves_held_tab() {
        let plugin = FrontTabPlugin::new(true);
        plugin
            .set_tab(Some(FrontTabRecord {
                title: "Keep".to_owned(),
                url: "https://example.com".to_owned(),
                icon_key: String::new(),
                flags: 0,
            }))
            .unwrap();

        let bad_cases = [
            FrontTabRecord {
                title: "Empty URL".to_owned(),
                url: String::new(),
                icon_key: String::new(),
                flags: 0,
            },
            FrontTabRecord {
                title: "Long URL".to_owned(),
                url: "a".repeat(TAB_URL_MAX_BYTES + 1),
                icon_key: String::new(),
                flags: 0,
            },
            FrontTabRecord {
                title: "Bad Flag".to_owned(),
                url: "https://example.com".to_owned(),
                icon_key: String::new(),
                flags: 2,
            },
            FrontTabRecord {
                title: "a".repeat(MAX_APP_STRING_BYTES + 1),
                url: "https://example.com".to_owned(),
                icon_key: String::new(),
                flags: 0,
            },
            FrontTabRecord {
                title: "Nul\0Title".to_owned(),
                url: "https://example.com".to_owned(),
                icon_key: String::new(),
                flags: 0,
            },
        ];
        for bad in bad_cases {
            assert!(matches!(
                plugin.set_tab(Some(bad)),
                Err(Error::InvalidArgument { .. })
            ));
        }
        // Held tab stayed intact.
        assert_eq!(
            plugin.activate("1.tab", "", Pick::Primary).unwrap(),
            Action::CopyText("https://example.com".to_owned())
        );

        // Clearing once reports changed; clearing again reports unchanged.
        assert!(plugin.set_tab(None).unwrap());
        assert!(!plugin.set_tab(None).unwrap());
    }
}
