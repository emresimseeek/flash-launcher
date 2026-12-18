//! The top of the screen on the UI thread: the island and the top bar with its chips, sharing one
//! set of devices that exists only while either is on (the dock keeps its own, so each turns on
//! and off alone). Holds the latest activity from Flash.exe, the cover art, the chips' worker,
//! the app in front, and hides both surfaces at once for Game Mode and fullscreen windows.

use std::time::Instant;

use windows::Win32::Foundation::HWND;

use crate::chips::worker::{Answer, Job, Worker};
use crate::dock::config::ShellConfig;
use crate::dock::model::IconSource;
use crate::dock::system::{self, Monitor};
use crate::dock::tracker::{Change, Tracker};
use crate::gfx::{self, Gfx};
use crate::glass::engine::Host;
use crate::glass::math::{self, Fill, Style};
use crate::icons::{Icons, Loaded};
use crate::island::activity::{Activity, Live};
use crate::island::geometry;
use crate::island::surface::{self as island_surface, Island};
use crate::topbar::surface::{self as bar_surface, Bar, Ctx};
use crate::topbar::tray_popup::TrayAnchor;
use crate::ui::{Event, Report, Ui};
use crate::units;

/// The island, the bar and what they share.
pub struct Top {
    config: ShellConfig,
    game: bool,
    fullscreen: bool,
    gfx: Option<std::rc::Rc<Gfx>>,
    host: Option<std::rc::Rc<Host>>,
    island: Option<Island>,
    bar: Option<Bar>,
    activity: Activity,
    timer_at: Instant,
    worker: Option<Worker>,
    icons: Option<Icons>,
    tracker: Option<Tracker>,
    art_wanted: Option<String>,
    reported: Option<(Vec<String>, u32)>,
    timeline_asked: Option<Instant>,
}

impl Default for Top {
    fn default() -> Self {
        Self::new()
    }
}

impl Top {
    /// Nothing on screen until a `config` turns a surface on.
    #[must_use]
    pub fn new() -> Self {
        Self {
            config: ShellConfig::default(),
            game: false,
            fullscreen: false,
            gfx: None,
            host: None,
            island: None,
            bar: None,
            activity: Activity::default(),
            timer_at: Instant::now(),
            worker: None,
            icons: None,
            tracker: None,
            art_wanted: None,
            reported: None,
            timeline_asked: None,
        }
    }

    fn dark(&self) -> bool {
        self.config.theme.dark.unwrap_or_else(system::system_dark)
    }

    fn fill(&self, dark: bool, scale: f32) -> Fill {
        let transparency = self
            .config
            .theme
            .transparency
            .unwrap_or_else(system::transparency);
        math::resolve(
            Style {
                mode: self.config.dock.glass,
                dark,
                transparency,
                opacity: self.config.dock.glass_opacity,
            },
            scale,
        )
    }

    /// Whether `hwnd` is one of the island's or the bar's windows.
    #[must_use]
    pub fn owns(&self, hwnd: HWND) -> bool {
        self.island.as_ref().is_some_and(|i| i.hwnd() == hwnd)
            || self.bar.as_ref().is_some_and(|b| b.owns(hwnd))
    }

    /// Takes a pending Glass Tray Popover anchor requested by the top bar's tray chip.
    pub fn take_tray_request(&mut self) -> Option<TrayAnchor> {
        self.bar.as_mut().and_then(Bar::take_tray_request)
    }

    /// Cancels any pending or visible top-bar chip hover tooltip.
    pub fn dismiss_tip(&mut self) {
        if let Some(b) = &mut self.bar {
            b.dismiss_tip();
        }
    }

    /// Whether a decoded image is the cover this side asked for.
    #[must_use]
    pub fn wants(&self, loaded: &Loaded) -> bool {
        matches!(&loaded.source, IconSource::Art(p) if Some(p) == self.art_wanted.as_ref())
    }

