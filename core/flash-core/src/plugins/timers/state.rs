//! Shared state for timers, the pomodoro and keep awake.
//!
//! Timers and the pomodoro are stored in SQLite through the writer thread; keep awake lives in RAM
//! only so a crash or reboot never leaves the machine awake.

use std::sync::{Arc, Mutex};

use jiff::Timestamp;
use jiff::tz::TimeZone;

use flash_store::{TimerRow, WriteOp};

use crate::clock::{CoreClock, MS_PER_DAY};
use crate::error::Error;
use crate::plugins::timers::parse::{MAX_TIMER_MS, MIN_TIMER_MS, truncate_label};
use crate::writer::WriterHandle;

/// Most concurrent timers allowed: keeps the status menu readable.
pub const MAX_TIMERS: usize = 20;

/// Timer record kind: a countdown timer.
pub const TIMER_KIND_TIMER: u32 = 1;
/// Timer record kind: the pomodoro.
pub const TIMER_KIND_POMODORO: u32 = 2;
/// Timer record kind: keep awake.
pub const TIMER_KIND_KEEP_AWAKE: u32 = 3;

/// Timer state: actively counting down or holding keep awake.
pub const TIMER_STATE_RUNNING: u32 = 1;
/// Timer state: paused by the user.
pub const TIMER_STATE_PAUSED: u32 = 2;

/// Pomodoro phase: focus round.
pub const TIMER_PHASE_FOCUS: u32 = 1;
/// Pomodoro phase: short break.
pub const TIMER_PHASE_SHORT_BREAK: u32 = 2;
/// Pomodoro phase: long break.
pub const TIMER_PHASE_LONG_BREAK: u32 = 3;

/// Keep-awake flag: also prevent display idle sleep.
pub const TIMER_FLAG_KEEP_DISPLAY: u32 = 1;

/// Edit action: pause a running timer or pomodoro.
pub const TIMER_EDIT_PAUSE: u32 = 1;
/// Edit action: resume a paused timer or pomodoro.
pub const TIMER_EDIT_RESUME: u32 = 2;
/// Edit action: stop / cancel an item.
pub const TIMER_EDIT_STOP: u32 = 3;
/// Edit action: skip the pomodoro to its next phase.
pub const TIMER_EDIT_SKIP: u32 = 4;

/// Fixed id assigned to keep awake (RAM-only, never stored in SQLite).
pub const KEEP_AWAKE_ID: u64 = u64::MAX;

/// Snapshot of `[timers]` settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimerSettings {
    /// Focus round length in minutes (1..=180).
    pub pomodoro_focus_minutes: i64,
    /// Short break length in minutes (1..=60).
    pub pomodoro_short_break_minutes: i64,
    /// Long break length in minutes (1..=120).
    pub pomodoro_long_break_minutes: i64,
    /// Focus rounds before a long break (2..=12).
    pub pomodoro_rounds: i64,
    /// Whether keep awake also keeps the display on.
    pub keep_awake_display: bool,
}

impl Default for TimerSettings {
    fn default() -> Self {
        Self {
            pomodoro_focus_minutes: 25,
            pomodoro_short_break_minutes: 5,
            pomodoro_long_break_minutes: 15,
            pomodoro_rounds: 4,
            keep_awake_display: true,
        }
    }
}

