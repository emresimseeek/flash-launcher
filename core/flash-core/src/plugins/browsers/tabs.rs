//! Built-in `browsertabs` plugin (`Scope::BrowserTabs`).
//!
//! Fed on macOS with open tabs and per-browser consent/read states via `Core::set_browser_tabs`.
//! Never writes to disk, never logs titles/URLs/app names/tab ids, and never learns ranking.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{
    FoldedQuery, Hit, KeySet, NO_KEY, Query, RecencyKeys, Sink, Tier, search_keys_by_recency,
};

use crate::abi::{
    BROWSER_FLAG_CAN_RELOAD, BROWSER_FLAGS_MASK, BROWSER_TAB_FLAG_FRONT_WINDOW,
    BROWSER_TAB_FLAGS_MASK, BrowserTabsState, MAX_BROWSER_STATES, MAX_TAB_APP_BYTES,
    MAX_TAB_REF_BYTES, MAX_TABS, Pick, PluginId, RecordKind, Scope,
};
use crate::action::Action;
use crate::browser_bridge::{BridgeTabInfo, BrowserBridgeService};
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch};
use crate::plugins::apps::AppRecord;
use crate::plugins::front_tab::markdown_link;
use crate::row_actions::{
    ActionsOut, ENTER, ROW_ACTION_FLAG_DESTRUCTIVE, RowAction, RowActionKind, RowPlace,
    SHORTCUT_MOD_ALT, SHORTCUT_MOD_SHIFT, Shortcut, ShortcutKey, shortcuts_of_actions,
};
use crate::sync::lock;

use super::BrowsersTailFlags;
use super::limits::{MAX_KEY_URL_BYTES, MAX_TITLE_BYTES, MAX_URL_BYTES};
use super::readers::{capped_url_key, has_control_char};
use super::tail::TabTailEntry;

/// One open browser tab fed by the macOS app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserTabInput {
    /// Browser bundle identifier (`1..=255` UTF-8 bytes).
    pub app: String,
    /// Browser window identifier as text (`1..=64` UTF-8 bytes).
    pub window: String,
    /// Tab identifier or 1-based tab index as text (`1..=64` UTF-8 bytes).
    pub tab: String,
    /// Tab title (at most 1,024 UTF-8 bytes; empty falls back to `url`).
    pub title: String,
    /// Tab URL (at most 8,192 UTF-8 bytes).
    pub url: String,
    /// Bitmask of `BROWSER_TAB_FLAG_*` bits.
    pub flags: u32,
}

/// Consent or read state of one running tab browser fed by the macOS app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserStateInput {
    /// Browser bundle identifier (`1..=255` UTF-8 bytes).
    pub app: String,
    /// Current state for this browser.
    pub state: BrowserTabsState,
    /// Bitmask of `BROWSER_FLAG_*` bits.
    pub flags: u32,
}

const SWITCH_TO_TAB: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Switch to Tab", "Switch to Tab");
const COPY_TITLE: RowAction = RowAction::other(
    RowActionKind::CopyName,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'C'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Copy Title",
);
const MAC_COPY_URL: RowAction = RowAction::activate(
    Pick::Action3,
    Shortcut::primary(ShortcutKey::Letter(b'C'), SHORTCUT_MOD_ALT),
    "Copy URL",
    "Copy URL",
);
const WIN_COPY_URL: RowAction = RowAction::activate_unkeyed(Pick::Action3, "Copy URL", "Copy URL");
const COPY_MARKDOWN: RowAction = RowAction::activate_unkeyed(
    Pick::Action4,
    "Copy as Markdown Link",
    "Copy as Markdown Link",
);
const SAVE_AS_QUICKLINK: RowAction = RowAction::other(
    RowActionKind::SaveAsQuicklink,
    None,
    "Save as Quicklink\u{2026}",
);
const RELOAD_TAB: RowAction = RowAction::activate(
    Pick::Action5,
    Shortcut::primary(ShortcutKey::Letter(b'R'), 0),
    "Reload Tab",
    "Reload Tab",
);
const CLOSE_TAB: RowAction = RowAction::activate(
    Pick::Action6,
    Shortcut::primary(ShortcutKey::Backspace, 0),
    "Close Tab",
    "Close Tab",
)
.with_flags(ROW_ACTION_FLAG_DESTRUCTIVE);

