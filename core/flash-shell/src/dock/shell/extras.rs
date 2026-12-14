//! The dock's Wave-2 behaviours that reach outside it: shell buttons and where Start opens,
//! attention effects, jump lists and the genie minimize and restore.

use std::time::{Duration, Instant};

use serde_json::json;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId, KillTimer, SWP_ASYNCWINDOWPOS,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetTimer, SetWindowPos,
};

use super::super::actions;
use super::super::effects::Trigger;
use super::super::genie::Rect;
use super::super::genie_fx::{self, Run};
use super::super::jump;
use super::super::shell_buttons::ShellButton;
use super::super::start_menu;
use super::super::tracker;
use super::{Dock, Popup, TIMER_START, frame_rect};
use crate::ipc::HelperMessage;
use crate::ui::Ui;
use crate::units::{f, px};

/// How long after the Start button the dock looks for Start to open.
const START_WATCH: Duration = Duration::from_millis(900);
/// The most window pictures kept for a later genie restore.
const PICTURES: usize = 6;

impl Dock {
    /// Runs a shell button.
    pub(super) fn press_button(&mut self, ui: &Ui, vi: usize, button: ShellButton) {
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
        // Start opens over the taskbar's strip; with the taskbar hidden that strip is empty, so
        // Start moves next to the dock once it shows.
        if button == ShellButton::Start && self.config.dock.hide_taskbar {
            self.start_watch = Some((Instant::now(), vi));
            // SAFETY: a repeating timer of our own control window, killed by `watch_start`.
            let _ = unsafe { SetTimer(Some(ui.control), TIMER_START, 16, None) };
        }
    }

    /// Looks for Start in front and moves it beside the dock (once); gives up after a moment.
    pub(super) fn watch_start(&mut self, ui: &Ui) {
        let Some((since, vi)) = self.start_watch else {
            return self.stop_start_watch(ui);
        };
        if since.elapsed() > START_WATCH || vi >= self.views.len() {
            return self.stop_start_watch(ui);
        }
        // SAFETY: plain queries of the foreground window.
        let fg = unsafe { GetForegroundWindow() };
        if fg.is_invalid() || !is_start(fg) {
            return;
        }
        let Some(r) = frame_rect(fg.0 as isize) else {
            return self.stop_start_watch(ui);
        };
        let l = &self.views[vi];
        let pill = l
            .view
            .pill_screen_rect(l.layout.rest_length.max(l.view.metrics.thickness));
        let b = l.view.monitor.bounds;
        let gap = px(12.0 * l.view.scale);
        let at = start_menu::place(
            (r.left, r.top, r.right, r.bottom),
            (pill.left, pill.top, pill.right, pill.bottom),
            l.view.edge,
            (b.left, b.top, b.right, b.bottom),
            gap,
        );
        if let Some((x, y)) = at {
            // The window frame sits inside invisible borders: move by the visible offset.
            let mut outer = windows::Win32::Foundation::RECT::default();
            // SAFETY: reading the rectangle of a live window, then asking its own thread to move
            // it (asynchronously, so a busy Start never blocks the dock).
            unsafe {
                if windows::Win32::UI::WindowsAndMessaging::GetWindowRect(fg, &raw mut outer)
                    .is_ok()
                {
                    let (dx, dy) = (x - r.left, y - r.top);
                    let _ = SetWindowPos(
                        fg,
                        None,
                        outer.left + dx,
                        outer.top + dy,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                    );
                }
            }
        }
        self.stop_start_watch(ui);
    }

    fn stop_start_watch(&mut self, ui: &Ui) {
        self.start_watch = None;
        // SAFETY: stopping our own timer.
        let _ = unsafe { KillTimer(Some(ui.control), TIMER_START) };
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

/// Whether `hwnd` is the Start surface: the shell's core window owned by the Start host.
fn is_start(hwnd: HWND) -> bool {
    let mut class = [0u16; 64];
    // SAFETY: the buffer outlives the call and its length is passed.
    let n = unsafe { GetClassNameW(hwnd, &mut class) };
    let len = usize::try_from(n).unwrap_or(0).min(class.len());
    if String::from_utf16_lossy(&class[..len]) != "Windows.UI.Core.CoreWindow" {
        return false;
    }
    let mut pid = 0u32;
    // SAFETY: reading the owner process id of a window into a local.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    tracker::exe_of(pid).is_some_and(|exe| {
        exe.rsplit(['\\', '/'])
            .next()
            .is_some_and(|n| n.eq_ignore_ascii_case("StartMenuExperienceHost.exe"))
    })
}
