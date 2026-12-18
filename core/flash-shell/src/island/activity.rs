//! What Flash.exe streams in `activity`: dictation, the floating timer, the followed track, the next
//! calendar event and the weather. Each top-level key replaces its part when present (`null`
//! clears it) and leaves it alone when absent, so a dictation level can travel on its own.
//!
//! Shape: `{"dictation": {"phase": "listening"|"transcribing", "level"}, "timer": {"running",
//! "shown_ms", "total_ms", "mode": "focus"|"break"|"timer"|"stopwatch"}, "media": {"title", "artist", "app",
//! "playing", "art", "lyric"}, "calendar": {"title", "starts_ms", "ends_ms"}, "weather":
//! {"temp_c", "condition", "city", "high_c", "low_c"}}`. The text is shown, never logged.

use serde_json::Value;

use crate::dock::config::{flag, text};

/// Where dictation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// The microphone is open.
    Listening,
    /// The recording is being turned into text.
    Transcribing,
}

/// Dictation as the island shows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dictation {
    /// Its phase.
    pub phase: Phase,
    /// The live input level, 0..1.
    pub level: f32,
}

/// What kind of countdown runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerMode {
    /// A focus session.
    Focus,
    /// A break.
    Break,
    /// A plain countdown.
    Timer,
    /// A stopwatch counting up.
    Stopwatch,
}

impl TimerMode {
    /// The word shown beside the clock.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Focus => "Focus",
            Self::Break => "Break",
            Self::Timer => "Timer",
            Self::Stopwatch => "Stopwatch",
        }
    }
}

/// The floating timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timer {
    /// Whether it counts now (false while paused).
    pub running: bool,
    /// What it showed when the snapshot was taken, in milliseconds.
    pub shown_ms: u64,
    /// Its kind.
    pub mode: TimerMode,
    /// A countdown's whole length in milliseconds, when the host sends it (for the progress ring).
    pub total_ms: Option<u64>,
}

impl Timer {
    /// What it shows `elapsed_ms` after the snapshot arrived: a countdown runs down to zero, a
    /// stopwatch counts up, a paused timer stands still.
    #[must_use]
    pub fn shown_after(&self, elapsed_ms: u64) -> u64 {
        if !self.running {
            return self.shown_ms;
        }
        match self.mode {
            TimerMode::Stopwatch => self.shown_ms.saturating_add(elapsed_ms),
            _ => self.shown_ms.saturating_sub(elapsed_ms),
        }
    }
}

/// The followed track.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Media {
    /// The title.
    pub title: String,
    /// The artist.
    pub artist: String,
    /// The player's name.
    pub app: String,
    /// Whether it plays now.
    pub playing: bool,
    /// The cover image file Flash.exe wrote, if any.
    pub art: Option<String>,
    /// The synced lyric line playing now, if any.
    pub lyric: Option<String>,
}

/// The next calendar event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// Its title.
    pub title: String,
    /// When it starts, in Unix milliseconds.
    pub starts_ms: i64,
    /// When it ends, in Unix milliseconds (0: unknown).
    pub ends_ms: i64,
}

/// The weather Flash.exe provides.
#[derive(Debug, Clone, PartialEq)]
pub struct Weather {
    /// The temperature in degrees Celsius.
    pub temp_c: f32,
    /// A short condition word ("cloudy", "rain", ...).
    pub condition: String,
    /// The place the reading is for (empty when the host sends none).
    pub city: String,
    /// Today's high and low in degrees Celsius, when the host sends them.
    pub range: Option<(f32, f32)>,
}

/// Flash Sparks agent ambient presence shown in the island.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SparksActivity {
    /// Attention tier (`"needs_approval"`, `"failed_unread"`, `"running"`, `"completed_unread"`).
    pub attention: String,
    /// Path-free, secret-free pill label (already prefixed with remote machine label if remote).
    pub label: String,
    /// Pending approval identifier when quick Allow/Deny buttons should appear.
    pub approval_id: Option<String>,
    /// Short tool name for the pending approval, if any.
    pub tool_name: Option<String>,
    /// Remote machine display label when the attention item originates from a paired peer.
    pub remote_label: Option<String>,
    /// Primary thread identifier to focus when clicking Open.
    pub thread_id: Option<String>,
}

impl SparksActivity {
    /// Whether this Sparks activity is awaiting an approval decision.
    #[must_use]
    pub fn needs_approval(&self) -> bool {
        self.attention == "needs_approval" && self.approval_id.is_some()
    }
}

/// What the island can show, in rising priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Live {
    /// Nothing runs.
    #[default]
    Idle,
    /// A track plays.
    Media,
    /// A timer counts.
    Timer,
    /// Flash Sparks has an active run, unread completion, or pending approval.
    Sparks,
    /// Dictation listens or transcribes.
    Dictation,
}

