//! The dock controller on the UI thread: it owns the devices, one [`View`] per monitor, the
//! window tracker, the icon and jump list workers and the app bars; turns pointer input into
//! magnification, clicks, drags, menus and previews; runs the springs and icon effects; and
//! decides when the dock slides away.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use serde_json::json;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    DeregisterShellHookWindow, DestroyWindow, GetWindowRect, KillTimer, SetTimer, WS_EX_TOOLWINDOW,
    WS_POPUP,
};

use super::actions;
use super::animator::Animator;
use super::config::{AutoHide, MonitorMode, ShellConfig};
use super::effects::Trigger;
use super::genie_fx::{Picture, Run};
use super::jump;
use super::layout::{self, Layout};
use super::menu::Menu;
use super::model::{self, AppWindow, IconSource, Item, ItemKind};
use super::motion::{self, Spring};
use super::preview::Preview;
use super::shell_buttons;
use super::system::{self, Monitor};
use super::tracker::{Change, Tracker};
use super::view::View;
use crate::gfx::Gfx;
use crate::glass::engine::Host;
use crate::glass::math::{self, Fill, Style};
use crate::icons::{Icons, Image};
use crate::ipc::HelperMessage;
use crate::jumplist::Jumper;
use crate::ui::{self, Report, Ui};
use crate::units::size;

mod extras;
mod frame;
mod input;
mod popups;
mod reserve;

const TIMER_RESCAN: usize = 1;
const TIMER_OVERLAP: usize = 2;
const TIMER_HIDE: usize = 3;
const TIMER_CURSOR: usize = 4;
const DRAG_START: f32 = 6.0;

/// Pointer and motion state of one view.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent pointer and window conditions"
)]
struct Live {
    view: View,
    hover: Spring,
    glint: Spring,
    slide: Spring,
    tag: Spring,
    pointer: Option<(f32, f32)>,
    inside: bool,
    at_edge: bool,
    overlapped: bool,
    fullscreen: bool,
    tag_item: Option<usize>,
    layout: Layout,
}

struct Press {
    view: usize,
    item: usize,
    at: (f32, f32),
}

struct Drag {
    view: usize,
    item: usize,
    main: f32,
    cross: f32,
}

enum Popup {
    Menu(Menu, usize, Option<usize>),
    Preview(Preview),
}

/// The dock.
pub struct Dock {
    config: ShellConfig,
    game: bool,
    gfx: Option<Gfx>,
    host: Option<Host>,
    tracker: Option<Tracker>,
    icons: Option<Icons>,
    views: Vec<Live>,
    base: Vec<Item>,
    items: Vec<Item>,
    ghost: Vec<bool>,
    windows: Vec<AppWindow>,
    foreground: isize,
    recycle: Option<bool>,
    bitmaps: HashMap<(IconSource, u32), Image>,
    asked: HashSet<(IconSource, u32)>,
    failed: HashSet<IconSource>,
    anim: Animator,
    press: Option<Press>,
    drag: Option<Drag>,
    popup: Option<Popup>,
    last: Instant,
    shown: bool,
    cursor_monitor: isize,
    stack_cache: Vec<String>,
    render_fault: bool,
    jumps: jump::Cache,
    jumper: Option<Jumper>,
    menu_jumps: Vec<String>,
    menu_app: Option<String>,
    bars: reserve::Bars,
    genie: Option<Run>,
    pictures: HashMap<isize, Picture>,
    hook: Option<HWND>,
    seen: HashMap<isize, u64>,
    next_seen: u64,
}

impl Dock {
    /// A dock with nothing on screen until the first `config` turns it on.
    #[must_use]
    pub fn new(_: &Ui) -> Self {
        Self {
            config: ShellConfig::default(),
            game: false,
            gfx: None,
            host: None,
            tracker: None,
            icons: None,
            views: Vec::new(),
            base: Vec::new(),
            items: Vec::new(),
            ghost: Vec::new(),
            windows: Vec::new(),
            foreground: 0,
            recycle: None,
            bitmaps: HashMap::new(),
            asked: HashSet::new(),
            failed: HashSet::new(),
            anim: Animator::default(),
            press: None,
            drag: None,
            popup: None,
            last: Instant::now(),
            shown: false,
            cursor_monitor: 0,
            stack_cache: Vec::new(),
            render_fault: false,
            jumps: jump::Cache::default(),
            jumper: None,
            menu_jumps: Vec::new(),
            menu_app: None,
            bars: reserve::Bars::default(),
            genie: None,
            pictures: HashMap::new(),
            hook: None,
            seen: HashMap::new(),
            next_seen: 0,
        }
    }