#[cfg(test)]
pub(crate) const MAC_TAB_ACTIONS_WITH_RELOAD: [RowAction; 7] = [
    SWITCH_TO_TAB,
    COPY_TITLE,
    MAC_COPY_URL,
    COPY_MARKDOWN,
    SAVE_AS_QUICKLINK,
    RELOAD_TAB,
    CLOSE_TAB,
];
#[cfg(test)]
pub(crate) const MAC_TAB_ACTIONS_NO_RELOAD: [RowAction; 6] = [
    SWITCH_TO_TAB,
    COPY_TITLE,
    MAC_COPY_URL,
    COPY_MARKDOWN,
    SAVE_AS_QUICKLINK,
    CLOSE_TAB,
];
#[cfg(test)]
pub(crate) const WIN_TAB_ACTIONS_WITH_RELOAD: [RowAction; 7] = [
    SWITCH_TO_TAB,
    COPY_TITLE,
    WIN_COPY_URL,
    COPY_MARKDOWN,
    SAVE_AS_QUICKLINK,
    RELOAD_TAB,
    CLOSE_TAB,
];
#[cfg(test)]
pub(crate) const WIN_TAB_ACTIONS_NO_RELOAD: [RowAction; 6] = [
    SWITCH_TO_TAB,
    COPY_TITLE,
    WIN_COPY_URL,
    COPY_MARKDOWN,
    SAVE_AS_QUICKLINK,
    CLOSE_TAB,
];

const RESERVED_SHORTCUT_ACTIONS: [RowAction; 5] = [
    SWITCH_TO_TAB,
    COPY_TITLE,
    #[cfg(target_os = "windows")]
    WIN_COPY_URL,
    #[cfg(not(target_os = "windows"))]
    MAC_COPY_URL,
    RELOAD_TAB,
    CLOSE_TAB,
];

/// Validates `tabs` and `states` against the C bridge caps and UTF-8 / control-character rules.
pub(crate) fn validate_tabs_feed(
    tabs: &[BrowserTabInput],
    states: &[BrowserStateInput],
) -> Result<(), Error> {
    if tabs.len() > MAX_TABS {
        return Err(Error::InvalidArgument { what: "tabs.count" });
    }
    if states.len() > MAX_BROWSER_STATES {
        return Err(Error::InvalidArgument {
            what: "states.count",
        });
    }
    for tab in tabs {
        if tab.app.is_empty() || tab.app.len() > MAX_TAB_APP_BYTES || has_control_char(&tab.app) {
            return Err(Error::InvalidArgument { what: "tabs.app" });
        }
        if tab.window.is_empty()
            || tab.window.len() > MAX_TAB_REF_BYTES
            || has_control_char(&tab.window)
        {
            return Err(Error::InvalidArgument {
                what: "tabs.window",
            });
        }
        if tab.tab.is_empty() || tab.tab.len() > MAX_TAB_REF_BYTES || has_control_char(&tab.tab) {
            return Err(Error::InvalidArgument { what: "tabs.tab" });
        }
        if tab.title.len() > MAX_TITLE_BYTES || has_control_char(&tab.title) {
            return Err(Error::InvalidArgument { what: "tabs.title" });
        }
        if tab.url.len() > MAX_URL_BYTES || has_control_char(&tab.url) {
            return Err(Error::InvalidArgument { what: "tabs.url" });
        }
        if tab.flags & !BROWSER_TAB_FLAGS_MASK != 0 {
            return Err(Error::InvalidArgument { what: "tabs.flags" });
        }
    }
    for st in states {
        if st.app.is_empty() || st.app.len() > MAX_TAB_APP_BYTES || has_control_char(&st.app) {
            return Err(Error::InvalidArgument { what: "states.app" });
        }
        if st.flags & !BROWSER_FLAGS_MASK != 0 {
            return Err(Error::InvalidArgument {
                what: "states.flags",
            });
        }
    }
    Ok(())
}

pub(crate) fn browser_name_for_app<'a>(app_id: &'a str, apps: &'a [AppRecord]) -> &'a str {
    apps.iter()
        .find(|a| a.stable_id == app_id && !a.name.is_empty())
        .map_or_else(
            || {
                app_id
                    .rsplit('.')
                    .next()
                    .filter(|part| !part.is_empty())
                    .unwrap_or(app_id)
            },
            |a| a.name.as_str(),
        )
}

