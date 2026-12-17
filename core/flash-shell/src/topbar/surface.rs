//! The top bar on the UI thread: samples the chips that show on its own one-second timer (the
//! costly ones less often, and nothing for a chip that is off), redraws only when a face changed,
//! turns the pointer into hover highlights, tooltips, detail cards, a wheel on the volume and
//! brightness chips with the HUD, the keep awake switch, and the Flash mark's click and glass
//! menu; and keeps its strip of the work area while it reserves space.

use serde_json::json;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, KillTimer, SetTimer,
};

use super::cards;
use super::config::TopBarConfig;
use super::paint::{self, Drawn, Face, Readings, Scene, Spot};
use super::tray_popup::TrayAnchor;
use super::view::{self, View};
use crate::appbar::{self, Rect};
use crate::chips::card::{Card, Outcome};
use crate::chips::model::{self, Chip};
use crate::chips::osd::Osd;
use crate::chips::sources::{self, Audio, Sampler};
use crate::chips::worker::{Answer, Job, SensorAsk, Worker};
use crate::dock::menu::{self, Entry, Menu};
use crate::dock::system::Monitor;
use crate::gfx::Gfx;
use crate::glass::engine::Host;
use crate::glass::math::Fill;
use crate::ink::Glyph;
use crate::ipc::HelperMessage;
use crate::island::activity::Activity;
use crate::keep_awake::Awake;
use crate::radios;
use crate::taskbar::AppBar;
use crate::ui::{Mouse, Ui, WM_APPBAR};
use crate::units::{self, px};
use crate::wireless_battery::{self, Device};

/// Samples the chips once a second.
pub const TIMER_SAMPLE: usize = 0x71;
/// Shows the tooltip of the chip under a resting pointer.
pub const TIMER_TIP: usize = 0x72;
const TIP_MS: u32 = 650;
const MENU_OPEN: u32 = 1;
const MENU_SETTINGS: u32 = 2;
const MENU_HIDE: u32 = 3;

/// What the bar needs from its owner for one call.
pub struct Ctx<'a> {
    /// The devices.
    pub gfx: &'a Gfx,
    /// The compositor.
    pub host: &'a Host,
    /// The loop.
    pub ui: &'a Ui,
    /// Dark glass.
    pub dark: bool,
    /// The glass fill.
    pub fill: Fill,
    /// The slow-work thread.
    pub worker: Option<&'a Worker>,
}

/// The top bar.
pub struct Bar {
    view: View,
    readings: Readings,
    sampler: Sampler,
    audio: Audio,
    app: Option<String>,
    hover: Option<Spot>,
    drawn: Drawn,
    faces: Vec<(Chip, Face)>,
    dirty: bool,
    card: Option<(Card, Chip)>,
    tip: Option<Card>,
    osd: Option<Osd>,
    menu: Option<Menu>,
    appbar: Option<(AppBar, Option<Rect>)>,
    ticks: u64,
    devices: Vec<Device>,
    awake: Awake,
    pop: cards::Pop,
    tray_request: Option<TrayAnchor>,
}

impl Bar {
    /// A hidden bar on `monitor`.
    pub fn new(
        gfx: &Gfx,
        host: &Host,
        monitor: Monitor,
        fill: Fill,
    ) -> windows::core::Result<Self> {
        let mut view = View::new(gfx, host, monitor)?;
        view.set_style(host, fill)?;
        Ok(Self {
            view,
            readings: Readings::default(),
            sampler: Sampler::new(),
            audio: Audio::new(),
            app: None,
            hover: None,
            drawn: Drawn::default(),
            faces: Vec::new(),
            dirty: true,
            card: None,
            tip: None,
            osd: None,
            menu: None,
            appbar: None,
            ticks: 0,
            devices: Vec::new(),
            awake: Awake::default(),
            pop: cards::Pop::default(),
            tray_request: None,
        })
    }

    /// The bar's window.
    #[must_use]
    pub fn hwnd(&self) -> HWND {
        self.view.hwnd
    }

