//! The island on the UI thread: picks the activity to show, morphs between the compact pill and
//! the expanded card on springs (pointer rest or a click opens it, leaving closes it after a short
//! grace), keeps a faint warm pearl sheen behind it while something runs, sends the card's
//! buttons to Flash.exe as actions, and hides at once for games and fullscreen windows. An island
//! hidden while idle watches the pointer: touching the top edge above it brings it back, with no
//! invisible window there to catch clicks meant for the app underneath.

use std::collections::VecDeque;
use std::time::Instant;

use serde_json::json;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, KillTimer, SetTimer};

use super::activity::{Activity, Live, SparksActivity};
use super::geometry::{self, Size};
use super::paint::{self, Button, Scene};
use super::tone;
use super::view::View;
use crate::chips::worker::Timeline;
use crate::dock::motion::{self, Spring};
use crate::dock::system::Monitor;
use crate::gfx::Gfx;
use crate::glass::engine::Host;
use crate::glass::math::Fill;
use crate::ipc::HelperMessage;
use crate::ui::{Mouse, Ui};
use crate::units;

/// Redraws the moving parts (equalizer, waveform, a running clock) while nothing else moves.
pub const TIMER_TICK: usize = 0x51;
/// Closes the card after the pointer left.
pub const TIMER_GRACE: usize = 0x52;
/// Looks for the pointer at the top edge while the idle island is hidden.
pub const TIMER_EDGE: usize = 0x53;
const EDGE_MS: u32 = 120;
/// How close to the top of the screen the pointer must be to bring the hidden island back (DIPs).
const EDGE_BAND: f32 = 6.0;
/// How wide the strip above the island is that brings it back (DIPs, centred).
const EDGE_SPAN: f32 = 240.0;
const TICK_MS: u32 = 60;
const TIMER_TICK_MS: u32 = 250;
const GRACE_MS: u32 = 380;
const LEVELS: usize = 32;

/// The island.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent pointer and animation conditions"
)]
pub struct Island {
    view: View,
    live: Live,
    w: Spring,
    h: Spring,
    open: Spring,
    glow: Spring,
    hover: bool,
    pinned: bool,
    hot: Option<Button>,
    pressed: bool,
    art: Option<(String, ID2D1Bitmap1)>,
    timeline: Option<(Timeline, Instant)>,
    levels: VecDeque<f32>,
    born: Instant,
    last: Instant,
    ticking: bool,
    wanted: bool,
    allowed: bool,
    hide_idle: bool,
    watching: bool,
    hover_expand: bool,
    ambient: bool,
    painted: Option<PaintKey>,
    tick_ms: Option<u32>,
}

/// What the last paint showed; an equal key skips the next paint.
#[derive(Debug, Clone, PartialEq)]
struct PaintKey {
    live: Live,
    activity: Activity,
    rect: (f32, f32, f32, f32),
    radius: f32,
    open: f32,
    glow: f32,
    tone: Option<crate::theme::Rgb>,
    levels: Vec<f32>,
    art: Option<String>,
    timer_s: u64,
    timeline_s: Option<u64>,
    hover: Option<Button>,
}

impl Island {
    /// A hidden island on `monitor`.
    pub fn new(
        gfx: &Gfx,
        host: &Host,
        monitor: Monitor,
        fill: Fill,
    ) -> windows::core::Result<Self> {
        let mut view = View::new(gfx, host, monitor)?;
        view.set_style(host, fill)?;
        let c = geometry::compact(Live::Idle);
        let now = Instant::now();
        Ok(Self {
            view,
            live: Live::Idle,
            w: Spring::new(c.w, motion::FLUID),
            h: Spring::new(c.h, motion::FLUID),
            open: Spring::new(0.0, motion::FLUID),
            glow: Spring::new(0.0, motion::GENTLE),
            hover: false,
            pinned: false,
            hot: None,
            pressed: false,
            art: None,
            timeline: None,
            levels: VecDeque::with_capacity(LEVELS),
            born: now,
            last: now,
            ticking: false,
            wanted: false,
            allowed: false,
            hide_idle: false,
            watching: false,
            hover_expand: true,
            ambient: true,
            painted: None,
            tick_ms: None,
        })
    }

