//! The dock's side of window previews: hovering a running app arms a one-shot timer that opens
//! its popup (500 ms from rest, 100 ms when another is already open), the pointer has a short
//! grace to travel between icon and popup, resting on a card peeks its window, and Escape, a
//! click elsewhere or a foreground change closes it. The popup never takes focus, so it gets no
//! keys: while it is open a low-level keyboard hook watches for Escape and passes every key on
//! untouched; it is removed with the popup, so nothing runs while none is open.

use std::cell::Cell;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, HC_ACTION, HHOOK, HWND_TOPMOST, IsIconic, KBDLLHOOKSTRUCT, KillTimer,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetTimer, SetWindowPos, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN,
};

use super::super::actions;
use super::super::config::Edge;
use super::super::model::ItemKind;
use super::super::preview::hover::{self, Target, Timer};
use super::super::preview::layout::Side;
use super::super::preview::{Outcome, Place, Preview, Source};
use super::super::system;
use super::{Dock, Popup};
use crate::ui::{self, Event, Mouse, Ui};
use crate::units::size;

/// Opens (or switches) the hovered app's popup.
pub(super) const TIMER_PREVIEW_OPEN: usize = 5;
/// Closes the popup once the pointer has left it and its icon.
pub(super) const TIMER_PREVIEW_CLOSE: usize = 6;
/// Peeks the window of the card the pointer rests on.
pub(super) const TIMER_PEEK: usize = 8;

thread_local! {
    static ESCAPE_HOOK: Cell<Option<HHOOK>> = const { Cell::new(None) };
}

/// Hears Escape for the open popup; every key goes on to its window unchanged.
extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == i32::try_from(HC_ACTION).unwrap_or(0)
        && u32::try_from(wparam.0).is_ok_and(|m| m == WM_KEYDOWN)
    {
        // SAFETY: for HC_ACTION, lParam points to a KBDLLHOOKSTRUCT valid during this call.
        let vk = unsafe { (*(lparam.0 as *const KBDLLHOOKSTRUCT)).vkCode };
        if vk == u32::from(VK_ESCAPE.0) {
            ui::push(Event::Key(HWND::default(), u32::from(VK_ESCAPE.0)));
        }
    }
    // SAFETY: passing the event on, as the hook contract requires.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Installs (`on`) or removes the Escape hook; idempotent.
fn hear_escape(on: bool) {
    ESCAPE_HOOK.with(|slot| match (on, slot.get()) {
        (true, None) => {
            // SAFETY: a low-level hook on this thread's own message loop, with this module's
            // handle; removed by the call below.
            let hook = unsafe {
                GetModuleHandleW(None).ok().and_then(|m| {
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(m.into()), 0).ok()
                })
            };
            slot.set(hook);
        }
        (false, Some(hook)) => {
            // SAFETY: the hook installed above, removed once.
            let _ = unsafe { UnhookWindowsHookEx(hook) };
            slot.set(None);
        }
        _ => {}
    });
}

fn set(ui: &Ui, id: usize, timer: Timer) {
    // SAFETY: (re)arming or stopping a timer of our own control window.
    unsafe {
        match timer {
            Timer::Keep => {}
            Timer::Set(ms) => {
                let _ = SetTimer(Some(ui.control), id, ms, None);
            }
            Timer::Kill => {
                let _ = KillTimer(Some(ui.control), id);
            }
        }
    }
}

fn plan(ui: &Ui, p: hover::Plan) {
    set(ui, TIMER_PREVIEW_OPEN, p.open);
    set(ui, TIMER_PREVIEW_CLOSE, p.close);
}

impl Dock {
    fn preview_mut(&mut self) -> Option<&mut Preview> {
        match &mut self.popup {
            Some(Popup::Preview(p)) => Some(p),
            _ => None,
        }
    }

    /// The pointer is on dock view `vi` over shown item `hit` (or none).
    pub(super) fn hover_dock(&mut self, ui: &Ui, vi: usize, hit: Option<usize>) {
        if self.hover.shown().is_some() && self.preview_mut().is_none() {
            self.hover.closed();
        }
        let busy = self.drag.is_some()
            || self.press.is_some()
            || self.anim.edit.is_some()
            || matches!(self.popup, Some(Popup::Menu(..)));
        let target = if busy {
            None
        } else {
            hit.and_then(|i| self.live_item(i))
                .filter(|it| it.kind == ItemKind::App && !it.windows.is_empty())
                .map(|it| Target {
                    view: vi,
                    key: it.key.clone(),
                })
                .or_else(|| self.over_shown_column(vi))
        };
        plan(ui, self.hover.on_icon(target));
    }

