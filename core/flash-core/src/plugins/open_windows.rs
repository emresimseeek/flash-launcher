//! Open windows of running apps, held in RAM only while the Switch Windows scope is open.
//! The app feeds a snapshot at scope entry and sends an empty list when the scope closes.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, fold_into, search_keys};

use crate::abi::{
    MAX_APP_STRING_BYTES, OPEN_WINDOW_FLAG_APP_HIDDEN, OPEN_WINDOW_FLAG_CAN_CLOSE,
    OPEN_WINDOW_FLAG_CAN_FULL_SCREEN, OPEN_WINDOW_FLAG_CAN_MAXIMIZE, OPEN_WINDOW_FLAG_FULL_SCREEN,
    OPEN_WINDOW_FLAG_MINIMIZED, OPEN_WINDOW_FLAGS_MASK, Pick, PluginId, RecordKind, Scope,
};
#[cfg(any(not(target_os = "linux"), test))]
use crate::abi::{OPEN_WINDOW_FLAG_CAN_HIDE_APP, OPEN_WINDOW_FLAG_CAN_MINIMIZE};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::row_actions::{
    ActionsOut, ENTER, RowAction, RowActionKind, RowPlace, SHORTCUT_MOD_CONTROL,
    SHORTCUT_MOD_SHIFT, Shortcut, ShortcutKey, shortcuts_of_actions,
};

/// Most open window records accepted in one feed: bounds one snapshot copy well above a heavy
/// desktop session.
pub const MAX_OPEN_WINDOWS: usize = 512;
/// Longest opaque window token in ASCII bytes: keeps item keys short and free of private titles.
pub const MAX_WINDOW_TOKEN: usize = 32;
/// Longest title routed through the fuzzy matcher; longer titles are matched by plain substring so
/// frizbee's greedy path never allocates per matched item.
const MAX_FUZZY_TITLE_BYTES: usize = 1024;
const CHUNK_CHECK: usize = 128;

const SWITCH_TO_WINDOW: RowAction =
    RowAction::activate(Pick::Primary, ENTER, "Switch to Window", "Switch to Window");

#[cfg(any(not(target_os = "linux"), test))]
const MAC_MINIMIZE: RowAction = RowAction::other(
    RowActionKind::MinimizeWindow,
    Some(Shortcut::primary(ShortcutKey::Letter(b'M'), 0)),
    "Minimize Window",
);
const MAC_ENTER_FULL_SCREEN: RowAction = RowAction::other(
    RowActionKind::FullScreenWindow,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'F'),
        SHORTCUT_MOD_CONTROL,
    )),
    "Enter Full Screen",
);
const MAC_EXIT_FULL_SCREEN: RowAction = RowAction::other(
    RowActionKind::FullScreenWindow,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'F'),
        SHORTCUT_MOD_CONTROL,
    )),
    "Exit Full Screen",
);
const MAC_CLOSE: RowAction = RowAction::other(
    RowActionKind::CloseWindow,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'W'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Close Window",
);
// Window rows exist only while their app is running and the core already gates this entry on
// CAN_HIDE_APP, so WHILE_RUNNING is intentionally omitted.
#[cfg(any(not(target_os = "linux"), test))]
const MAC_HIDE_APP: RowAction = RowAction::other(
    RowActionKind::HideApp,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'H'),
        SHORTCUT_MOD_CONTROL,
    )),
    "Hide Application",
);

#[cfg(any(not(target_os = "linux"), test))]
const WIN_MINIMIZE: RowAction = RowAction::other(
    RowActionKind::MinimizeWindow,
    Some(Shortcut::primary(ShortcutKey::Letter(b'M'), 0)),
    "Minimize Window",
);
const WIN_MAXIMIZE: RowAction = RowAction::other(
    RowActionKind::MaximizeWindow,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'M'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Maximize Window",
);
#[cfg(any(not(target_os = "linux"), test))]
const WIN_CLOSE: RowAction = RowAction::other(
    RowActionKind::CloseWindow,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'W'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Close Window",
);