/// One live item returned by [`TimerState::list`] and serialized into `FLASH_LIST_KIND_TIMERS`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimerListItem {
    /// Stable numeric id (`id` from SQLite for timers/pomodoro, [`KEEP_AWAKE_ID`] for keep awake).
    pub id: u64,
    /// End time in Unix ms, or 0 for until-stopped keep awake.
    pub ends_at_ms: i64,
    /// Remaining ms (0 for until-stopped keep awake).
    pub remaining_ms: i64,
    /// `TIMER_KIND_*`.
    pub kind: u32,
    /// `TIMER_STATE_*`.
    pub state: u32,
    /// `TIMER_PHASE_*` for pomodoro, 0 otherwise.
    pub phase: u32,
    /// 1-based focus round number for pomodoro, 0 otherwise.
    pub round: u32,
    /// `TIMER_FLAG_*`.
    pub flags: u32,
    /// Row / menu title.
    pub title: String,
    /// Row / menu subtitle (shared by scope rows and status menu).
    pub subtitle: String,
    /// Compact menu-bar / accessory text (`"24m"`, `"1h 5m"`, `"<1m"`, `"Paused"`).
    pub short_text: String,
    /// Icon key (`timers.timer`, `timers.focus`, `timers.break`, `timers.keep_awake`).
    pub icon_key: String,
    /// Notification title when this item ends (empty for keep awake).
    pub alert_title: String,
    /// Notification body when this item ends (empty for keep awake).
    pub alert_body: String,
    /// Primary action verb (`"Pause Timer"`, `"Resume Timer"`, `"Stop Keeping Awake"`, etc.).
    pub primary_verb: String,
    /// Stop / cancel verb (`"Cancel Timer"`, `"Stop Pomodoro"`, `"Stop Keeping Awake"`).
    pub stop_verb: String,
    /// Skip verb for pomodoro (`"Skip to Break"`, `"Skip to Focus"`), empty otherwise.
    pub skip_verb: String,
}

#[derive(Debug, Clone)]
struct StoredTimer {
    id: i64,
    label: String,
    started_at: i64,
    duration_ms: i64,
    paused_at: i64,
    paused_total_ms: i64,
}

impl StoredTimer {
    fn to_row(&self) -> TimerRow {
        TimerRow {
            id: self.id,
            kind: i64::from(TIMER_KIND_TIMER),
            label: self.label.clone(),
            started_at: self.started_at,
            duration_ms: self.duration_ms,
            paused_at: self.paused_at,
            paused_total_ms: self.paused_total_ms,
            focus_ms: 0,
            short_ms: 0,
            long_ms: 0,
            rounds: 0,
        }
    }

    fn ends_at_ms(&self, now_ms: i64) -> i64 {
        let base_end = self
            .started_at
            .saturating_add(self.duration_ms)
            .saturating_add(self.paused_total_ms);
        if self.paused_at > 0 {
            let rem = base_end.saturating_sub(self.paused_at).max(0);
            now_ms.saturating_add(rem)
        } else {
            base_end
        }
    }

    fn remaining_ms(&self, now_ms: i64) -> i64 {
        let base_end = self
            .started_at
            .saturating_add(self.duration_ms)
            .saturating_add(self.paused_total_ms);
        if self.paused_at > 0 {
            base_end.saturating_sub(self.paused_at).max(0)
        } else {
            base_end.saturating_sub(now_ms)
        }
    }

    fn is_expired(&self, now_ms: i64) -> bool {
        self.paused_at == 0 && self.remaining_ms(now_ms) <= 0
    }
}

#[derive(Debug, Clone)]
struct StoredPomodoro {
    id: i64,
    started_at: i64,
    paused_at: i64,
    paused_total_ms: i64,
    focus_ms: i64,
    short_ms: i64,
    long_ms: i64,
    rounds: i64,
}

/// Pure pomodoro phase state computed from elapsed time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PomodoroPhaseState {
    /// `TIMER_PHASE_FOCUS`, `TIMER_PHASE_SHORT_BREAK`, or `TIMER_PHASE_LONG_BREAK`.
    pub phase: u32,
    /// 1-based focus round index (1..=`rounds`).
    pub round: u32,
    /// Total focus rounds per cycle.
    pub rounds: u32,
    /// Length of the current phase in ms.
    pub phase_ms: i64,
    /// Remaining ms in the current phase.
    pub remaining_ms: i64,
    /// End time in Unix ms (if resumed now when paused).
    pub ends_at_ms: i64,
}

impl StoredPomodoro {
    fn to_row(&self) -> TimerRow {
        TimerRow {
            id: self.id,
            kind: i64::from(TIMER_KIND_POMODORO),
            label: String::new(),
            started_at: self.started_at,
            duration_ms: 0,
            paused_at: self.paused_at,
            paused_total_ms: self.paused_total_ms,
            focus_ms: self.focus_ms,
            short_ms: self.short_ms,
            long_ms: self.long_ms,
            rounds: self.rounds,
        }
    }

