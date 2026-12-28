//! Executes row actions from the Actions popover and direct row shortcuts.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use flash_core::abi::Pick;
use flash_core::row_actions::{
    ROW_ACTION_FLAG_DESTRUCTIVE, ROW_ACTION_FLAG_IN_SUBLIST, ROW_ACTION_FLAG_TERTIARY,
    ROW_ACTION_FLAG_WHILE_RUNNING, RowAction, RowActionKind,
};
use gtk4::gdk;
use gtk4::gio;
use gtk4::prelude::*;

use crate::actions_panel::{self, OpenWithApp};
use crate::block::ResultRow;
use crate::desktop;
use crate::hyprland;
use crate::input::ActiveScope;
use crate::panel::PanelApp;
use crate::shortcuts;

/// Returns whether `kind` has a real Linux implementation (or Settings hook) in `perform_row_entry`.
/// Every `RowActionKind` that `flash-core` can list on Linux must return `true`.
#[cfg(test)]
pub fn has_linux_handler(kind: RowActionKind) -> bool {
    matches!(
        kind,
        RowActionKind::Activate
            | RowActionKind::CopyName
            | RowActionKind::CopyPath
            | RowActionKind::CopyUrl
            | RowActionKind::CopyAppId
            | RowActionKind::CopyAppPath
            | RowActionKind::CopyLink
            | RowActionKind::OpenInBrowser
            | RowActionKind::Pin
            | RowActionKind::Unpin
            | RowActionKind::HideSuggestion
            | RowActionKind::MoveUp
            | RowActionKind::MoveDown
            | RowActionKind::DisableItem
            | RowActionKind::ResetRanking
            | RowActionKind::PinClip
            | RowActionKind::UnpinClip
            | RowActionKind::DeleteClip
            | RowActionKind::RenameClip
            | RowActionKind::EditClip
            | RowActionKind::DeleteRecentClips
            | RowActionKind::PasteAs
            | RowActionKind::SaveAsSnippet
            | RowActionKind::SaveAsQuicklink
            | RowActionKind::ShowQrCode
            | RowActionKind::CopyQrText
            | RowActionKind::ShowCalcHistory
            | RowActionKind::DeleteCalcEntry
            | RowActionKind::OpenWith
            | RowActionKind::QuickLook
            | RowActionKind::ShowInfo
            | RowActionKind::MoveToTrash
            | RowActionKind::OpenInTerminal
            | RowActionKind::Duplicate
            | RowActionKind::ExcludeFromIndex
            | RowActionKind::CloseWindow
            | RowActionKind::FullScreenWindow
            | RowActionKind::MaximizeWindow
            | RowActionKind::QuitApp
            | RowActionKind::ForceQuitApp
            | RowActionKind::RestartApp
            | RowActionKind::AddAlias
            | RowActionKind::SetHotkey
            | RowActionKind::EditQuicklink
            | RowActionKind::NextTrack
            | RowActionKind::PreviousTrack
            | RowActionKind::ShowTrackInApp
    )
}

impl PanelApp {
    pub(crate) fn current_row_actions(&self) -> Option<(usize, Vec<RowAction>)> {
        let row_idx = self.selected_row?;
        let block = self.block.as_ref()?;
        if row_idx >= block.rows.len() {
            return None;
        }
        let raw = self
            .core
            .row_actions(block.query_no, block.block_no, row_idx as u32)
            .ok()?;
        let has_while_running = raw
            .iter()
            .any(|a| a.flags & ROW_ACTION_FLAG_WHILE_RUNNING != 0);
        let actions = if has_while_running {
            let key = self
                .core
                .row_item_key(block.query_no, block.block_no, row_idx as u32)
                .unwrap_or_default();
            let running = !self.running_clients_for_app_key(&key).is_empty();
            raw.into_iter()
                .filter(|a| a.flags & ROW_ACTION_FLAG_WHILE_RUNNING == 0 || running)
                .collect()
        } else {
            raw
        };
        Some((row_idx, actions))
    }