#[cfg(all(not(target_os = "windows"), not(target_os = "linux")))]
const RESERVED_ACTIONS: [RowAction; 5] = [
    SWITCH_TO_WINDOW,
    MAC_MINIMIZE,
    MAC_ENTER_FULL_SCREEN,
    MAC_CLOSE,
    MAC_HIDE_APP,
];
#[cfg(target_os = "linux")]
const RESERVED_ACTIONS: [RowAction; 4] = [
    SWITCH_TO_WINDOW,
    MAC_ENTER_FULL_SCREEN,
    WIN_MAXIMIZE,
    MAC_CLOSE,
];
#[cfg(target_os = "windows")]
const RESERVED_ACTIONS: [RowAction; 4] = [SWITCH_TO_WINDOW, WIN_MINIMIZE, WIN_MAXIMIZE, WIN_CLOSE];

/// One open window fed by the app in browse order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenWindowRecord {
    /// Opaque app-assigned handle, 1 to [`MAX_WINDOW_TOKEN`] bytes of `[a-z0-9.]`.
    pub token: String,
    /// Window title; may be empty, in which case the row displays `app_name`.
    pub title: String,
    /// Owning application's display name; non-empty.
    pub app_name: String,
    /// Owning application's icon key (bundle id on macOS); may be empty.
    pub icon_key: String,
    /// `OPEN_WINDOW_FLAG_*` bitmask describing window state and supported actions.
    pub flags: u32,
}

/// Formats a window row's subtitle from its app name and state flags.
#[must_use]
pub fn format_window_subtitle(app_name: &str, flags: u32) -> String {
    if flags & OPEN_WINDOW_FLAG_MINIMIZED != 0 {
        format!("{app_name} \u{00b7} Minimized")
    } else if flags & OPEN_WINDOW_FLAG_APP_HIDDEN != 0 {
        format!("{app_name} \u{00b7} Hidden")
    } else {
        app_name.to_owned()
    }
}

/// Validates an open windows feed before replacing the active view.
pub fn validate_open_windows(records: &[OpenWindowRecord]) -> Result<(), Error> {
    if records.len() > MAX_OPEN_WINDOWS {
        return Err(Error::InvalidArgument {
            what: "too many open window records",
        });
    }
    let mut seen = HashSet::with_capacity(records.len());
    for rec in records {
        if rec.token.is_empty()
            || rec.token.len() > MAX_WINDOW_TOKEN
            || !rec
                .token
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.')
        {
            return Err(Error::InvalidArgument {
                what: "invalid window token",
            });
        }
        if !seen.insert(rec.token.as_str()) {
            return Err(Error::InvalidArgument {
                what: "duplicate window token",
            });
        }
        if rec.title.len() > MAX_APP_STRING_BYTES {
            return Err(Error::InvalidArgument {
                what: "window title too long",
            });
        }
        if rec.app_name.is_empty() || rec.app_name.len() > MAX_APP_STRING_BYTES {
            return Err(Error::InvalidArgument {
                what: "window app name empty or too long",
            });
        }
        if rec.icon_key.len() > MAX_APP_STRING_BYTES {
            return Err(Error::InvalidArgument {
                what: "window icon key too long",
            });
        }
        if rec.flags & !OPEN_WINDOW_FLAGS_MASK != 0 {
            return Err(Error::InvalidArgument {
                what: "unknown open window flag bit",
            });
        }
    }
    Ok(())
}

/// Emits the Linux/Hyprland row actions for one window's `flags`.
/// Omits Minimize and Hide App because Hyprland has no honest minimize or macOS app-hide state.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn push_linux_window_actions(flags: u32, out: &mut ActionsOut) {
    out.push(SWITCH_TO_WINDOW);
    let can_full_screen = flags & OPEN_WINDOW_FLAG_CAN_FULL_SCREEN != 0;
    let full_screen = flags & OPEN_WINDOW_FLAG_FULL_SCREEN != 0;
    if can_full_screen {
        out.push(if full_screen {
            MAC_EXIT_FULL_SCREEN
        } else {
            MAC_ENTER_FULL_SCREEN
        });
    }
    if flags & OPEN_WINDOW_FLAG_CAN_MAXIMIZE != 0 {
        out.push(WIN_MAXIMIZE);
    }
    if flags & OPEN_WINDOW_FLAG_CAN_CLOSE != 0 {
        out.push(MAC_CLOSE);
    }
}

