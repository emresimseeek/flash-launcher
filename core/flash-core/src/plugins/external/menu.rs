//! Menu-bar / tray snapshot ring, `menu.json` disk persistence, menu block builder, and
//! activation mapping for external plugins.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flash_plugin_protocol::menu::{
    CheckedMenuBar, CheckedMenuItem, MenuAction, decode_menu_bar_for,
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::abi::{
    MenuItemKind, PLUGIN_MENU_ITEM_FLAG_CHECKED, PLUGIN_MENU_ITEM_FLAG_DISABLED, PluginMenuItem,
    PluginState,
};
use crate::action::Action;
use crate::error::Error;
use crate::row_actions::ShortcutOs;
use crate::sync::lock;

/// Snapshots kept in memory per plugin so a click on a menu opened just before a refresh still
/// resolves.
pub const MENU_SNAPSHOTS_KEPT: usize = 2;

/// Maximum serialized bytes of `menu.json`; larger menus stay in RAM only.
pub const MENU_SNAPSHOT_BYTES: usize = 64 * 1024;

/// Minimum gap between user-open refreshes per plugin.
pub const MENU_OPEN_REFRESH_GAP: Duration = Duration::from_secs(10);

/// Per-OS tail labels appended to every plugin menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TailWords {
    /// "Refresh".
    pub refresh: &'static str,
    /// "Hide from Menu Bar" (macOS) or "Hide from Tray" (Windows).
    pub hide: &'static str,
}

/// Tail words for macOS.
pub const MAC_TAIL_WORDS: TailWords = TailWords {
    refresh: "Refresh",
    hide: "Hide from Menu Bar",
};

/// Tail words for Windows.
pub const WINDOWS_TAIL_WORDS: TailWords = TailWords {
    refresh: "Refresh",
    hide: "Hide from Tray",
};

/// Tail words for the current OS.
#[must_use]
pub const fn tail_words_for(os: ShortcutOs) -> TailWords {
    match os {
        ShortcutOs::Mac => MAC_TAIL_WORDS,
        ShortcutOs::Windows => WINDOWS_TAIL_WORDS,
    }
}

/// What activating a menu record resolves to.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuActivation {
    /// Return a core action directly to the app.
    Action(Action),
    /// Open this plugin's scope with a pre-filled query string (always prefixed with this plugin's
    /// own id so a plugin can never target another plugin's scope).
    SetQuery(String),
    /// Dispatch a `run` action to the plugin host and return `ActionKind::Pending`.
    Run {
        /// Action identifier.
        id: String,
        /// Optional JSON payload.
        data: Option<serde_json::Value>,
    },
    /// User clicked the tail "Refresh" item.
    Refresh,
    /// User clicked the tail "Hide from Menu Bar" / "Hide from Tray" item.
    Hide,
}

#[derive(Clone)]
struct MenuSnapshot {
    number: u32,
    menu: Arc<CheckedMenuBar>,
    actions: Vec<Option<MenuActivation>>,
}

#[derive(Default)]
struct PluginMenuSlot {
    next_snapshot: u32,
    ring: VecDeque<MenuSnapshot>,
    last_open_refresh: Option<Duration>,
}

/// Persisted `menu.json` envelope stored under `<data>/plugins/state/<id_>/menu.json`.
#[derive(Serialize, Deserialize)]
struct StoredMenu {
    answered_ms: u64,
    #[serde(flatten)]
    menu: CheckedMenuBar,
}

/// Owns the per-plugin menu snapshot ring and open-refresh throttle.
#[derive(Default)]
pub struct PluginMenus {
    slots: Mutex<HashMap<String, PluginMenuSlot>>,
}

impl PluginMenus {
    /// Creates an empty menu store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a newly received menu snapshot in the ring and persists it to disk (if <= 64 KiB).
    /// Returns the assigned snapshot number.
    pub fn record(
        &self,
        plugin_id: &str,
        menu: &Arc<CheckedMenuBar>,
        data_root: &Path,
        answered_ms: u64,
        is_box: bool,
    ) -> u32 {
        let number = self.push_snapshot(plugin_id, Arc::clone(menu), is_box);
        write_stored_menu(data_root, plugin_id, menu, answered_ms);
        number
    }

    /// Restores a plugin's last persisted `menu.json` into snapshot 1 without spawning the plugin.
    /// Returns true if a valid menu was restored.
    pub fn restore_from_disk(&self, plugin_id: &str, data_root: &Path, is_box: bool) -> bool {
        let Some(checked) = read_stored_menu(data_root, plugin_id, is_box) else {
            return false;
        };
        let mut slots = lock(&self.slots);
        let slot = slots.entry(plugin_id.to_owned()).or_default();
        if !slot.ring.is_empty() {
            return true;
        }
        let number = slot.next_snapshot.saturating_add(1);
        slot.next_snapshot = number;
        let menu = Arc::new(checked);
        let actions = collect_activations(&menu, is_box);
        slot.ring.push_back(MenuSnapshot {
            number,
            menu,
            actions,
        });
        true
    }