    /// Its window.
    #[must_use]
    pub fn hwnd(&self) -> HWND {
        self.view.hwnd
    }

    /// Its monitor.
    #[must_use]
    pub fn monitor(&self) -> Monitor {
        self.view.monitor
    }

    /// Restyles the glass.
    pub fn set_fill(&mut self, host: &Host, fill: Fill) {
        let _ = self.view.set_style(host, fill);
    }

    /// The cover now shown, by its file.
    #[must_use]
    pub fn art_path(&self) -> Option<&str> {
        self.art.as_ref().map(|a| a.0.as_str())
    }

    /// Takes a decoded cover for `path`.
    pub fn set_art(&mut self, path: String, bitmap: Option<ID2D1Bitmap1>) {
        self.art = bitmap.map(|b| (path, b));
    }

    /// The track's timeline from the system session.
    pub fn set_timeline(&mut self, t: Option<Timeline>) {
        self.timeline = t.map(|t| (t, Instant::now()));
    }

    /// Whether the card is open (the timeline is only read then).
    #[must_use]
    pub fn expanded(&self) -> bool {
        self.open.target > 0.5
    }

    /// The live activity shown.
    #[must_use]
    pub fn live(&self) -> Live {
        self.live
    }

    /// How far below the monitor's top the resting island reaches, in pixels (0 when hidden).
    #[must_use]
    pub fn bottom_px(&self) -> u32 {
        if self.view.shown() {
            units::size((geometry::TOP_GAP + geometry::COMPACT_H) * self.view.scale)
        } else {
            0
        }
    }

    /// Applies a new activity (and whether the island may show at all).
    pub fn sync(
        &mut self,
        ui: &Ui,
        activity: &Activity,
        allowed: bool,
        (hide_idle, hover_expand, ambient): (bool, bool, bool),
    ) {
        self.hover_expand = hover_expand;
        self.ambient = ambient;
        let live = activity.live();
        if live != self.live {
            self.live = live;
            self.pinned = false;
            self.hot = None;
        }
        if let Some(d) = activity.dictation {
            if self.levels.len() == LEVELS {
                self.levels.pop_front();
            }
            self.levels.push_back(d.level);
        } else {
            self.levels.clear();
        }
        self.allowed = allowed;
        self.hide_idle = hide_idle;
        self.decide();
        self.retarget();
        self.set_ticking(ui, activity);
    }

    /// Whether the island shows now; a hidden one forgets its pointer state.
    fn decide(&mut self) {
        self.wanted = self.allowed && !(self.live == Live::Idle && self.hide_idle && !self.hover);
        if !self.wanted {
            self.view.show(false);
            self.hover = false;
            self.pinned = false;
        }
        self.watch_edge();
    }

    /// Watches the top edge only while the island is hidden for being idle.
    fn watch_edge(&mut self) {
        let want = self.allowed && !self.wanted;
        if want == self.watching {
            return;
        }
        self.watching = want;
        // SAFETY: (un)setting a timer of our own window.
        unsafe {
            if want {
                let _ = SetTimer(Some(self.view.hwnd), TIMER_EDGE, EDGE_MS, None);
            } else {
                let _ = KillTimer(Some(self.view.hwnd), TIMER_EDGE);
            }
        }
    }

    /// Whether the pointer rests against the top edge above where the island sits.
    fn pointer_at_edge(&self) -> bool {
        let mut at = windows::Win32::Foundation::POINT::default();
        // SAFETY: plain query into a local.
        if unsafe { GetCursorPos(&raw mut at) }.is_err() {
            return false;
        }
        let b = self.view.monitor.bounds;
        let k = self.view.scale;
        let centre = b.left.midpoint(b.right);
        let half = units::px(EDGE_SPAN * k / 2.0);
        (b.left..b.right).contains(&at.x)
            && at.y >= b.top
            && at.y < b.top + units::px(EDGE_BAND * k).max(1)
            && (at.x - centre).abs() <= half
    }