    fn dark(&self) -> bool {
        self.config.theme.dark.unwrap_or_else(system::system_dark)
    }

    fn fill(&self, scale: f32) -> Fill {
        let transparency = self
            .config
            .theme
            .transparency
            .unwrap_or_else(system::transparency);
        math::resolve(
            Style {
                mode: self.config.dock.glass,
                dark: self.dark(),
                transparency,
                opacity: self.config.dock.glass_opacity,
            },
            scale,
        )
    }

    fn apply(&mut self, ui: &Ui, next: ShellConfig) {
        let geometry_changed = {
            let (a, b) = (&self.config.dock, &next.dock);
            a.edge != b.edge
                || a.monitors != b.monitors
                || (a.icon_size - b.icon_size).abs() > 0.01
                || (a.spacing - b.spacing).abs() > 0.01
                || (a.magnification - b.magnification).abs() > 0.01
                || a.enabled != b.enabled
        };
        self.config = next;
        if !self.config.dock.enabled {
            self.tear_down(ui);
            return;
        }
        if self.gfx.is_none() && !self.start_devices(ui) {
            return;
        }
        if geometry_changed || self.views.is_empty() {
            self.rebuild_views(ui);
        }
        self.restyle(ui);
        self.rescan(ui);
        self.sync_reserve(ui);
        actions::query_recycle_bin(ui.courier.clone());
    }

    fn start_devices(&mut self, ui: &Ui) -> bool {
        let Ok(gfx) = Gfx::new() else {
            ui.send(fault("gpu_unavailable"));
            return false;
        };
        let Ok(host) = Host::new(&gfx) else {
            ui.send(fault("compositor_unavailable"));
            return false;
        };
        self.gfx = Some(gfx);
        self.host = Some(host);
        self.tracker = Some(Tracker::new());
        self.icons = Icons::spawn(ui.courier.clone());
        self.jumper = Jumper::spawn(ui.courier.clone());
        // A hidden window of our own hears which windows flash for attention.
        self.hook = ui::create_window(WS_EX_TOOLWINDOW, WS_POPUP, None, 0);
        if let Some(h) = self.hook
            && !ui::hear_shell(h)
        {
            ui.send(fault("attention_unavailable"));
        }
        true
    }

    fn tear_down(&mut self, ui: &Ui) {
        self.bars.release_all(Some(ui));
        self.finish_genie();
        self.popup = None;
        self.views.clear();
        self.tracker = None;
        self.icons = None;
        self.jumper = None;
        if let Some(h) = self.hook.take() {
            // SAFETY: unregistering and destroying our own hook window once.
            unsafe {
                let _ = DeregisterShellHookWindow(h);
                let _ = DestroyWindow(h);
            }
        }
        self.host = None;
        self.gfx = None;
        self.bitmaps.clear();
        self.asked.clear();
        self.failed.clear();
        self.anim.clear();
        self.anim.edit = None;
        self.pictures.clear();
        self.report_shown(ui, false);
    }

    fn report_shown(&mut self, ui: &Ui, shown: bool) {
        if self.shown != shown {
            self.shown = shown;
            let _ = ui.reports.send(Report::DockShown(shown));
        }
    }

    fn wanted_monitors(&mut self) -> Vec<Monitor> {
        let all: Vec<Monitor> = system::monitors()
            .into_iter()
            .map(|m| self.bars.unreserve(m))
            .collect();
        match self.config.dock.monitors {
            MonitorMode::All => all,
            MonitorMode::Primary => all.into_iter().take(1).collect(),
            MonitorMode::Cursor => {
                let at = system::monitor_at(system::cursor());
                self.cursor_monitor = at;
                let pick: Vec<Monitor> = all.iter().filter(|m| m.handle == at).copied().collect();
                if pick.is_empty() {
                    all.into_iter().take(1).collect()
                } else {
                    pick
                }
            }
        }
    }