    /// Clears a plugin's in-memory snapshots and deletes its persisted `menu.json`.
    pub fn clear_plugin(&self, plugin_id: &str, data_root: &Path) {
        lock(&self.slots).remove(plugin_id);
        delete_stored_menu(data_root, plugin_id);
    }

    /// Returns true if `plugin_id` currently has a stored snapshot in memory.
    #[must_use]
    pub fn has_snapshot(&self, plugin_id: &str) -> bool {
        lock(&self.slots)
            .get(plugin_id)
            .is_some_and(|s| !s.ring.is_empty())
    }

    /// Returns a compact `(head_title, detail)` summary from the newest non-hidden menu snapshot
    /// for `plugin_id`, used by Root Search plugin widget slots.
    #[must_use]
    pub fn latest_summary(&self, plugin_id: &str) -> Option<(String, String)> {
        let latest = lock(&self.slots)
            .get(plugin_id)
            .and_then(|s| s.ring.back().cloned())?;
        if latest.menu.hidden {
            return None;
        }
        let head = latest.menu.title.trim().to_owned();
        let detail = if latest.menu.tooltip.trim().is_empty() {
            latest
                .menu
                .items
                .iter()
                .find_map(|item| match item {
                    CheckedMenuItem::Item { title, .. } if !title.trim().is_empty() => {
                        Some(title.trim().to_owned())
                    }
                    _ => None,
                })
                .unwrap_or_default()
        } else {
            latest.menu.tooltip.trim().to_owned()
        };
        if head.is_empty() && detail.is_empty() {
            return None;
        }
        Some((head, detail))
    }

    /// Checks and records the 10-second open-refresh throttle; returns true if a refresh should
    /// be requested now.
    pub fn allow_open_refresh(&self, plugin_id: &str, now: Duration) -> bool {
        let mut slots = lock(&self.slots);
        let slot = slots.entry(plugin_id.to_owned()).or_default();
        if let Some(prev) = slot.last_open_refresh
            && now.saturating_sub(prev) < MENU_OPEN_REFRESH_GAP
        {
            return false;
        }
        slot.last_open_refresh = Some(now);
        true
    }

    /// Builds the flat `PluginMenuItem` records for `flash_plugin_menu`.
    /// Returns an empty vector when the item is hidden or the plugin is Off.
    #[must_use]
    pub fn build_records(
        &self,
        plugin_id: &str,
        plugin_name: &str,
        state: PluginState,
        state_words: &str,
        template_icon_path: &str,
        os: ShortcutOs,
    ) -> Vec<PluginMenuItem> {
        if state == PluginState::Off {
            return Vec::new();
        }
        let latest = lock(&self.slots)
            .get(plugin_id)
            .and_then(|s| s.ring.back().cloned());

        if state == PluginState::Ready
            && let Some(snap) = &latest
            && snap.menu.hidden
        {
            return Vec::new();
        }

        let snapshot_no = latest.as_ref().map_or(0, |s| s.number);
        let mut out = Vec::new();

        // Record 0: Head.
        let (head_title, head_tooltip) = if state == PluginState::Ready {
            match &latest {
                Some(snap) => (snap.menu.title.clone(), snap.menu.tooltip.clone()),
                None => (String::new(), plugin_name.to_owned()),
            }
        } else {
            (String::new(), plugin_name.to_owned())
        };
        out.push(PluginMenuItem {
            kind: MenuItemKind::Head,
            depth: 0,
            flags: 0,
            snapshot: snapshot_no,
            title: head_title,
            subtitle: head_tooltip,
            icon_path: template_icon_path.to_owned(),
        });

        // Plugin items, or one disabled status line when not ready / still loading.
        if state != PluginState::Ready {
            out.push(PluginMenuItem {
                kind: MenuItemKind::Item,
                depth: 0,
                flags: PLUGIN_MENU_ITEM_FLAG_DISABLED,
                snapshot: snapshot_no,
                title: state_words.to_owned(),
                subtitle: String::new(),
                icon_path: String::new(),
            });
        } else if let Some(snap) = &latest {
            push_checked_items(&snap.menu.items, 0, snapshot_no, &mut out);
        } else {
            out.push(PluginMenuItem {
                kind: MenuItemKind::Item,
                depth: 0,
                flags: PLUGIN_MENU_ITEM_FLAG_DISABLED,
                snapshot: snapshot_no,
                title: "Loading\u{2026}".to_owned(),
                subtitle: String::new(),
                icon_path: String::new(),
            });
        }

        // Flash's tail: separator, Open <name>, Refresh, Hide from Menu Bar / Tray.
        let tail = tail_words_for(os);
        out.push(PluginMenuItem {
            kind: MenuItemKind::Separator,
            depth: 0,
            flags: 0,
            snapshot: snapshot_no,
            title: String::new(),
            subtitle: String::new(),
            icon_path: String::new(),
        });
        out.push(PluginMenuItem {
            kind: MenuItemKind::Item,
            depth: 0,
            flags: 0,
            snapshot: snapshot_no,
            title: format!("Open {plugin_name}"),
            subtitle: String::new(),
            icon_path: String::new(),
        });
        out.push(PluginMenuItem {
            kind: MenuItemKind::Item,
            depth: 0,
            flags: 0,
            snapshot: snapshot_no,
            title: tail.refresh.to_owned(),
            subtitle: String::new(),
            icon_path: String::new(),
        });
        out.push(PluginMenuItem {
            kind: MenuItemKind::Item,
            depth: 0,
            flags: 0,
            snapshot: snapshot_no,
            title: tail.hide.to_owned(),
            subtitle: String::new(),
            icon_path: String::new(),
        });

        out
    }