    fn phase_at(&self, now_ms: i64) -> PomodoroPhaseState {
        let ref_ms = if self.paused_at > 0 {
            self.paused_at
        } else {
            now_ms
        };
        let elapsed = ref_ms
            .saturating_sub(self.started_at)
            .saturating_sub(self.paused_total_ms)
            .max(0);
        let rounds = self.rounds.max(1);
        let focus = self.focus_ms.max(MIN_TIMER_MS);
        let short = self.short_ms.max(MIN_TIMER_MS);
        let long = self.long_ms.max(MIN_TIMER_MS);
        let cycle_ms = rounds
            .saturating_mul(focus)
            .saturating_add((rounds - 1).saturating_mul(short))
            .saturating_add(long)
            .max(1);
        let mut pos = elapsed % cycle_ms;
        for r in 1..=rounds {
            if pos < focus {
                let remaining = focus - pos;
                return PomodoroPhaseState {
                    phase: TIMER_PHASE_FOCUS,
                    round: u32::try_from(r).unwrap_or(1),
                    rounds: u32::try_from(rounds).unwrap_or(4),
                    phase_ms: focus,
                    remaining_ms: remaining,
                    ends_at_ms: now_ms.saturating_add(remaining),
                };
            }
            pos -= focus;
            let (brk_phase, brk_ms) = if r == rounds {
                (TIMER_PHASE_LONG_BREAK, long)
            } else {
                (TIMER_PHASE_SHORT_BREAK, short)
            };
            if pos < brk_ms {
                let remaining = brk_ms - pos;
                return PomodoroPhaseState {
                    phase: brk_phase,
                    round: u32::try_from(r).unwrap_or(1),
                    rounds: u32::try_from(rounds).unwrap_or(4),
                    phase_ms: brk_ms,
                    remaining_ms: remaining,
                    ends_at_ms: now_ms.saturating_add(remaining),
                };
            }
            pos -= brk_ms;
        }
        PomodoroPhaseState {
            phase: TIMER_PHASE_FOCUS,
            round: 1,
            rounds: u32::try_from(rounds).unwrap_or(4),
            phase_ms: focus,
            remaining_ms: focus,
            ends_at_ms: now_ms.saturating_add(focus),
        }
    }

