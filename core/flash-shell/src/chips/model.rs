//! The top bar's chips: which exist, their order and overflow priority, and how each turns a
//! reading into text. Pure, tested on every OS.

/// One chip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Chip {
    /// Temperature and condition, when Flash provides them.
    Weather,
    /// The next calendar event.
    Calendar,
    /// CPU, memory and GPU load.
    Telemetry,
    /// Wi-Fi or Ethernet and the live throughput.
    Network,
    /// Monitor brightness.
    Brightness,
    /// The lowest charge of the connected wireless devices.
    Wireless,
    /// The keep awake switch.
    KeepAwake,
    /// The floating timer: its countdown while one runs, quick presets otherwise.
    Timer,
    /// Opens Flash AI.
    Ai,
    /// System tray icons popover.
    Tray,
    /// Master volume and mute.
    Audio,
    /// Battery level and charging.
    Battery,
    /// The unread notification count.
    Notifications,
    /// Dots while the microphone or the camera is in use.
    Privacy,
    /// Date and time.
    Clock,
}

impl Chip {
    /// Every chip in bar order, left to right.
    pub const ORDER: [Self; 15] = [
        Self::Weather,
        Self::Calendar,
        Self::Telemetry,
        Self::Network,
        Self::Brightness,
        Self::Wireless,
        Self::KeepAwake,
        Self::Timer,
        Self::Ai,
        Self::Tray,
        Self::Audio,
        Self::Battery,
        Self::Notifications,
        Self::Privacy,
        Self::Clock,
    ];

    /// The settings key.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Weather => "weather",
            Self::Calendar => "calendar",
            Self::Telemetry => "telemetry",
            Self::Network => "network",
            Self::Brightness => "brightness",
            Self::Wireless => "wireless_battery",
            Self::KeepAwake => "keep_awake",
            Self::Timer => "timer",
            Self::Ai => "ai",
            Self::Tray => "tray",
            Self::Audio => "audio",
            Self::Battery => "battery",
            Self::Notifications => "notifications",
            Self::Privacy => "privacy",
            Self::Clock => "clock",
        }
    }

    /// Whether a new bar shows it: system tray, volume, battery (hidden without one) and the
    /// clock, so the bar starts calm; every other chip is switched on in settings.
    #[must_use]
    pub fn on_by_default(self) -> bool {
        matches!(self, Self::Tray | Self::Audio | Self::Battery | Self::Clock)
    }

    /// Whether a click flips it instead of opening its card.
    #[must_use]
    pub fn is_switch(self) -> bool {
        self == Self::KeepAwake
    }

    /// Which goes first when the bar runs out of room: lower goes earlier.
    #[must_use]
    pub fn keep(self) -> u8 {
        match self {
            Self::Weather => 0,
            Self::Ai => 1,
            Self::Notifications => 2,
            Self::Telemetry => 3,
            Self::Network => 4,
            Self::Calendar => 5,
            Self::Wireless => 6,
            Self::KeepAwake => 7,
            Self::Timer => 8,
            Self::Brightness => 9,
            Self::Battery => 10,
            Self::Audio => 11,
            Self::Tray => 12,
            Self::Privacy => 13,
            Self::Clock => 14,
        }
    }

    /// The short description shown in its tooltip.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Weather => "Weather",
            Self::Calendar => "Calendar",
            Self::Telemetry => "System load",
            Self::Network => "Network",
            Self::Brightness => "Brightness",
            Self::Wireless => "Wireless devices",
            Self::KeepAwake => "Keep awake",
            Self::Timer => "Timer",
            Self::Ai => "Flash AI",
            Self::Tray => "System tray",
            Self::Audio => "Volume",
            Self::Battery => "Battery",
            Self::Notifications => "Notifications",
            Self::Privacy => "Microphone or camera in use",
            Self::Clock => "Date and time",
        }
    }
}