    /// Resolves a click on `(snapshot, index)` for `plugin_id`.
    pub fn resolve_activation(
        &self,
        plugin_id: &str,
        state: PluginState,
        snapshot: u32,
        index: u32,
    ) -> Result<MenuActivation, Error> {
        let idx = index as usize;
        if idx == 0 {
            return Err(Error::InvalidArgument {
                what: "menu head record cannot be activated",
            });
        }

        let (plugin_item_count, snap_actions) = if state != PluginState::Ready {
            if snapshot != 0
                && !lock(&self.slots)
                    .get(plugin_id)
                    .is_some_and(|s| s.ring.iter().any(|r| r.number == snapshot))
            {
                return Err(Error::NotFound {
                    what: "plugin menu snapshot",
                });
            }
            (1usize, None)
        } else if snapshot == 0 {
            // Loading placeholder (before first snapshot arrives).
            (1usize, None)
        } else {
            let found = lock(&self.slots)
                .get(plugin_id)
                .and_then(|s| s.ring.iter().find(|r| r.number == snapshot).cloned());
            let Some(snap) = found else {
                return Err(Error::NotFound {
                    what: "plugin menu snapshot",
                });
            };
            (snap.actions.len(), Some(snap.actions))
        };

        // Tail layout after Head (0) and plugin items (1..=plugin_item_count):
        //   plugin_item_count + 1: Separator
        //   plugin_item_count + 2: Open <name>
        //   plugin_item_count + 3: Refresh
        //   plugin_item_count + 4: Hide
        let sep_idx = plugin_item_count + 1;
        if idx == sep_idx {
            return Err(Error::InvalidArgument {
                what: "separator cannot be activated",
            });
        }
        if idx == sep_idx + 1 {
            return Ok(MenuActivation::Action(Action::OpenPlugin(format!(
                "{plugin_id}\n"
            ))));
        }
        if idx == sep_idx + 2 {
            return Ok(MenuActivation::Refresh);
        }
        if idx == sep_idx + 3 {
            return Ok(MenuActivation::Hide);
        }
        if idx > sep_idx + 3 {
            return Err(Error::InvalidArgument {
                what: "menu item index out of range",
            });
        }

        let item_offset = idx - 1;
        match snap_actions.and_then(|actions| actions.get(item_offset).cloned().flatten()) {
            Some(act) => Ok(act),
            None => Err(Error::InvalidArgument {
                what: "menu item is disabled or non-interactive",
            }),
        }
    }

    fn push_snapshot(&self, plugin_id: &str, menu: Arc<CheckedMenuBar>, is_box: bool) -> u32 {
        let mut slots = lock(&self.slots);
        let slot = slots.entry(plugin_id.to_owned()).or_default();
        let number = slot.next_snapshot.saturating_add(1);
        slot.next_snapshot = number;
        let actions = collect_activations(&menu, is_box);
        slot.ring.push_back(MenuSnapshot {
            number,
            menu,
            actions,
        });
        while slot.ring.len() > MENU_SNAPSHOTS_KEPT {
            slot.ring.pop_front();
        }
        number
    }
}