/// Emits the row actions for one window's `flags` using either the macOS or Windows table.
#[cfg(any(not(target_os = "linux"), test))]
pub(crate) fn push_window_actions(flags: u32, is_windows: bool, out: &mut ActionsOut) {
    out.push(SWITCH_TO_WINDOW);
    let minimized = flags & OPEN_WINDOW_FLAG_MINIMIZED != 0;
    let can_minimize = flags & OPEN_WINDOW_FLAG_CAN_MINIMIZE != 0;
    let can_close = flags & OPEN_WINDOW_FLAG_CAN_CLOSE != 0;
    if is_windows {
        if can_minimize && !minimized {
            out.push(WIN_MINIMIZE);
        }
        if flags & OPEN_WINDOW_FLAG_CAN_MAXIMIZE != 0 {
            out.push(WIN_MAXIMIZE);
        }
        if can_close {
            out.push(WIN_CLOSE);
        }
        return;
    }
    if can_minimize && !minimized {
        out.push(MAC_MINIMIZE);
    }
    let can_full_screen = flags & OPEN_WINDOW_FLAG_CAN_FULL_SCREEN != 0;
    let full_screen = flags & OPEN_WINDOW_FLAG_FULL_SCREEN != 0;
    if can_full_screen && full_screen {
        out.push(MAC_EXIT_FULL_SCREEN);
    } else if can_full_screen && !minimized {
        out.push(MAC_ENTER_FULL_SCREEN);
    }
    if can_close {
        out.push(MAC_CLOSE);
    }
    let can_hide = flags & OPEN_WINDOW_FLAG_CAN_HIDE_APP != 0;
    let app_hidden = flags & OPEN_WINDOW_FLAG_APP_HIDDEN != 0;
    if can_hide && !app_hidden {
        out.push(MAC_HIDE_APP);
    }
}

#[derive(Debug)]
struct WindowEntry {
    token: String,
    title: String,
    subtitle: String,
    icon_key: String,
    flags: u32,
}

#[derive(Debug)]
struct LongTitleEntry {
    slot: u32,
    folded_title: Box<str>,
    folded_app: Box<str>,
}

#[derive(Debug, Default)]
struct OpenWindowsView {
    raw: Vec<OpenWindowRecord>,
    entries: Vec<WindowEntry>,
    keys: KeySet,
    long_titles: Vec<LongTitleEntry>,
    by_id: HashMap<Box<str>, u32>,
}

impl OpenWindowsView {
    fn build(records: Vec<OpenWindowRecord>) -> OpenWindowsView {
        let mut builder = KeySet::builder();
        let mut entries = Vec::with_capacity(records.len());
        let mut long_titles = Vec::new();
        let mut by_id = HashMap::with_capacity(records.len());
        let mut fold_buf = String::new();
        for (slot, rec) in (0_u32..).zip(&records) {
            let display_title = if rec.title.is_empty() {
                rec.app_name.as_str()
            } else {
                rec.title.as_str()
            };
            if display_title.len() > MAX_FUZZY_TITLE_BYTES {
                builder.push_item("", &[]);
                fold_into(display_title, &mut fold_buf);
                let folded_title = fold_buf.clone().into_boxed_str();
                fold_into(&rec.app_name, &mut fold_buf);
                let folded_app = fold_buf.clone().into_boxed_str();
                long_titles.push(LongTitleEntry {
                    slot,
                    folded_title,
                    folded_app,
                });
            } else if rec.title.is_empty() {
                builder.push_item(display_title, &[]);
            } else {
                builder.push_item(display_title, &[rec.app_name.as_str()]);
            }
            let subtitle = format_window_subtitle(&rec.app_name, rec.flags);
            by_id.insert(rec.token.clone().into_boxed_str(), slot);
            entries.push(WindowEntry {
                token: rec.token.clone(),
                title: display_title.to_owned(),
                subtitle,
                icon_key: rec.icon_key.clone(),
                flags: rec.flags,
            });
        }
        OpenWindowsView {
            raw: records,
            entries,
            keys: builder.build(),
            long_titles,
            by_id,
        }
    }
}