    pub(crate) fn open_actions(&mut self) {
        if self.actions_panel.is_open {
            self.close_actions();
            return;
        }
        let Some((row_idx, actions)) = self.current_row_actions() else {
            return;
        };
        let Some(block) = self.block.as_ref() else {
            return;
        };
        let row = &block.rows[row_idx];
        let top_level: Vec<RowAction> = actions
            .into_iter()
            .filter(|a| a.flags & ROW_ACTION_FLAG_IN_SUBLIST == 0)
            .collect();
        if top_level.is_empty() {
            return;
        }
        let title = row.title.clone();
        let kind = row.kind_label().to_owned();
        self.actions_panel.show(top_level, &title, &kind);
    }

    pub(crate) fn close_actions(&mut self) {
        if !self.actions_panel.is_open {
            return;
        }
        self.actions_panel.hide();
        if self.is_visible {
            self.entry.grab_focus();
            self.entry.set_position(-1);
        }
    }

    pub(crate) fn run_selected_action_panel_item(&mut self) {
        if self.actions_panel.is_showing_open_with {
            let Some((path, app)) = self.actions_panel.selected_open_with() else {
                return;
            };
            self.pick_open_with(&path, &app);
            return;
        }
        if self.actions_panel.is_showing_delete_recent {
            let Some(window) = self.actions_panel.selected_delete_recent() else {
                return;
            };
            self.close_actions();
            match self.core.clip_delete_recent(window.within_ms) {
                Ok(n) => {
                    let msg = if n == 0 {
                        format!("No clips deleted ({}).", window.title)
                    } else if n == 1 {
                        format!("Deleted 1 clip ({}).", window.title)
                    } else {
                        format!("Deleted {n} clips ({}).", window.title)
                    };
                    self.set_status(&msg);
                    self.submit_search();
                }
                Err(e) => self.set_status(&format!("Could not delete recent clips: {e}")),
            }
            return;
        }
        let Some(action) = self.actions_panel.selected_action() else {
            return;
        };
        self.run_row_action(&action);
    }

    pub(crate) fn run_row_shortcut(&mut self, keyval: gdk::Key, mods: gdk::ModifierType) -> bool {
        let Some((_, actions)) = self.current_row_actions() else {
            return false;
        };
        let matched = actions.into_iter().find(|a| {
            a.shortcut
                .as_ref()
                .is_some_and(|sc| shortcuts::matches_shortcut(keyval, mods, sc))
        });
        let Some(action) = matched else {
            return false;
        };
        self.run_row_action(&action);
        true
    }

    pub(crate) fn run_tertiary_action(&mut self) -> bool {
        let Some((_, actions)) = self.current_row_actions() else {
            return false;
        };
        let Some(action) = actions
            .into_iter()
            .find(|a| a.flags & ROW_ACTION_FLAG_TERTIARY != 0)
        else {
            return false;
        };
        self.run_row_action(&action);
        true
    }

    pub(crate) fn run_row_action(&mut self, action: &RowAction) {
        if action.flags & ROW_ACTION_FLAG_DESTRUCTIVE != 0 {
            let item_title = self
                .selected_row
                .and_then(|i| self.block.as_ref()?.rows.get(i))
                .map(|r| r.title.clone())
                .unwrap_or_default();
            self.close_actions();
            self.views.confirm.ask(action.clone(), &item_title);
            return;
        }
        self.run_row_action_inner(action);
    }

    pub(crate) fn run_row_action_inner(&mut self, action: &RowAction) {
        if action.kind == RowActionKind::Activate {
            let pick = action.pick;
            self.close_actions();
            self.activate_selected(pick);
            return;
        }
        self.perform_row_entry(action.kind, &action.title);
    }

    fn selected_row_and_key(&self) -> Option<(ResultRow, String)> {
        let row_idx = self.selected_row?;
        let block = self.block.as_ref()?;
        let row = block.rows.get(row_idx)?.clone();
        let key = self
            .core
            .row_item_key(block.query_no, block.block_no, row_idx as u32)
            .ok()
            .unwrap_or_default();
        Some((row, key))
    }

