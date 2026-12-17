//! Local `jiff`-powered automation schedule solver, failure backoff policy, and lazy zero-idle
//! `flash-agent-sched` background worker.

pub mod cron;

use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use jiff::tz::TimeZone;

use crate::AgentError;
use crate::model::{MissPolicy, ScheduleKind};
use crate::schedule::cron::CronSchedule;

/// Minimum allowed recurring interval in seconds (5 minutes).
pub const MIN_INTERVAL_SECS: u64 = 300;
/// Maximum sleep slice for the lazy scheduler thread so laptop sleep/wake clock jumps are
/// detected within 60 seconds.
pub const MAX_SCHEDULER_SLEEP: Duration = Duration::from_secs(60);
/// Consecutive failure count at which an automation is automatically disabled.
pub const MAX_CONSECUTIVE_FAILURES: u32 = 5;

/// Computes the next strictly-future fire instant (Unix ms) after `now_ms`.
///
/// Validates schedule constraints (e.g. `Interval >= 300s`, valid `Daily` clock fields, valid
/// 5-field `Cron` expression and timezone).
pub fn compute_next_run_ms(
    schedule: &ScheduleKind,
    now_ms: i64,
) -> Result<Option<i64>, AgentError> {
    match schedule {
        ScheduleKind::OneShot { run_at_ms } => Ok((*run_at_ms > now_ms).then_some(*run_at_ms)),
        ScheduleKind::Interval { every_secs } => {
            if *every_secs < MIN_INTERVAL_SECS {
                return Err(AgentError::InvalidInput(format!(
                    "interval must be at least {MIN_INTERVAL_SECS} seconds"
                )));
            }
            let delta_ms = i64::try_from(every_secs.saturating_mul(1_000)).unwrap_or(i64::MAX);
            Ok(Some(now_ms.saturating_add(delta_ms)))
        }
        ScheduleKind::Daily { hour, minute, tz } => {
            if *hour > 23 || *minute > 59 {
                return Err(AgentError::InvalidInput(
                    "daily schedule hour must be 0..=23 and minute 0..=59".to_owned(),
                ));
            }
            let zone = resolve_timezone(tz)?;
            let expr = format!("{minute} {hour} * * *");
            let parsed = CronSchedule::parse(&expr)?;
            Ok(parsed.next_run_ms(now_ms, &zone))
        }
        ScheduleKind::Cron { expr, tz } => {
            let zone = resolve_timezone(tz)?;
            let parsed = CronSchedule::parse(expr)?;
            Ok(parsed.next_run_ms(now_ms, &zone))
        }
    }
}

/// Evaluates whether an overdue automation (`scheduled_at_ms <= now_ms`) should fire now and
/// returns `(should_fire_now, next_run_ms_after_now)`.
pub fn evaluate_due_schedule(
    schedule: &ScheduleKind,
    scheduled_at_ms: i64,
    now_ms: i64,
    miss_policy: MissPolicy,
    grace_window_ms: i64,
) -> Result<(bool, Option<i64>), AgentError> {
    if scheduled_at_ms > now_ms {
        return Ok((false, Some(scheduled_at_ms)));
    }
    let lag_ms = now_ms.saturating_sub(scheduled_at_ms);
    let should_fire = match miss_policy {
        MissPolicy::RunOnce => true,
        MissPolicy::Skip => lag_ms <= grace_window_ms.max(0),
    };
    let next_after = compute_next_run_ms(schedule, now_ms)?;
    Ok((should_fire, next_after))
}

/// Returns exponential failure backoff in milliseconds (`2m -> 10m -> 30m -> 30m`), or `None`
/// once `consecutive_failures >= MAX_CONSECUTIVE_FAILURES` (caller should auto-disable).
#[must_use]
pub const fn failure_backoff_ms(consecutive_failures: u32) -> Option<i64> {
    match consecutive_failures {
        0 => Some(0),
        1 => Some(2 * 60 * 1_000),
        2 => Some(10 * 60 * 1_000),
        3 | 4 => Some(30 * 60 * 1_000),
        _ => None,
    }
}

fn resolve_timezone(raw: &str) -> Result<TimeZone, AgentError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("local") {
        return Ok(TimeZone::system());
    }
    if trimmed.eq_ignore_ascii_case("utc") || trimmed == "Z" {
        return Ok(TimeZone::UTC);
    }
    TimeZone::get(trimmed)
        .map_err(|_| AgentError::InvalidInput(format!("unknown timezone '{trimmed}'")))
}

struct SchedulerState {
    enabled_count: usize,
    active_worker_id: Option<u64>,
    next_worker_id: u64,
    shutdown: bool,
    generation: u64,
}