fn tab_url_host_and_path(url: &str) -> (&str, String) {
    let Some((_, rest)) = url.split_once("://") else {
        return ("", url.to_owned());
    };
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..host_end];
    let host_part = authority.rsplit('@').next().unwrap_or(authority);
    let host = if host_part.starts_with('[') {
        host_part
            .find(']')
            .map_or(host_part, |end| &host_part[..=end])
    } else {
        host_part.split(':').next().unwrap_or(host_part)
    };
    let trimmed_rest = rest.trim_end_matches('/');
    let host_and_path = if trimmed_rest.is_empty() {
        host.to_owned()
    } else {
        trimmed_rest.to_owned()
    };
    (host, host_and_path)
}

const ROOT_TABS_CAP: usize = 5;
const ROOT_MIN_QUERY_BYTES: usize = 2;

struct TabEntry {
    stable_id: String,
    app: String,
    window: String,
    tab: String,
    title: String,
    display_title: String,
    subtitle: String,
    url: String,
    can_reload: bool,
    is_bridge: bool,
    bridge_browser: String,
    bridge_tab_id: i64,
    bridge_window_id: i64,
}

fn bridge_browser_display(browser: &str) -> &str {
    match browser.to_ascii_lowercase().as_str() {
        "chrome" => "Chrome",
        "chromium" => "Chromium",
        "arc" => "Arc",
        "brave" => "Brave",
        "edge" => "Edge",
        "firefox" => "Firefox",
        "safari" => "Safari",
        "zen" => "Zen",
        "vivaldi" => "Vivaldi",
        "opera" => "Opera",
        _ => browser,
    }
}

fn bridge_browser_icon_key(browser: &str) -> &'static str {
    match browser.to_ascii_lowercase().as_str() {
        "chrome" => "com.google.Chrome",
        "chromium" => "org.chromium.Chromium",
        "arc" => "company.thebrowser.Browser",
        "brave" => "com.brave.Browser",
        "edge" => "com.microsoft.edgemac",
        "firefox" => "org.mozilla.firefox",
        "safari" => "com.apple.Safari",
        "zen" => "app.zen-browser.zen",
        "vivaldi" => "com.vivaldi.Vivaldi",
        "opera" => "com.operasoftware.Opera",
        _ => "browsers.tab",
    }
}

struct BrowserTabsView {
    rows: Vec<TabEntry>,
    by_id: HashMap<String, usize>,
    recency: Vec<f64>,
    keys: KeySet,
}

impl BrowserTabsView {
    fn empty() -> Self {
        Self {
            rows: Vec::new(),
            by_id: HashMap::new(),
            recency: Vec::new(),
            keys: KeySet::builder().build(),
        }
    }