    /// The shown popup's app when the pointer is anywhere in its icon's column of the dock
    /// window (for instance above the icon, on the way up to the popup).
    fn over_shown_column(&self, vi: usize) -> Option<Target> {
        let shown = self.hover.shown()?.clone();
        if shown.view != vi {
            return None;
        }
        let l = self.views.get(vi)?;
        let (main, _) = l.pointer?;
        let i = self.items.iter().position(|it| it.key == shown.key)?;
        let s = l.layout.slots.get(i)?;
        let o = l.view.origin(l.layout.rest_length);
        let half = s.extent / 2.0;
        (main >= o + s.center - half && main <= o + s.center + half).then_some(shown)
    }

    /// The pointer left every dock icon (it left the dock window).
    pub(super) fn hover_off_dock(&mut self, ui: &Ui) {
        plan(ui, self.hover.on_icon(None));
    }

    /// An icon was clicked: its hover opens nothing until the pointer moves on.
    pub(super) fn hover_clicked(&mut self, ui: &Ui) {
        plan(ui, self.hover.clicked());
    }

    /// Opens the popup for shown item `index` on view `vi` now.
    pub(super) fn open_preview(&mut self, ui: &Ui, vi: usize, index: usize) {
        let (Some(gfx), Some(host)) = (self.gfx.clone(), self.host.clone()) else {
            return;
        };
        let Some(item) = self.live_item(index).cloned() else {
            return;
        };
        if item.windows.is_empty() || vi >= self.views.len() {
            return;
        }
        let (anchor, work, _) = self.anchor(vi, index);
        let side = match self.views[vi].view.edge {
            Edge::Bottom => Side::Above,
            Edge::Left => Side::Right,
            Edge::Right => Side::Left,
        };
        let scale = self.views[vi].view.scale;
        let rest = size(self.views[vi].view.metrics.icon);
        let place = Place {
            anchor,
            side,
            work,
            scale,
            dark: self.dark(),
            fill: self.fill(scale),
        };
        // The old popup goes first: its thumbnails and window are released before new ones.
        if matches!(self.popup, Some(Popup::Preview(_))) {
            self.popup = None;
        }
        let source = Source {
            view: vi,
            key: &item.key,
            windows: &item.windows,
            icon: self.bitmaps.get(&(item.icon.clone(), rest)),
        };
        match Preview::open(&gfx, &host, &source, place) {
            Ok(p) => {
                self.popup = Some(Popup::Preview(p));
                self.hover.opened(Target {
                    view: vi,
                    key: item.key,
                });
                hear_escape(true);
            }
            Err(_) => self.close_preview(ui),
        }
    }

    /// Toggles the popup from a click on an app with several windows.
    pub(super) fn toggle_preview(&mut self, ui: &Ui, vi: usize, index: usize) {
        let key = self.items.get(index).map(|it| it.key.clone());
        let open_here = self
            .hover
            .shown()
            .is_some_and(|t| Some(&t.key) == key.as_ref())
            && self.preview_mut().is_some();
        if open_here {
            self.close_preview(ui);
        } else {
            self.open_preview(ui, vi, index);
        }
    }

    /// Closes the popup (and its peek) if one is open.
    pub(super) fn close_preview(&mut self, ui: &Ui) {
        if matches!(self.popup, Some(Popup::Preview(_))) {
            self.popup = None;
        }
        self.hover.closed();
        hear_escape(false);
        for id in [TIMER_PREVIEW_CLOSE, TIMER_PEEK] {
            set(ui, id, Timer::Kill);
        }
    }

    /// Forgets every preview and timer (the docks are rebuilt or torn down).
    pub(super) fn reset_previews(&mut self, ui: &Ui) {
        self.close_preview(ui);
        set(ui, TIMER_PREVIEW_OPEN, Timer::Kill);
        self.hover.reset();
    }

    /// Whether `hwnd` is the popup or its peek veil.
    pub(super) fn is_preview_window(&self, hwnd: HWND) -> bool {
        matches!(&self.popup, Some(Popup::Preview(p)) if p.hwnd == hwnd || p.peek_hwnd() == Some(hwnd))
    }