    fn retarget(&mut self) {
        let open = (self.hover && self.hover_expand) || self.pinned;
        let s = if open {
            geometry::expanded(self.live)
        } else {
            geometry::compact(self.live)
        };
        self.w.target = s.w;
        self.h.target = s.h;
        self.open.target = if open { 1.0 } else { 0.0 };
        self.glow.target = if self.live == Live::Idle || !self.ambient {
            0.0
        } else {
            1.0
        };
    }

    fn set_ticking(&mut self, ui: &Ui, activity: &Activity) {
        let moving = match self.live {
            Live::Idle | Live::Sparks => false,
            Live::Media => activity.media.as_ref().is_some_and(|m| m.playing),
            Live::Timer => activity.timer.is_some_and(|t| t.running),
            Live::Dictation => true,
        };
        let want = moving && self.wanted;
        // A timer only changes its digits once a second; a quarter second keeps them on time.
        let interval = if self.live == Live::Timer {
            TIMER_TICK_MS
        } else {
            TICK_MS
        };
        let wanted = want.then_some(interval);
        if wanted == self.tick_ms {
            return;
        }
        self.tick_ms = wanted;
        self.ticking = want;
        let _ = ui;
        // SAFETY: (un)setting a timer of our own window.
        unsafe {
            if want {
                let _ = SetTimer(Some(self.view.hwnd), TIMER_TICK, interval, None);
            } else {
                let _ = KillTimer(Some(self.view.hwnd), TIMER_TICK);
            }
        }
    }

