//! What the top bar draws: the Flash mark and the app in front on the left, the chips on the
//! right (each a glyph and tabular figures), a soft highlight under the item the pointer is on,
//! and the island's gap kept clear. Returns where everything landed, for input.

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::core::Result;

use super::layout::{self, Want};
use crate::chips::model::{self, Chip};
use crate::chips::sources::{Battery, Clock, Link, Volume};
use crate::chips::telemetry::Rates;
use crate::gfx::Gfx;
use crate::ink::{self, Font, Glyph, REGULAR, SEMIBOLD, of, rect};
use crate::island::activity::Activity;
use crate::privacy::Privacy;
use crate::radios::Radios;
use crate::theme;
use crate::wireless_battery;

/// The latest readings of every chip that shows.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Readings {
    /// Local time.
    pub clock: Clock,
    /// The battery (none on a desktop).
    pub battery: Option<Battery>,
    /// CPU load.
    pub cpu: Option<f32>,
    /// Memory in use.
    pub ram: Option<f32>,
    /// GPU load.
    pub gpu: Option<f32>,
    /// The network.
    pub link: Option<Link>,
    /// Throughput.
    pub rates: Rates,
    /// The master volume.
    pub volume: Option<Volume>,
    /// Monitor brightness.
    pub brightness: Option<f32>,
    /// Unread notifications.
    pub notifications: Option<u32>,
    /// The microphone and the camera.
    pub privacy: Privacy,
    /// Whether keep awake holds the machine.
    pub awake: bool,
    /// The lowest wireless device level.
    pub wireless: Option<u8>,
    /// The Wi-Fi and Bluetooth radios.
    pub radios: Radios,
    /// Memory in use and installed, in bytes.
    pub memory: Option<(u64, u64)>,
    /// Seconds since the system started.
    pub uptime_s: u64,
}

/// What one chip shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    /// Its glyph.
    pub glyph: Option<Glyph>,
    /// Its text (empty for a glyph-only chip).
    pub text: String,
    /// A switch's state: on shows the glyph in the accent, off dims it; `None` for a chip that is
    /// not a switch.
    pub lit: Option<bool>,
    /// The system load chip's CPU and memory fractions, drawn as two small rings with their
    /// figures instead of `text`.
    pub meters: Option<(f32, f32)>,
}

