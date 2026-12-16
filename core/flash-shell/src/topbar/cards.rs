//! The detail card and tooltip of each chip, built from the latest readings.

use crate::chips::calendar::{self, Month};
use crate::chips::card::Row;
use crate::chips::model::{self, Chip};
use crate::chips::sources::Link;
use crate::ink::Glyph;
use crate::island::activity::Activity;
use crate::radios::{self, Line};
use crate::wireless_battery::{self, Device};

use super::paint::Readings;

/// The volume slider.
pub const VOLUME: u32 = 1;
/// The brightness slider.
pub const BRIGHTNESS: u32 = 2;
/// The mute switch.
pub const MUTE: u32 = 3;
/// The keep awake switch.
pub const KEEP_AWAKE: u32 = 4;

/// Quick timer presets: one, five, ten, fifteen and twenty-five minutes.
pub const TIMER_PRESETS: [(u32, u32); 5] = [(21, 1), (22, 5), (23, 10), (24, 15), (25, 25)];
/// Pause or resume the running timer.
pub const TIMER_TOGGLE: u32 = 30;
/// Add a minute to the running timer.
pub const TIMER_ADD: u32 = 31;
/// Cancel the running timer.
pub const TIMER_CANCEL: u32 = 32;
/// Show Flash's own timer window.
pub const TIMER_OPEN: u32 = 33;
/// Open Task Manager.
pub const TASK_MANAGER: u32 = 40;
/// Open Flash settings (where the weather city is set).
pub const OPEN_SETTINGS: u32 = 41;
/// Refresh the weather now.
pub const WEATHER_REFRESH: u32 = 42;
/// Open Flash AI.
pub const AI_OPEN: u32 = 44;
/// Open the Windows notification center.
pub const NOTIFICATION_CENTER: u32 = 43;

/// What a popover shows beyond the readings: the month it is paged to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pop {
    /// Months away from this one the calendar shows.
    pub month_shift: i32,
}

/// The rows of `chip`'s detail card; `devices` are the wireless devices that report a level.
#[must_use]
pub fn rows(
    chip: Chip,
    r: &Readings,
    a: &Activity,
    (now_ms, pop): (i64, Pop),
    devices: &[Device],
) -> Vec<Row> {
    let pair = |l: &str, v: String| Row::Pair(l.to_owned(), v);
    match chip {
        Chip::Clock | Chip::Calendar => clock_rows(r, a, (now_ms, pop)),
        Chip::Timer => timer_rows(a),
        Chip::Ai => vec![
            Row::Title("Flash AI".to_owned()),
            Row::Buttons(vec![(AI_OPEN, "Open Flash AI".to_owned(), true)]),
        ],
        Chip::Tray => vec![Row::Title("System tray".to_owned())],
        Chip::Audio => {
            let v = r.volume.unwrap_or(crate::chips::sources::Volume {
                level: 0.0,
                muted: false,
            });
            vec![
                Row::Title("Volume".to_owned()),
                Row::Slider(VOLUME, Glyph::Speaker(v.muted, 2), v.level),
                Row::Toggle(MUTE, "Mute".to_owned(), v.muted),
            ]
        }
        Chip::Brightness => vec![
            Row::Title("Brightness".to_owned()),
            Row::Slider(BRIGHTNESS, Glyph::Sun, r.brightness.unwrap_or(0.0)),
        ],
        Chip::Battery => match r.battery {
            Some(b) => {
                let state = if b.charging {
                    "Charging".to_owned()
                } else {
                    b.minutes_left
                        .map_or_else(|| "On battery".to_owned(), model::duration)
                };
                vec![
                    Row::Title("Battery".to_owned()),
                    Row::Bar("Level".to_owned(), f32::from(b.percent) / 100.0),
                    pair(if b.charging { "State" } else { "Time left" }, state),
                ]
            }
            None => vec![Row::Title("No battery".to_owned())],
        },
        Chip::Network => {
            let title = match r.link {
                Some(Link::Wifi) => "Wi-Fi",
                Some(Link::Ethernet) => "Ethernet",
                _ => "Offline",
            };
            let mut out = vec![
                Row::Title(title.to_owned()),
                pair("Download", model::rate(r.rates.rx)),
                pair("Upload", model::rate(r.rates.tx)),
            ];
            out.extend(radios::lines(&r.radios).into_iter().map(|l| match l {
                Line::Switch(id, label, on) => Row::Toggle(id, label.to_owned(), on),
                Line::Fixed(label, state) => pair(label, state.to_owned()),
            }));
            out
        }
        Chip::Telemetry => {
            let mut out = vec![
                Row::Title("System".to_owned()),
                Row::Bar("CPU".to_owned(), r.cpu.unwrap_or(0.0)),
                Row::Bar("Memory".to_owned(), r.ram.unwrap_or(0.0)),
            ];
            if let Some((used, total)) = r.memory {
                out.push(pair(
                    "In use",
                    format!("{} of {}", model::gigabytes(used), model::gigabytes(total)),
                ));
            }
            if let Some(g) = r.gpu {
                out.push(Row::Bar("GPU".to_owned(), g));
            }
            out.push(pair("Up for", model::uptime(r.uptime_s)));
            out.push(Row::Buttons(vec![(
                TASK_MANAGER,
                "Open Task Manager".to_owned(),
                false,
            )]));
            out
        }
        Chip::Weather => weather_rows(a),
        Chip::Notifications => vec![
            Row::Title("Notifications".to_owned()),
            pair(
                "Unread",
                r.notifications
                    .map_or_else(|| "Not available".to_owned(), |n| n.to_string()),
            ),
            Row::Buttons(vec![(
                NOTIFICATION_CENTER,
                "Open notification center".to_owned(),
                true,
            )]),
        ],
        Chip::Privacy | Chip::KeepAwake | Chip::Wireless => extra_rows(chip, r, devices),
    }
}