    fn build(tabs: &[BrowserTabInput], states: &[BrowserStateInput], apps: &[AppRecord]) -> Self {
        if tabs.is_empty() {
            return Self::empty();
        }
        let mut can_reload_map: HashMap<&str, bool> = HashMap::with_capacity(states.len());
        for st in states {
            can_reload_map.insert(st.app.as_str(), st.flags & BROWSER_FLAG_CAN_RELOAD != 0);
        }

        // Order: browsers in fed order; within a browser, FRONT_WINDOW first, then strip order.
        let mut browser_order: HashMap<&str, usize> = HashMap::new();
        let mut indexed: Vec<(usize, bool, usize, &BrowserTabInput)> =
            Vec::with_capacity(tabs.len());
        for (idx, tab) in tabs.iter().enumerate() {
            let next_id = browser_order.len();
            let b_ord = *browser_order.entry(tab.app.as_str()).or_insert(next_id);
            let is_front = tab.flags & BROWSER_TAB_FLAG_FRONT_WINDOW != 0;
            indexed.push((b_ord, !is_front, idx, tab));
        }
        indexed.sort_unstable_by_key(|item| (item.0, item.1, item.2));

        let total = indexed.len();
        #[expect(
            clippy::cast_precision_loss,
            reason = "MAX_TABS is 2_000, exact in f64"
        )]
        let recency: Vec<f64> = (0..total).map(|idx| (total - idx) as f64).collect();
        let mut builder = KeySet::builder();
        let mut rows = Vec::with_capacity(total);
        let mut by_id = HashMap::with_capacity(total);

        for (slot, (_, _, _, tab)) in indexed.into_iter().enumerate() {
            let display_title = if tab.title.is_empty() {
                tab.url.clone()
            } else {
                tab.title.clone()
            };
            let browser_name = browser_name_for_app(&tab.app, apps);
            let (host, host_and_path) = tab_url_host_and_path(&tab.url);
            let subtitle = if host.is_empty() {
                browser_name.to_owned()
            } else {
                format!("{browser_name} \u{00B7} {host}")
            };
            let url_key = capped_url_key(&host_and_path);
            builder.push_item(&display_title, &[url_key.as_str(), browser_name]);

            let stable_id = format!("{}/{}/{}", tab.app, tab.window, tab.tab);
            by_id.entry(stable_id.clone()).or_insert(slot);
            rows.push(TabEntry {
                stable_id,
                app: tab.app.clone(),
                window: tab.window.clone(),
                tab: tab.tab.clone(),
                title: tab.title.clone(),
                display_title,
                subtitle,
                url: tab.url.clone(),
                can_reload: can_reload_map
                    .get(tab.app.as_str())
                    .copied()
                    .unwrap_or(false),
                is_bridge: false,
                bridge_browser: String::new(),
                bridge_tab_id: 0,
                bridge_window_id: 0,
            });
        }

        Self {
            rows,
            by_id,
            recency,
            keys: builder.build(),
        }
    }

    fn build_bridge(tabs: &[BridgeTabInfo]) -> Self {
        if tabs.is_empty() {
            return Self::empty();
        }
        let mut indexed: Vec<(bool, usize, &BridgeTabInfo)> = tabs
            .iter()
            .enumerate()
            .map(|(idx, tab)| (!tab.active, idx, tab))
            .collect();
        indexed.sort_unstable_by_key(|item| (item.0, item.1));

        let total = indexed.len();
        #[expect(
            clippy::cast_precision_loss,
            reason = "bridge tabs are capped at 500 per browser, exact in f64"
        )]
        let recency: Vec<f64> = (0..total).map(|idx| (total - idx) as f64).collect();
        let mut builder = KeySet::builder();
        let mut rows = Vec::with_capacity(total);
        let mut by_id = HashMap::with_capacity(total);

        for (slot, (_, _, tab)) in indexed.into_iter().enumerate() {
            let display_title = if tab.title.is_empty() {
                tab.url.clone()
            } else {
                tab.title.clone()
            };
            let browser_label = bridge_browser_display(&tab.browser);
            let (host, host_and_path) = tab_url_host_and_path(&tab.url);
            let subtitle = if host.is_empty() {
                browser_label.to_owned()
            } else {
                format!("{host} \u{00B7} {browser_label}")
            };
            let url_key = capped_url_key(&host_and_path);
            builder.push_item(&display_title, &[host, url_key.as_str(), browser_label]);

            let window_str = tab.window_id.to_string();
            let tab_str = tab.id.to_string();
            let stable_id = format!("ext/{}/{}/{}", tab.browser, window_str, tab_str);
            by_id.entry(stable_id.clone()).or_insert(slot);
            rows.push(TabEntry {
                stable_id,
                app: bridge_browser_icon_key(&tab.browser).to_owned(),
                window: window_str,
                tab: tab_str,
                title: tab.title.clone(),
                display_title,
                subtitle,
                url: tab.url.clone(),
                can_reload: false,
                is_bridge: true,
                bridge_browser: tab.browser.clone(),
                bridge_tab_id: tab.id,
                bridge_window_id: tab.window_id,
            });
        }

        Self {
            rows,
            by_id,
            recency,
            keys: builder.build(),
        }
    }
}

impl PluginView for BrowserTabsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() {
            for (idx, _) in self.rows.iter().enumerate() {
                if out.cancelled() {
                    return;
                }
                if let Ok(slot) = u32::try_from(idx) {
                    out.push(Hit {
                        plugin: PluginId::BROWSER_TABS,
                        slot,
                        key_index: NO_KEY,
                        key: "",
                        tier: Tier::Exact,
                        score: u16::MAX.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX)),
                        title_len: 0,
                        pick: f64::NEG_INFINITY,
                        frecency: f64::NEG_INFINITY,
                        exactness: 0,
                    });
                }
            }
            return;
        }
        search_keys_by_recency(
            &self.keys,
            PluginId::BROWSER_TABS,
            RecencyKeys {
                recency: &self.recency,
                max_key_bytes: MAX_TITLE_BYTES.max(MAX_KEY_URL_BYTES),
            },
            q,
            out,
        );
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let entry = self.rows.get(hit.slot as usize)?;
        Some(Row {
            kind: RecordKind::Tab,
            title: &entry.display_title,
            subtitle: &entry.subtitle,
            icon_key: &entry.app,
            accessory: "",
            stable_id: &entry.stable_id,
            title_is_key: hit.key_index == self.keys.title_key(hit.slot),
            arg: "",
        })
    }
}

