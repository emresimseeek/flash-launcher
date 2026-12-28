//! Tail plugin appending loading placeholders, the macOS Safari access row, and tab status
//! rows to `Scope::BrowserHistory`, `Scope::Bookmarks`, and `Scope::BrowserTabs`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use crate::abi::{BrowserTabsState, Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, RowAction, RowPlace, Shortcut, shortcuts_of,
};

use super::BrowsersTailFlags;

const LOADING_HISTORY_SLOT: u32 = 0;
const LOADING_BOOKMARKS_SLOT: u32 = 1;
const SAFARI_ACCESS_SLOT: u32 = 2;

const LOADING_HISTORY_ID: &str = "loading/history";
const LOADING_BOOKMARKS_ID: &str = "loading/bookmarks";
const SAFARI_ACCESS_ID: &str = "access/safari";
const TAB_TAIL_SLOT_BASE: u32 = 100;

/// One tail row produced by `BrowsersTailPlugin` inside `Scope::BrowserTabs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabTailEntry {
    /// Browser bundle id (`com.apple.Safari`, ...).
    pub app: String,
    /// Consent/read state that generated this row.
    pub state: BrowserTabsState,
    /// Localized/user-facing row title.
    pub title: String,
    /// Symbol key for the row (`browsers.loading`, `browsers.allow`, `browsers.denied`).
    pub icon_key: &'static str,
    /// Tail row stable id (`tabs/...`).
    pub stable_id: String,
    /// True when Primary triggers an allow or `app_actions` command.
    pub actionable: bool,
}

pub(crate) const ACCESS_ACTIONS: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    "Open File Access Settings",
    "Open File Access Settings",
))];
const TAB_ALLOW_ACTIONS: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    "Allow Access",
    "Allow Access",
))];
const TAB_APP_ACTIONS: [ActionSpec; 1] = [ActionSpec::Fixed(RowAction::activate(
    Pick::Primary,
    ENTER,
    "Open App Actions",
    "Open App Actions",
))];

/// Tail plugin for `Scope::BrowserHistory`, `Scope::Bookmarks`, and `Scope::BrowserTabs`.
///
/// Never learns (`learns() = false`), never a shortcut target, and refuses unsupported picks.
pub struct BrowsersTailPlugin {
    flag_enabled: bool,
    tabs_flag_enabled: bool,
    setting_enabled: Arc<AtomicBool>,
    flags: Arc<BrowsersTailFlags>,
}

impl BrowsersTailPlugin {
    /// Creates the browsers tail plugin sharing state flags with history, bookmarks, and tabs.
    #[must_use]
    pub fn new(
        flag_enabled: bool,
        tabs_flag_enabled: bool,
        setting_enabled: Arc<AtomicBool>,
        flags: Arc<BrowsersTailFlags>,
    ) -> Self {
        Self {
            flag_enabled,
            tabs_flag_enabled,
            setting_enabled,
            flags,
        }
    }
}

struct BrowsersTailView {
    scope: Scope,
    loading: bool,
    safari_blocked: bool,
    tab_rows: Arc<Vec<TabTailEntry>>,
}