    /// Whether `hwnd` is one of the bar's windows (bar, card, tooltip, HUD, menu).
    #[must_use]
    pub fn owns(&self, hwnd: HWND) -> bool {
        hwnd == self.view.hwnd
            || self.card.as_ref().is_some_and(|c| c.0.hwnd == hwnd)
            || self.tip.as_ref().is_some_and(|c| c.hwnd == hwnd)
            || self.osd.as_ref().is_some_and(|o| o.hwnd == hwnd)
            || self.menu.as_ref().is_some_and(|m| m.hwnd == hwnd)
    }

    /// Its monitor.
    #[must_use]
    pub fn monitor(&self) -> Monitor {
        self.view.monitor
    }

    /// How far below the monitor's top the bar reaches, in pixels (0 when hidden).
    #[must_use]
    pub fn bottom_px(&self) -> u32 {
        if self.view.shown() {
            units::size(view::RESERVE_H * self.view.scale)
        } else {
            0
        }
    }

    /// Restyles the glass.
    pub fn set_fill(&mut self, host: &Host, fill: Fill) {
        let _ = self.view.set_style(host, fill);
        self.dirty = true;
    }

    /// The app in front changed (`None`: Flash's own or the shell's windows).
    pub fn set_app(&mut self, app: Option<String>) {
        if app != self.app {
            self.app = app;
            self.dirty = true;
        }
    }

    /// Takes a pending Glass Tray Popover anchor requested by clicking the `^` chip.
    pub fn take_tray_request(&mut self) -> Option<TrayAnchor> {
        self.tray_request.take()
    }

    /// Cancels any pending or visible chip hover tooltip (e.g. before opening the tray popover).
    pub fn dismiss_tip(&mut self) {
        self.tip = None;
        // SAFETY: stopping our own hover tooltip timer (no-op if not armed).
        let _ = unsafe { KillTimer(Some(self.view.hwnd), TIMER_TIP) };
    }

    /// Clears slider capture state on the active detail card when Windows ends capture.
    pub fn on_capture_lost(&mut self, hwnd: HWND) {
        if let Some((card, _)) = &mut self.card
            && card.hwnd == hwnd
        {
            card.on_capture_lost();
        }
    }

    /// Shows or hides the bar and holds or gives back its strip.
    pub fn show(&mut self, ui: &Ui, on: bool, reserve: bool) {
        let was = self.view.shown();
        self.view.show(on);
        if on != was {
            // Nobody reads a hidden bar: its sensors (audio, battery, load, network) rest with it,
            // and sampling starts again when it comes back.
            // SAFETY: the sampling timer of our own window.
            unsafe {
                if on {
                    let _ = SetTimer(Some(self.view.hwnd), TIMER_SAMPLE, 1000, None);
                } else {
                    let _ = KillTimer(Some(self.view.hwnd), TIMER_SAMPLE);
                }
            }
        }
        if !on {
            self.card = None;
            self.tip = None;
            self.menu = None;
            if let Some(o) = &self.osd {
                o.hide();
            }
        }
        self.reserve(ui, on && reserve);
    }

    fn bounds(&self) -> Rect {
        let b = self.view.monitor.bounds;
        Rect {
            left: b.left,
            top: b.top,
            right: b.right,
            bottom: b.bottom,
        }
    }

    fn thickness(&self) -> i32 {
        px(view::RESERVE_H * self.view.scale)
    }

    fn reserve(&mut self, _ui: &Ui, want: bool) {
        match (want, self.appbar.is_some()) {
            (true, false) => {
                if let Some(mut bar) = AppBar::register(self.view.hwnd.0, WM_APPBAR) {
                    let strip = bar.place(appbar::Edge::Top, self.bounds(), self.thickness());
                    self.appbar = Some((bar, strip));
                }
            }
            (false, true) => self.release(),
            _ => {}
        }
    }

    /// Gives the strip back (before the window goes).
    pub fn release(&mut self) {
        let bounds = self.bounds();
        if let Some((mut bar, _)) = self.appbar.take() {
            bar.release(appbar::Edge::Top, bounds);
        }
    }

    /// The shell's app bar notification: re-place the strip only when it moved.
    pub fn on_appbar(&mut self, code: u32) {
        // ABN_STATECHANGE (0) and ABN_POSCHANGED (1).
        if code > 1 {
            return;
        }
        let (bounds, thickness) = (self.bounds(), self.thickness());
        if let Some((bar, strip)) = &mut self.appbar {
            let wanted = bar.query(appbar::Edge::Top, bounds, thickness);
            if wanted.is_some() && wanted != *strip {
                *strip = bar.place(appbar::Edge::Top, bounds, thickness);
            }
        }
    }