    fn rebuild_views(&mut self, ui: &Ui) {
        // Read the monitors as if nothing were reserved before giving the strips back: the shell
        // updates the work area after a release on its own time, so a read after it can still
        // see our strip.
        let monitors = self.wanted_monitors();
        // Strips belong to the windows about to go: give them back first.
        self.bars.release_all(Some(ui));
        self.popup = None;
        self.views.clear();
        let (Some(gfx), Some(host)) = (&self.gfx, &self.host) else {
            return;
        };
        let d = &self.config.dock;
        for m in monitors {
            match View::new(
                gfx,
                host,
                m,
                d.edge,
                d.icon_size,
                d.spacing,
                d.magnification,
            ) {
                Ok(view) => {
                    let hide = d.auto_hide != AutoHide::Never;
                    self.views.push(Live {
                        view,
                        hover: Spring::new(0.0, motion::SNAPPY),
                        glint: Spring::new(0.0, motion::SNAPPY),
                        slide: Spring::new(if hide { 1.0 } else { 0.0 }, motion::FLUID),
                        tag: Spring::new(0.0, motion::SNAPPY),
                        pointer: None,
                        inside: false,
                        at_edge: false,
                        overlapped: false,
                        fullscreen: false,
                        tag_item: None,
                        layout: Layout {
                            slots: Vec::new(),
                            start: 0.0,
                            length: 0.0,
                            rest_length: 0.0,
                        },
                    });
                }
                Err(_) => ui.send(fault("dock_window_failed")),
            }
        }
        // SAFETY: (un)setting a timer of our own control window.
        unsafe {
            if self.config.dock.monitors == MonitorMode::Cursor {
                let _ = SetTimer(Some(ui.control), TIMER_CURSOR, 400, None);
            } else {
                let _ = KillTimer(Some(ui.control), TIMER_CURSOR);
            }
        }
        let shown = !self.views.is_empty();
        self.report_shown(ui, shown);
        self.sync_reserve(ui);
    }

    fn restyle(&mut self, ui: &Ui) {
        let dark = self.dark();
        let Some(host) = &self.host else {
            return;
        };
        let mut failed = false;
        let fills: Vec<Fill> = self.views.iter().map(|l| self.fill(l.view.scale)).collect();
        for (l, fill) in self.views.iter_mut().zip(fills) {
            if l.view.set_style(host, dark, fill).is_err() {
                failed = true;
            }
        }
        if failed {
            ui.send(fault("glass_failed"));
        }
    }

    fn rescan(&mut self, ui: &Ui) {
        let Some(tracker) = &mut self.tracker else {
            return;
        };
        let (mut windows, fg) = tracker.scan();
        // The scan comes in z-order, which changes on every activation; running apps keep the
        // order their windows first appeared in, so the dock does not shift under the pointer.
        for w in &windows {
            if !self.seen.contains_key(&w.handle) {
                self.next_seen += 1;
                self.seen.insert(w.handle, self.next_seen);
            }
        }
        self.seen
            .retain(|h, _| windows.iter().any(|w| w.handle == *h));
        windows.sort_by_key(|w| self.seen.get(&w.handle).copied().unwrap_or(u64::MAX));
        self.windows = windows;
        self.foreground = fg;
        let d = &self.config.dock;
        let recycle = d.recycle_bin.then_some(self.recycle.unwrap_or(false));
        let built = model::build(&d.pins, &self.windows, fg, &d.stacks, recycle);
        let base = shell_buttons::decorate(built, &d.buttons);
        if base != self.base {
            self.anim.arrive(&self.base, &base, Instant::now());
            self.base = base;
            self.reshow();
            if self.drag.is_some() || self.press.is_some() {
                self.drag = None;
                self.press = None;
                input::release_pointer();
            }
        }
        self.check_overlap();
        let _ = ui;
    }

    /// Rebuilds the shown list from the model and the leaving ghosts.
    fn reshow(&mut self) {
        let shown = self.anim.shown(&self.base);
        if shown.items != self.items || shown.ghost != self.ghost {
            self.items = shown.items;
            self.ghost = shown.ghost;
            self.request_icons();
        }
    }

    fn icon_sizes(&self) -> Vec<u32> {
        let mut out = Vec::new();
        for l in &self.views {
            let rest = size(l.view.metrics.icon);
            let big = size(l.view.metrics.icon * (1.0 + self.config.dock.magnification));
            for s in [rest, big] {
                if !out.contains(&s) {
                    out.push(s);
                }
            }
        }
        out
    }

    fn request_icons(&mut self) {
        let sizes = self.icon_sizes();
        let Some(icons) = &self.icons else {
            return;
        };
        for item in &self.items {
            if !matches!(item.icon, IconSource::File(_) | IconSource::Shell(_)) {
                continue;
            }
            for &s in &sizes {
                let key = (item.icon.clone(), s);
                if self.asked.insert(key.clone()) {
                    icons.request(key.0, s);
                }
            }
        }
    }