    /// A pointer event in the island window's pixels.
    #[expect(
        clippy::many_single_char_names,
        reason = "drawing code names its corners"
    )]
    pub fn on_mouse(
        &mut self,
        ui: &Ui,
        kind: Mouse,
        x: i32,
        y: i32,
        sparks: Option<&SparksActivity>,
    ) {
        let k = self.view.scale;
        let (dx, dy) = (units::f(x) / k, units::f(y) / k);
        let now = self.size_now();
        let over = geometry::hit(now, dx, dy, 2.0);
        if !over {
            if matches!(kind, Mouse::Move) {
                self.on_leave(ui);
            }
            return;
        }
        // SAFETY: stopping a timer of our own window.
        let _ = unsafe { KillTimer(Some(self.view.hwnd), TIMER_GRACE) };
        let (l, t) = geometry::place(now);
        let (ix, iy) = (dx - l, dy - t);
        let sparks_has_approval = sparks.is_some_and(SparksActivity::needs_approval);
        let hot = if self.open.value > 0.85 {
            paint::buttons(self.live, now, sparks_has_approval)
                .into_iter()
                .find(|&(_, bl, bt, side)| {
                    ix >= bl && ix <= bl + side && iy >= bt && iy <= bt + side
                })
                .map(|b| b.0)
        } else {
            None
        };
        self.hot = hot;
        match kind {
            Mouse::Move => {
                if !self.hover {
                    self.hover = true;
                    self.retarget();
                }
            }
            Mouse::LeftDown => self.pressed = true,
            Mouse::LeftUp if self.pressed => {
                self.pressed = false;
                self.click(ui, hot, sparks);
            }
            _ => {}
        }
    }

    fn click(&mut self, ui: &Ui, hot: Option<Button>, sparks: Option<&SparksActivity>) {
        if let Some(b) = hot {
            let args = match b {
                Button::SparksApprove | Button::SparksDeny => {
                    let Some(id) = sparks
                        .and_then(|s| s.approval_id.as_deref())
                        .filter(|id| !id.is_empty())
                    else {
                        return;
                    };
                    json!({ "approval_id": id })
                }
                Button::SparksOpen => {
                    if let Some(tid) = sparks
                        .and_then(|s| s.thread_id.as_deref())
                        .filter(|tid| !tid.is_empty())
                    {
                        json!({ "thread_id": tid })
                    } else {
                        json!({})
                    }
                }
                _ => json!({}),
            };
            ui.send(HelperMessage::Action {
                name: b.action().to_owned(),
                args,
            });
            return;
        }
        if self.live == Live::Idle {
            ui.send(HelperMessage::Action {
                name: "open_launcher".to_owned(),
                args: json!({}),
            });
            return;
        }
        self.pinned = !self.pinned;
        self.retarget();
    }

    /// The pointer left: the card closes after a short grace unless a click pinned it.
    pub fn on_leave(&mut self, _ui: &Ui) {
        self.hot = None;
        self.pressed = false;
        if self.hover {
            // SAFETY: a one-shot timer of our own window.
            let _ = unsafe { SetTimer(Some(self.view.hwnd), TIMER_GRACE, GRACE_MS, None) };
        }
    }

    /// A timer of the island's window fired; returns whether a frame is needed.
    pub fn on_timer(&mut self, id: usize) -> bool {
        if id == TIMER_GRACE {
            // SAFETY: a one-shot timer of our own window is stopped when it fires.
            let _ = unsafe { KillTimer(Some(self.view.hwnd), TIMER_GRACE) };
            self.hover = false;
            self.pinned = false;
            self.decide();
            self.retarget();
        }
        if id == TIMER_EDGE {
            if !self.pointer_at_edge() {
                return false;
            }
            self.hover = true;
            self.decide();
            self.retarget();
        }
        true
    }

    fn size_now(&self) -> Size {
        Size {
            w: self.w.value.max(1.0),
            h: self.h.value.max(1.0),
        }
    }

    /// Advances the springs and redraws; returns whether anything still moves.
    pub fn frame(&mut self, gfx: &Gfx, activity: &Activity, timer_ms: u64, now: Instant) -> bool {
        let dt = now.duration_since(self.last).as_secs_f32().clamp(0.0, 0.05);
        self.last = now;
        if !self.wanted {
            return false;
        }
        let mut moving = false;
        for s in [&mut self.w, &mut self.h, &mut self.open, &mut self.glow] {
            moving |= s.step(dt);
        }
        let k = self.view.scale;
        let size = self.size_now();
        let (l, t) = geometry::place(size);
        let rect = (l * k, t * k, size.w * k, size.h * k);
        let radius = geometry::radius(size, self.open.value) * k;
        let tone = tone::ambient(self.live).filter(|_| self.ambient);
        let timeline = self.timeline.map(|(t, at)| {
            let run = if t.playing {
                u64::try_from(now.duration_since(at).as_millis()).unwrap_or(0)
            } else {
                0
            };
            Timeline {
                position_ms: (t.position_ms + run).min(t.length_ms),
                ..t
            }
        });
        let levels: Vec<f32> = self.levels.iter().copied().collect();
        // Media and dictation animate on their own clock while they tick; everything else is
        // repainted only when what it shows changed (a running timer: once a second).
        let animated = self.ticking && self.live != Live::Timer;
        let key = PaintKey {
            live: self.live,
            activity: activity.clone(),
            rect,
            radius,
            open: self.open.value,
            glow: self.glow.value,
            tone,
            levels: levels.clone(),
            art: self.art.as_ref().map(|a| a.0.clone()),
            timer_s: timer_ms / 1000,
            timeline_s: timeline.map(|t| t.position_ms / 1000),
            hover: self.hot,
        };
        if !moving && !animated && self.painted.as_ref() == Some(&key) && self.view.shown() {
            return false;
        }
        self.painted = Some(key);
        let _ = self.view.set_shape(rect, radius, tone, self.glow.value);
        let scene = Scene {
            live: self.live,
            activity,
            rect,
            size,
            scale: k,
            open: self.open.value.clamp(0.0, 1.0),
            time: now.duration_since(self.born).as_secs_f32(),
            levels: &levels,
            art: self.art.as_ref().map(|a| &a.1),
            tone,
            timer_ms,
            timeline,
            hover: self.hot,
        };
        let _ = self.view.paint(gfx, |dc| paint::draw(gfx, dc, &scene));
        if !self.view.shown() {
            self.view.show(true);
        }
        moving
    }

    /// Puts the island above the other topmost windows.
    pub fn raise(&self) {
        self.view.raise();
    }
}