struct TabsState {
    scope_open: bool,
    tabs: Vec<BrowserTabInput>,
    states: Vec<BrowserStateInput>,
    apps: Vec<AppRecord>,
}

/// Built-in plugin serving [`Scope::BrowserTabs`] and direct [`Scope::Root`] browser-tab matches
/// from RAM-only snapshots (native app feed + connected Flash Browser Extension).
pub struct BrowserTabsPlugin {
    flag_enabled: bool,
    tail_flags: Arc<BrowsersTailFlags>,
    state: Arc<Mutex<TabsState>>,
    view: Arc<ArcSwap<BrowserTabsView>>,
    bridge_view: Arc<ArcSwap<BrowserTabsView>>,
    bridge: Mutex<Option<Arc<BrowserBridgeService>>>,
}

impl BrowserTabsPlugin {
    /// Creates an empty browser-tabs plugin sharing tail state with `BrowsersTailPlugin`.
    #[must_use]
    pub(crate) fn new(flag_enabled: bool, tail_flags: Arc<BrowsersTailFlags>) -> Self {
        Self {
            flag_enabled,
            tail_flags,
            state: Arc::new(Mutex::new(TabsState {
                scope_open: false,
                tabs: Vec::new(),
                states: Vec::new(),
                apps: Vec::new(),
            })),
            view: Arc::new(ArcSwap::from_pointee(BrowserTabsView::empty())),
            bridge_view: Arc::new(ArcSwap::from_pointee(BrowserTabsView::empty())),
            bridge: Mutex::new(None),
        }
    }

    /// Attaches the loopback browser bridge service so activating a Root browser-tab row focuses
    /// that exact tab/window directly via the connected extension.
    pub(crate) fn attach_bridge(&self, bridge: Arc<BrowserBridgeService>) {
        *lock(&self.bridge) = Some(bridge);
    }

    /// Replaces the RAM-only cache of non-incognito open tabs pushed by the browser extension.
    pub(crate) fn set_bridge_tabs(&self, tabs: &[BridgeTabInfo]) {
        let next = Arc::new(BrowserTabsView::build_bridge(tabs));
        self.bridge_view.store(next);
    }

    /// Marks `Scope::BrowserTabs` open so subsequent feeds are accepted.
    pub fn ensure_open(&self) {
        if !self.flag_enabled {
            return;
        }
        lock(&self.state).scope_open = true;
    }

    /// Marks `Scope::BrowserTabs` closed and clears held tabs and tail states quietly.
    pub fn leave_scope(&self) {
        let mut st = lock(&self.state);
        if !st.scope_open && st.tabs.is_empty() && st.states.is_empty() {
            return;
        }
        let had_any = !st.tabs.is_empty() || !st.states.is_empty();
        st.scope_open = false;
        if had_any {
            st.tabs = Vec::new();
            st.states = Vec::new();
            self.view.store(Arc::new(BrowserTabsView::empty()));
            self.tail_flags.tab_rows.store(Arc::new(Vec::new()));
        }
    }

    /// Replaces the held tabs and browser states. Returns `true` when `RESULTS_STALE` should be
    /// posted. Non-empty feeds when the scope is closed or disabled are accepted and dropped.
    pub fn set_tabs(
        &self,
        tabs: Vec<BrowserTabInput>,
        states: Vec<BrowserStateInput>,
    ) -> Result<bool, Error> {
        validate_tabs_feed(&tabs, &states)?;
        if !self.flag_enabled {
            return Ok(false);
        }
        let is_empty = tabs.is_empty() && states.is_empty();
        let mut st = lock(&self.state);
        if !st.scope_open {
            return Ok(false);
        }
        if is_empty {
            let had_any = !st.tabs.is_empty() || !st.states.is_empty();
            if !had_any {
                return Ok(false);
            }
            st.tabs = Vec::new();
            st.states = Vec::new();
            self.view.store(Arc::new(BrowserTabsView::empty()));
            self.tail_flags.tab_rows.store(Arc::new(Vec::new()));
            return Ok(true);
        }
        let next_view = Arc::new(BrowserTabsView::build(&tabs, &states, &st.apps));
        let tail_rows = build_tab_tail_entries(&states, &st.apps);
        st.tabs = tabs;
        st.states = states;
        self.view.store(next_view);
        self.tail_flags.tab_rows.store(Arc::new(tail_rows));
        Ok(true)
    }