    fn perform_row_entry(&mut self, kind: RowActionKind, title: &str) {
        let Some((row, key)) = self.selected_row_and_key() else {
            self.close_actions();
            return;
        };
        match kind {
            RowActionKind::Activate => {}
            RowActionKind::CopyName => {
                self.copy_text_own(&row.title);
                self.close_actions();
                self.set_status("Copied name.");
            }
            RowActionKind::CopyPath => {
                self.copy_text_own(&row.icon_key);
                self.close_actions();
                self.set_status("Copied path.");
            }
            RowActionKind::CopyUrl => {
                self.copy_text_own(&row.icon_key);
                self.close_actions();
                self.set_status("Copied URL.");
            }
            RowActionKind::CopyAppId => {
                let id = key.strip_prefix("apps:").unwrap_or(&key);
                self.copy_text_own(id);
                self.close_actions();
                self.set_status("Copied app ID.");
            }
            RowActionKind::CopyAppPath => {
                let path = self.app_path_for_key(&key).unwrap_or_default();
                if path.is_empty() {
                    self.close_actions();
                    self.set_status("App path is unavailable.");
                } else {
                    self.copy_text_own(&path);
                    self.close_actions();
                    self.set_status("Copied app path.");
                }
            }
            RowActionKind::CopyLink => {
                self.close_actions();
                match self.core.link_for(&key) {
                    Ok(link) => {
                        self.copy_text_own(&link);
                        self.set_status("Link copied.");
                    }
                    Err(e) => self.set_status(&format!("Could not copy link: {e}")),
                }
            }
            RowActionKind::OpenInBrowser => {
                self.close_actions();
                if crate::actions::spawn_xdg_open_url(&row.icon_key) {
                    self.hide();
                } else {
                    self.set_status("Could not open link in browser.");
                }
            }
            RowActionKind::Pin => {
                self.close_actions();
                match self.core.pin_set(&key, u32::MAX) {
                    Ok(()) => self.set_status("Pinned."),
                    Err(e) => self.set_status(&format!("Could not pin: {e}")),
                }
            }
            RowActionKind::Unpin => {
                self.close_actions();
                match self.core.pin_remove(&key) {
                    Ok(()) => self.set_status("Unpinned."),
                    Err(e) => self.set_status(&format!("Could not unpin: {e}")),
                }
            }
            RowActionKind::HideSuggestion => {
                self.close_actions();
                match self.core.suggestion_hide(&key) {
                    Ok(()) => self.set_status("Removed from suggestions."),
                    Err(e) => self.set_status(&format!("Could not hide suggestion: {e}")),
                }
            }
            RowActionKind::MoveUp | RowActionKind::MoveDown => {
                self.close_actions();
                self.move_pin(&key, kind == RowActionKind::MoveUp);
            }
            RowActionKind::DisableItem => {
                self.close_actions();
                match self.core.item_disable(&key) {
                    Ok(()) => {
                        self.set_status(&format!("{} disabled.", row.title));
                        if self.query.is_empty() && self.scope == ActiveScope::Root {
                            self.refresh_home();
                        }
                    }
                    Err(e) => self.set_status(&format!("Could not disable: {e}")),
                }
            }
            RowActionKind::ResetRanking => {
                self.close_actions();
                match self.core.forget_ranking(&key) {
                    Ok(()) => self.set_status("Ranking reset."),
                    Err(e) => self.set_status(&format!("Could not reset ranking: {e}")),
                }
            }
            RowActionKind::PinClip | RowActionKind::UnpinClip => {
                self.close_actions();
                if let Some(id) = clip_id_from_key(&key) {
                    let pin = kind == RowActionKind::PinClip;
                    match self.core.clip_set_pinned(id, pin) {
                        Ok(()) => {
                            self.set_status(if pin {
                                "Clip pinned."
                            } else {
                                "Clip unpinned."
                            });
                            self.submit_search();
                        }
                        Err(e) => self.set_status(&format!("Could not update clip: {e}")),
                    }
                }
            }
            RowActionKind::DeleteClip => {
                self.close_actions();
                if let Some(id) = clip_id_from_key(&key) {
                    match self.core.clip_delete(id) {
                        Ok(()) => {
                            self.set_status("Clip deleted.");
                            self.submit_search();
                        }
                        Err(e) => self.set_status(&format!("Could not delete clip: {e}")),
                    }
                }
            }
            RowActionKind::RenameClip => {
                self.close_actions();
                if let Some(id) = clip_id_from_key(&key) {
                    self.clip_overlays.open_rename(id.to_owned(), &row.title);
                }
            }
            RowActionKind::EditClip => {
                self.close_actions();
                if let Some(id) = clip_id_from_key(&key) {
                    match self.core.clip_get(id) {
                        Ok(clip) => self.clip_overlays.open_editor(&clip.text),
                        Err(e) => self.set_status(&format!("Could not open clip editor: {e}")),
                    }
                }
            }
            RowActionKind::DeleteRecentClips => match self.core.clip_recent_windows() {
                Ok(windows) if !windows.is_empty() => {
                    self.actions_panel.show_delete_recent(windows.to_vec());
                }
                Ok(_) => {
                    self.close_actions();
                    self.set_status("No recent delete windows available.");
                }
                Err(e) => {
                    self.close_actions();
                    self.set_status(&format!("Could not load delete windows: {e}"));
                }
            },
            RowActionKind::PasteAs => {
                let sub: Vec<RowAction> = self
                    .current_row_actions()
                    .map(|(_, list)| {
                        list.into_iter()
                            .filter(|a| a.flags & ROW_ACTION_FLAG_IN_SUBLIST != 0)
                            .collect()
                    })
                    .unwrap_or_default();
                if sub.is_empty() {
                    self.close_actions();
                } else {
                    self.actions_panel.show_paste_as(sub);
                }
            }
            RowActionKind::SaveAsSnippet => {
                self.close_actions();
                if let Some(id) = clip_id_from_key(&key) {
                    match self.core.clip_get(id) {
                        Ok(clip) => self.clip_overlays.open_save_snippet(&clip.text),
                        Err(e) => self.set_status(&format!("Could not read clip: {e}")),
                    }
                }
            }
            RowActionKind::SaveAsQuicklink => {
                self.close_actions();
                let target = row.icon_key.clone();
                let name = if row.is_file_or_folder() {
                    Path::new(&target)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| row.title.clone())
                } else {
                    row.title.clone()
                };
                self.clip_overlays.open_save_quicklink(&name, &target);
            }
            RowActionKind::ShowQrCode => {
                self.close_actions();
                if let Some(id) = clip_id_from_key(&key) {
                    match self.core.clip_get(id) {
                        Ok(clip) => {
                            self.footer_capsule.set_visible(false);
                            if let Err(msg) = self.views.qr.show(&clip.text) {
                                self.footer_capsule.set_visible(true);
                                self.set_status(&msg);
                            }
                        }
                        Err(e) => self.set_status(&format!("Could not read clip: {e}")),
                    }
                }
            }
            RowActionKind::CopyQrText => {
                self.close_actions();
                let Some(id) = clip_id_from_key(&key) else {
                    return;
                };
                let Ok(clip) = self.core.clip_get(id) else {
                    self.set_status("Clipboard item is no longer available.");
                    return;
                };
                let Some(ref path) = clip.image_path else {
                    self.set_status("Image file is no longer available.");
                    return;
                };
                let bytes = match crate::qr_media::read_clip_image_bytes(Path::new(path)) {
                    Ok(b) => b,
                    Err(msg) => {
                        self.set_status(&msg);
                        return;
                    }
                };
                match crate::qr_media::decode_qr_from_png(&bytes) {
                    Ok(payloads) if payloads.is_empty() => {
                        self.set_status("No QR code found in image.");
                    }
                    Ok(payloads) => {
                        self.copy_text_own(&payloads.join("\n"));
                        self.set_status("Copied QR text.");
                    }
                    Err(msg) => self.set_status(&msg),
                }
            }
            RowActionKind::ShowInfo => {
                self.close_actions();
                if !row.icon_key.is_empty() {
                    self.info_overlay.open_info(&row.icon_key);
                }
            }
            RowActionKind::QuickLook => {
                self.close_actions();
                if !row.icon_key.is_empty() {
                    self.info_overlay.open_quicklook(&row.icon_key);
                }
            }
            RowActionKind::QuitApp => {
                self.close_actions();
                let clients = self.running_clients_for_app_key(&key);
                if clients.is_empty() {
                    self.set_status("Application is not running.");
                    return;
                }
                let mut err_count = 0usize;
                for c in &clients {
                    if hyprland::close_window(&c.address).is_err() {
                        err_count += 1;
                    }
                }
                if err_count == 0 {
                    self.set_status(&format!("Closed {}.", row.title));
                } else {
                    self.set_status(&format!("Could not close all windows of {}.", row.title));
                }
            }
            RowActionKind::ForceQuitApp => {
                self.close_actions();
                let clients = self.running_clients_for_app_key(&key);
                if clients.is_empty() {
                    self.set_status("Application is not running.");
                    return;
                }
                let mut killed = 0usize;
                let mut denied = 0usize;
                let mut seen_pids = std::collections::HashSet::new();
                for c in &clients {
                    if c.pid <= 1 || !seen_pids.insert(c.pid) {
                        continue;
                    }
                    if !pid_belongs_to_current_user(c.pid) {
                        denied += 1;
                        continue;
                    }
                    let ok = Command::new("kill")
                        .args(["-KILL", &c.pid.to_string()])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status()
                        .is_ok_and(|s| s.success());
                    if ok {
                        killed += 1;
                    }
                }
                if killed > 0 {
                    self.set_status(&format!("Force quit {}.", row.title));
                } else if denied > 0 {
                    self.set_status("Refused to kill process owned by another user.");
                } else {
                    self.set_status(&format!("Could not force quit {}.", row.title));
                }
            }
            RowActionKind::RestartApp => {
                self.close_actions();
                let Some(app_path) = self.app_path_for_key(&key) else {
                    self.set_status("Application launcher file is unavailable.");
                    return;
                };
                let clients = self.running_clients_for_app_key(&key);
                let pids: Vec<i32> = clients.iter().map(|c| c.pid).filter(|&p| p > 1).collect();
                for c in &clients {
                    let _ = hyprland::close_window(&c.address);
                }
                let title = row.title.clone();
                let title_for_thread = title.clone();
                self.set_status(&format!("Restarting {title}…"));
                crate::panel::spawn_worker("flash-app-restart", move || {
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
                    let running = || {
                        hyprland::query_clients()
                            .iter()
                            .any(|c| pids.contains(&c.pid))
                    };
                    while running() {
                        if std::time::Instant::now() >= deadline {
                            // Often a question about unsaved work: a second copy would not help.
                            let msg = format!("{title_for_thread} is still open. Close it first.");
                            crate::panel::show_status_from_worker(msg);
                            return;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(150));
                    }
                    let res = desktop::launch_desktop_file(Path::new(&app_path));
                    let msg = match res {
                        Ok(()) => format!("Restarted {title_for_thread}."),
                        Err(e) => e,
                    };
                    crate::panel::show_status_from_worker(msg);
                });
            }
            RowActionKind::ShowCalcHistory => {
                self.close_actions();
                self.enter_scope(ActiveScope::Calculator, "");
            }
            RowActionKind::DeleteCalcEntry => {
                self.close_actions();
                match self.core.calc_history_delete(&key) {
                    Ok(()) => {
                        self.set_status("Calculation removed.");
                        self.submit_search();
                    }
                    Err(e) => self.set_status(&format!("Could not delete entry: {e}")),
                }
            }
            RowActionKind::OpenWith => {
                let path = row.icon_key;
                if path.is_empty() {
                    self.close_actions();
                    return;
                }
                let apps = actions_panel::open_with_apps_for_path(&path);
                self.actions_panel.show_open_with(path, apps);
            }
            RowActionKind::MoveToTrash => {
                self.close_actions();
                let path = row.icon_key;
                match move_to_trash(&path) {
                    Ok(()) => {
                        self.set_status("Moved to Trash.");
                        self.notify_file_removed(&path);
                    }
                    Err(msg) => self.set_status(&msg),
                }
            }
            RowActionKind::OpenInTerminal => {
                self.close_actions();
                let target = if row.kind == crate::block::kind::DIR {
                    PathBuf::from(&row.icon_key)
                } else {
                    Path::new(&row.icon_key)
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| PathBuf::from(&row.icon_key))
                };
                match open_in_terminal(&target) {
                    Ok(()) => self.hide(),
                    Err(msg) => self.set_status(&msg),
                }
            }
            RowActionKind::Duplicate => {
                self.close_actions();
                match duplicate_path(Path::new(&row.icon_key)) {
                    Ok(copy_path) => {
                        self.set_status("Duplicated.");
                        self.notify_file_created(&copy_path);
                    }
                    Err(msg) => self.set_status(&msg),
                }
            }
            RowActionKind::ExcludeFromIndex => {
                self.close_actions();
                self.exclude_from_index(&row.icon_key);
            }
            RowActionKind::CloseWindow
            | RowActionKind::FullScreenWindow
            | RowActionKind::MaximizeWindow => {
                self.close_actions();
                let Some(token) = key.strip_prefix("open_windows:").map(str::to_owned) else {
                    self.set_status("Window handle is unavailable.");
                    return;
                };
                let win_sync = self.window_sync.clone();
                let action_kind = kind;
                crate::panel::spawn_worker("flash-win-action", move || {
                    let res = match action_kind {
                        RowActionKind::CloseWindow => crate::hypr_windows::close_window(&token),
                        RowActionKind::FullScreenWindow => {
                            crate::hypr_windows::toggle_fullscreen(&token)
                        }
                        RowActionKind::MaximizeWindow => {
                            crate::hypr_windows::toggle_maximize(&token)
                        }
                        _ => Ok(()),
                    };
                    match res {
                        Ok(()) => win_sync.sync(),
                        Err(err) => {
                            crate::panel::show_status_from_worker(err);
                        }
                    }
                });
            }
            RowActionKind::AddAlias => {
                self.open_settings_at("aliases", Some(&key));
            }
            RowActionKind::SetHotkey => {
                self.open_settings_at("hotkeys", Some(&key));
            }
            RowActionKind::EditQuicklink => {
                self.open_settings_at("quicklinks", Some(&key));
            }
            RowActionKind::NextTrack
            | RowActionKind::PreviousTrack
            | RowActionKind::ShowTrackInApp => {
                let token = key.strip_prefix("now_playing:").map(str::to_owned);
                let act = match kind {
                    RowActionKind::NextTrack => crate::media::MediaAction::Next,
                    RowActionKind::PreviousTrack => crate::media::MediaAction::Previous,
                    _ => crate::media::MediaAction::Raise,
                };
                let mpris = self.mpris.clone();
                self.close_actions();
                crate::panel::spawn_worker("flash-media-act", move || {
                    if let Err(msg) = mpris.send_action(token.as_deref(), act) {
                        crate::panel::show_status_from_worker(msg);
                    }
                });
            }
            _ => {
                self.close_actions();
                let label = if title.is_empty() {
                    format!("{kind:?}")
                } else {
                    title.to_owned()
                };
                self.set_status(&format!("\"{label}\" is unavailable on Linux."));
            }
        }
    }

    fn pick_open_with(&mut self, path: &str, app: &OpenWithApp) {
        self.close_actions();
        let file = gio::File::for_path(path);
        match app.app_info.launch(&[file], gio::AppLaunchContext::NONE) {
            Ok(()) => self.hide(),
            Err(e) => self.set_status(&format!("Could not open with {}: {e}", app.name)),
        }
    }

    fn move_pin(&mut self, key: &str, up: bool) {
        let Ok(pins) = self.core.pins() else {
            return;
        };
        let Some(idx) = pins.iter().position(|p| p == key) else {
            return;
        };
        let target = if up {
            if idx == 0 {
                return;
            }
            idx - 1
        } else {
            if idx + 1 >= pins.len() {
                return;
            }
            idx + 1
        };
        if let Err(e) = self.core.pin_set(key, target as u32) {
            self.set_status(&format!("Could not move pin: {e}"));
        }
    }

    fn app_path_for_key(&self, key: &str) -> Option<String> {
        let id = key.strip_prefix("apps:")?;
        desktop::scan_applications()
            .into_iter()
            .find(|e| e.desktop_id == id)
            .map(|e| e.path.to_string_lossy().into_owned())
    }

    fn running_clients_for_app_key(&self, key: &str) -> Vec<hyprland::HyprClient> {
        let Some(id) = key.strip_prefix("apps:") else {
            return Vec::new();
        };
        let Some(entry) = desktop::scan_applications()
            .into_iter()
            .find(|e| e.desktop_id == id)
        else {
            return Vec::new();
        };
        let clients = hyprland::query_clients();
        if clients.is_empty() {
            return Vec::new();
        }
        let exec_bin = desktop::exec_program_basename(&entry.exec);
        hyprland::matching_clients_for_app(
            &clients,
            &entry.desktop_id,
            &entry.startup_wm_class,
            exec_bin.as_deref(),
        )
    }

    fn exclude_from_index(&mut self, path: &str) {
        let raw = self.core.setting_get("files.exclude").unwrap_or_default();
        let mut items = parse_toml_string_list(&raw);
        if !items.iter().any(|p| p == path) {
            items.push(path.to_owned());
            let encoded = encode_toml_string_list(&items);
            if let Err(e) = self.core.setting_set("files.exclude", &encoded) {
                self.set_status(&format!("Could not exclude path: {e}"));
                return;
            }
        }
        self.set_status("Excluded from the index.");
    }

    fn notify_file_removed(&self, path: &str) {
        let change = flash_core::FileChange {
            kind: flash_core::FileChangeKind::Removed,
            is_dir: false,
            path,
            old_path: "",
        };
        if let Err(err) = self.core.files_changed(&[change], 0) {
            crate::panel::report_core_error("files_changed", &err);
        }
    }

    fn notify_file_created(&self, path: &Path) {
        let s = path.to_string_lossy();
        let change = flash_core::FileChange {
            kind: flash_core::FileChangeKind::Created,
            is_dir: path.is_dir(),
            path: &s,
            old_path: "",
        };
        if let Err(err) = self.core.files_changed(&[change], 0) {
            crate::panel::report_core_error("files_changed", &err);
        }
    }

    pub(crate) fn activate_secondary_shortcut(&mut self) {
        self.activate_selected_or_defer(Pick::Alternate);
    }
}