    /// A new settings snapshot.
    pub fn apply(&mut self, ui: &Ui, config: ShellConfig) {
        let monitors_changed = config.theme != self.config.theme;
        self.config = config;
        let any = self.config.island.enabled || self.config.top_bar.enabled;
        if !any {
            self.tear_down(ui);
            return;
        }
        if self.gfx.is_none() {
            let Ok((gfx, host)) = crate::gfx::shared() else {
                return;
            };
            self.gfx = Some(gfx);
            self.host = Some(host);
            self.worker = Worker::spawn(ui.courier.clone());
            self.icons = Icons::spawn(ui.courier.clone());
            self.tracker = Some(Tracker::new());
        }
        self.build(monitors_changed);
        self.on_foreground();
        self.sync(ui);
    }

    fn primary() -> Option<Monitor> {
        system::monitors().into_iter().next()
    }

    /// Creates or drops the windows the settings ask for; `restyle` restyles the ones kept.
    fn build(&mut self, restyle: bool) {
        let (Some(gfx), Some(host)) = (&self.gfx, &self.host) else {
            return;
        };
        let Some(monitor) = Self::primary() else {
            return;
        };
        let scale = units::scale(monitor.dpi);
        let dark = self.dark();
        let bar_fill = self.fill(dark, scale);
        let island_fill = self.fill(true, scale);
        // The bar first, so the island opens above it.
        if self.config.top_bar.enabled {
            if self
                .bar
                .as_ref()
                .is_some_and(|b| !b.monitor().same_screen(&monitor))
            {
                self.bar = None;
            }
            match &mut self.bar {
                Some(b) if restyle => b.set_fill(host, bar_fill),
                Some(_) => {}
                None => self.bar = Bar::new(gfx, host, monitor, bar_fill).ok(),
            }
        } else {
            self.bar = None;
        }
        if self.config.island.enabled {
            if self
                .island
                .as_ref()
                .is_some_and(|i| !i.monitor().same_screen(&monitor))
            {
                self.island = None;
            }
            match &mut self.island {
                Some(i) if restyle => i.set_fill(host, island_fill),
                Some(_) => {}
                None => self.island = Island::new(gfx, host, monitor, island_fill).ok(),
            }
        } else {
            self.island = None;
        }
    }

    fn tear_down(&mut self, ui: &Ui) {
        self.island = None;
        self.bar = None;
        self.tracker = None;
        self.icons = None;
        self.worker = None;
        self.host = None;
        self.gfx = None;
        self.art_wanted = None;
        self.report(ui);
    }

    /// Game Mode turned on or off.
    pub fn game(&mut self, ui: &Ui, on: bool) {
        self.game = on;
        self.sync(ui);
    }

    /// A new activity payload.
    pub fn activity(&mut self, ui: &Ui, v: &serde_json::Value) {
        if v.get("timer").is_some() {
            self.timer_at = Instant::now();
        }
        self.activity.merge(v);
        let art = self.activity.media.as_ref().and_then(|m| m.art.clone());
        if art != self.art_wanted {
            self.art_wanted.clone_from(&art);
            if let Some(i) = &mut self.island {
                i.set_art(String::new(), None);
            }
            if let (Some(path), Some(icons)) = (art, &self.icons) {
                icons.request(IconSource::Art(path), 160);
            }
        }
        self.sync(ui);
    }

    /// The decoded cover.
    pub fn art(&mut self, loaded: Loaded) {
        let (Some(gfx), Some(island)) = (&self.gfx, &mut self.island) else {
            return;
        };
        let IconSource::Art(path) = loaded.source else {
            return;
        };
        let Some(image) = loaded.image else {
            return;
        };
        let bitmap = gfx.context().ok().and_then(|dc| {
            gfx::bitmap(
                &dc,
                image.width,
                image.height,
                &image.pixels,
                image.width * 4,
            )
            .ok()
        });
        island.set_art(path, bitmap);
    }

    /// A slow chip reading came back.
    pub fn answer(&mut self, answer: Answer) {
        match answer {
            Answer::Timeline(t) => {
                if let Some(i) = &mut self.island {
                    i.set_timeline(t);
                }
            }
            other => {
                if let Some(b) = &mut self.bar {
                    b.answer(other);
                }
            }
        }
    }

    fn timer_ms(&self) -> u64 {
        let elapsed = u64::try_from(self.timer_at.elapsed().as_millis()).unwrap_or(0);
        self.activity.timer.map_or(0, |t| t.shown_after(elapsed))
    }