    fn rebuild_for_apps(&self) -> bool {
        let st = lock(&self.state);
        if !st.scope_open || (st.tabs.is_empty() && st.states.is_empty()) {
            return false;
        }
        let next_view = Arc::new(BrowserTabsView::build(&st.tabs, &st.states, &st.apps));
        let tail_rows = build_tab_tail_entries(&st.states, &st.apps);
        self.view.store(next_view);
        self.tail_flags.tab_rows.store(Arc::new(tail_rows));
        true
    }
}

fn build_tab_tail_entries(states: &[BrowserStateInput], apps: &[AppRecord]) -> Vec<TabTailEntry> {
    let mut out = Vec::new();
    let mut pushed_reading = false;
    for st in states {
        let browser = browser_name_for_app(&st.app, apps);
        match st.state {
            BrowserTabsState::Listed => {}
            BrowserTabsState::Reading => {
                if !pushed_reading {
                    pushed_reading = true;
                    out.push(TabTailEntry {
                        app: st.app.clone(),
                        state: st.state,
                        title: "Reading tabs\u{2026}".to_owned(),
                        icon_key: "browsers.loading",
                        stable_id: "tabs/reading".to_owned(),
                        actionable: false,
                    });
                }
            }
            BrowserTabsState::NotAsked => out.push(TabTailEntry {
                app: st.app.clone(),
                state: st.state,
                title: format!("Allow Flash to list {browser}'s tabs"),
                icon_key: "browsers.allow",
                stable_id: format!("tabs/not_asked/{}", st.app),
                actionable: true,
            }),
            BrowserTabsState::Denied => out.push(TabTailEntry {
                app: st.app.clone(),
                state: st.state,
                title: format!("Flash may not list {browser}'s tabs"),
                icon_key: "browsers.denied",
                stable_id: format!("tabs/denied/{}", st.app),
                actionable: true,
            }),
            BrowserTabsState::NoAnswer => out.push(TabTailEntry {
                app: st.app.clone(),
                state: st.state,
                title: if cfg!(target_os = "linux") {
                    format!("The browser did not answer for {browser}")
                } else {
                    format!("macOS did not answer for {browser}")
                },
                icon_key: "browsers.denied",
                stable_id: format!("tabs/no_answer/{}", st.app),
                actionable: true,
            }),
            BrowserTabsState::Failed => out.push(TabTailEntry {
                app: st.app.clone(),
                state: st.state,
                title: format!("{browser} did not answer"),
                icon_key: "browsers.denied",
                stable_id: format!("tabs/failed/{}", st.app),
                actionable: true,
            }),
        }
    }
    out
}

pub(crate) fn push_tab_row_actions(can_reload: bool, is_windows: bool, out: &mut ActionsOut) {
    out.push(SWITCH_TO_TAB);
    out.push(COPY_TITLE);
    out.push(if is_windows {
        WIN_COPY_URL
    } else {
        MAC_COPY_URL
    });
    out.push(COPY_MARKDOWN);
    out.push(SAVE_AS_QUICKLINK);
    if can_reload {
        out.push(RELOAD_TAB);
    }
    out.push(CLOSE_TAB);
}

impl Plugin for BrowserTabsPlugin {
    fn id(&self) -> u16 {
        PluginId::BROWSER_TABS
    }