    /// One sampling tick: cheap readings every second, load every two, slow ones on the worker.
    pub fn sample(&mut self, config: &TopBarConfig, worker: Option<&Worker>) {
        self.ticks += 1;
        let r = &mut self.readings;
        let before = *r;
        r.clock = sources::clock();
        let every2 = self.ticks % 2 == 1;
        let ask = SensorAsk {
            battery: config.shows(Chip::Battery),
            audio: config.shows(Chip::Audio),
            network: (config.shows(Chip::Network) || config.shows(Chip::Telemetry)) && every2,
        };
        // The battery, volume and network reads go to the worker when there is one; their answer lands
        // in `answer`. Without a worker they are read here, as before.
        let inline = worker.is_none();
        if let Some(w) = worker
            && ask != SensorAsk::default()
        {
            w.ask(Job::Sensors(ask));
        }
        if inline && ask.battery {
            r.battery = sources::battery();
        }
        if inline && ask.audio {
            r.volume = self.audio.read();
        }
        if config.shows(Chip::Telemetry) && every2 {
            r.cpu = self.sampler.cpu().or(r.cpu);
            let memory = sources::memory_detail();
            r.ram = memory.map(|m| m.0);
            r.memory = memory.map(|m| (m.1, m.2));
            r.uptime_s = sources::uptime_s();
            r.gpu = self.sampler.gpu();
        } else if !config.shows(Chip::Telemetry) {
            self.sampler.drop_gpu();
        }
        if inline && ask.network {
            let (link, rates) = self.sampler.network();
            r.link = Some(link);
            r.rates = rates;
        }
        if !config.shows(Chip::Privacy) {
            r.privacy = crate::privacy::Privacy::default();
        }
        if !config.shows(Chip::Wireless) {
            r.wireless = None;
        }
        if !config.shows(Chip::KeepAwake) && self.awake.held() {
            self.awake.set_now(false);
        }
        r.awake = self.awake.held();
        if let Some(w) = worker {
            if config.shows(Chip::Brightness) && self.ticks % 5 == 1 {
                w.ask(Job::ReadBrightness(self.view.monitor.handle));
            }
            if config.shows(Chip::Notifications) && self.ticks % 15 == 1 {
                w.ask(Job::Notifications);
            }
            if config.shows(Chip::Privacy) && self.ticks % 3 == 1 {
                w.ask(Job::Privacy);
            }
            if config.shows(Chip::Wireless)
                && self.ticks % u64::from(wireless_battery::POLL_SECONDS) == 1
            {
                w.ask(Job::Wireless);
            }
            if config.shows(Chip::Network) && self.ticks % 30 == 1 {
                w.ask(Job::Radios);
            }
        }
        if *r != before {
            self.dirty = true;
        }
    }

    /// A slow reading came back.
    pub fn answer(&mut self, answer: Answer) {
        match answer {
            Answer::Brightness(b) => {
                if b != self.readings.brightness {
                    self.readings.brightness = b;
                    self.dirty = true;
                }
            }
            Answer::Notifications(n) => {
                if n != self.readings.notifications {
                    self.readings.notifications = n;
                    self.dirty = true;
                }
            }
            Answer::Privacy(p) => {
                if p != self.readings.privacy {
                    self.readings.privacy = p;
                    self.dirty = true;
                }
            }
            Answer::Wireless(devices) => {
                let level = wireless_battery::lowest(&devices);
                self.devices = devices;
                if level != self.readings.wireless {
                    self.readings.wireless = level;
                    self.dirty = true;
                }
            }
            Answer::Radios(radios) => {
                if radios != self.readings.radios {
                    self.readings.radios = radios;
                    self.dirty = true;
                }
            }
            Answer::Sensors(found) => {
                let r = &mut self.readings;
                let before = *r;
                if let Some(battery) = found.battery {
                    r.battery = battery;
                }
                if let Some(volume) = found.volume {
                    r.volume = volume;
                }
                if let Some((link, rates)) = found.network {
                    r.link = Some(link);
                    r.rates = rates;
                }
                if *r != before {
                    self.dirty = true;
                }
            }
            Answer::Timeline(_) => {}
        }
    }