fn push_checked_items(
    items: &[CheckedMenuItem],
    depth: u32,
    snapshot: u32,
    out: &mut Vec<PluginMenuItem>,
) {
    for item in items {
        match item {
            CheckedMenuItem::Item {
                title,
                subtitle,
                checked,
                disabled,
                action,
            } => {
                let mut flags = 0u32;
                if *disabled || action.is_none() {
                    flags |= PLUGIN_MENU_ITEM_FLAG_DISABLED;
                }
                if *checked {
                    flags |= PLUGIN_MENU_ITEM_FLAG_CHECKED;
                }
                out.push(PluginMenuItem {
                    kind: MenuItemKind::Item,
                    depth,
                    flags,
                    snapshot,
                    title: title.clone(),
                    subtitle: subtitle.clone().unwrap_or_default(),
                    icon_path: String::new(),
                });
            }
            CheckedMenuItem::Section { title } => {
                out.push(PluginMenuItem {
                    kind: MenuItemKind::Section,
                    depth,
                    flags: PLUGIN_MENU_ITEM_FLAG_DISABLED,
                    snapshot,
                    title: title.clone(),
                    subtitle: String::new(),
                    icon_path: String::new(),
                });
            }
            CheckedMenuItem::Separator => {
                out.push(PluginMenuItem {
                    kind: MenuItemKind::Separator,
                    depth,
                    flags: 0,
                    snapshot,
                    title: String::new(),
                    subtitle: String::new(),
                    icon_path: String::new(),
                });
            }
            CheckedMenuItem::Submenu { title, items } => {
                out.push(PluginMenuItem {
                    kind: MenuItemKind::Submenu,
                    depth,
                    flags: 0,
                    snapshot,
                    title: title.clone(),
                    subtitle: String::new(),
                    icon_path: String::new(),
                });
                push_checked_items(items, 1, snapshot, out);
            }
        }
    }
}

fn collect_activations(menu: &CheckedMenuBar, is_box: bool) -> Vec<Option<MenuActivation>> {
    let mut out = Vec::new();
    collect_item_activations(&menu.items, is_box, &mut out);
    out
}

fn collect_item_activations(
    items: &[CheckedMenuItem],
    is_box: bool,
    out: &mut Vec<Option<MenuActivation>>,
) {
    for item in items {
        match item {
            CheckedMenuItem::Item {
                disabled, action, ..
            } => {
                if *disabled {
                    out.push(None);
                } else {
                    out.push(action.as_ref().and_then(|a| map_menu_action(a, is_box)));
                }
            }
            CheckedMenuItem::Section { .. } | CheckedMenuItem::Separator => {
                out.push(None);
            }
            CheckedMenuItem::Submenu { items, .. } => {
                out.push(None);
                collect_item_activations(items, is_box, out);
            }
        }
    }
}

/// Maps a validated protocol `MenuAction` into a `MenuActivation`, enforcing box policy.
#[must_use]
pub fn map_menu_action(action: &MenuAction, is_box: bool) -> Option<MenuActivation> {
    match action {
        MenuAction::OpenUrl { url } => Some(MenuActivation::Action(Action::OpenUrl(url.clone()))),
        MenuAction::OpenFile { path } => {
            if is_box {
                return None;
            }
            Some(MenuActivation::Action(Action::OpenFile(path.clone())))
        }
        MenuAction::RevealFile { path } => {
            Some(MenuActivation::Action(Action::RevealFile(path.clone())))
        }
        MenuAction::CopyText { text } => {
            Some(MenuActivation::Action(Action::CopyText(text.clone())))
        }
        MenuAction::CopyImage { path } => {
            Some(MenuActivation::Action(Action::CopyImage(path.clone())))
        }
        MenuAction::CopyFile { path } => {
            Some(MenuActivation::Action(Action::CopyFile(path.clone())))
        }
        MenuAction::SetQuery { text } => Some(MenuActivation::SetQuery(text.clone())),
        MenuAction::Run { id, data } => Some(MenuActivation::Run {
            id: id.clone(),
            data: data.clone(),
        }),
    }
}

/// Rewrites `SetQuery`'s argument to `<plugin_id>\n<text>` when returning to the app.
#[must_use]
pub fn finalize_menu_activation(plugin_id: &str, act: MenuActivation) -> MenuActivation {
    match act {
        MenuActivation::SetQuery(text) => {
            MenuActivation::Action(Action::OpenPlugin(format!("{plugin_id}\n{text}")))
        }
        other => other,
    }
}

/// Path to `<data>/plugins/state/<id_>/menu.json`.
#[must_use]
pub fn stored_menu_path(data_root: &Path, plugin_id: &str) -> PathBuf {
    data_root
        .join("plugins")
        .join("state")
        .join(plugin_id.replace('/', "_"))
        .join("menu.json")
}