    fn allowed(&self) -> bool {
        !self.game && !self.fullscreen
    }

    /// Applies visibility after any change.
    fn sync(&mut self, ui: &Ui) {
        let allowed = self.allowed();
        let i = self.config.island;
        let (enabled, switches) = (i.enabled, (i.hide_idle, i.hover_expand, i.ambient));
        if let Some(i) = &mut self.island {
            i.sync(ui, &self.activity, allowed && enabled, switches);
        }
        let reserve = self.config.top_bar.reserve;
        if let Some(b) = &mut self.bar {
            b.show(ui, allowed, reserve);
            if allowed {
                b.sample(&self.config.top_bar, self.worker.as_ref());
            }
        }
        self.report(ui);
    }

    fn report(&mut self, ui: &Ui) {
        let mut surfaces = Vec::new();
        let island = self.island.as_ref().map_or(0, Island::bottom_px);
        let bar = self.bar.as_ref().map_or(0, Bar::bottom_px);
        if island > 0 {
            surfaces.push("island".to_owned());
        }
        if bar > 0 {
            surfaces.push("top_bar".to_owned());
        }
        let now = (surfaces, island.max(bar));
        if self.reported.as_ref() != Some(&now) {
            self.reported = Some(now.clone());
            let _ = ui.reports.send(Report::Top(now.0, now.1));
        }
    }

    fn on_foreground(&mut self) {
        let primary = Self::primary().map(|m| m.handle);
        self.fullscreen = primary.is_some() && system::fullscreen_monitor() == primary;
        let (Some(tracker), Some(bar)) = (&mut self.tracker, &mut self.bar) else {
            return;
        };
        if let Some(w) = tracker.window(system::foreground()) {
            bar.set_app(Some(w.name));
        }
    }

    /// Handles one window event meant for these surfaces (or a broadcast).
    pub fn event(&mut self, ui: &Ui, event: &Event) {
        match *event {
            Event::Mouse { hwnd, kind, x, y } => self.on_mouse(ui, hwnd, (kind, x, y)),
            Event::Leave(hwnd) => {
                if let Some(i) = self.island.as_mut().filter(|i| i.hwnd() == hwnd) {
                    i.on_leave(ui);
                }
                if let Some(b) = self.bar.as_mut().filter(|b| b.hwnd() == hwnd) {
                    b.on_leave();
                }
            }
            Event::CaptureLost(hwnd) => {
                if let Some(b) = &mut self.bar {
                    b.on_capture_lost(hwnd);
                }
            }
            Event::Timer(hwnd, id) => self.on_timer(ui, hwnd, id),
            Event::Activate(hwnd, false) => {
                if let Some(b) = &mut self.bar {
                    b.on_deactivate(hwnd);
                }
            }
            Event::Key(hwnd, vk) => {
                let dark = self.dark();
                if let (Some(gfx), Some(host), Some(b)) = (&self.gfx, &self.host, &mut self.bar) {
                    let ctx = Ctx {
                        gfx,
                        host,
                        ui,
                        dark,
                        fill: Fill::Solid(crate::theme::SHADOW),
                        worker: self.worker.as_ref(),
                    };
                    b.on_key(&ctx, hwnd, vk);
                }
            }
            Event::AppBar(hwnd, code) => {
                if let Some(b) = self.bar.as_mut().filter(|b| b.hwnd() == hwnd) {
                    b.on_appbar(code);
                }
            }
            Event::Shell(Change::Foreground) => {
                self.on_foreground();
                // Only a topmost window can cover the island; an ordinary activation needs nothing.
                if let Some(i) = self
                    .island
                    .as_ref()
                    .filter(|_| system::foreground_topmost())
                {
                    i.raise();
                }
                self.sync(ui);
            }
            Event::Dpi(..) | Event::Display => {
                let moved = Self::primary().is_some_and(|m| {
                    // A changed work area alone (the dock's strip resized) rebuilds nothing.
                    self.island
                        .as_ref()
                        .is_some_and(|i| !i.monitor().same_screen(&m))
                        || self
                            .bar
                            .as_ref()
                            .is_some_and(|b| !b.monitor().same_screen(&m))
                });
                if moved {
                    self.build(false);
                }
                self.sync(ui);
            }
            _ => {}
        }
    }