/// The chip's face now, or `None` while it has nothing to show (no battery, no weather, ...).
#[must_use]
#[expect(clippy::too_many_lines, reason = "every chip's face in one place")]
pub fn face(chip: Chip, r: &Readings, a: &Activity, now_ms: i64) -> Option<Face> {
    let f = |glyph: Option<Glyph>, text: String| {
        Some(Face {
            glyph,
            text,
            lit: None,
            meters: None,
        })
    };
    match chip {
        Chip::Clock => f(
            None,
            format!(
                "{}   {}",
                model::date(r.clock.weekday, r.clock.day, r.clock.month),
                model::clock(r.clock.hour, r.clock.minute)
            ),
        ),
        Chip::Calendar => {
            let next = a.calendar.as_ref().and_then(|e| {
                let when = model::until(e.starts_ms, e.ends_ms, now_ms);
                (when != "ended").then(|| format!("{} · {when}", e.title))
            });
            // Without an event the chip still shows (the clock chip has the date), so it always
            // opens the calendar.
            let text = next.unwrap_or_else(|| "No events".to_owned());
            f(Some(Glyph::Calendar), text)
        }
        Chip::Timer => match a.timer {
            Some(t) => f(Some(Glyph::Timer), model::countdown(t.shown_ms)),
            None => f(Some(Glyph::Timer), String::new()),
        },
        Chip::Ai => f(Some(Glyph::Sparkle), "AI".to_owned()),
        Chip::Tray => f(Some(Glyph::Tray), String::new()),
        Chip::Audio => {
            let v = r.volume?;
            let waves = if v.level < 0.01 {
                0
            } else if v.level < 0.34 {
                1
            } else if v.level < 0.67 {
                2
            } else {
                3
            };
            f(
                Some(Glyph::Speaker(v.muted, waves)),
                model::percent(if v.muted { 0.0 } else { v.level }),
            )
        }
        Chip::Brightness => f(Some(Glyph::Sun), model::percent(r.brightness?)),
        Chip::Battery => {
            let b = r.battery?;
            f(
                Some(Glyph::Battery(b.percent, b.charging)),
                format!("{}%", b.percent),
            )
        }
        Chip::Network => {
            let link = r.link?;
            let glyph = match link {
                Link::Wifi => Glyph::Wifi,
                Link::Ethernet => Glyph::Ethernet,
                Link::Offline => Glyph::Offline,
            };
            let text = if link == Link::Offline {
                "Offline".to_owned()
            } else {
                format!("↓ {}", model::rate(r.rates.rx))
            };
            f(Some(glyph), text)
        }
        Chip::Telemetry => Some(Face {
            glyph: None,
            text: format!(
                "CPU {} · MEM {}",
                model::percent(r.cpu.unwrap_or(0.0)),
                model::percent(r.ram.unwrap_or(0.0))
            ),
            lit: None,
            meters: Some((r.cpu.unwrap_or(0.0), r.ram.unwrap_or(0.0))),
        }),
        Chip::Weather => match a.weather.as_ref() {
            Some(w) => f(Some(Glyph::Cloud), model::weather(w.temp_c, &w.city)),
            // Not set up yet: the chip still shows, and its card says how to set a city.
            None => f(Some(Glyph::Cloud), "Weather".to_owned()),
        },
        // The bell always shows, so it always opens the notification center; the count joins it
        // when Windows lets Flash read one.
        Chip::Notifications => f(
            Some(Glyph::Bell),
            r.notifications
                .filter(|n| *n > 0)
                .map_or_else(String::new, |n| n.to_string()),
        ),
        Chip::Privacy => {
            let p = r.privacy;
            if !p.any() {
                return None;
            }
            f(Some(Glyph::Dots(p.mic, p.camera)), String::new())
        }
        Chip::KeepAwake => Some(Face {
            glyph: Some(Glyph::Cup),
            text: String::new(),
            lit: Some(r.awake),
            meters: None,
        }),
        Chip::Wireless => {
            let level = r.wireless?;
            f(Some(Glyph::Headphones), wireless_battery::chip_text(level))
        }
    }
}

/// What the pointer is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    /// The Flash mark (and the app name beside it).
    Mark,
    /// A chip.
    Chip(Chip),
}

/// Where things landed, in window pixels.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawn {
    /// Each spot's horizontal span.
    pub spots: Vec<(Spot, f32, f32)>,
}

impl Drawn {
    /// The spot at window x.
    #[must_use]
    pub fn at(&self, x: f32) -> Option<(Spot, f32, f32)> {
        self.spots
            .iter()
            .copied()
            .find(|&(_, l, r)| x >= l && x <= r)
    }
}

/// The scene of one bar frame.
pub struct Scene<'a> {
    /// The bar inside the window.
    pub bar: (f32, f32, f32, f32),
    /// Pixels per DIP.
    pub scale: f32,
    /// Dark glass.
    pub dark: bool,
    /// The app in front.
    pub app: Option<&'a str>,
    /// The chips that have something to show, in bar order.
    pub faces: &'a [(Chip, Face)],
    /// The island's gap in window pixels.
    pub gap: Option<(f32, f32)>,
    /// What the pointer is on.
    pub hover: Option<Spot>,
}

const PAD: f32 = 10.0;
const CHIP_PAD: f32 = 8.0;
const GLYPH: f32 = 14.0;

/// The system load chip: for CPU and memory a small dim name, a thin ring that fills with the
/// load and the figure; each figure gets the width of `100%`, so the chip never changes width as
/// it ticks.
struct Meters {
    names: [ink::Label; 2],
    slot: f32,
    k: f32,
}

impl Meters {
    const RING: f32 = 5.0;