fn write_stored_menu(data_root: &Path, plugin_id: &str, menu: &CheckedMenuBar, answered_ms: u64) {
    let stored = StoredMenu {
        answered_ms,
        menu: menu.clone(),
    };
    let Ok(bytes) = serde_json::to_vec(&stored) else {
        return;
    };
    if bytes.len() > MENU_SNAPSHOT_BYTES {
        return;
    }
    let path = stored_menu_path(data_root, plugin_id);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, &bytes).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

fn read_stored_menu(data_root: &Path, plugin_id: &str, is_box: bool) -> Option<CheckedMenuBar> {
    let path = stored_menu_path(data_root, plugin_id);
    let text = fs::read_to_string(path).ok()?;
    if text.len() > MENU_SNAPSHOT_BYTES {
        return None;
    }
    let raw = RawValue::from_string(text).ok()?;
    decode_menu_bar_for(&raw, is_box).ok()
}

fn delete_stored_menu(data_root: &Path, plugin_id: &str) {
    let _ = fs::remove_file(stored_menu_path(data_root, plugin_id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_testkit::Scratch;

    #[test]
    fn tail_words_per_os() {
        assert_eq!(tail_words_for(ShortcutOs::Mac).refresh, "Refresh");
        assert_eq!(tail_words_for(ShortcutOs::Mac).hide, "Hide from Menu Bar");
        assert_eq!(tail_words_for(ShortcutOs::Windows).refresh, "Refresh");
        assert_eq!(tail_words_for(ShortcutOs::Windows).hide, "Hide from Tray");
    }

    #[test]
    fn snapshot_ring_keeps_two_and_evicts_older() {
        let scratch = Scratch::new("plugin-menu", "ring");
        let menus = PluginMenus::new();
        for i in 1..=3 {
            let m = Arc::new(CheckedMenuBar {
                title: format!("{i}"),
                items: vec![CheckedMenuItem::Item {
                    title: format!("Item {i}"),
                    subtitle: None,
                    checked: false,
                    disabled: false,
                    action: Some(MenuAction::CopyText {
                        text: format!("v{i}"),
                    }),
                }],
                ..CheckedMenuBar::default()
            });
            let n = menus.record("you/a", &m, scratch.path(), i * 1000, false);
            assert_eq!(n, u32::try_from(i).unwrap());
        }
        assert!(matches!(
            menus.resolve_activation("you/a", PluginState::Ready, 1, 1),
            Err(Error::NotFound { .. })
        ));
        assert!(
            menus
                .resolve_activation("you/a", PluginState::Ready, 2, 1)
                .is_ok()
        );
        assert!(
            menus
                .resolve_activation("you/a", PluginState::Ready, 3, 1)
                .is_ok()
        );
    }

    #[test]
    fn turning_off_deletes_the_stored_menu() {
        let scratch = Scratch::new("plugin-menu", "delete");
        let menus = PluginMenus::new();
        let m = Arc::new(CheckedMenuBar {
            title: "3".to_owned(),
            ..CheckedMenuBar::default()
        });
        menus.record("you/a", &m, scratch.path(), 1000, false);
        assert!(stored_menu_path(scratch.path(), "you/a").is_file());
        menus.clear_plugin("you/a", scratch.path());
        assert!(!stored_menu_path(scratch.path(), "you/a").is_file());
    }

    #[test]
    fn damaged_stored_menu_returns_false_and_shows_loading() {
        let scratch = Scratch::new("plugin-menu", "damaged");
        let path = stored_menu_path(scratch.path(), "you/a");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "not json at all").unwrap();
        let menus = PluginMenus::new();
        assert!(!menus.restore_from_disk("you/a", scratch.path(), false));
        let records =
            menus.build_records("you/a", "Demo", PluginState::Ready, "", "", ShortcutOs::Mac);
        assert_eq!(records[1].title, "Loading\u{2026}");
        assert_ne!(records[1].flags & PLUGIN_MENU_ITEM_FLAG_DISABLED, 0);
    }

    #[test]
    fn set_query_with_newline_cannot_hijack_another_plugin_scope() {
        let act = map_menu_action(
            &MenuAction::SetQuery {
                text: "victim/plugin\nhijacked".to_owned(),
            },
            false,
        )
        .unwrap();
        let finalized = finalize_menu_activation("attacker/plugin", act);
        assert_eq!(
            finalized,
            MenuActivation::Action(Action::OpenPlugin(
                "attacker/plugin\nvictim/plugin\nhijacked".to_owned()
            ))
        );
    }
}