fn extra_rows(chip: Chip, r: &Readings, devices: &[Device]) -> Vec<Row> {
    let pair = |l: &str, v: String| Row::Pair(l.to_owned(), v);
    match chip {
        Chip::Privacy => {
            let state = |on: bool| if on { "In use" } else { "Off" }.to_owned();
            vec![
                Row::Title("Privacy".to_owned()),
                pair("Microphone", state(r.privacy.mic)),
                pair("Camera", state(r.privacy.camera)),
            ]
        }
        Chip::KeepAwake => vec![Row::Toggle(KEEP_AWAKE, "Keep awake".to_owned(), r.awake)],
        _ => {
            let mut out = vec![Row::Title("Wireless devices".to_owned())];
            if devices.is_empty() {
                out.push(pair("Devices", "None report a level".to_owned()));
            }
            out.extend(
                devices
                    .iter()
                    .map(|d| pair(&d.name, wireless_battery::chip_text(d.percent))),
            );
            out
        }
    }
}

fn clock_rows(r: &Readings, a: &Activity, (now_ms, pop): (i64, Pop)) -> Vec<Row> {
    let pair = |l: &str, v: String| Row::Pair(l.to_owned(), v);
    let c = r.clock;
    let year = i32::from(c.year);
    let mut out = vec![Row::Hero(
        model::clock(c.hour, c.minute),
        calendar::long_date(c.weekday, c.day, c.month, year),
    )];
    out.push(match &a.calendar {
        Some(e) if model::until(e.starts_ms, e.ends_ms, now_ms) != "ended" => {
            pair(&e.title, model::until(e.starts_ms, e.ends_ms, now_ms))
        }
        _ => Row::Note("No more events today".to_owned()),
    });
    let month = u8::try_from(c.month).unwrap_or(1);
    let day = u8::try_from(c.day).unwrap_or(1);
    out.push(Row::Month(Month::around(year, month, day, pop.month_shift)));
    out
}

fn weather_rows(a: &Activity) -> Vec<Row> {
    let pair = |l: &str, v: String| Row::Pair(l.to_owned(), v);
    match &a.weather {
        Some(w) => {
            let mut out = vec![
                Row::Title(if w.city.is_empty() {
                    "Weather".to_owned()
                } else {
                    w.city.clone()
                }),
                pair("Now", model::temperature(w.temp_c)),
                pair("Sky", w.condition.clone()),
            ];
            if let Some((high, low)) = w.range {
                out.push(pair(
                    "High / low",
                    format!("{} / {}", model::temperature(high), model::temperature(low)),
                ));
            }
            out.push(Row::Buttons(vec![
                (WEATHER_REFRESH, "Refresh".to_owned(), false),
                (OPEN_SETTINGS, "Change city".to_owned(), false),
            ]));
            out
        }
        None => vec![
            Row::Title("Weather".to_owned()),
            Row::Note("Set your city in Flash settings.".to_owned()),
            Row::Buttons(vec![(OPEN_SETTINGS, "Set city".to_owned(), true)]),
        ],
    }
}

fn timer_rows(a: &Activity) -> Vec<Row> {
    match a.timer {
        Some(t) => vec![
            Row::Title("Timer".to_owned()),
            Row::Pair(
                if t.running { "Running" } else { "Paused" }.to_owned(),
                model::countdown(t.shown_ms),
            ),
            Row::Buttons(vec![
                (
                    TIMER_TOGGLE,
                    if t.running { "Pause" } else { "Resume" }.to_owned(),
                    true,
                ),
                (TIMER_ADD, "+1 min".to_owned(), false),
                (TIMER_CANCEL, "Cancel".to_owned(), false),
            ]),
            Row::Buttons(vec![(TIMER_OPEN, "Open Timer in Flash".to_owned(), false)]),
        ],
        None => vec![
            Row::Title("Quick timer".to_owned()),
            Row::Buttons(
                TIMER_PRESETS
                    .iter()
                    .map(|&(id, m)| (id, format!("{m}m"), false))
                    .collect(),
            ),
            Row::Buttons(vec![(TIMER_OPEN, "Open Timer in Flash".to_owned(), false)]),
        ],
    }
}

/// The card's width in DIPs.
#[must_use]
pub fn width(chip: Chip) -> f32 {
    match chip {
        Chip::Clock | Chip::Calendar => 296.0,
        Chip::Timer | Chip::Wireless => 300.0,
        Chip::Telemetry | Chip::Audio | Chip::Brightness | Chip::Notifications => 260.0,
        _ => 230.0,
    }
}
