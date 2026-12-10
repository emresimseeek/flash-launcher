//! Pure scheduling function for periodic store safety checks, launch delay, jitter, and backoff.

use crate::store::state::StoreState;

/// Delay after `Core::new` before the launch check runs, so startup never competes with first show.
pub const STORE_LAUNCH_DELAY_S: i64 = 60;
/// Minimum age of the last good check before a launch triggers another check (30 minutes).
pub const STORE_LAUNCH_MIN_GAP_S: i64 = 30 * 60;
/// Normal interval between background store checks while store plugins are installed (4 hours).
pub const STORE_CHECK_EVERY_S: i64 = 4 * 3600;
/// Maximum symmetric jitter percentage applied to `STORE_CHECK_EVERY_S` (±10%).
pub const STORE_CHECK_JITTER_PCT: i64 = 10;
/// Maximum wait slice before re-reading the wall clock so checks overdue after sleep run promptly.
pub const STORE_WALL_RECHECK_S: i64 = 30 * 60;
/// First retry delay after a failed check (15 minutes), doubling up to `STORE_CHECK_EVERY_S`.
pub const STORE_RETRY_FIRST_S: i64 = 15 * 60;
/// Age without a successful check before showing the staleness notice (30 days).
pub const STORE_STALE_DAYS_S: i64 = 30 * 86_400;
/// Age before opening the Store scope triggers a fresh browse check (1 hour).
pub const STORE_BROWSE_REFRESH_S: i64 = 3600;

/// What the store worker should do next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleAction {
    /// No store plugins are installed; worker should exit when its queue is empty.
    Idle,
    /// A check is due right now.
    CheckNow,
    /// Wait until `wait_until_s` (Unix seconds, capped to `STORE_WALL_RECHECK_S` from `now_s`).
    WaitUntil(i64),
}

/// Computes the next check decision from `state` at Unix seconds `now_s`.
///
/// `jitter_unit` is a caller-supplied value in `-100..=100` representing `-10%..=+10%` jitter.
#[must_use]
pub fn next_check(
    state: &StoreState,
    now_s: i64,
    started_at_s: i64,
    has_store_plugins: bool,
    jitter_unit: i64,
) -> ScheduleAction {
    if !has_store_plugins {
        return ScheduleAction::Idle;
    }

    let due_at_s = if state.fetch_failures > 0 {
        let shift = state.fetch_failures.saturating_sub(1).min(5);
        let backoff = STORE_RETRY_FIRST_S
            .saturating_mul(1_i64 << shift)
            .min(STORE_CHECK_EVERY_S);
        let base = if state.last_attempt_at_s > 0 {
            state.last_attempt_at_s
        } else {
            started_at_s
        };
        base.saturating_add(backoff)
    } else if state.checked_at_s <= 0 {
        started_at_s.saturating_add(STORE_LAUNCH_DELAY_S)
    } else {
        let age_at_start = started_at_s.saturating_sub(state.checked_at_s);
        if age_at_start >= STORE_LAUNCH_MIN_GAP_S {
            started_at_s.saturating_add(STORE_LAUNCH_DELAY_S)
        } else {
            let clamped = jitter_unit.clamp(-100, 100);
            let jitter_s = (STORE_CHECK_EVERY_S * STORE_CHECK_JITTER_PCT * clamped) / 10_000;
            state
                .checked_at_s
                .saturating_add(STORE_CHECK_EVERY_S)
                .saturating_add(jitter_s)
        }
    };

    if now_s >= due_at_s {
        ScheduleAction::CheckNow
    } else {
        let capped = due_at_s.min(now_s.saturating_add(STORE_WALL_RECHECK_S));
        ScheduleAction::WaitUntil(capped)
    }
}

/// Returns true when `state` has gone at least `STORE_STALE_DAYS_S` without a successful check.
#[must_use]
pub fn is_check_stale(state: &StoreState, now_s: i64, has_store_plugins: bool) -> bool {
    if !has_store_plugins || state.checked_at_s <= 0 {
        return false;
    }
    now_s.saturating_sub(state.checked_at_s) >= STORE_STALE_DAYS_S
}