impl PluginView for BrowsersTailView {
    fn search<'v>(&'v self, _q: &mut Query<'_>, out: &mut Sink<'v>) {
        if self.scope == Scope::BrowserTabs {
            for (idx, _) in self.tab_rows.iter().enumerate() {
                if let Ok(offset) = u32::try_from(idx) {
                    out.push(Hit {
                        plugin: PluginId::BROWSERS_TAIL,
                        slot: TAB_TAIL_SLOT_BASE + offset,
                        key_index: NO_KEY,
                        key: "",
                        tier: Tier::Exact,
                        score: 200_u16.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX)),
                        title_len: 0,
                        pick: f64::NEG_INFINITY,
                        frecency: f64::NEG_INFINITY,
                        exactness: 0,
                    });
                }
            }
            return;
        }
        if self.loading {
            let slot = match self.scope {
                Scope::Bookmarks => LOADING_BOOKMARKS_SLOT,
                _ => LOADING_HISTORY_SLOT,
            };
            out.push(Hit {
                plugin: PluginId::BROWSERS_TAIL,
                slot,
                key_index: NO_KEY,
                key: "",
                tier: Tier::Exact,
                score: 100,
                title_len: 0,
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
            return;
        }
        if self.safari_blocked {
            out.push(Hit {
                plugin: PluginId::BROWSERS_TAIL,
                slot: SAFARI_ACCESS_SLOT,
                key_index: NO_KEY,
                key: "",
                tier: Tier::Exact,
                score: 50,
                title_len: 0,
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        match hit.slot {
            LOADING_HISTORY_SLOT => Some(Row {
                kind: RecordKind::Command,
                title: "Reading browser history\u{2026}",
                subtitle: "",
                icon_key: "browsers.loading",
                accessory: "",
                stable_id: LOADING_HISTORY_ID,
                title_is_key: false,
                arg: "",
            }),
            LOADING_BOOKMARKS_SLOT => Some(Row {
                kind: RecordKind::Command,
                title: "Reading bookmarks\u{2026}",
                subtitle: "",
                icon_key: "browsers.loading",
                accessory: "",
                stable_id: LOADING_BOOKMARKS_ID,
                title_is_key: false,
                arg: "",
            }),
            SAFARI_ACCESS_SLOT => Some(Row {
                kind: RecordKind::Command,
                title: "Flash may not read Safari's history and bookmarks",
                subtitle: "",
                icon_key: "browsers.access",
                accessory: "",
                stable_id: SAFARI_ACCESS_ID,
                title_is_key: false,
                arg: "",
            }),
            slot if slot >= TAB_TAIL_SLOT_BASE => {
                let entry = self.tab_rows.get((slot - TAB_TAIL_SLOT_BASE) as usize)?;
                Some(Row {
                    kind: RecordKind::Command,
                    title: &entry.title,
                    subtitle: "",
                    icon_key: entry.icon_key,
                    accessory: "",
                    stable_id: &entry.stable_id,
                    title_is_key: false,
                    arg: "",
                })
            }
            _ => None,
        }
    }
}

impl Plugin for BrowsersTailPlugin {
    fn id(&self) -> u16 {
        PluginId::BROWSERS_TAIL
    }

    fn name(&self) -> &'static str {
        "browsers_tail"
    }

    fn scope(&self) -> Scope {
        Scope::BrowserHistory
    }

    fn answers_in(&self, scope: Scope) -> bool {
        matches!(
            scope,
            Scope::BrowserHistory | Scope::Bookmarks | Scope::BrowserTabs
        )
    }

    fn tail(&self) -> bool {
        true
    }

    fn learns(&self) -> bool {
        false
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        match scope {
            Scope::BrowserHistory | Scope::Bookmarks => {
                self.flag_enabled && self.setting_enabled.load(Ordering::Acquire)
            }
            Scope::BrowserTabs => self.tabs_flag_enabled,
            _ => false,
        }
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.view_in(Scope::BrowserHistory, "", 0, "", 0)
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        _tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        if scope == Scope::BrowserTabs {
            let tab_rows = if self.tabs_flag_enabled {
                self.flags.tab_rows.load_full()
            } else {
                Arc::new(Vec::new())
            };
            return Arc::new(BrowsersTailView {
                scope,
                loading: false,
                safari_blocked: false,
                tab_rows,
            });
        }
        let enabled = self.flag_enabled && self.setting_enabled.load(Ordering::Acquire);
        let loading = enabled
            && match scope {
                Scope::BrowserHistory => self.flags.history_loading.load(Ordering::Acquire),
                Scope::Bookmarks => self.flags.bookmarks_loading.load(Ordering::Acquire),
                _ => false,
            };
        let safari_blocked = enabled
            && cfg!(target_os = "macos")
            && self.flags.safari_blocked.load(Ordering::Acquire);
        Arc::new(BrowsersTailView {
            scope,
            loading,
            safari_blocked,
            tab_rows: Arc::new(Vec::new()),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if let Some(entry) = self
            .tabs_flag_enabled
            .then(|| self.flags.tab_rows.load())
            .and_then(|rows| rows.iter().find(|r| r.stable_id == stable_id).cloned())
        {
            if !entry.actionable {
                return Err(Error::NotFound {
                    what: "browser_tail",
                });
            }
            if pick != Pick::Primary {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            return match entry.state {
                BrowserTabsState::NotAsked => {
                    Ok(Action::BrowserTab(format!("allow\n{}", entry.app)))
                }
                BrowserTabsState::Denied
                | BrowserTabsState::NoAnswer
                | BrowserTabsState::Failed => Ok(Action::FlashCommand("app_actions".to_owned())),
                BrowserTabsState::Listed | BrowserTabsState::Reading => Err(Error::NotFound {
                    what: "browser_tail",
                }),
            };
        }
        if !self.flag_enabled || !self.setting_enabled.load(Ordering::Acquire) {
            return Err(Error::NotFound {
                what: "browser_tail",
            });
        }
        if stable_id == SAFARI_ACCESS_ID
            && pick == Pick::Primary
            && self.flags.safari_blocked.load(Ordering::Acquire)
        {
            return Ok(Action::FlashCommand("files_access".to_owned()));
        }
        Err(Error::NotFound {
            what: "browser_tail",
        })
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == SAFARI_ACCESS_ID {
            out.extend(&ACCESS_ACTIONS);
        } else if stable_id.starts_with("tabs/not_asked/") {
            out.extend(&TAB_ALLOW_ACTIONS);
        } else if stable_id.starts_with("tabs/denied/")
            || stable_id.starts_with("tabs/no_answer/")
            || stable_id.starts_with("tabs/failed/")
        {
            out.extend(&TAB_APP_ACTIONS);
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(&ACCESS_ACTIONS, out);
    }
}