/// Lazy singleton automation scheduler guaranteeing `0` background threads when no automations
/// are enabled and bounded shutdown cleanup.
pub struct AutomationScheduler {
    shared: Arc<(Mutex<SchedulerState>, Condvar)>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl Default for AutomationScheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl AutomationScheduler {
    /// Creates an idle scheduler with `0` spawned threads.
    #[must_use]
    pub fn new() -> Self {
        Self {
            shared: Arc::new((
                Mutex::new(SchedulerState {
                    enabled_count: 0,
                    active_worker_id: None,
                    next_worker_id: 1,
                    shutdown: false,
                    generation: 0,
                }),
                Condvar::new(),
            )),
            worker: Mutex::new(None),
        }
    }

    /// Updates the count of enabled automations.
    ///
    /// - When `enabled_count > 0`, lazily spawns `flash-agent-sched` if not running and wakes it.
    /// - When `enabled_count == 0`, wakes the worker so it exits cleanly (returning to 0 threads).
    ///
    /// `tick` returns `Option<Duration>` giving the desired delay until the next due automation
    /// (clamped to [`MAX_SCHEDULER_SLEEP`]); returning `None` exits the worker cleanly.
    pub fn sync_enabled<F>(&self, enabled_count: usize, tick: F)
    where
        F: Fn() -> Option<Duration> + Send + 'static,
    {
        let (lock, cv) = &*self.shared;
        let handle_to_join = {
            let mut worker_guard = self
                .worker
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut st = lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if st.shutdown {
                return;
            }
            st.enabled_count = enabled_count;
            st.generation = st.generation.wrapping_add(1);
            cv.notify_all();

            if st.enabled_count == 0 {
                // Retire the current worker id so it always exits even if another thread
                // immediately re-enables and spawns a newer worker.
                st.active_worker_id = None;
                worker_guard.take()
            } else if st.active_worker_id.is_none() {
                let old = worker_guard.take();
                let my_id = st.next_worker_id;
                st.next_worker_id = st.next_worker_id.wrapping_add(1);
                let shared = Arc::clone(&self.shared);
                if let Ok(spawned) = thread::Builder::new()
                    .name("flash-agent-sched".to_owned())
                    .spawn(move || scheduler_loop(&shared, my_id, tick))
                {
                    st.active_worker_id = Some(my_id);
                    *worker_guard = Some(spawned);
                }
                old
            } else {
                None
            }
        };
        if let Some(handle) = handle_to_join {
            let _ = handle.join();
        }
    }

    /// Wakes the worker thread (if running) so newly scheduled automations are re-evaluated.
    pub fn poke(&self) {
        let (lock, cv) = &*self.shared;
        let mut st = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        st.generation = st.generation.wrapping_add(1);
        cv.notify_all();
    }

    /// Returns `true` when the background scheduler thread is currently alive.
    #[must_use]
    pub fn is_running(&self) -> bool {
        let (lock, _) = &*self.shared;
        lock.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .active_worker_id
            .is_some()
    }

    /// Signals shutdown and joins the scheduler thread cleanly.
    pub fn shutdown(&self) {
        let (lock, cv) = &*self.shared;
        let handle = {
            let mut worker_guard = self
                .worker
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut st = lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            st.shutdown = true;
            st.enabled_count = 0;
            st.active_worker_id = None;
            cv.notify_all();
            worker_guard.take()
        };
        if let Some(h) = handle {
            let _ = h.join();
        }
    }
}

impl Drop for AutomationScheduler {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct WorkerRunningGuard<'a> {
    lock: &'a Mutex<SchedulerState>,
    my_id: u64,
}

impl Drop for WorkerRunningGuard<'_> {
    fn drop(&mut self) {
        let mut st = self
            .lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if st.active_worker_id == Some(self.my_id) {
            st.active_worker_id = None;
        }
    }
}

fn scheduler_loop<F>(shared: &(Mutex<SchedulerState>, Condvar), my_id: u64, tick: F)
where
    F: Fn() -> Option<Duration>,
{
    let (lock, cv) = shared;
    let _running_guard = WorkerRunningGuard { lock, my_id };
    let retire_if_mine = |st: &mut SchedulerState| {
        if st.active_worker_id == Some(my_id) {
            st.active_worker_id = None;
        }
    };
    loop {
        let seen_gen = {
            let mut st = lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if st.shutdown || st.enabled_count == 0 || st.active_worker_id != Some(my_id) {
                retire_if_mine(&mut st);
                return;
            }
            st.generation
        };

        let Some(wait_hint) = tick() else {
            let mut st = lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !st.shutdown
                && st.enabled_count > 0
                && st.active_worker_id == Some(my_id)
                && st.generation != seen_gen
            {
                continue;
            }
            retire_if_mine(&mut st);
            return;
        };
        let sleep_for = wait_hint.min(MAX_SCHEDULER_SLEEP);

        let mut st = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if st.shutdown || st.enabled_count == 0 || st.active_worker_id != Some(my_id) {
            retire_if_mine(&mut st);
            return;
        }
        if st.generation != seen_gen {
            continue;
        }
        let (next_st, _) = cv
            .wait_timeout(st, sleep_for)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        st = next_st;
        if st.shutdown || st.enabled_count == 0 || st.active_worker_id != Some(my_id) {
            retire_if_mine(&mut st);
            return;
        }
    }
}