    fn new(gfx: &Gfx, k: f32) -> Result<Self> {
        let name = Font {
            size: 10.5 * k,
            weight: SEMIBOLD,
            tabular: false,
        };
        let figure = Font {
            size: 12.5 * k,
            weight: SEMIBOLD,
            tabular: true,
        };
        Ok(Self {
            names: [
                ink::label(gfx, "CPU", name, 60.0 * k)?,
                ink::label(gfx, "MEM", name, 60.0 * k)?,
            ],
            slot: ink::label(gfx, "100%", figure, 80.0 * k)?.width,
            k,
        })
    }

    fn one(&self, i: usize) -> f32 {
        let k = self.k;
        self.names[i].width + 5.0 * k + Self::RING * 2.0 * k + 5.0 * k + self.slot
    }

    fn width(&self) -> f32 {
        self.one(0) + 10.0 * self.k + self.one(1)
    }

    #[expect(
        clippy::many_single_char_names,
        reason = "drawing code names its corners"
    )]
    fn draw(
        &self,
        gfx: &Gfx,
        dc: &ID2D1DeviceContext,
        (x, mid): (f32, f32),
        (cpu, mem): (f32, f32),
        pal: &theme::Palette,
    ) -> Result<()> {
        let k = self.k;
        let figure = Font {
            size: 12.5 * k,
            weight: SEMIBOLD,
            tabular: true,
        };
        let mut cx = x;
        for (i, load) in [cpu, mem].into_iter().enumerate() {
            let n = &self.names[i];
            ink::text(
                dc,
                n,
                cx,
                mid - n.height / 2.0,
                of(pal.text_secondary, 0.62),
            )?;
            cx += n.width + 5.0 * k;
            let r = Self::RING * k;
            let tint = if load > 0.85 {
                of(theme::DANGER, 1.0)
            } else {
                of(pal.accent, 1.0)
            };
            ink::ring(
                gfx,
                dc,
                (cx + r, mid),
                r - 0.8 * k,
                load,
                1.6 * k,
                (of(pal.text_secondary, 0.22), tint),
            )?;
            cx += r * 2.0 + 5.0 * k;
            let v = ink::label(gfx, &model::percent(load), figure, self.slot + 4.0 * k)?;
            ink::text(dc, &v, cx, mid - v.height / 2.0, of(pal.text, 0.94))?;
            // The next pair starts after the widest figure, so the chip keeps its width.
            cx += self.slot + 10.0 * k;
        }
        Ok(())
    }
}