    /// Redraws when something changed; `gap` is the island's span in window pixels.
    pub fn render(
        &mut self,
        ctx: &Ctx,
        config: &TopBarConfig,
        activity: &Activity,
        gap: Option<(f32, f32)>,
        (now_ms, timer_ms): (i64, u64),
    ) {
        // The timer chip counts with the island: the snapshot's figure moved on by the time since.
        let ticking;
        let activity = if let Some(t) = activity.timer {
            let mut a = activity.clone();
            a.timer = Some(crate::island::activity::Timer {
                shown_ms: timer_ms,
                ..t
            });
            ticking = a;
            &ticking
        } else {
            activity
        };
        let faces: Vec<(Chip, Face)> = config
            .chips
            .iter()
            .filter_map(|&c| paint::face(c, &self.readings, activity, now_ms).map(|f| (c, f)))
            .collect();
        if faces != self.faces {
            self.faces = faces;
            self.dirty = true;
        }
        if let Some((card, chip)) = &mut self.card {
            card.update(
                ctx.gfx,
                cards::rows(
                    *chip,
                    &self.readings,
                    activity,
                    (now_ms, self.pop),
                    &self.devices,
                ),
            );
        }
        if !self.dirty || !self.view.shown() {
            return;
        }
        self.dirty = false;
        let app = if config.app_name {
            self.app.as_deref()
        } else {
            None
        };
        let scene = Scene {
            bar: self.view.bar(),
            scale: self.view.scale,
            dark: ctx.dark,
            app,
            faces: &self.faces,
            gap,
            hover: self.hover,
        };
        let mut drawn = Drawn::default();
        let _ = self.view.paint(ctx.gfx, |dc| {
            drawn = paint::draw(ctx.gfx, dc, &scene)?;
            Ok(())
        });
        self.drawn = drawn;
    }

    /// A pointer event on the bar window.
    pub fn on_mouse(
        &mut self,
        ctx: &Ctx,
        config: &TopBarConfig,
        activity: &Activity,
        (kind, x, y): (Mouse, i32, i32),
    ) {
        let (fx, fy) = (units::f(x), units::f(y));
        let (_, by, _, bh) = self.view.bar();
        let spot = if fy >= by && fy <= by + bh {
            self.drawn.at(fx)
        } else {
            None
        };
        self.view.set_glint(fx, fy, 1.0);
        let now_spot = spot.map(|s| s.0);
        if now_spot != self.hover {
            self.hover = now_spot;
            self.dirty = true;
            self.tip = None;
            // SAFETY: (re)arming a one-shot timer of our own window.
            let _ = unsafe { SetTimer(Some(self.view.hwnd), TIMER_TIP, TIP_MS, None) };
        }
        let Some((spot, left, right)) = spot else {
            return;
        };
        match (kind, spot) {
            (Mouse::LeftUp, Spot::Mark) => send(ctx.ui, "open_launcher"),
            (Mouse::RightUp, Spot::Mark) => self.open_menu(ctx, left),
            (Mouse::LeftUp, Spot::Chip(chip)) if chip.is_switch() => self.flip_awake(),
            (Mouse::LeftUp, Spot::Chip(Chip::Tray)) => {
                self.dismiss_tip();
                self.card = None;
                self.menu = None;
                let (sl, sr, sb) = self.screen_span((left, right));
                self.tray_request = Some(TrayAnchor {
                    x: i32::midpoint(sl, sr),
                    y: sb + px(6.0 * self.view.scale),
                    work: self.screen(),
                    scale: self.view.scale,
                    above: false,
                });
            }
            (Mouse::LeftUp, Spot::Chip(Chip::Ai)) => {
                self.dismiss_tip();
                self.card = None;
                send(ctx.ui, "open_ai");
            }
            (Mouse::LeftUp, Spot::Chip(Chip::Notifications)) => {
                self.dismiss_tip();
                self.card = None;
                if !crate::chips::shell_keys::notification_center() {
                    self.open_card(ctx, activity, Chip::Notifications, (left, right));
                }
            }
            (Mouse::LeftUp, Spot::Chip(chip)) => self.open_card(ctx, activity, chip, (left, right)),
            (Mouse::Wheel(delta), Spot::Chip(Chip::Audio)) => {
                let level = model::wheel(self.readings.volume.map_or(0.0, |v| v.level), delta);
                self.set_volume(ctx, level);
            }
            (Mouse::Wheel(delta), Spot::Chip(Chip::Brightness)) => {
                if let Some(b) = self.readings.brightness {
                    self.set_brightness(ctx, model::wheel(b, delta));
                }
            }
            _ => {}
        }
        let _ = config;
    }