/// Returns true when entering the Store scope should trigger a refresh fetch.
#[must_use]
pub fn needs_browse_refresh(state: &StoreState, now_s: i64) -> bool {
    state.checked_at_s <= 0 || now_s.saturating_sub(state.checked_at_s) >= STORE_BROWSE_REFRESH_S
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_store_plugins_is_always_idle() {
        let state = StoreState::default();
        assert_eq!(
            next_check(&state, 10_000, 10_000, false, 0),
            ScheduleAction::Idle
        );
    }

    #[test]
    fn launch_check_waits_60_seconds() {
        let state = StoreState::default();
        assert_eq!(
            next_check(&state, 1_000, 1_000, true, 0),
            ScheduleAction::WaitUntil(1_060)
        );
        assert_eq!(
            next_check(&state, 1_060, 1_000, true, 0),
            ScheduleAction::CheckNow
        );
    }

    #[test]
    fn quick_relaunch_skips_launch_check() {
        let state = StoreState {
            checked_at_s: 900,
            ..StoreState::default()
        };
        // Checked 100s ago (< 30 min gap), so next due is 900 + 4h, capped to +30 min slice.
        assert_eq!(
            next_check(&state, 1_000, 1_000, true, 0),
            ScheduleAction::WaitUntil(1_000 + STORE_WALL_RECHECK_S)
        );
    }

    #[test]
    fn jitter_bounds_are_applied() {
        let state = StoreState {
            checked_at_s: 1_000,
            ..StoreState::default()
        };
        let min_due = 1_000 + STORE_CHECK_EVERY_S - (STORE_CHECK_EVERY_S / 10);
        let max_due = 1_000 + STORE_CHECK_EVERY_S + (STORE_CHECK_EVERY_S / 10);
        assert_eq!(
            next_check(&state, min_due - 1, 1_000, true, -100),
            ScheduleAction::WaitUntil(min_due)
        );
        assert_eq!(
            next_check(&state, min_due, 1_000, true, -100),
            ScheduleAction::CheckNow
        );
        assert_eq!(
            next_check(&state, max_due - 1, 1_000, true, 100),
            ScheduleAction::WaitUntil(max_due)
        );
    }

    #[test]
    fn backoff_anchors_on_last_attempt_and_doubles_to_4_hours() {
        // Even if checked_at_s and started_at_s are hours old, a failure at t=20_000 waits 15 min.
        let mut state = StoreState {
            checked_at_s: 1_000,
            last_attempt_at_s: 20_000,
            fetch_failures: 1,
            ..StoreState::default()
        };
        assert_eq!(
            next_check(&state, 20_000, 1_000, true, 0),
            ScheduleAction::WaitUntil(20_000 + 900)
        );
        state.fetch_failures = 2;
        state.last_attempt_at_s = 20_900;
        assert_eq!(
            next_check(&state, 20_900, 1_000, true, 0),
            ScheduleAction::WaitUntil(20_900 + 1_800)
        );
        state.fetch_failures = 6;
        state.last_attempt_at_s = 25_000;
        assert_eq!(
            next_check(&state, 25_000 + STORE_CHECK_EVERY_S - 1, 1_000, true, 0),
            ScheduleAction::WaitUntil(25_000 + STORE_CHECK_EVERY_S)
        );
    }

    #[test]
    fn launch_check_fires_at_delay_when_last_check_is_older_than_min_gap() {
        // Checked 1 hour before start (>= 30 min gap, < 4h periodic interval).
        let state = StoreState {
            checked_at_s: 10_000,
            ..StoreState::default()
        };
        let started = 13_600;
        assert_eq!(
            next_check(&state, started, started, true, 0),
            ScheduleAction::WaitUntil(started + STORE_LAUNCH_DELAY_S)
        );
        assert_eq!(
            next_check(&state, started + STORE_LAUNCH_DELAY_S, started, true, 0),
            ScheduleAction::CheckNow
        );
    }
}