    fn name(&self) -> &'static str {
        "browsertabs"
    }

    fn scope(&self) -> Scope {
        Scope::BrowserTabs
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::BrowserTabs || scope == Scope::Root
    }

    fn learns(&self) -> bool {
        false
    }

    fn runs_for(&self, scope: Scope, folded: &FoldedQuery) -> bool {
        match scope {
            Scope::BrowserTabs => self.flag_enabled,
            Scope::Root => {
                folded.text().len() >= ROOT_MIN_QUERY_BYTES
                    && !self.bridge_view.load().rows.is_empty()
            }
            _ => false,
        }
    }

    fn row_cap(&self, scope: Scope) -> Option<usize> {
        match scope {
            Scope::Root => Some(ROOT_TABS_CAP),
            _ => Some(MAX_TABS),
        }
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.view.load_full()
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        _tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        if scope == Scope::Root {
            self.bridge_view.load_full()
        } else {
            self.view.load_full()
        }
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if stable_id.starts_with("ext/") {
            let view = self.bridge_view.load();
            let Some(&slot) = view.by_id.get(stable_id) else {
                return Err(Error::NotFound {
                    what: "browser_tabs",
                });
            };
            let entry = &view.rows[slot];
            return match pick {
                Pick::Primary => {
                    if entry.is_bridge
                        && let Some(bridge) = lock(&self.bridge).clone()
                    {
                        let _ = bridge.focus_tab(
                            Some(&entry.bridge_browser),
                            entry.bridge_tab_id,
                            Some(entry.bridge_window_id),
                        );
                    }
                    Ok(Action::BrowserTab(format!(
                        "ext_focus\n{}\n{}\n{}\n{}",
                        entry.bridge_browser, entry.window, entry.tab, entry.url
                    )))
                }
                Pick::Action3 => Ok(Action::CopyText(entry.url.clone())),
                Pick::Action4 => Ok(Action::CopyText(markdown_link(&entry.title, &entry.url))),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }
        if !self.flag_enabled {
            return Err(Error::NotFound {
                what: "browser_tabs",
            });
        }
        let view = self.view.load();
        let Some(&slot) = view.by_id.get(stable_id) else {
            return Err(Error::NotFound {
                what: "browser_tabs",
            });
        };
        let entry = &view.rows[slot];
        match pick {
            Pick::Primary => Ok(Action::BrowserTab(format!(
                "switch\n{}\n{}\n{}\n{}",
                entry.app, entry.window, entry.tab, entry.url
            ))),
            Pick::Action3 => Ok(Action::CopyText(entry.url.clone())),
            Pick::Action4 => Ok(Action::CopyText(markdown_link(&entry.title, &entry.url))),
            Pick::Action5 => {
                if !entry.can_reload {
                    return Err(Error::InvalidArgument { what: "pick" });
                }
                Ok(Action::BrowserTab(format!(
                    "reload\n{}\n{}\n{}\n{}",
                    entry.app, entry.window, entry.tab, entry.url
                )))
            }
            Pick::Action6 => Ok(Action::BrowserTab(format!(
                "close\n{}\n{}\n{}\n{}",
                entry.app, entry.window, entry.tab, entry.url
            ))),
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        match event {
            PluginEvent::AppsSync(apps) => {
                lock(&self.state).apps = (*apps).to_vec();
                if self.rebuild_for_apps() {
                    return Ok(Reply::Changed);
                }
            }
            PluginEvent::AppsChanged { added, removed } => {
                {
                    let mut st = lock(&self.state);
                    st.apps.retain(|a| !removed.contains(&a.stable_id.as_str()));
                    for app in *added {
                        if let Some(slot) =
                            st.apps.iter_mut().find(|a| a.stable_id == app.stable_id)
                        {
                            *slot = app.clone();
                        } else {
                            st.apps.push(app.clone());
                        }
                    }
                }
                if self.rebuild_for_apps() {
                    return Ok(Reply::Changed);
                }
            }
            _ => {}
        }
        Ok(Reply::None)
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id.starts_with("ext/") {
            out.push(SWITCH_TO_TAB);
            out.push(COPY_TITLE);
            out.push(if cfg!(target_os = "windows") {
                WIN_COPY_URL
            } else {
                MAC_COPY_URL
            });
            out.push(COPY_MARKDOWN);
            out.push(SAVE_AS_QUICKLINK);
            return;
        }
        let view = self.view.load();
        let can_reload = view
            .by_id
            .get(stable_id)
            .is_some_and(|&slot| view.rows[slot].can_reload);
        push_tab_row_actions(can_reload, cfg!(target_os = "windows"), out);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        if self.flag_enabled {
            shortcuts_of_actions(&RESERVED_SHORTCUT_ACTIONS, out);
        }
    }

    fn scope_entered(&self, scope: Scope) {
        if scope == Scope::BrowserTabs {
            self.ensure_open();
        }
    }

    fn scope_left(&self, scope: Scope) {
        if scope == Scope::BrowserTabs {
            self.leave_scope();
        }
    }
}