    /// The pointer left the bar.
    pub fn on_leave(&mut self) {
        self.view.set_glint(-1000.0, -1000.0, 0.0);
        if self.hover.is_some() {
            self.hover = None;
            self.dirty = true;
        }
        self.tip = None;
    }

    /// A timer of one of the bar's windows fired.
    pub fn on_timer(
        &mut self,
        ctx: &Ctx,
        config: &TopBarConfig,
        activity: &Activity,
        (hwnd, id): (HWND, usize),
    ) {
        if self.osd.as_ref().is_some_and(|o| o.hwnd == hwnd) {
            if let Some(o) = &self.osd {
                o.hide();
            }
            return;
        }
        match id {
            TIMER_SAMPLE => self.sample(config, ctx.worker),
            TIMER_TIP => {
                // SAFETY: a one-shot timer of our own window is stopped when it fires.
                let _ = unsafe { KillTimer(Some(self.view.hwnd), TIMER_TIP) };
                self.open_tip(ctx, activity);
            }
            _ => {}
        }
    }

    fn screen_span(&self, (left, right): (f32, f32)) -> (i32, i32, i32) {
        let m = self.view.monitor.bounds;
        let (_, by, _, bh) = self.view.bar();
        (m.left + px(left), m.left + px(right), m.top + px(by + bh))
    }

    fn screen(&self) -> RECT {
        self.view.monitor.bounds
    }

    fn open_tip(&mut self, ctx: &Ctx, activity: &Activity) {
        if self.card.is_some() || self.menu.is_some() {
            return;
        }
        let Some(Spot::Chip(chip)) = self.hover else {
            return;
        };
        let Some(&(_, l, r)) = self.drawn.spots.iter().find(|s| s.0 == Spot::Chip(chip)) else {
            return;
        };
        let text = self
            .faces
            .iter()
            .find(|f| f.0 == chip)
            .map_or_else(String::new, |f| f.1.text.clone());
        let (sl, sr, sb) = self.screen_span((l, r));
        let _ = activity;
        self.tip = Card::open(
            ctx.gfx,
            ctx.host,
            0,
            vec![crate::chips::card::Row::Pair(chip.title().to_owned(), text)],
            (
                (i32::midpoint(sl, sr), sb + px(6.0 * self.view.scale)),
                self.screen(),
            ),
            210.0,
            (self.view.scale, ctx.dark, ctx.fill),
            false,
        )
        .ok();
    }

    fn open_card(&mut self, ctx: &Ctx, activity: &Activity, chip: Chip, span: (f32, f32)) {
        self.dismiss_tip();
        if self.card.as_ref().is_some_and(|c| c.1 == chip) {
            self.card = None;
            return;
        }
        let (sl, sr, sb) = self.screen_span(span);
        if chip == Chip::Audio
            && let Some(v) = self.audio.read()
        {
            self.readings.volume = Some(v);
        }
        if chip == Chip::Network
            && let Some(w) = ctx.worker
        {
            w.ask(Job::Radios);
        }
        if chip == Chip::Telemetry {
            self.readings.uptime_s = sources::uptime_s();
            if let Some(m) = sources::memory_detail() {
                self.readings.ram = Some(m.0);
                self.readings.memory = Some((m.1, m.2));
            }
        }
        if matches!(chip, Chip::Clock | Chip::Calendar) {
            self.readings.clock = sources::clock();
        }
        self.pop = cards::Pop::default();
        let rows = cards::rows(
            chip,
            &self.readings,
            activity,
            (now_ms(), self.pop),
            &self.devices,
        );
        self.card = Card::open(
            ctx.gfx,
            ctx.host,
            1,
            rows,
            (
                (i32::midpoint(sl, sr), sb + px(6.0 * self.view.scale)),
                self.screen(),
            ),
            cards::width(chip),
            (self.view.scale, ctx.dark, ctx.fill),
            true,
        )
        .ok()
        .map(|c| (c, chip));
    }