pub fn clip_id_from_key(key: &str) -> Option<&str> {
    let id = key.strip_prefix("clipboard:")?;
    if id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        Some(id)
    } else {
        None
    }
}

pub fn move_to_trash(path: &str) -> Result<(), String> {
    let file = gio::File::for_path(path);
    file.trash(gio::Cancellable::NONE)
        .map_err(|e| format!("Could not move to Trash: {e}"))
}

fn open_in_terminal(folder: &Path) -> Result<(), String> {
    let preferred = std::env::var("TERMINAL").ok();
    let (term, _) = desktop::find_terminal_program(preferred.as_deref())
        .ok_or_else(|| "No terminal emulator found.".to_owned())?;
    let mut cmd = Command::new(&term);
    if folder.is_dir() {
        cmd.current_dir(folder);
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not open {term}: {e}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn duplicate_path(src: &Path) -> Result<PathBuf, String> {
    let parent = src
        .parent()
        .ok_or_else(|| "Cannot duplicate root path.".to_owned())?;
    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "copy".to_owned());
    let ext = src
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();

    let mut candidate = parent.join(format!("{stem} copy{ext}"));
    let mut n = 2u32;
    while candidate.exists() && n < 1000 {
        candidate = parent.join(format!("{stem} copy {n}{ext}"));
        n += 1;
    }
    if candidate.exists() {
        return Err("Too many copies already exist.".to_owned());
    }
    if src.is_dir() {
        copy_dir_recursive(src, &candidate)?;
    } else {
        fs::copy(src, &candidate).map_err(|e| format!("Could not duplicate file: {e}"))?;
    }
    Ok(candidate)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("Could not create folder: {e}"))?;
    for entry in fs::read_dir(src).map_err(|e| format!("Could not read folder: {e}"))? {
        let entry = entry.map_err(|e| format!("Could not read entry: {e}"))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            fs::copy(&from, &to).map_err(|e| format!("Could not copy file: {e}"))?;
        }
    }
    Ok(())
}

fn parse_toml_string_list(raw: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(raw.trim()).unwrap_or_default()
}

fn encode_toml_string_list(items: &[String]) -> String {
    serde_json::to_string(items).unwrap_or_else(|_| "[]".to_owned())
}

fn read_proc_uid(status_path: &Path) -> Option<u32> {
    let text = fs::read_to_string(status_path).ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            // Format: real effective saved fs
            return rest.split_whitespace().next()?.parse::<u32>().ok();
        }
    }
    None
}

fn pid_belongs_to_current_user(pid: i32) -> bool {
    if pid <= 1 {
        return false;
    }
    let Some(my_uid) = read_proc_uid(Path::new("/proc/self/status")) else {
        return false;
    };
    let target = PathBuf::from(format!("/proc/{pid}/status"));
    read_proc_uid(&target) == Some(my_uid)
}

#[cfg(test)]
#[path = "row_actions_exec_tests.rs"]
mod tests;