    /// A pointer event on the popup or its veil.
    pub(super) fn preview_mouse(&mut self, ui: &Ui, hwnd: HWND, kind: Mouse, x: i32, y: i32) {
        let Some(gfx) = self.gfx.clone() else { return };
        let Some(p) = self.preview_mut() else { return };
        if p.peek_hwnd() == Some(hwnd) {
            // The veil covers the screen; any click on it is a click elsewhere.
            if matches!(kind, Mouse::LeftUp | Mouse::RightUp | Mouse::MiddleUp) {
                self.close_preview(ui);
            }
            return;
        }
        let glass = p.on_glass(crate::units::f(x), crate::units::f(y));
        let (outcome, changed) = p.on_mouse(&gfx, kind, x, y);
        let peeking = p.peeking();
        if changed {
            if peeking {
                // Once a peek shows, it follows the pointer from card to card at once.
                p.set_peek(&gfx, true);
                self.raise_docks();
            } else {
                let has = p.hovered_window().is_some();
                set(
                    ui,
                    TIMER_PEEK,
                    if has {
                        Timer::Set(hover::PEEK_MS)
                    } else {
                        Timer::Kill
                    },
                );
            }
        }
        plan(ui, self.hover.on_card(glass));
        match outcome {
            Outcome::Stay => {}
            Outcome::Activate(w) => {
                self.close_preview(ui);
                // SAFETY: plain query; a stale handle reads as not minimized.
                let minimized = unsafe { IsIconic(HWND(w as *mut _)) }.as_bool();
                if !minimized && system::foreground() == w {
                    actions::minimize(w);
                } else {
                    actions::activate(w);
                }
            }
            Outcome::Close(w) => {
                if let Some(p) = self.preview_mut() {
                    p.set_peek(&gfx, false);
                }
                actions::close(w);
            }
            Outcome::Dismiss => self.close_preview(ui),
        }
    }

    /// The pointer left the popup window.
    pub(super) fn preview_leave(&mut self, ui: &Ui, hwnd: HWND) {
        let Some(gfx) = self.gfx.clone() else { return };
        let Some(p) = self.preview_mut() else { return };
        if p.hwnd != hwnd {
            return;
        }
        p.on_leave(&gfx);
        set(ui, TIMER_PEEK, Timer::Kill);
        plan(ui, self.hover.on_card(false));
    }

    /// Handles a preview timer; false when `id` is not one.
    pub(super) fn preview_timer(&mut self, ui: &Ui, id: usize) -> bool {
        match id {
            TIMER_PREVIEW_OPEN => {
                if let Some(t) = self.hover.due_open()
                    && let Some(i) = self.items.iter().position(|it| it.key == t.key)
                {
                    self.open_preview(ui, t.view, i);
                }
            }
            TIMER_PREVIEW_CLOSE => {
                if self.hover.due_close() {
                    self.close_preview(ui);
                }
            }
            TIMER_PEEK => {
                if let Some(gfx) = self.gfx.clone()
                    && let Some(p) = self.preview_mut()
                {
                    p.set_peek(&gfx, true);
                    self.raise_docks();
                }
            }
            _ => return false,
        }
        true
    }

    /// After a rescan: the popup follows its app's windows (a closed one loses its card) and
    /// goes away with the app.
    pub(super) fn refresh_preview(&mut self, ui: &Ui) {
        let Some((key, view, windows)) = (match &self.popup {
            Some(Popup::Preview(p)) => Some((p.key.clone(), p.view, p.windows.clone())),
            _ => None,
        }) else {
            return;
        };
        let now = self
            .items
            .iter()
            .position(|it| it.key == key)
            .and_then(|i| self.live_item(i).map(|it| (i, it.windows.clone())));
        match now {
            Some((i, w)) if !w.is_empty() => {
                if w != windows {
                    self.open_preview(ui, view, i);
                }
            }
            _ => self.close_preview(ui),
        }
    }

    /// Puts every dock window back above the peek veil, without activating anything.
    fn raise_docks(&self) {
        for l in &self.views {
            // SAFETY: re-ordering our own window without moving, sizing or activating it.
            let _ = unsafe {
                SetWindowPos(
                    l.view.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
        }
        if let Some(Popup::Preview(p)) = &self.popup {
            // SAFETY: as above, for the popup, so it stays above the docks it overlaps.
            let _ = unsafe {
                SetWindowPos(
                    p.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
        }
    }
}
