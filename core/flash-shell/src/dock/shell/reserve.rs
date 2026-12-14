//! Reserve Space: while the dock is always shown, each dock window registers as an app bar and
//! keeps the pill's strip (pill plus its gap to the edge) out of the work area, so maximized
//! windows stop above the dock. The strip is given back before a dock window is destroyed and
//! whenever the setting, auto-hide or Game Mode says so, and on exit. The dock windows are always
//! placed as if the strip were not reserved, so reserving never moves the dock or rebuilds it.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;

use super::super::config::{AutoHide, Edge};
use super::super::system::Monitor;
use super::{Dock, Live};
use crate::appbar::{self, Rect};
use crate::taskbar::AppBar;
use crate::ui::{Report, Ui, WM_APPBAR};
use crate::units::px;

/// `ABN_POSCHANGED`: another bar or the taskbar moved; ours must query and set again.
const ABN_POSCHANGED: u32 = 1;
/// Notifications this soon after our own placement are its echo.
const ECHO: Duration = Duration::from_millis(500);

struct Held {
    hwnd: HWND,
    monitor: isize,
    edge: appbar::Edge,
    bounds: Rect,
    thickness: i32,
    bar: AppBar,
    strip: Option<Rect>,
}

/// The app bars the dock holds now.
#[derive(Default)]
pub(super) struct Bars {
    held: Vec<Held>,
    reported: u32,
    placed: Option<Instant>,
}

fn rect(r: windows::Win32::Foundation::RECT) -> Rect {
    Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

fn edge(e: Edge) -> appbar::Edge {
    match e {
        Edge::Bottom => appbar::Edge::Bottom,
        Edge::Left => appbar::Edge::Left,
        Edge::Right => appbar::Edge::Right,
    }
}

impl Bars {
    /// `m` as if the dock reserved nothing on it: the work area grows back over our own strip.
    pub(super) fn unreserve(&self, mut m: Monitor) -> Monitor {
        for h in self.held.iter().filter(|h| h.monitor == m.handle) {
            let Some(s) = h.strip else { continue };
            match h.edge {
                appbar::Edge::Bottom => m.work.bottom = m.work.bottom.max(s.bottom),
                appbar::Edge::Left => m.work.left = m.work.left.min(s.left),
                appbar::Edge::Right => m.work.right = m.work.right.max(s.right),
                appbar::Edge::Top => m.work.top = m.work.top.min(s.top),
            }
        }
        m
    }

    fn report(&mut self, ui: &Ui) {
        let px = self
            .held
            .iter()
            .filter_map(|h| h.strip.map(|s| s.width().min(s.height())))
            .max()
            .and_then(|p| u32::try_from(p).ok())
            .unwrap_or(0);
        if px != self.reported {
            self.reported = px;
            let _ = ui.reports.send(Report::AppBar(px));
        }
    }

    /// Gives every strip back.
    pub(super) fn release_all(&mut self, ui: Option<&Ui>) {
        for mut h in self.held.drain(..) {
            h.bar.release(h.edge, h.bounds);
        }
        if let Some(ui) = ui {
            self.report(ui);
        }
    }

    fn place(h: &mut Held) {
        h.strip = h.bar.place(h.edge, h.bounds, h.thickness);
    }

    /// Holds a strip for every view when `want`, none otherwise.
    pub(super) fn sync(&mut self, ui: &Ui, views: &[Live], want: bool) {
        if !want {
            if !self.held.is_empty() {
                self.release_all(Some(ui));
            }
            return;
        }
        let mut changed = false;
        for l in views {
            let v = &l.view;
            let thickness = px(v.metrics.margin + v.metrics.thickness);
            if let Some(h) = self.held.iter_mut().find(|h| h.hwnd == v.hwnd) {
                if h.thickness != thickness {
                    h.thickness = thickness;
                    Self::place(h);
                    changed = true;
                }
                continue;
            }
            let Some(bar) = AppBar::register(v.hwnd.0, WM_APPBAR) else {
                continue;
            };
            let mut h = Held {
                hwnd: v.hwnd,
                monitor: v.monitor.handle,
                edge: edge(v.edge),
                bounds: rect(v.monitor.bounds),
                thickness,
                bar,
                strip: None,
            };
            Self::place(&mut h);
            self.held.push(h);
            changed = true;
        }
        if changed {
            self.placed = Some(Instant::now());
        }
        self.report(ui);
    }

    /// The shell says bars moved: query and set again (our own placement's echo is ignored).
    pub(super) fn notified(&mut self, ui: &Ui, hwnd: HWND, code: u32) {
        if code != ABN_POSCHANGED || self.placed.is_some_and(|at| at.elapsed() < ECHO) {
            return;
        }
        if let Some(h) = self.held.iter_mut().find(|h| h.hwnd == hwnd) {
            Self::place(h);
            self.placed = Some(Instant::now());
        }
        self.report(ui);
    }
}

impl Drop for Bars {
    fn drop(&mut self) {
        self.release_all(None);
    }
}

impl Dock {
    /// Whether the dock should hold its strip now.
    pub(super) fn wants_reserve(&self) -> bool {
        let d = &self.config.dock;
        d.enabled
            && d.reserve
            && d.auto_hide == AutoHide::Never
            && !self.game
            && !self.views.is_empty()
    }

    /// Brings the app bars in line with the settings and the views.
    pub(super) fn sync_reserve(&mut self, ui: &Ui) {
        let want = self.wants_reserve();
        self.bars.sync(ui, &self.views, want);
    }
}