    fn open_menu(&mut self, ctx: &Ctx, left: f32) {
        self.dismiss_tip();
        let (sl, _, sb) = self.screen_span((left, left));
        let entries = vec![
            Entry::row("Open Flash", MENU_OPEN),
            Entry::row("Flash Settings…", MENU_SETTINGS),
            Entry::line(),
            Entry::row("Hide Top Bar", MENU_HIDE),
        ];
        let anchor = POINT {
            x: sl + px(100.0 * self.view.scale),
            y: sb + px(4.0 * self.view.scale),
        };
        self.menu = Menu::open(
            ctx.gfx,
            ctx.host,
            entries,
            anchor,
            self.screen(),
            false,
            self.view.scale,
            ctx.dark,
            ctx.fill,
        )
        .ok();
    }

    /// A pointer event on one of the bar's popups.
    pub fn on_popup_mouse(&mut self, ctx: &Ctx, hwnd: HWND, (kind, x, y): (Mouse, i32, i32)) {
        if let Some(m) = &mut self.menu
            && m.hwnd == hwnd
        {
            match m.on_mouse(ctx.gfx, kind, y) {
                menu::Outcome::Chose(id) => {
                    self.menu = None;
                    Self::run_menu(ctx.ui, id);
                }
                menu::Outcome::Dismiss => self.menu = None,
                menu::Outcome::Stay => {}
            }
            return;
        }
        let Some((card, chip)) = &mut self.card else {
            return;
        };
        if card.hwnd != hwnd {
            return;
        }
        let chip = *chip;
        match card.on_mouse(kind, x, y) {
            Outcome::Button(id) => self.on_button(ctx, chip, id),
            Outcome::Slider(cards::VOLUME, v) => self.set_volume(ctx, v),
            Outcome::Slider(cards::BRIGHTNESS, v) => self.set_brightness(ctx, v),
            Outcome::Toggle(cards::MUTE) => {
                let muted = self.readings.volume.is_some_and(|v| v.muted);
                if let Some(v) = self.audio.set_muted(!muted) {
                    self.readings.volume = Some(v);
                    self.dirty = true;
                }
            }
            Outcome::Toggle(cards::KEEP_AWAKE) => self.flip_awake(),
            Outcome::Toggle(id) => {
                if let (Some((kind, on)), Some(w)) =
                    (radios::flip(&self.readings.radios, id), ctx.worker)
                {
                    w.ask(Job::SetRadio(kind, on));
                    for r in self.readings.radios.iter_mut().flatten() {
                        if r.kind == kind {
                            r.on = on;
                        }
                    }
                    self.dirty = true;
                }
            }
            _ => {}
        }
    }

    /// A popover button: page the calendar, or run what the button names and close the card.
    fn on_button(&mut self, ctx: &Ctx, chip: Chip, id: u32) {
        use crate::chips::card_rows::{MONTH_NEXT, MONTH_PREV, MONTH_TODAY};
        let shift = match id {
            MONTH_PREV => Some(self.pop.month_shift - 1),
            MONTH_NEXT => Some(self.pop.month_shift + 1),
            MONTH_TODAY => Some(0),
            _ => None,
        };
        if let Some(shift) = shift {
            self.pop.month_shift = shift.clamp(-1200, 1200);
            // Paging redraws now rather than at the next tick.
            if let Some((card, _)) = &mut self.card {
                let rows = cards::rows(
                    chip,
                    &self.readings,
                    &Activity::default(),
                    (now_ms(), self.pop),
                    &self.devices,
                );
                card.update(ctx.gfx, rows);
            }
            self.dirty = true;
            return;
        }
        let keep_open = id == cards::TIMER_TOGGLE || id == cards::TIMER_ADD;
        match id {
            cards::TIMER_TOGGLE => send(ctx.ui, "timer_toggle"),
            cards::TIMER_ADD => send_args(ctx.ui, "timer_add", json!({"minutes": 1})),
            cards::TIMER_CANCEL => send(ctx.ui, "timer_cancel"),
            cards::TIMER_OPEN => send(ctx.ui, "open_timer"),
            cards::TASK_MANAGER => send(ctx.ui, "open_task_manager"),
            cards::OPEN_SETTINGS => send(ctx.ui, "open_settings"),
            cards::WEATHER_REFRESH => send(ctx.ui, "weather_refresh"),
            cards::AI_OPEN => send(ctx.ui, "open_ai"),
            cards::NOTIFICATION_CENTER => {
                self.card = None;
                let _ = crate::chips::shell_keys::notification_center();
                return;
            }
            _ => {
                if let Some(&(_, minutes)) = cards::TIMER_PRESETS.iter().find(|p| p.0 == id) {
                    send_args(ctx.ui, "timer_start", json!({"minutes": minutes}));
                }
            }
        }
        if !keep_open {
            self.card = None;
        }
    }