fn contains_all_words(haystack: &str, query_folded: &str) -> bool {
    query_folded
        .split_whitespace()
        .all(|word| haystack.contains(word))
}

impl PluginView for OpenWindowsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if q.folded.is_empty() {
            let cap = out.capacity();
            for (slot, _entry) in (0_u32..).zip(&self.entries).take(cap) {
                if (slot as usize).is_multiple_of(CHUNK_CHECK) && out.cancelled() {
                    return;
                }
                out.push(Hit {
                    plugin: PluginId::OPEN_WINDOWS,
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
        search_keys(&self.keys, PluginId::OPEN_WINDOWS, q, out);
        for item in &self.long_titles {
            if out.cancelled() {
                return;
            }
            if contains_all_words(&item.folded_title, q.folded.text()) {
                out.push(Hit {
                    plugin: PluginId::OPEN_WINDOWS,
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
            } else if contains_all_words(&item.folded_app, q.folded.text()) {
                out.push(Hit {
                    plugin: PluginId::OPEN_WINDOWS,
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
            kind: RecordKind::Window,
            title: &entry.title,
            subtitle: &entry.subtitle,
            icon_key: &entry.icon_key,
            accessory: "",
            stable_id: &entry.token,
            title_is_key: hit.key_index == self.keys.title_key(hit.slot),
            arg: &entry.token,
        })
    }
}

/// Open windows plugin answering in [`Scope::OpenWindows`].
pub struct OpenWindowsPlugin {
    enabled: bool,
    current: ArcSwap<OpenWindowsView>,
    write: Mutex<()>,
}

impl OpenWindowsPlugin {
    /// Creates an empty open-windows plugin.
    #[must_use]
    pub fn new(enabled: bool) -> OpenWindowsPlugin {
        OpenWindowsPlugin {
            enabled,
            current: ArcSwap::from_pointee(OpenWindowsView::default()),
            write: Mutex::new(()),
        }
    }

    /// Replaces the current list; returns `true` when the list changed (including emptying a
    /// non-empty list) and `false` when nothing changed.
    pub fn set(&self, records: Vec<OpenWindowRecord>) -> Result<bool, Error> {
        validate_open_windows(&records)?;
        let _guard = crate::sync::lock(&self.write);
        if self.current.load().raw == records {
            return Ok(false);
        }
        let view = if records.is_empty() {
            OpenWindowsView::default()
        } else {
            OpenWindowsView::build(records)
        };
        self.current.store(Arc::new(view));
        Ok(true)
    }
}

impl Plugin for OpenWindowsPlugin {
    fn id(&self) -> u16 {
        PluginId::OPEN_WINDOWS
    }

    fn name(&self) -> &'static str {
        "open_windows"
    }

    fn scope(&self) -> Scope {
        Scope::OpenWindows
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
                what: "that window is no longer in the list",
            });
        }
        match pick {
            Pick::Primary => Ok(Action::FocusWindow(stable_id.to_owned())),
            _ => Err(Error::InvalidArgument {
                what: "unsupported pick for window row",
            }),
        }
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let view = self.current.load();
        let flags = view
            .by_id
            .get(stable_id)
            .and_then(|&slot| view.entries.get(slot as usize))
            .map_or(0, |entry| entry.flags);
        #[cfg(target_os = "linux")]
        push_linux_window_actions(flags, out);
        #[cfg(not(target_os = "linux"))]
        push_window_actions(flags, cfg!(target_os = "windows"), out);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        if self.enabled {
            shortcuts_of_actions(&RESERVED_ACTIONS, out);
        }
    }
}
