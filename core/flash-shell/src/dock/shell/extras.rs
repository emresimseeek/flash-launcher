//! The dock's behaviours that reach outside it: shell buttons, attention effects, jump lists and
//! the genie minimize and restore. Start opens where Windows puts it: above the work area, which
//! with Reserve Space on already leaves the dock clear; the dock never moves another process's
//! window.

use std::time::Instant;

use serde_json::json;

use super::super::actions;
use super::super::effects::Trigger;
use super::super::genie::Rect;
use super::super::genie_fx::{self, Run};
use super::super::jump;
use super::super::shell_buttons::ShellButton;
use super::{Dock, Popup};
use crate::ipc::HelperMessage;
use crate::ui::Ui;
use crate::units::f;

/// The most window pictures kept for a later genie restore.
const PICTURES: usize = 6;

impl Dock {
    /// Runs a shell button.
    pub(super) fn press_button(&mut self, ui: &Ui, button: ShellButton) {
        self.play(button.key(), Trigger::Restore);
        match button.keys(self.config.dock.search) {
            Some(keys) => {
                if !actions::send_keys(keys) {
                    ui.send(super::fault("button_input_blocked"));
                }
            }
            None => ui.send(HelperMessage::Action {
                name: "open_launcher".to_owned(),
                args: json!({}),
            }),
        }
    }

    /// A window flashed: its dock icon asks for attention.
    pub(super) fn attention(&mut self, window: isize) {
        let key = self
            .items
            .iter()
            .find(|it| it.windows.contains(&window))
            .map(|it| it.key.clone());
        if let Some(key) = key {
            self.play(&key, Trigger::Attention);
        }
    }

    /// The app id whose jump lists belong to the item at shown index `i`.
    pub(super) fn jump_app(&self, i: usize) -> Option<String> {
        let item = self.live_item(i)?;
        let ids = self
            .windows
            .iter()
            .filter(|w| item.windows.contains(&w.handle))
            .map(|w| w.app_id.as_deref());
        jump::app_id(&item.target, ids)
    }

    /// Starts a background read of the item's jump lists when the cached one is stale.
    pub(super) fn prefetch_jump(&mut self, i: usize) {
        let Some(app) = self.jump_app(i) else {
            return;
        };
        let now = Instant::now();
        if let Some(j) = &self.jumper
            && self.jumps.wants(&app, now)
        {
            self.jumps.asked(&app, now);
            j.request(&app);
        }
    }

    /// A read arrived: keep it, and refresh the open menu when it is that app's and changed.
    pub(super) fn jump_read(&mut self, app: &str, entries: Vec<jump::Entry>) {
        let changed = self.jumps.get(app) != Some(entries.as_slice());
        self.jumps.put(app, entries, Instant::now());
        if !changed || self.menu_app.as_deref() != Some(app) {
            return;
        }
        if let Some(Popup::Menu(_, vi, Some(index))) = &self.popup {
            let (vi, index) = (*vi, *index);
            self.open_menu(vi, Some(index));
        }
    }

    /// Opens jump list row `row` of the open menu.
    pub(super) fn open_jump(&mut self, row: usize) {
        if let Some(target) = self.menu_jumps.get(row).cloned() {
            let _ = actions::open_entry(&target);
        }
    }

    /// The screen rectangle of the item's icon at rest.
    fn icon_rect(&self, vi: usize, index: usize) -> Option<Rect> {
        let live = self.views.get(vi)?;
        let metrics = live.view.metrics;
        let slot = live.layout.slots.get(index)?;
        let origin = live.view.origin(live.layout.rest_length);
        let (cx, cy) = live.view.local(
            origin + slot.center,
            metrics.margin + metrics.pad + metrics.icon / 2.0,
        );
        let window = live.view.screen_rect();
        let (x, y) = (f(window.left) + cx, f(window.top) + cy);
        let half = metrics.icon / 2.0;
        Some(Rect {
            left: x - half,
            top: y - half,
            right: x + half,
            bottom: y + half,
        })
    }

    /// Minimizes `window`, through the genie when it is on and the window can be pictured.
    pub(super) fn minimize(&mut self, vi: usize, index: usize, window: isize) {
        self.finish_genie();
        let icon = self.icon_rect(vi, index).filter(|_| self.config.dock.genie);
        if let Some(icon) = icon
            && let (Some(pic), Some(gfx)) = (genie_fx::picture(window), &self.gfx)
        {
            genie_fx::system_transitions_off(window, true);
            match Run::start(gfx, &pic, icon, self.views[vi].view.edge, window, true) {
                Ok(run) => {
                    self.genie = Some(run);
                    if self.pictures.len() >= PICTURES
                        && let Some(k) = self.pictures.keys().next().copied()
                    {
                        self.pictures.remove(&k);
                    }
                    self.pictures.insert(window, pic);
                }
                Err(_) => genie_fx::system_transitions_off(window, false),
            }
        }
        actions::minimize(window);
    }

    /// Restores `window`, flowing out of its icon when the genie has its picture.
    pub(super) fn restore(&mut self, vi: usize, index: usize, window: isize) {
        self.finish_genie();
        let pic = if self.config.dock.genie {
            self.pictures.remove(&window)
        } else {
            None
        };
        let run = match (pic, self.icon_rect(vi, index), &self.gfx) {
            (Some(pic), Some(icon), Some(gfx)) => {
                genie_fx::system_transitions_off(window, true);
                Run::start(gfx, &pic, icon, self.views[vi].view.edge, window, false).ok()
            }
            _ => None,
        };
        if let Some(run) = run {
            self.genie = Some(run);
        } else {
            genie_fx::system_transitions_off(window, false);
            actions::activate(window);
        }
    }

    /// Ends a running genie: a restore shows its window now; the system animation comes back.
    pub(super) fn finish_genie(&mut self) {
        if let Some(run) = self.genie.take() {
            if !run.minimize {
                actions::activate(run.window);
            }
            genie_fx::system_transitions_off(run.window, false);
        }
    }
}