    fn on_mouse(&mut self, ui: &Ui, hwnd: HWND, input: (crate::ui::Mouse, i32, i32)) {
        if let Some(i) = self.island.as_mut().filter(|i| i.hwnd() == hwnd) {
            let sparks_has_approval = self
                .activity
                .sparks
                .as_ref()
                .is_some_and(crate::island::activity::SparksActivity::needs_approval);
            i.on_mouse(ui, input.0, input.1, input.2, sparks_has_approval);
            return;
        }
        let dark = self.dark();
        let scale = self
            .bar
            .as_ref()
            .map_or(1.0, |b| units::scale(b.monitor().dpi));
        let fill = self.fill(dark, scale);
        let (Some(gfx), Some(host), Some(b)) = (&self.gfx, &self.host, &mut self.bar) else {
            return;
        };
        let ctx = Ctx {
            gfx,
            host,
            ui,
            dark,
            fill,
            worker: self.worker.as_ref(),
        };
        if b.hwnd() == hwnd {
            b.on_mouse(&ctx, &self.config.top_bar, &self.activity, input);
        } else {
            b.on_popup_mouse(&ctx, hwnd, input);
        }
    }

    fn on_timer(&mut self, ui: &Ui, hwnd: HWND, id: usize) {
        if let Some(i) = self.island.as_mut().filter(|i| i.hwnd() == hwnd) {
            let _ = i.on_timer(id);
            if id == island_surface::TIMER_TICK
                && i.expanded()
                && i.live() == Live::Media
                && self
                    .timeline_asked
                    .is_none_or(|t| t.elapsed().as_millis() > 1000)
                && let Some(w) = &self.worker
            {
                self.timeline_asked = Some(Instant::now());
                w.ask(Job::Timeline);
            }
            return;
        }
        let dark = self.dark();
        let scale = self
            .bar
            .as_ref()
            .map_or(1.0, |b| units::scale(b.monitor().dpi));
        let fill = self.fill(dark, scale);
        let (Some(gfx), Some(host), Some(b)) = (&self.gfx, &self.host, &mut self.bar) else {
            return;
        };
        let ctx = Ctx {
            gfx,
            host,
            ui,
            dark,
            fill,
            worker: self.worker.as_ref(),
        };
        b.on_timer(&ctx, &self.config.top_bar, &self.activity, (hwnd, id));
    }

    /// One frame: the island's springs and both surfaces' drawing; whether anything still moves.
    pub fn frame(&mut self, ui: &Ui, now: Instant) -> bool {
        let timer_ms = self.timer_ms();
        let Some(gfx) = &self.gfx else {
            return false;
        };
        if gfx.lost() {
            let config = self.config.clone();
            self.tear_down(ui);
            self.apply(ui, config);
            return true;
        }
        let mut moving = false;
        if let Some(i) = &mut self.island {
            moving |= i.frame(gfx, &self.activity, timer_ms, now);
        }
        let gap = self
            .island
            .as_ref()
            .filter(|_| self.config.island.enabled)
            .map(|i| {
                let m = i.monitor();
                let k = units::scale(m.dpi);
                let half = (geometry::compact(i.live()).w / 2.0 + 14.0) * k;
                let mid = units::f(m.bounds.right - m.bounds.left) / 2.0;
                (mid - half, mid + half)
            });
        let dark = self.dark();
        let scale = self
            .bar
            .as_ref()
            .map_or(1.0, |b| units::scale(b.monitor().dpi));
        let fill = self.fill(dark, scale);
        if let (Some(host), Some(b)) = (&self.host, &mut self.bar) {
            let ctx = Ctx {
                gfx,
                host,
                ui,
                dark,
                fill,
                worker: self.worker.as_ref(),
            };
            b.render(
                &ctx,
                &self.config.top_bar,
                &self.activity,
                gap,
                (bar_surface::now_ms(), timer_ms),
            );
        }
        self.report(ui);
        moving
    }
}