    fn check_overlap(&mut self) {
        let fullscreen = system::fullscreen_monitor();
        let windows: Vec<RECT> = self
            .windows
            .iter()
            .filter(|w| !w.minimized)
            .filter_map(|w| frame_rect(w.handle))
            .collect();
        for l in &mut self.views {
            let pill = l
                .view
                .pill_screen_rect(l.layout.rest_length.max(l.view.metrics.thickness));
            l.overlapped = windows.iter().any(|r| system::overlap(*r, pill) > 0);
            l.fullscreen = fullscreen == Some(l.view.monitor.handle);
        }
    }

    fn view_of(&self, hwnd: HWND) -> Option<usize> {
        self.views.iter().position(|l| l.view.hwnd == hwnd)
    }

    /// Whether `(main, cross)` is over the dock itself (pill or a magnified icon).
    fn over_dock(l: &Live, main: f32, cross: f32) -> bool {
        let m = &l.view.metrics;
        let o = l.view.origin(l.layout.rest_length);
        let start = o + l.layout.start;
        let within = main >= start && main <= start + l.layout.length;
        if !within {
            return false;
        }
        if cross <= m.margin + m.thickness {
            return true;
        }
        layout::hit(&l.layout, main - o).is_some_and(|i| {
            let s = l.layout.slots[i];
            cross <= m.margin + m.pad + m.icon * s.scale
        })
    }

    fn on_timer(&mut self, ui: &Ui, id: usize) {
        // SAFETY: one-shot timers of our own control window are stopped when they fire.
        unsafe {
            if id != TIMER_CURSOR {
                let _ = KillTimer(Some(ui.control), id);
            }
        }
        match id {
            TIMER_RESCAN => self.rescan(ui),
            TIMER_OVERLAP => self.check_overlap(),
            TIMER_HIDE => {
                for l in &mut self.views {
                    if !l.inside {
                        l.at_edge = false;
                    }
                }
            }
            TIMER_CURSOR => {
                let at = system::monitor_at(system::cursor());
                if at != self.cursor_monitor && self.drag.is_none() && self.popup.is_none() {
                    self.rebuild_views(ui);
                    self.restyle(ui);
                    self.request_icons();
                }
            }
            _ => {}
        }
    }

    fn on_shell(&mut self, ui: &Ui, change: Change) {
        let (id, ms) = match change {
            Change::Windows => (TIMER_RESCAN, 60),
            Change::Foreground => {
                self.keep_on_top();
                (TIMER_RESCAN, 30)
            }
            Change::Moved => (TIMER_OVERLAP, 120),
            Change::Attention(window) => {
                self.attention(window);
                return;
            }
        };
        // SAFETY: a one-shot timer of our own control window (re-arming coalesces bursts).
        let _ = unsafe { SetTimer(Some(ui.control), id, ms, None) };
    }

    fn holding(&self) -> bool {
        self.drag.is_some() || self.popup.is_some() || self.anim.edit.is_some()
    }

    /// Plays `trigger`'s effect on the item keyed `key`.
    fn play(&mut self, key: &str, trigger: Trigger) {
        let spec = self.config.dock.effect(trigger);
        self.anim.trigger(key, trigger, spec, Instant::now());
    }

    /// The model item (not a ghost) at shown index `i`.
    fn live_item(&self, i: usize) -> Option<&Item> {
        if self.ghost.get(i).copied().unwrap_or(false) {
            return None;
        }
        self.items.get(i).filter(|it| it.kind != ItemKind::Divider)
    }
}

fn fault(code: &str) -> HelperMessage {
    HelperMessage::Action {
        name: "dock_fault".to_owned(),
        args: json!({ "code": code }),
    }
}

/// The visible frame of a window on screen (without its invisible resize borders).
fn frame_rect(window: isize) -> Option<RECT> {
    let h = HWND(window as *mut _);
    let mut r = RECT::default();
    // SAFETY: attribute and rect reads into `r`; a stale handle fails.
    unsafe {
        if DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut r).cast(),
            u32::try_from(size_of::<RECT>()).unwrap_or(16),
        )
        .is_err()
        {
            GetWindowRect(h, &raw mut r).ok()?;
        }
    }
    Some(r)
}