    fn next_phase_alert(&self, current: PomodoroPhaseState) -> (String, String) {
        match current.phase {
            TIMER_PHASE_FOCUS => {
                if current.round >= current.rounds {
                    (
                        "Break time".to_owned(),
                        format!(
                            "Long break \u{00b7} {}",
                            format_duration_words(self.long_ms)
                        ),
                    )
                } else {
                    (
                        "Break time".to_owned(),
                        format!(
                            "Short break \u{00b7} {}",
                            format_duration_words(self.short_ms)
                        ),
                    )
                }
            }
            TIMER_PHASE_SHORT_BREAK => {
                let next_round = current.round + 1;
                (
                    "Focus time".to_owned(),
                    format!(
                        "Focus {next_round} of {} \u{00b7} {}",
                        current.rounds,
                        format_duration_words(self.focus_ms)
                    ),
                )
            }
            _ => (
                "Focus time".to_owned(),
                format!(
                    "Focus 1 of {} \u{00b7} {}",
                    current.rounds,
                    format_duration_words(self.focus_ms)
                ),
            ),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct KeepAwake {
    ends_at_ms: Option<i64>,
    keep_display: bool,
}

impl KeepAwake {
    fn is_expired(&self, now_ms: i64) -> bool {
        self.ends_at_ms.is_some_and(|end| end <= now_ms)
    }
}

#[derive(Debug, Default)]
struct Inner {
    timers: Vec<StoredTimer>,
    pomodoro: Option<StoredPomodoro>,
    keep_awake: Option<KeepAwake>,
    next_id: i64,
    settings: TimerSettings,
    /// Zone of the "Ends at" times; `None` means UTC.
    zone: Option<TimeZone>,
}

/// Summary of root-row state read on the keystroke path without mutating SQLite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RootSummary {
    /// Pomodoro state: `None` if stopped, `Some(true)` if paused, `Some(false)` if running.
    pub pomodoro_paused: Option<bool>,
    /// True while keep awake is active (and not yet expired).
    pub keep_awake_active: bool,
}

/// Shared state behind `TimersPlugin`, `TimerListPlugin`, `flash_timer_list` and `flash_timer_edit`.
pub struct TimerState {
    inner: Mutex<Inner>,
    clock: Arc<CoreClock>,
    writer: Mutex<Option<WriterHandle>>,
}

impl TimerState {
    /// Creates an empty timer state backed by `clock`.
    #[must_use]
    pub fn new(clock: Arc<CoreClock>) -> TimerState {
        TimerState {
            inner: Mutex::new(Inner {
                next_id: 1,
                ..Inner::default()
            }),
            clock,
            writer: Mutex::new(None),
        }
    }

    /// Attaches the store writer thread once started.
    pub(crate) fn attach_writer(&self, writer: WriterHandle) {
        *crate::sync::lock(&self.writer) = Some(writer);
    }

    /// Loads persisted timers and pomodoro at start-up, queuing deletes for already-ended timers.
    pub fn load(&self, rows: Vec<TimerRow>, next_id: i64) {
        let now = self.clock.now_ms();
        let mut expired_ids = Vec::new();
        {
            let mut inner = crate::sync::lock(&self.inner);
            inner.timers.clear();
            inner.pomodoro = None;
            inner.keep_awake = None;
            inner.next_id = next_id.max(1);
            for row in rows {
                if row.kind == i64::from(TIMER_KIND_TIMER) {
                    let t = StoredTimer {
                        id: row.id,
                        label: row.label,
                        started_at: row.started_at,
                        duration_ms: row.duration_ms,
                        paused_at: row.paused_at,
                        paused_total_ms: row.paused_total_ms,
                    };
                    if t.is_expired(now) {
                        expired_ids.push(t.id);
                    } else {
                        inner.timers.push(t);
                    }
                } else if row.kind == i64::from(TIMER_KIND_POMODORO) && inner.pomodoro.is_none() {
                    inner.pomodoro = Some(StoredPomodoro {
                        id: row.id,
                        started_at: row.started_at,
                        paused_at: row.paused_at,
                        paused_total_ms: row.paused_total_ms,
                        focus_ms: row.focus_ms,
                        short_ms: row.short_ms,
                        long_ms: row.long_ms,
                        rounds: row.rounds,
                    });
                }
            }
        }
        for id in expired_ids {
            self.write(WriteOp::TimerDelete { id });
        }
    }

    /// Updates `[timers]` settings; applies to future starts.
    pub fn set_settings(&self, settings: TimerSettings) {
        crate::sync::lock(&self.inner).settings = settings;
    }

    /// Sets the zone in which "Ends at" times are shown; `None` means UTC.
    pub(crate) fn set_time_zone(&self, zone: Option<TimeZone>) {
        crate::sync::lock(&self.inner).zone = zone;
    }

    /// Read-only summary for root rows (never writes to SQLite on the keystroke path).
    #[must_use]
    pub fn root_summary(&self) -> RootSummary {
        let now = self.clock.now_ms();
        let inner = crate::sync::lock(&self.inner);
        let pomodoro_paused = inner.pomodoro.as_ref().map(|p| p.paused_at > 0);
        let keep_awake_active = inner.keep_awake.is_some_and(|ka| !ka.is_expired(now));
        RootSummary {
            pomodoro_paused,
            keep_awake_active,
        }
    }

    /// Read-only snapshot of live items for the Timers scope (never writes to SQLite on keystrokes).
    #[must_use]
    pub fn snapshot_items(&self) -> Vec<TimerListItem> {
        let now = self.clock.now_ms();
        let inner = crate::sync::lock(&self.inner);
        build_items(&inner, now)
    }

    /// Live list for `flash_timer_list`: prunes ended timers and queues their SQLite deletes.
    #[must_use]
    pub fn list(&self) -> Vec<TimerListItem> {
        let now = self.clock.now_ms();
        let mut expired = Vec::new();
        let items = {
            let mut inner = crate::sync::lock(&self.inner);
            inner.timers.retain(|t| {
                if t.is_expired(now) {
                    expired.push(t.id);
                    false
                } else {
                    true
                }
            });
            if inner.keep_awake.is_some_and(|ka| ka.is_expired(now)) {
                inner.keep_awake = None;
            }
            build_items(&inner, now)
        };
        for id in expired {
            self.write(WriteOp::TimerDelete { id });
        }
        items
    }

    /// Starts a new timer; returns `InvalidArgument` if 20 timers are already running.
    pub fn start_timer(&self, duration_ms: i64, label: &str) -> Result<u64, Error> {
        if !(MIN_TIMER_MS..=MAX_TIMER_MS).contains(&duration_ms) {
            return Err(Error::InvalidArgument {
                what: "timer duration out of range",
            });
        }
        let now = self.clock.now_ms();
        let mut expired = Vec::new();
        let row = {
            let mut inner = crate::sync::lock(&self.inner);
            inner.timers.retain(|t| {
                if t.is_expired(now) {
                    expired.push(t.id);
                    false
                } else {
                    true
                }
            });
            if inner.timers.len() >= MAX_TIMERS {
                return Err(Error::InvalidArgument {
                    what: "20 timers are already running",
                });
            }
            let id = inner.next_id;
            inner.next_id = inner.next_id.saturating_add(1);
            let timer = StoredTimer {
                id,
                label: truncate_label(label.trim()).to_owned(),
                started_at: now,
                duration_ms,
                paused_at: 0,
                paused_total_ms: 0,
            };
            let row = timer.to_row();
            inner.timers.push(timer);
            row
        };
        for id in expired {
            self.write(WriteOp::TimerDelete { id });
        }
        let id = u64::try_from(row.id).unwrap_or(0);
        self.write(WriteOp::TimerPut(row));
        Ok(id)
    }

    /// Starts, pauses, or resumes the pomodoro (root `pomodoro` row and hotkey).
    pub fn toggle_pomodoro(&self) -> Result<(), Error> {
        let now = self.clock.now_ms();
        let row = {
            let mut inner = crate::sync::lock(&self.inner);
            if let Some(pomo) = inner.pomodoro.as_mut() {
                if pomo.paused_at > 0 {
                    pomo.paused_total_ms = pomo
                        .paused_total_ms
                        .saturating_add(now.saturating_sub(pomo.paused_at).max(0));
                    pomo.paused_at = 0;
                } else {
                    pomo.paused_at = now;
                }
                pomo.to_row()
            } else {
                let s = inner.settings;
                let id = inner.next_id;
                inner.next_id = inner.next_id.saturating_add(1);
                let pomo = StoredPomodoro {
                    id,
                    started_at: now,
                    paused_at: 0,
                    paused_total_ms: 0,
                    focus_ms: s.pomodoro_focus_minutes * 60_000,
                    short_ms: s.pomodoro_short_break_minutes * 60_000,
                    long_ms: s.pomodoro_long_break_minutes * 60_000,
                    rounds: s.pomodoro_rounds,
                };
                let row = pomo.to_row();
                inner.pomodoro = Some(pomo);
                row
            }
        };
        self.write(WriteOp::TimerPut(row));
        Ok(())
    }

    /// Stops the pomodoro if running or paused.
    pub fn stop_pomodoro(&self) -> Result<(), Error> {
        let removed_id = {
            let mut inner = crate::sync::lock(&self.inner);
            inner.pomodoro.take().map(|p| p.id)
        };
        let Some(id) = removed_id else {
            return Err(Error::NotFound {
                what: "no pomodoro is running",
            });
        };
        self.write(WriteOp::TimerDelete { id });
        Ok(())
    }

    /// Turns keep awake on (with optional duration) or off when already active.
    pub fn toggle_keep_awake(&self, duration_ms: Option<i64>) -> Result<(), Error> {
        if let Some(ms) = duration_ms
            && !(MIN_TIMER_MS..=MAX_TIMER_MS).contains(&ms)
        {
            return Err(Error::InvalidArgument {
                what: "keep awake duration out of range",
            });
        }
        let now = self.clock.now_ms();
        let mut inner = crate::sync::lock(&self.inner);
        if inner.keep_awake.is_some_and(|ka| ka.is_expired(now)) {
            inner.keep_awake = None;
        }
        if inner.keep_awake.is_some() {
            if duration_ms.is_some() {
                return Err(Error::InvalidArgument {
                    what: "keep awake is already on",
                });
            }
            inner.keep_awake = None;
            return Ok(());
        }
        let ends_at_ms = duration_ms.map(|ms| now.saturating_add(ms));
        inner.keep_awake = Some(KeepAwake {
            ends_at_ms,
            keep_display: inner.settings.keep_awake_display,
        });
        Ok(())
    }

    /// Stops keep awake if active.
    pub fn stop_keep_awake(&self) -> Result<(), Error> {
        let now = self.clock.now_ms();
        let mut inner = crate::sync::lock(&self.inner);
        if inner.keep_awake.is_some_and(|ka| ka.is_expired(now)) {
            inner.keep_awake = None;
        }
        if inner.keep_awake.take().is_none() {
            return Err(Error::NotFound {
                what: "keep awake is not running",
            });
        }
        Ok(())
    }

    /// Applies an edit (`PAUSE`, `RESUME`, `STOP`, `SKIP`) to `id`.
    pub fn edit(&self, id: u64, edit: u32) -> Result<(), Error> {
        if id == KEEP_AWAKE_ID {
            return match edit {
                TIMER_EDIT_STOP => self.stop_keep_awake(),
                TIMER_EDIT_PAUSE | TIMER_EDIT_RESUME | TIMER_EDIT_SKIP => {
                    Err(Error::InvalidArgument {
                        what: "keep awake can only be stopped",
                    })
                }
                _ => Err(Error::InvalidArgument {
                    what: "unknown timer edit",
                }),
            };
        }
        let now = self.clock.now_ms();
        let row_id = i64::try_from(id).map_err(|_| Error::NotFound {
            what: "timer not found",
        })?;
        let op = {
            let mut inner = crate::sync::lock(&self.inner);
            if let Some(pomo) = inner.pomodoro.as_mut()
                && pomo.id == row_id
            {
                match edit {
                    TIMER_EDIT_PAUSE => {
                        if pomo.paused_at == 0 {
                            pomo.paused_at = now;
                        }
                        WriteOp::TimerPut(pomo.to_row())
                    }
                    TIMER_EDIT_RESUME => {
                        if pomo.paused_at > 0 {
                            pomo.paused_total_ms = pomo
                                .paused_total_ms
                                .saturating_add(now.saturating_sub(pomo.paused_at).max(0));
                            pomo.paused_at = 0;
                        }
                        WriteOp::TimerPut(pomo.to_row())
                    }
                    TIMER_EDIT_STOP => {
                        inner.pomodoro = None;
                        WriteOp::TimerDelete { id: row_id }
                    }
                    TIMER_EDIT_SKIP => {
                        let phase = pomo.phase_at(now);
                        pomo.started_at = pomo.started_at.saturating_sub(phase.remaining_ms);
                        WriteOp::TimerPut(pomo.to_row())
                    }
                    _ => {
                        return Err(Error::InvalidArgument {
                            what: "unknown timer edit",
                        });
                    }
                }
            } else if let Some(pos) = inner.timers.iter().position(|t| t.id == row_id) {
                match edit {
                    TIMER_EDIT_PAUSE => {
                        let t = &mut inner.timers[pos];
                        if t.is_expired(now) {
                            return Err(Error::NotFound {
                                what: "timer has already ended",
                            });
                        }
                        if t.paused_at == 0 {
                            t.paused_at = now;
                        }
                        WriteOp::TimerPut(t.to_row())
                    }
                    TIMER_EDIT_RESUME => {
                        let t = &mut inner.timers[pos];
                        if t.paused_at > 0 {
                            t.paused_total_ms = t
                                .paused_total_ms
                                .saturating_add(now.saturating_sub(t.paused_at).max(0));
                            t.paused_at = 0;
                        }
                        WriteOp::TimerPut(t.to_row())
                    }
                    TIMER_EDIT_STOP => {
                        inner.timers.remove(pos);
                        WriteOp::TimerDelete { id: row_id }
                    }
                    TIMER_EDIT_SKIP => {
                        return Err(Error::InvalidArgument {
                            what: "only the pomodoro can be skipped",
                        });
                    }
                    _ => {
                        return Err(Error::InvalidArgument {
                            what: "unknown timer edit",
                        });
                    }
                }
            } else {
                return Err(Error::NotFound {
                    what: "timer not found",
                });
            }
        };
        self.write(op);
        Ok(())
    }

    fn write(&self, op: WriteOp) {
        if let Some(writer) = crate::sync::lock(&self.writer).as_ref() {
            writer.send(op);
        }
    }
}

fn build_items(inner: &Inner, now_ms: i64) -> Vec<TimerListItem> {
    let zone = inner.zone.as_ref();
    let mut items = Vec::with_capacity(inner.timers.len() + 2);
    for t in &inner.timers {
        if !t.is_expired(now_ms) {
            items.push(build_countdown_item(t, now_ms, zone));
        }
    }
    if let Some(pomo) = &inner.pomodoro {
        items.push(build_pomodoro_item(pomo, now_ms, zone));
    }
    if let Some(ka) = inner.keep_awake
        && !ka.is_expired(now_ms)
    {
        items.push(build_keep_awake_item(ka, now_ms, zone));
    }

    // End order: soonest running/timed end first; untimed keep awake (ends_at_ms == 0) last.
    items.sort_by(|a, b| {
        let a_key = if a.ends_at_ms == 0 {
            i64::MAX
        } else {
            a.ends_at_ms
        };
        let b_key = if b.ends_at_ms == 0 {
            i64::MAX
        } else {
            b.ends_at_ms
        };
        a_key.cmp(&b_key).then_with(|| a.id.cmp(&b.id))
    });
    items
}

fn build_countdown_item(t: &StoredTimer, now_ms: i64, zone: Option<&TimeZone>) -> TimerListItem {
    let paused = t.paused_at > 0;
    let rem = t.remaining_ms(now_ms).max(0);
    let ends_at_ms = t.ends_at_ms(now_ms);
    let dur_words = format_duration_words(t.duration_ms);
    let title = if t.label.is_empty() {
        format!("{dur_words} timer")
    } else {
        t.label.clone()
    };
    let alert_body = if t.label.is_empty() {
        dur_words
    } else {
        format!("{} \u{00b7} {dur_words}", t.label)
    };
    TimerListItem {
        id: u64::try_from(t.id).unwrap_or(0),
        ends_at_ms,
        remaining_ms: rem,
        kind: TIMER_KIND_TIMER,
        state: if paused {
            TIMER_STATE_PAUSED
        } else {
            TIMER_STATE_RUNNING
        },
        phase: 0,
        round: 0,
        flags: 0,
        title,
        subtitle: format_subtitle(paused, Some(ends_at_ms), rem, zone),
        short_text: format_short_text(paused, Some(rem)),
        icon_key: "timers.timer".to_owned(),
        alert_title: "Timer done".to_owned(),
        alert_body,
        primary_verb: if paused {
            "Resume Timer".to_owned()
        } else {
            "Pause Timer".to_owned()
        },
        stop_verb: "Cancel Timer".to_owned(),
        skip_verb: String::new(),
    }
}

fn build_pomodoro_item(
    pomo: &StoredPomodoro,
    now_ms: i64,
    zone: Option<&TimeZone>,
) -> TimerListItem {
    let paused = pomo.paused_at > 0;
    let phase = pomo.phase_at(now_ms);
    let (title, icon_key, skip_verb) = match phase.phase {
        TIMER_PHASE_FOCUS => (
            format!("Focus {} of {}", phase.round, phase.rounds),
            "timers.focus",
            "Skip to Break",
        ),
        TIMER_PHASE_SHORT_BREAK => ("Short Break".to_owned(), "timers.break", "Skip to Focus"),
        _ => ("Long Break".to_owned(), "timers.break", "Skip to Focus"),
    };
    let (alert_title, alert_body) = pomo.next_phase_alert(phase);
    TimerListItem {
        id: u64::try_from(pomo.id).unwrap_or(0),
        ends_at_ms: phase.ends_at_ms,
        remaining_ms: phase.remaining_ms,
        kind: TIMER_KIND_POMODORO,
        state: if paused {
            TIMER_STATE_PAUSED
        } else {
            TIMER_STATE_RUNNING
        },
        phase: phase.phase,
        round: phase.round,
        flags: 0,
        title,
        subtitle: format_subtitle(paused, Some(phase.ends_at_ms), phase.remaining_ms, zone),
        short_text: format_short_text(paused, Some(phase.remaining_ms)),
        icon_key: icon_key.to_owned(),
        alert_title,
        alert_body,
        primary_verb: if paused {
            "Resume Pomodoro".to_owned()
        } else {
            "Pause Pomodoro".to_owned()
        },
        stop_verb: "Stop Pomodoro".to_owned(),
        skip_verb: skip_verb.to_owned(),
    }
}

fn build_keep_awake_item(ka: KeepAwake, now_ms: i64, zone: Option<&TimeZone>) -> TimerListItem {
    let rem = ka.ends_at_ms.map(|end| end.saturating_sub(now_ms).max(0));
    TimerListItem {
        id: KEEP_AWAKE_ID,
        ends_at_ms: ka.ends_at_ms.unwrap_or(0),
        remaining_ms: rem.unwrap_or(0),
        kind: TIMER_KIND_KEEP_AWAKE,
        state: TIMER_STATE_RUNNING,
        phase: 0,
        round: 0,
        flags: if ka.keep_display {
            TIMER_FLAG_KEEP_DISPLAY
        } else {
            0
        },
        title: "Keeping awake".to_owned(),
        subtitle: format_subtitle(false, ka.ends_at_ms, rem.unwrap_or(0), zone),
        short_text: format_short_text(false, rem),
        icon_key: "timers.keep_awake".to_owned(),
        alert_title: String::new(),
        alert_body: String::new(),
        primary_verb: "Stop Keeping Awake".to_owned(),
        stop_verb: "Stop Keeping Awake".to_owned(),
        skip_verb: String::new(),
    }
}

/// Shared subtitle formatter used by both the Timers scope rows and `flash_timer_list`.
///
/// The end is shown as wall clock time in `zone`, or in UTC when the zone is not known.
#[must_use]
pub fn format_subtitle(
    paused: bool,
    ends_at_ms: Option<i64>,
    remaining_ms: i64,
    zone: Option<&TimeZone>,
) -> String {
    if paused {
        let mins = ((remaining_ms + 59_999) / 60_000).max(1);
        return format!("Paused, {mins} min left");
    }
    match ends_at_ms {
        Some(end) if end > 0 => {
            let offset_ms = zone
                .zip(Timestamp::from_millisecond(end).ok())
                .map_or(0, |(tz, ts)| i64::from(tz.to_offset(ts).seconds()) * 1_000);
            let day_ms = (end + offset_ms).rem_euclid(MS_PER_DAY);
            let total_minutes = day_ms / 60_000;
            let hour = total_minutes / 60;
            let minute = total_minutes % 60;
            format!("Ends at {hour:02}:{minute:02}")
        }
        _ => "Until stopped".to_owned(),
    }
}

/// Compact countdown text (`"24m"`, `"1h 5m"`, `"<1m"`, `"Paused"`, `"Awake"`).
#[must_use]
pub fn format_short_text(paused: bool, remaining_ms: Option<i64>) -> String {
    if paused {
        return "Paused".to_owned();
    }
    let Some(rem) = remaining_ms else {
        return "Awake".to_owned();
    };
    if rem < 60_000 {
        return "<1m".to_owned();
    }
    let total_mins = (rem + 59_999) / 60_000;
    let hours = total_mins / 60;
    let mins = total_mins % 60;
    if hours > 0 && mins > 0 {
        format!("{hours}h {mins}m")
    } else if hours > 0 {
        format!("{hours}h")
    } else {
        format!("{mins}m")
    }
}

/// Human-readable duration words (`"10 min"`, `"2 h"`, `"1 h 30 min"`, `"45 s"`).
#[must_use]
pub fn format_duration_words(duration_ms: i64) -> String {
    let total_secs = (duration_ms.max(0) + 500) / 1_000;
    let hours = total_secs / 3_600;
    let mins = (total_secs % 3_600) / 60;
    let secs = total_secs % 60;
    if hours > 0 && mins > 0 {
        format!("{hours} h {mins} min")
    } else if hours > 0 {
        format!("{hours} h")
    } else if mins > 0 && secs > 0 {
        format!("{mins} min {secs} s")
    } else if mins > 0 {
        format!("{mins} min")
    } else {
        format!("{secs} s")
    }
}