/// Draws the bar's foreground.
#[expect(clippy::too_many_lines, reason = "one strip laid out in one place")]
pub fn draw(gfx: &Gfx, dc: &ID2D1DeviceContext, s: &Scene) -> Result<Drawn> {
    let k = s.scale;
    let (bx, by, bw, bh) = s.bar;
    let mid = by + bh / 2.0;
    let pal = theme::palette(s.dark);
    let ink_c = |a: f32| of(pal.text, a);
    let font = Font {
        size: 12.5 * k,
        weight: SEMIBOLD,
        tabular: true,
    };
    let small = Font {
        weight: REGULAR,
        ..font
    };
    let labels = s
        .faces
        .iter()
        .map(|(_, f)| ink::label(gfx, &f.text, small, 260.0 * k))
        .collect::<Result<Vec<_>>>()?;
    let meter = Meters::new(gfx, k)?;
    let widths: Vec<f32> = s
        .faces
        .iter()
        .zip(&labels)
        .map(|((_, f), l)| {
            if f.meters.is_some() {
                return meter.width() + CHIP_PAD * 2.0 * k;
            }
            let g = match (f.glyph.is_some(), f.text.is_empty()) {
                (true, false) => (GLYPH + 6.0) * k,
                (true, true) => GLYPH * k,
                (false, _) => 0.0,
            };
            l.width + g + CHIP_PAD * 2.0 * k
        })
        .collect();
    let app = s
        .app
        .map(|a| ink::label(gfx, a, font, 360.0 * k))
        .transpose()?;
    let inner_l = bx + PAD * k;
    let inner_w = bw - PAD * 2.0 * k;
    let mark_w = (GLYPH + 2.0 + CHIP_PAD * 2.0) * k;
    let plan = layout::plan(&layout::Input {
        width: inner_w,
        mark: mark_w,
        name: app.as_ref().map_or(0.0, |l| l.width),
        spacing: 2.0 * k,
        gap: s.gap.map(|(l, r)| (l - inner_l, r - inner_l)),
        chips: s
            .faces
            .iter()
            .zip(&widths)
            .map(|((c, _), w)| Want {
                width: *w,
                keep: c.keep(),
            })
            .collect(),
    });
    let mut drawn = Drawn::default();
    let hl = |l: f32, r: f32| {
        ink::fill(
            dc,
            rect(l, by + 4.0 * k, r, by + bh - 4.0 * k),
            8.0 * k,
            if s.dark {
                of(pal.sheen, 0.10)
            } else {
                of(pal.text, 0.07)
            },
        )
    };
    // The mark and the app in front: symmetric CHIP_PAD leading and trailing inset inside the hover pill.
    let mark_r = if plan.name > 0.0 {
        inner_l + mark_w - 2.0 * k + plan.name + CHIP_PAD * k
    } else {
        inner_l + mark_w
    };
    if s.hover == Some(Spot::Mark) {
        hl(inner_l, mark_r)?;
    }
    let g = (GLYPH + 2.0) * k;
    ink::glyph(
        gfx,
        dc,
        Glyph::Bolt,
        (inner_l + CHIP_PAD * k, mid - g / 2.0, g),
        ink_c(0.96),
    )?;
    if let (Some(l), true) = (&app, plan.name > 0.0) {
        let named = if l.width > plan.name {
            s.app
                .map(|a| ink::label(gfx, a, font, plan.name))
                .transpose()?
        } else {
            None
        };
        let l = named.as_ref().unwrap_or(l);
        ink::text(
            dc,
            l,
            inner_l + mark_w - 2.0 * k,
            mid - l.height / 2.0,
            ink_c(0.92),
        )?;
    }
    drawn.spots.push((Spot::Mark, inner_l, mark_r));
    // The chips.
    for (i, ((chip, f), l)) in s.faces.iter().zip(&labels).enumerate() {
        let Some(Some(x)) = plan.chips.get(i) else {
            continue;
        };
        let (left, right) = (inner_l + x, inner_l + x + widths[i]);
        if s.hover == Some(Spot::Chip(*chip)) {
            hl(left, right)?;
        }
        let mut cx = left + CHIP_PAD * k;
        if let Some(loads) = f.meters {
            meter.draw(gfx, dc, (cx, mid), loads, pal)?;
            drawn.spots.push((Spot::Chip(*chip), left, right));
            continue;
        }
        if let Some(gl) = f.glyph {
            let gs = GLYPH * k;
            ink::glyph(
                gfx,
                dc,
                gl,
                (cx, mid - gs / 2.0, gs),
                match f.lit {
                    Some(true) => of(pal.accent, 1.0),
                    Some(false) => of(pal.text_secondary, 0.45),
                    None => of(pal.text_secondary, 0.95),
                },
            )?;
            cx += gs + 6.0 * k;
        }
        ink::text(dc, l, cx, mid - l.height / 2.0, ink_c(0.92))?;
        drawn.spots.push((Spot::Chip(*chip), left, right));
    }
    // A hairline rim and a faint top sheen make the strip read as glass.
    let sheen = crate::dock::paint::linear(
        dc,
        (bx, by),
        (bx, by + bh),
        &[
            (0.0, of(pal.sheen, if s.dark { 0.05 } else { 0.28 })),
            (1.0, of(pal.sheen, 0.0)),
        ],
    )?;
    let rim = ink::brush(
        dc,
        if s.dark {
            of(pal.overlay, 1.0)
        } else {
            of(pal.sheen, 0.6)
        },
    )?;
    let r = super::view::RADIUS * k;
    // SAFETY: drawing on a context inside BeginDraw/EndDraw.
    unsafe {
        dc.FillRoundedRectangle(&ink::rounded(bx, by, bx + bw, by + bh, r), &sheen);
        dc.DrawRoundedRectangle(
            &ink::rounded(bx + 0.5, by + 0.5, bx + bw - 0.5, by + bh - 0.5, r - 0.5),
            &rim,
            1.0,
            None,
        );
    }
    Ok(drawn)
}