    fn flip_awake(&mut self) {
        self.readings.awake = self.awake.toggle_now();
        self.dirty = true;
    }

    /// A key on one of the bar's popups.
    pub fn on_key(&mut self, ctx: &Ctx, hwnd: HWND, vk: u32) {
        if let Some(m) = &mut self.menu
            && m.hwnd == hwnd
        {
            match m.on_key(ctx.gfx, vk) {
                menu::Outcome::Chose(id) => {
                    self.menu = None;
                    Self::run_menu(ctx.ui, id);
                }
                menu::Outcome::Dismiss => self.menu = None,
                menu::Outcome::Stay => {}
            }
        } else if vk == 0x1B {
            self.card = None;
        }
    }

    /// One of the bar's popups lost the foreground: it closes.
    pub fn on_deactivate(&mut self, hwnd: HWND) {
        if self.card.as_ref().is_some_and(|c| c.0.hwnd == hwnd) {
            self.card = None;
        }
        if self.menu.as_ref().is_some_and(|m| m.hwnd == hwnd) {
            self.menu = None;
        }
    }

    fn run_menu(ui: &Ui, id: u32) {
        match id {
            MENU_OPEN => send(ui, "open_launcher"),
            MENU_SETTINGS => send(ui, "open_settings"),
            MENU_HIDE => send(ui, "hide_top_bar"),
            _ => {}
        }
    }

    fn osd(&mut self, ctx: &Ctx, glyph: Glyph, level: f32) {
        if self.osd.is_none() {
            let m = self.view.monitor;
            self.osd = Osd::new(ctx.gfx, ctx.host, m.work, self.view.scale, ctx.fill).ok();
        }
        if let Some(o) = &self.osd {
            o.show(ctx.gfx, glyph, level, ctx.dark);
        }
    }

    fn set_volume(&mut self, ctx: &Ctx, level: f32) {
        if self.readings.volume.is_none() {
            self.readings.volume = self.audio.read();
        }
        if let Some(v) = self.audio.set(level) {
            self.readings.volume = Some(v);
            self.dirty = true;
            self.osd(ctx, Glyph::Speaker(v.muted, 3), v.level);
        }
    }

    fn set_brightness(&mut self, ctx: &Ctx, level: f32) {
        let level = level.clamp(0.0, 1.0);
        if let Some(w) = ctx.worker {
            w.ask(Job::SetBrightness(self.view.monitor.handle, level));
        }
        self.readings.brightness = Some(level);
        self.dirty = true;
        self.osd(ctx, Glyph::Sun, level);
    }
}

impl Drop for Bar {
    fn drop(&mut self) {
        self.release();
    }
}

fn send(ui: &Ui, name: &str) {
    send_args(ui, name, json!({}));
}

/// The click that asked for a window came to this process, so only this process may hand the
/// foreground on: Flash.exe gets it before it is asked to open the window.
fn grant_foreground(name: &str) {
    if name.starts_with("open_") {
        // SAFETY: a plain call; it fails harmlessly when this process may not grant the foreground.
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    }
}

fn send_args(ui: &Ui, name: &str, args: serde_json::Value) {
    grant_foreground(name);
    ui.send(HelperMessage::Action {
        name: name.to_owned(),
        args,
    });
}

/// The time now in Unix milliseconds.
#[must_use]
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}