/// The latest activity snapshot.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Activity {
    /// Dictation, while it runs.
    pub dictation: Option<Dictation>,
    /// The timer, while one is active.
    pub timer: Option<Timer>,
    /// The track, while a player has one.
    pub media: Option<Media>,
    /// The next calendar event.
    pub calendar: Option<Event>,
    /// The weather.
    pub weather: Option<Weather>,
    /// Flash Sparks ambient presence, while agents need attention.
    pub sparks: Option<SparksActivity>,
}

impl Activity {
    /// Applies one `activity` payload on top of what is known.
    pub fn merge(&mut self, v: &Value) {
        if let Some(d) = v.get("dictation") {
            self.dictation = read_dictation(d);
        }
        if let Some(t) = v.get("timer") {
            self.timer = read_timer(t);
        }
        if let Some(m) = v.get("media") {
            self.media = read_media(m);
        }
        if let Some(c) = v.get("calendar") {
            self.calendar = read_event(c);
        }
        if let Some(w) = v.get("weather") {
            self.weather = read_weather(w);
        }
        if let Some(s) = v.get("sparks") {
            self.sparks = read_sparks(s);
        }
    }

    /// The activity with the highest priority: dictation, then Sparks, then a timer, then a playing track.
    #[must_use]
    pub fn live(&self) -> Live {
        if self.dictation.is_some() {
            Live::Dictation
        } else if self.sparks.is_some() {
            Live::Sparks
        } else if self.timer.is_some() {
            Live::Timer
        } else if self.media.as_ref().is_some_and(|m| m.playing) {
            Live::Media
        } else {
            Live::Idle
        }
    }
}

fn unit(v: &Value, name: &str) -> Option<f64> {
    v.get(name)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "levels are 0..1 and drawn in f32"
)]
fn read_dictation(v: &Value) -> Option<Dictation> {
    let phase = match text(v, "phase")? {
        "listening" => Phase::Listening,
        "transcribing" => Phase::Transcribing,
        _ => return None,
    };
    let level = unit(v, "level").unwrap_or(0.0).clamp(0.0, 1.0) as f32;
    Some(Dictation { phase, level })
}

fn read_timer(v: &Value) -> Option<Timer> {
    let shown_ms = v.get("shown_ms").and_then(Value::as_u64)?;
    let mode = match text(v, "mode") {
        Some("focus") => TimerMode::Focus,
        Some("break") => TimerMode::Break,
        Some("stopwatch") => TimerMode::Stopwatch,
        _ => TimerMode::Timer,
    };
    Some(Timer {
        running: flag(v, "running").unwrap_or(false),
        shown_ms,
        mode,
        total_ms: v.get("total_ms").and_then(Value::as_u64).filter(|t| *t > 0),
    })
}

fn owned(v: &Value, name: &str) -> Option<String> {
    text(v, name)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(200).collect())
}

fn read_media(v: &Value) -> Option<Media> {
    if !v.is_object() {
        return None;
    }
    Some(Media {
        title: owned(v, "title").unwrap_or_default(),
        artist: owned(v, "artist").unwrap_or_default(),
        app: owned(v, "app").unwrap_or_default(),
        playing: flag(v, "playing").unwrap_or(false),
        art: owned(v, "art"),
        lyric: owned(v, "lyric"),
    })
}

fn read_event(v: &Value) -> Option<Event> {
    Some(Event {
        title: owned(v, "title")?,
        starts_ms: v.get("starts_ms").and_then(Value::as_i64)?,
        ends_ms: v.get("ends_ms").and_then(Value::as_i64).unwrap_or(0),
    })
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a temperature is drawn in f32"
)]
fn read_weather(v: &Value) -> Option<Weather> {
    Some(Weather {
        temp_c: unit(v, "temp_c")?.clamp(-100.0, 100.0) as f32,
        condition: owned(v, "condition").unwrap_or_default(),
        city: owned(v, "city").unwrap_or_default(),
        range: unit(v, "high_c")
            .zip(unit(v, "low_c"))
            .map(|(h, l)| (h.clamp(-100.0, 100.0) as f32, l.clamp(-100.0, 100.0) as f32)),
    })
}

fn read_sparks(v: &Value) -> Option<SparksActivity> {
    if !v.is_object() {
        return None;
    }
    let attention = owned(v, "attention")?;
    if attention == "idle" {
        return None;
    }
    let label = owned(v, "label")?;
    Some(SparksActivity {
        attention,
        label,
        approval_id: owned(v, "approval_id"),
        tool_name: owned(v, "tool_name"),
        remote_label: owned(v, "remote_label"),
        thread_id: owned(v, "thread_id"),
    })
}

#[cfg(test)]
#[path = "activity_tests.rs"]
mod tests;
