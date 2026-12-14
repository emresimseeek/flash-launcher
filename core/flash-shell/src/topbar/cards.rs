//! The detail card and tooltip of each chip, built from the latest readings.

use crate::chips::card::Row;
use crate::chips::model::{self, Chip};
use crate::chips::sources::Link;
use crate::ink::Glyph;
use crate::island::activity::Activity;

use super::paint::Readings;

/// The volume slider.
pub const VOLUME: u32 = 1;
/// The brightness slider.
pub const BRIGHTNESS: u32 = 2;
/// The mute switch.
pub const MUTE: u32 = 3;

const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The rows of `chip`'s detail card.
#[must_use]
pub fn rows(chip: Chip, r: &Readings, a: &Activity, now_ms: i64) -> Vec<Row> {
    let pair = |l: &str, v: String| Row::Pair(l.to_owned(), v);
    match chip {
        Chip::Clock => {
            let c = r.clock;
            let day = DAYS.get(usize::from(c.weekday)).copied().unwrap_or("");
            let month = MONTHS
                .get(usize::from(c.month.saturating_sub(1)))
                .copied()
                .unwrap_or("");
            vec![
                Row::Title(format!("{day} {} {month}", c.day)),
                pair("Time", model::clock(c.hour, c.minute)),
            ]
        }
        Chip::Calendar => match &a.calendar {
            Some(e) => vec![
                Row::Title(e.title.clone()),
                pair("Starts", model::until(e.starts_ms, e.ends_ms, now_ms)),
            ],
            None => vec![Row::Title("No upcoming events".to_owned())],
        },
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
            vec![
                Row::Title(title.to_owned()),
                pair("Download", model::rate(r.rates.rx)),
                pair("Upload", model::rate(r.rates.tx)),
            ]
        }
        Chip::Telemetry => {
            let mut out = vec![
                Row::Title("System".to_owned()),
                Row::Bar("CPU".to_owned(), r.cpu.unwrap_or(0.0)),
                Row::Bar("Memory".to_owned(), r.ram.unwrap_or(0.0)),
            ];
            if let Some(g) = r.gpu {
                out.push(Row::Bar("GPU".to_owned(), g));
            }
            out.push(pair("Network", format!("↓ {}", model::rate(r.rates.rx))));
            out
        }
        Chip::Weather => match &a.weather {
            Some(w) => vec![
                Row::Title("Weather".to_owned()),
                pair("Now", model::temperature(w.temp_c)),
                pair("Sky", w.condition.clone()),
            ],
            None => vec![Row::Title("Weather".to_owned())],
        },
        Chip::Notifications => vec![
            Row::Title("Notifications".to_owned()),
            pair("Unread", r.notifications.unwrap_or(0).to_string()),
        ],
    }
}

/// The card's width in DIPs.
#[must_use]
pub fn width(chip: Chip) -> f32 {
    match chip {
        Chip::Calendar => 300.0,
        Chip::Telemetry | Chip::Audio | Chip::Brightness => 260.0,
        _ => 230.0,
    }
}
