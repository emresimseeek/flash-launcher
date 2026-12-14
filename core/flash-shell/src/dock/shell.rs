//! The dock controller on the UI thread: it owns the devices, one [`View`] per monitor, the
//! window tracker and the icon worker; turns pointer input into magnification, clicks, drags,
//! menus and previews; runs the springs; and decides when the dock slides away.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use serde_json::json;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, HWND_TOPMOST, IsIconic, KillTimer, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetTimer, SetWindowPos,
};

use super::actions;

mod popups;
use super::config::{MonitorMode, ShellConfig};
use super::layout::{self, Layout, SlotKind};
use super::menu::{self, Menu};
use super::model::{self, AppWindow, IconSource, Item, ItemKind, Visibility};
use super::motion::{self, Spring};
use super::preview::{self, Preview};
use super::system::{self, Monitor};
use super::tracker::{Change, Tracker};
use super::view::{Scene, View};
use crate::gfx::Gfx;
use crate::glass::engine::Host;
use crate::glass::math::{self, Fill, Style};
use crate::icons::{Icons, Image};
use crate::ipc::HelperMessage;
use crate::ui::{Command, Delivery, Event, Mouse, Report, Surfaces, Ui};
use crate::units::{f, size};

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
    items: Vec<Item>,
    windows: Vec<AppWindow>,
    foreground: isize,
    recycle: Option<bool>,
    bitmaps: HashMap<(IconSource, u32), Image>,
    asked: HashSet<(IconSource, u32)>,
    failed: HashSet<IconSource>,
    hops: HashMap<String, Instant>,
    press: Option<Press>,
    drag: Option<Drag>,
    popup: Option<Popup>,
    last: Instant,
    shown: bool,
    cursor_monitor: isize,
    stack_cache: Vec<String>,
    render_fault: bool,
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
            items: Vec::new(),
            windows: Vec::new(),
            foreground: 0,
            recycle: None,
            bitmaps: HashMap::new(),
            asked: HashSet::new(),
            failed: HashSet::new(),
            hops: HashMap::new(),
            press: None,
            drag: None,
            popup: None,
            last: Instant::now(),
            shown: false,
            cursor_monitor: 0,
            stack_cache: Vec::new(),
            render_fault: false,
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
        true
    }

    fn tear_down(&mut self, ui: &Ui) {
        self.popup = None;
        self.views.clear();
        self.tracker = None;
        self.icons = None;
        self.host = None;
        self.gfx = None;
        self.bitmaps.clear();
        self.asked.clear();
        self.failed.clear();
        self.report_shown(ui, false);
    }

    fn report_shown(&mut self, ui: &Ui, shown: bool) {
        if self.shown != shown {
            self.shown = shown;
            let _ = ui.reports.send(Report::DockShown(shown));
        }
    }

    fn wanted_monitors(&mut self) -> Vec<Monitor> {
        let all = system::monitors();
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
        self.popup = None;
        self.views.clear();
        let monitors = self.wanted_monitors();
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
                    let hide = !d.auto_hide.eq(&super::config::AutoHide::Never);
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
        let (windows, fg) = tracker.scan();
        self.windows = windows;
        self.foreground = fg;
        let d = &self.config.dock;
        let recycle = d.recycle_bin.then_some(self.recycle.unwrap_or(false));
        let items = model::build(&d.pins, &self.windows, fg, &d.stacks, recycle);
        if items != self.items {
            self.items = items;
            self.request_icons();
            if self.drag.is_some() || self.press.is_some() {
                self.drag = None;
                self.press = None;
            }
        }
        self.check_overlap();
        let _ = ui;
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

    #[expect(
        clippy::too_many_lines,
        reason = "one pointer state machine: press, drag, click, menus"
    )]
    fn on_mouse(&mut self, ui: &Ui, hwnd: HWND, kind: Mouse, x: i32, y: i32) {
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
                Popup::Preview(p) if p.hwnd == hwnd => {
                    let Some(gfx) = &self.gfx else { return };
                    match p.on_mouse(gfx, kind, x, y) {
                        preview::Outcome::Activate(w) => {
                            self.popup = None;
                            actions::activate(w);
                        }
                        preview::Outcome::Close(w) => {
                            actions::close(w);
                        }
                        preview::Outcome::Stay => {}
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
        {
            let l = &mut self.views[vi];
            l.pointer = Some((main, cross));
            let hidden = l.slide.value > 0.5;
            if hidden {
                l.at_edge = true;
            }
            l.inside = Self::over_dock(l, main, cross);
        }
        let o = self.views[vi]
            .view
            .origin(self.views[vi].layout.rest_length);
        let hit = layout::hit(&self.views[vi].layout, main - o).filter(|&i| {
            self.items
                .get(i)
                .is_some_and(|it| it.kind != ItemKind::Divider)
        });
        let hit = if self.views[vi].inside { hit } else { None };
        match kind {
            Mouse::Move => {
                if let Some(p) = &self.press
                    && self.drag.is_none()
                    && p.view == vi
                    && ((p.at.0 - main).abs() > DRAG_START || (p.at.1 - cross).abs() > DRAG_START)
                    && self
                        .items
                        .get(p.item)
                        .is_some_and(|it| it.pinned && it.kind == ItemKind::App)
                {
                    self.drag = Some(Drag {
                        view: vi,
                        item: p.item,
                        main,
                    });
                }
                if let Some(d) = &mut self.drag {
                    d.main = main;
                }
            }
            Mouse::LeftDown => {
                self.press = hit.map(|item| Press {
                    view: vi,
                    item,
                    at: (main, cross),
                });
            }
            Mouse::LeftUp => {
                let press = self.press.take();
                if let Some(drag) = self.drag.take() {
                    self.finish_drag(ui, &drag);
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
                        self.hops.insert(key, Instant::now());
                    }
                }
            }
            Mouse::Wheel(_) => {}
        }
        self.views[vi].tag_item = if self.drag.is_none() && self.popup.is_none() {
            hit
        } else {
            None
        };
        Self::arm_hide(ui);
    }

    fn on_leave(&mut self, ui: &Ui, hwnd: HWND) {
        if let Some(vi) = self.view_of(hwnd) {
            let l = &mut self.views[vi];
            l.pointer = None;
            l.inside = false;
            l.tag_item = None;
            if self.drag.as_ref().is_some_and(|d| d.view == vi) {
                // Dropped outside the dock: cancel the move.
                self.drag = None;
            }
            self.press = None;
            Self::arm_hide(ui);
        }
    }

    // Leaving the edge hides only after a short grace, so a pointer that brushes past stays calm.
    fn arm_hide(ui: &Ui) {
        // SAFETY: a one-shot timer of our own control window.
        let _ = unsafe { SetTimer(Some(ui.control), TIMER_HIDE, 450, None) };
    }

    fn click(&mut self, ui: &Ui, vi: usize, index: usize) {
        let Some(item) = self.items.get(index).cloned() else {
            return;
        };
        match item.kind {
            ItemKind::App => {
                match item.windows.len() {
                    0 => {
                        if actions::open(&item.target, None) {
                            self.hops.insert(item.key.clone(), Instant::now());
                        } else {
                            ui.send(fault("launch_failed"));
                        }
                    }
                    1 => {
                        let w = item.windows[0];
                        // SAFETY: plain query.
                        let minimized = unsafe { IsIconic(HWND(w as *mut _)) }.as_bool();
                        if item.active && !minimized {
                            actions::minimize(w);
                        } else {
                            actions::activate(w);
                        }
                    }
                    _ => self.open_preview(vi, index),
                }
            }
            ItemKind::Stack => self.open_stack(vi, index),
            ItemKind::RecycleBin => {
                let _ = actions::open(model::RECYCLE_BIN_TARGET, None);
            }
            ItemKind::Divider => {}
        }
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
        };
        // SAFETY: a one-shot timer of our own control window (re-arming coalesces bursts).
        let _ = unsafe { SetTimer(Some(ui.control), id, ms, None) };
    }

    fn holding(&self) -> bool {
        self.drag.is_some() || self.popup.is_some()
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

impl Surfaces for Dock {
    fn command(&mut self, ui: &Ui, command: Command) -> bool {
        match command {
            Command::Config(next) => self.apply(ui, *next),
            Command::GameMode(on) => self.game = on,
            Command::Quit => {
                self.tear_down(ui);
                return false;
            }
        }
        true
    }

    fn event(&mut self, ui: &Ui, event: Event) {
        match event {
            Event::Mouse { hwnd, kind, x, y } => self.on_mouse(ui, hwnd, kind, x, y),
            Event::Leave(hwnd) => self.on_leave(ui, hwnd),
            Event::Drop(_, paths) => Self::on_drop(ui, paths),
            Event::Dpi(..) | Event::Display => {
                if self.views.is_empty() {
                    return;
                }
                // Settings broadcasts are frequent: rebuild only when a monitor, its work area or its
                // DPI changed; a theme or transparency change only restyles.
                let wanted = self.wanted_monitors();
                let same = wanted.len() == self.views.len()
                    && wanted
                        .iter()
                        .zip(&self.views)
                        .all(|(m, l)| *m == l.view.monitor);
                if !same {
                    self.rebuild_views(ui);
                    self.request_icons();
                }
                self.restyle(ui);
            }
            Event::Timer(_, id) => self.on_timer(ui, id),
            Event::Activate(hwnd, false) => {
                if let Some(p) = &self.popup {
                    let mine = match p {
                        Popup::Menu(m, ..) => m.hwnd == hwnd,
                        Popup::Preview(p) => p.hwnd == hwnd,
                    };
                    if mine {
                        self.popup = None;
                    }
                }
            }
            Event::Key(hwnd, vk) => {
                if let (Some(Popup::Menu(menu, vi, item)), Some(gfx)) = (&mut self.popup, &self.gfx)
                    && menu.hwnd == hwnd
                {
                    match menu.on_key(gfx, vk) {
                        menu::Outcome::Chose(id) => {
                            let (vi, item) = (*vi, *item);
                            self.popup = None;
                            self.run_menu(ui, vi, item, id);
                        }
                        menu::Outcome::Dismiss => self.popup = None,
                        menu::Outcome::Stay => {}
                    }
                } else if vk == 0x1B {
                    self.popup = None;
                }
            }
            Event::Shell(change) => self.on_shell(ui, change),
            Event::Activate(_, true) | Event::Close(_) | Event::AppBar(..) => {}
        }
    }

    fn deliver(&mut self, ui: &Ui, delivery: Delivery) {
        match delivery {
            Delivery::Icon(loaded) => match loaded.image {
                Some(image) => {
                    self.bitmaps.insert((loaded.source, loaded.px), image);
                }
                None => {
                    self.failed.insert(loaded.source);
                }
            },
            Delivery::Recycle(state) => {
                if state != self.recycle {
                    self.recycle = state;
                    self.rescan(ui);
                }
            }
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one frame: springs, layout and every view"
    )]
    fn frame(&mut self, ui: &Ui, now: Instant) -> bool {
        let dt = now.duration_since(self.last).as_secs_f32().clamp(0.0, 0.05);
        self.last = now;
        let (Some(gfx), Some(host)) = (&self.gfx, &self.host) else {
            return false;
        };
        if gfx.lost() {
            ui.send(fault("gpu_lost"));
            let config = self.config.clone();
            self.tear_down(ui);
            self.apply(ui, config);
            return true;
        }
        let holding = self.holding();
        let magnification = self.config.dock.magnification;
        let kinds: Vec<SlotKind> = self.items.iter().map(Item::slot).collect();
        let mut moving = false;
        let hops: Vec<(f32, f32)> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, it)| {
                let hop = self
                    .hops
                    .get(&it.key)
                    .map_or(0.0, |t| motion::hop(now.duration_since(*t).as_secs_f32()));
                let pressed =
                    self.press.as_ref().is_some_and(|p| p.item == i) && self.drag.is_none();
                (hop, if pressed { 0.9 } else { 1.0 })
            })
            .collect();
        self.hops
            .retain(|_, t| now.duration_since(*t).as_secs_f32() < motion::HOP_SECONDS);
        moving |= !self.hops.is_empty();
        let big_px = self
            .views
            .first()
            .map_or(64, |l| size(l.view.metrics.icon * (1.0 + magnification)));
        let mut broken = false;
        for (vi, l) in self.views.iter_mut().enumerate() {
            let vis = Visibility {
                mode: self.config.dock.auto_hide,
                game: self.game,
                fullscreen: l.fullscreen,
                overlapped: l.overlapped,
                pointer_inside: l.inside,
                pointer_at_edge: l.at_edge,
                holding,
            };
            l.slide.target = if model::shows(vis) { 0.0 } else { 1.0 };
            l.hover.set_feel(if l.inside {
                motion::SNAPPY
            } else {
                motion::FLUID
            });
            l.hover.target = if l.inside || self.drag.as_ref().is_some_and(|d| d.view == vi) {
                1.0
            } else {
                0.0
            };
            l.glint.target = if l.inside { 1.0 } else { 0.0 };
            l.tag.target = if l.tag_item.is_some() && !holding {
                1.0
            } else {
                0.0
            };
            for s in [&mut l.slide, &mut l.hover, &mut l.glint, &mut l.tag] {
                moving |= s.step(dt);
            }
            let rest = layout::lay_out(&kinds, &l.view.metrics, 0.0, None, 0.0);
            let o = l.view.origin(rest.rest_length);
            let pointer = l
                .pointer
                .map(|(main, _)| main - o)
                .filter(|_| l.hover.value > 0.0);
            l.layout = layout::lay_out(
                &kinds,
                &l.view.metrics,
                magnification,
                pointer,
                l.hover.value,
            );
            let synced = l
                .view
                .sync(gfx, &self.items, &self.bitmaps, &self.failed, big_px);
            let light = l.pointer.map(|(main, cross)| {
                let (x, y) = l.view.local(main, cross);
                (x, y, l.glint.value)
            });
            let dragged = self
                .drag
                .as_ref()
                .filter(|d| d.view == vi)
                .map(|d| (d.item, d.main));
            let scene = Scene {
                items: &self.items,
                layout: &l.layout,
                lift: &hops,
                slide: l.slide.value,
                tag: l
                    .tag_item
                    .or(if l.tag.value > 0.01 { l.tag_item } else { None })
                    .map(|i| (i, l.tag.value)),
                light,
                hovered: l.inside || l.pointer.is_some(),
                dragged,
            };
            if synced
                .and_then(|()| l.view.render(gfx, host, &scene))
                .is_err()
            {
                broken = true;
            }
        }
        // SAFETY: one commit per frame for every view's foreground.
        let _ = unsafe { gfx.dcomp.Commit() };
        if broken && !self.render_fault {
            self.render_fault = true;
            ui.send(fault("render_failed"));
        }
        moving || self.drag.is_some()
    }
}

impl Dock {
    // Another topmost window (a game overlay, a tool) may have come in front; the dock goes back
    // on top, without taking focus, whenever the foreground changes.
    fn keep_on_top(&self) {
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
    }
}