const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `HH:MM`, 24-hour.
#[must_use]
pub fn clock(hour: u16, minute: u16) -> String {
    format!("{:02}:{:02}", hour.min(23), minute.min(59))
}

/// `Tue 15 Dec` from a 0-based weekday (Sunday 0), a day and a 1-based month.
#[must_use]
pub fn date(weekday: u16, day: u16, month: u16) -> String {
    let wd = DAYS.get(usize::from(weekday)).copied().unwrap_or("");
    let mo = MONTHS
        .get(usize::from(month.saturating_sub(1)))
        .copied()
        .unwrap_or("");
    format!("{wd} {day} {mo}")
}

/// A whole percentage of a 0..1 fraction.
#[must_use]
pub fn percent(fraction: f32) -> String {
    format!("{}%", whole(fraction * 100.0))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0..=100 first"
)]
fn whole(v: f32) -> u32 {
    if v.is_finite() {
        v.round().clamp(0.0, 100.0) as u32
    } else {
        0
    }
}

/// A throughput: `0 KB/s`, `820 KB/s`, `1.2 MB/s`, `48 MB/s`.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "a rate shown with two significant digits"
)]
pub fn rate(bytes_per_second: u64) -> String {
    let kb = bytes_per_second as f64 / 1000.0;
    if kb < 1000.0 {
        format!("{kb:.0} KB/s")
    } else if kb < 10_000.0 {
        format!("{:.1} MB/s", kb / 1000.0)
    } else {
        format!("{:.0} MB/s", kb / 1000.0)
    }
}

/// `2 h 05 m` or `35 m` from whole minutes.
#[must_use]
pub fn duration(minutes: u32) -> String {
    if minutes >= 60 {
        format!("{} h {:02} m", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} m")
    }
}

/// How far an event is from now: `now`, `in 12 m`, `in 1 h 05 m`, or `ended`.
#[must_use]
pub fn until(starts_ms: i64, ends_ms: i64, now_ms: i64) -> String {
    if starts_ms > now_ms {
        let minutes = u32::try_from((starts_ms - now_ms + 59_999) / 60_000).unwrap_or(u32::MAX);
        format!("in {}", duration(minutes))
    } else if ends_ms == 0 || ends_ms > now_ms {
        "now".to_owned()
    } else {
        "ended".to_owned()
    }
}

/// A temperature: `12°`.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "a temperature is clamped to -100..100 when read"
)]
pub fn temperature(celsius: f32) -> String {
    format!("{}°", celsius.round() as i32)
}

/// The weather chip's text: `14° Istanbul`, or the temperature alone without a city.
#[must_use]
pub fn weather(celsius: f32, city: &str) -> String {
    let t = temperature(celsius);
    let city = city.trim();
    if city.is_empty() {
        t
    } else {
        format!("{t} {city}")
    }
}

/// Gigabytes with one decimal: `15.6 GB`.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "a memory size shown with one decimal"
)]
pub fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1_073_741_824.0)
}

/// An uptime: `3 d 4 h`, `4 h 05 m` or `35 m`.
#[must_use]
pub fn uptime(seconds: u64) -> String {
    let minutes = seconds / 60;
    let (d, h, m) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    if d > 0 {
        format!("{d} d {h} h")
    } else if h > 0 {
        format!("{h} h {m:02} m")
    } else {
        format!("{m} m")
    }
}

/// The countdown text of a timer: `MM:SS`, with hours in front past the hour.
#[must_use]
pub fn countdown(ms: u64) -> String {
    let seconds = ms / 1000;
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// The volume (or brightness) after a wheel turn of `delta` (120 per notch): two points a notch,
/// on the two-point grid, kept inside 0..1.
#[must_use]
pub fn wheel(current: f32, delta: i16) -> f32 {
    let notches = f32::from(delta) / 120.0;
    ((current + notches * 0.02) * 50.0).round().clamp(0.0, 50.0) / 50.0
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
