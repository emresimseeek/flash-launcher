//! Pointer input of the dock windows and their popups: hover, press, click, drag to reorder,
//! drag far off the dock to unpin, menus, and customize-mode badges and Done.

use std::time::Instant;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SetTimer};

use super::super::actions;
use super::super::edit_mode;
use super::super::effects::Trigger;
use super::super::layout;
use super::super::menu;
use super::super::model::{self, ItemKind};
use super::{DRAG_START, Dock, Drag, Live, Popup, Press, TIMER_HIDE, fault};
use crate::ui::{Mouse, Ui};
use crate::units::f;

/// How long the dock stays after the pointer leaves it before it may slide away.
const HIDE_MS: u32 = 400;

/// Gives the pointer back after a press or drag held it.
pub(super) fn release_pointer() {
    // SAFETY: releasing a capture this thread may hold; harmless when it holds none.
    let _ = unsafe { ReleaseCapture() };
}

/// Whether a dragged pin is far enough off the dock to be removed when dropped.
pub(super) fn off_dock(l: &Live, cross: f32) -> bool {
    let m = &l.view.metrics;
    cross > m.margin + m.thickness * 2.4
}

impl Dock {
    #[expect(
        clippy::too_many_lines,
        reason = "one pointer state machine: press, drag, click, menus, customize mode"
    )]
    pub(super) fn on_mouse(&mut self, ui: &Ui, hwnd: HWND, kind: Mouse, x: i32, y: i32) {
        if self.is_preview_window(hwnd) {
            self.preview_mouse(ui, hwnd, kind, x, y);
            return;
        }
        if let Some(popup) = &mut self.popup {
            match popup {
                Popup::Menu(menu, view, item) if menu.hwnd == hwnd => {
                    let (view, item) = (*view, *item);
                    let Some(gfx) = &self.gfx else { return };
                    if let menu::Outcome::Chose(id) = menu.on_mouse(gfx, kind, y) {
                        self.popup = None;
                        self.run_menu(ui, view, item, id);
                    }
                    return;
                }
                _ => {}
            }
        }
        let Some(vi) = self.view_of(hwnd) else {
            return;
        };
        let (main, cross) = self.views[vi].view.axes(f(x), f(y));
        let entered = {
            let l = &mut self.views[vi];
            l.pointer = Some((main, cross));
            if l.slide.value > 0.5 {
                l.at_edge = true;
            }
            let was = l.inside;
            l.inside = Self::over_dock(l, main, cross);
            l.inside && !was
        };
        // The bin has no change event of ours; it is looked at again when the pointer comes to
        // the dock, so nothing polls it while nobody looks.
        if entered {
            self.ask_recycle_bin(ui, false);
        }
        let o = self.views[vi]
            .view
            .origin(self.views[vi].layout.rest_length);
        let hit = layout::hit(&self.views[vi].layout, main - o)
            .filter(|&i| self.live_item(i).is_some())
            .filter(|_| self.views[vi].inside);
        let editing = self.anim.edit.is_some();
        match kind {
            Mouse::Move => {
                let threshold = if editing {
                    DRAG_START / 2.0
                } else {
                    DRAG_START
                };
                if let Some(p) = &self.press
                    && self.drag.is_none()
                    && p.view == vi
                    && ((p.at.0 - main).abs() > threshold || (p.at.1 - cross).abs() > threshold)
                    && self
                        .items
                        .get(p.item)
                        .is_some_and(|it| it.pinned && it.kind == ItemKind::App)
                {
                    self.drag = Some(Drag {
                        view: vi,
                        item: p.item,
                        main,
                        cross,
                    });
                }
                if let Some(d) = &mut self.drag {
                    d.main = main;
                    d.cross = cross;
                }
            }
            Mouse::LeftDown => {
                self.press = hit.map(|item| Press {
                    view: vi,
                    item,
                    at: (main, cross),
                });
                if self.press.is_some() {
                    // Keep the pointer while the button is down so a pin can leave the dock.
                    // SAFETY: capturing for our own window while its button is down.
                    let _ = unsafe { SetCapture(hwnd) };
                }
            }
            Mouse::LeftUp => {
                release_pointer();
                let press = self.press.take();
                if let Some(drag) = self.drag.take() {
                    if off_dock(&self.views[drag.view], drag.cross) {
                        self.unpin_at(ui, drag.item);
                    } else {
                        self.finish_drag(ui, &drag);
                    }
                } else if editing {
                    self.edit_click(ui, vi, main, cross);
                } else if let (Some(p), Some(h)) = (press, hit)
                    && p.item == h
                {
                    self.click(ui, vi, h);
                }
            }
            Mouse::RightUp => {
                self.press = None;
                self.open_menu(vi, hit);
            }
            Mouse::MiddleUp => {
                if let Some(item) = hit.and_then(|i| self.items.get(i))
                    && item.kind == ItemKind::App
                {
                    let target = item.target.clone();
                    let key = item.key.clone();
                    if actions::open(&target, None) {
                        self.play(&key, Trigger::Launch);
                    }
                }
            }
            Mouse::Wheel(_) => {}
        }
        let tag = if self.drag.is_none() && self.popup.is_none() && !editing {
            hit
        } else {
            None
        };
        if let Some(i) = tag
            && tag != self.views[vi].tag_item
        {
            if let Some(key) = self.items.get(i).map(|it| it.key.clone()) {
                self.play(&key, Trigger::Mouseover);
            }
            self.prefetch_jump(i);
        }
        self.views[vi].tag_item = tag;
        let over = if self.views[vi].inside { hit } else { None };
        self.hover_dock(ui, vi, over);
        Self::arm_hide(ui);
    }

    pub(super) fn on_leave(&mut self, ui: &Ui, hwnd: HWND) {
        if self.is_preview_window(hwnd) {
            self.preview_leave(ui, hwnd);
            return;
        }
        if let Some(vi) = self.view_of(hwnd) {
            if self.drag.as_ref().is_some_and(|d| d.view == vi) {
                // The pointer is held: a dragged pin may travel off the dock and come back.
                return;
            }
            let l = &mut self.views[vi];
            l.pointer = None;
            l.inside = false;
            l.tag_item = None;
            self.press = None;
            self.hover_off_dock(ui);
            Self::arm_hide(ui);
        }
    }

    /// Something else took the pointer mid-press: the drag ends without a drop.
    pub(super) fn on_capture_lost(&mut self, ui: &Ui, hwnd: HWND) {
        let Some(vi) = self.view_of(hwnd) else {
            return;
        };
        if self.drag.as_ref().is_some_and(|d| d.view == vi)
            || self.press.as_ref().is_some_and(|p| p.view == vi)
        {
            self.drag = None;
            self.press = None;
            let l = &mut self.views[vi];
            l.pointer = None;
            l.inside = false;
            l.tag_item = None;
            Self::arm_hide(ui);
        }
    }

    // Leaving the edge hides only after a short grace, so a pointer that brushes past stays calm.
    pub(super) fn arm_hide(ui: &Ui) {
        // SAFETY: a one-shot timer of our own control window.
        let _ = unsafe { SetTimer(Some(ui.control), TIMER_HIDE, HIDE_MS, None) };
    }

    // Customize mode: Done ends it, a badge unpins, anything else does nothing.
    fn edit_click(&mut self, ui: &Ui, vi: usize, main: f32, cross: f32) {
        let l = &self.views[vi];
        if let Some((dm, dc, w, h)) = l.view.done_at
            && edit_mode::on_done((dm, dc), w, h, main, cross)
        {
            self.anim.edit = None;
            return;
        }
        let m = l.view.metrics;
        let o = l.view.origin(l.layout.rest_length);
        let hit = l.layout.slots.iter().enumerate().find(|(i, s)| {
            self.live_item(*i)
                .is_some_and(|it| it.pinned && it.kind == ItemKind::App)
                && {
                    let badge =
                        edit_mode::badge_center(o + s.center, m.margin + m.pad, m.icon * s.scale);
                    edit_mode::on_badge(badge, main, cross, m.icon)
                }
        });
        if let Some((i, _)) = hit {
            self.unpin_at(ui, i);
        }
    }

    /// Unpins the item at shown index `i` with a puff.
    pub(super) fn unpin_at(&mut self, ui: &Ui, i: usize) {
        let Some(item) = self.live_item(i).cloned() else {
            return;
        };
        if !item.pinned || item.kind != ItemKind::App {
            return;
        }
        self.anim.poof(&item, i, Instant::now());
        // Show the result at once; Flash.exe persists it and echoes the config.
        self.config.dock.pins.retain(|p| p.key != item.key);
        self.rescan(ui);
        self.reshow();
        Self::patch(ui, serde_json::json!({ "op": "unpin", "match": item.key }));
    }

    pub(super) fn click(&mut self, ui: &Ui, vi: usize, index: usize) {
        let Some(item) = self.live_item(index).cloned() else {
            return;
        };
        self.hover_clicked(ui);
        if item.kind != ItemKind::App || item.windows.len() < 2 {
            self.close_preview(ui);
        }
        match item.kind {
            ItemKind::App => match item.windows.len() {
                0 => {
                    if actions::open(&item.target, None) {
                        self.play(&item.key, Trigger::Launch);
                    } else {
                        ui.send(fault("launch_failed"));
                    }
                }
                1 => {
                    let w = item.windows[0];
                    // SAFETY: plain query.
                    let minimized = unsafe { IsIconic(HWND(w as *mut _)) }.as_bool();
                    if minimized {
                        self.play(&item.key, Trigger::Restore);
                        self.restore(vi, index, w);
                    } else if item.active {
                        self.minimize(vi, index, w);
                    } else {
                        actions::activate(w);
                    }
                }
                _ => self.toggle_preview(ui, vi, index),
            },
            ItemKind::Stack => self.open_stack(vi, index),
            ItemKind::RecycleBin => {
                let _ = actions::open(model::RECYCLE_BIN_TARGET, None);
            }
            ItemKind::Button(super::super::shell_buttons::ShellButton::Tray) => {
                self.play(
                    super::super::shell_buttons::ShellButton::Tray.key(),
                    Trigger::Restore,
                );
                let (anchor, work, above) = self.anchor(vi, index);
                self.tray_request = Some(crate::topbar::tray_popup::TrayAnchor {
                    x: anchor.x,
                    y: anchor.y,
                    work,
                    scale: self.views[vi].view.scale,
                    above,
                });
            }
            ItemKind::Button(b) => self.press_button(ui, b),
            ItemKind::Divider => {}
        }
    }
}
