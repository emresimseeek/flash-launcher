//! Pure RFC 8628 device-flow polling schedule shared by Flash account sign-in and OAuth device
//! flow grants (such as GitHub).

/// Access token refresh leeway before expiry (1 minute).
pub const REFRESH_LEEWAY_S: i64 = 60;
/// Default access token lifetime when `expires_in` is absent from a token reply (1 hour).
pub const ACCESS_TOKEN_DEFAULT_S: u64 = 3600;
/// Minimum clamped device-code polling interval (seconds).
pub const POLL_INTERVAL_MIN_S: u64 = 1;
/// Maximum clamped device-code polling interval (seconds).
pub const POLL_INTERVAL_MAX_S: u64 = 60;
/// Minimum clamped device-code expiry duration (seconds).
pub const DEVICE_EXPIRES_MIN_S: u64 = 60;
/// Maximum clamped device-code expiry duration (seconds).
pub const DEVICE_EXPIRES_MAX_S: u64 = 1800;
/// Maximum accepted `retry-after` delta-seconds value (1 hour).
pub const RETRY_AFTER_MAX_S: u64 = 3600;
/// Step added to the poll interval on `slow_down` (RFC 8628 section 3.5).
pub const SLOW_DOWN_STEP_S: u64 = flash_types::oauth::SLOW_DOWN_STEP_S;

/// Next step of a pure RFC 8628 device-code polling loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevicePollAction {
    /// Device code expired (or next poll would fall at/after expiry); stop polling.
    ExpireCode,
    /// Poll the token endpoint at the returned Unix-second deadline.
    PollAt(i64),
}

/// Pure RFC 8628 device-code polling state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DevicePollSchedule {
    /// Current base interval in seconds (starts clamped from server reply; grows on `slow_down`).
    pub interval_s: u64,
    /// Effective interval for the next poll (may be backed off on transport failure).
    pub next_gap_s: u64,
    /// Next scheduled poll timestamp in Unix seconds.
    pub next_poll_at: i64,
    /// Device code expiry timestamp in Unix seconds.
    pub expires_at: i64,
}

impl DevicePollSchedule {
    /// Starts a new device-code schedule from `now_s`, clamped server `interval_s`, and `expires_in_s`.
    #[must_use]
    pub fn start(now_s: i64, interval_s: Option<u64>, expires_in_s: u64) -> Self {
        let clamped_interval = clamp_poll_interval(interval_s);
        let clamped_expires = clamp_device_expires(expires_in_s);
        let gap = i64::try_from(clamped_interval).unwrap_or(i64::MAX);
        let ttl = i64::try_from(clamped_expires).unwrap_or(i64::MAX);
        Self {
            interval_s: clamped_interval,
            next_gap_s: clamped_interval,
            next_poll_at: now_s.saturating_add(gap),
            expires_at: now_s.saturating_add(ttl),
        }
    }

    /// Returns whether the caller should expire the code or poll at a deadline.
    #[must_use]
    pub fn next_action(&self, now_s: i64) -> DevicePollAction {
        if now_s >= self.expires_at || self.next_poll_at >= self.expires_at {
            DevicePollAction::ExpireCode
        } else {
            DevicePollAction::PollAt(self.next_poll_at)
        }
    }

    /// Advances the schedule after an `authorization_pending` response.
    pub fn on_pending(&mut self, now_s: i64) {
        self.next_gap_s = self.interval_s;
        let gap = i64::try_from(self.interval_s).unwrap_or(i64::MAX);
        self.next_poll_at = now_s.saturating_add(gap);
    }

    /// Advances the schedule after a `slow_down` response (+5 s for this and all later polls).
    pub fn on_slow_down(&mut self, now_s: i64) {
        self.interval_s = self
            .interval_s
            .saturating_add(SLOW_DOWN_STEP_S)
            .min(POLL_INTERVAL_MAX_S);
        self.next_gap_s = self.interval_s;
        let gap = i64::try_from(self.interval_s).unwrap_or(i64::MAX);
        self.next_poll_at = now_s.saturating_add(gap);
    }

    /// Advances the schedule after a transport failure (doubles the gap, capped at 60 s).
    pub fn on_transport_error(&mut self, now_s: i64) {
        self.next_gap_s = backoff_poll_interval(self.next_gap_s);
        let gap = i64::try_from(self.next_gap_s).unwrap_or(i64::MAX);
        self.next_poll_at = now_s.saturating_add(gap);
    }

    /// Advances the schedule after an HTTP 429 with an optional `retry-after` header.
    pub fn on_rate_limited(&mut self, now_s: i64, retry_after_header: Option<&str>) {
        let wait = retry_after_header
            .and_then(parse_retry_after)
            .unwrap_or_else(|| backoff_poll_interval(self.next_gap_s));
        let gap = i64::try_from(wait.max(self.interval_s)).unwrap_or(i64::MAX);
        self.next_poll_at = now_s.saturating_add(gap);
    }
}

/// Parses a `retry-after` header as non-negative delta-seconds only, capped at [`RETRY_AFTER_MAX_S`].
/// HTTP-dates and malformed values return `None`.
#[must_use]
pub fn parse_retry_after(value: &str) -> Option<u64> {
    let trimmed = value.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let seconds: u64 = trimmed.parse().ok()?;
    Some(seconds.min(RETRY_AFTER_MAX_S))
}

/// Clamps a device-code `interval` into `POLL_INTERVAL_MIN_S..=POLL_INTERVAL_MAX_S`.
#[must_use]
pub fn clamp_poll_interval(interval_s: Option<u64>) -> u64 {
    interval_s
        .unwrap_or(flash_types::oauth::DEFAULT_INTERVAL_S)
        .clamp(POLL_INTERVAL_MIN_S, POLL_INTERVAL_MAX_S)
}

/// Clamps a device-code `expires_in` into `DEVICE_EXPIRES_MIN_S..=DEVICE_EXPIRES_MAX_S`.
#[must_use]
pub fn clamp_device_expires(expires_in_s: u64) -> u64 {
    expires_in_s.clamp(DEVICE_EXPIRES_MIN_S, DEVICE_EXPIRES_MAX_S)
}

/// Doubles the poll interval on a transport failure, capped at [`POLL_INTERVAL_MAX_S`].
#[must_use]
pub fn backoff_poll_interval(current_s: u64) -> u64 {
    current_s.saturating_mul(2).min(POLL_INTERVAL_MAX_S)
}

/// Returns true if the access token should be refreshed before making an authorized call.
#[must_use]
pub fn needs_proactive_refresh(access_expires_at: i64, now_s: i64) -> bool {
    access_expires_at <= now_s.saturating_add(REFRESH_LEEWAY_S)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_handles_pending_slow_down_backoff_and_expiry() {
        let mut sched = DevicePollSchedule::start(1_000, None, 300);
        assert_eq!(sched.interval_s, 5);
        assert_eq!(sched.next_action(1_000), DevicePollAction::PollAt(1_005));

        sched.on_pending(1_005);
        assert_eq!(sched.next_action(1_005), DevicePollAction::PollAt(1_010));

        sched.on_slow_down(1_010);
        assert_eq!(sched.interval_s, 10);
        assert_eq!(sched.next_action(1_010), DevicePollAction::PollAt(1_020));

        sched.on_transport_error(1_020);
        assert_eq!(sched.next_gap_s, 20);
        assert_eq!(sched.next_action(1_020), DevicePollAction::PollAt(1_040));

        sched.on_pending(1_040);
        assert_eq!(sched.next_gap_s, 10);
        assert_eq!(sched.next_action(1_040), DevicePollAction::PollAt(1_050));

        assert_eq!(sched.next_action(1_300), DevicePollAction::ExpireCode);
    }

    #[test]
    fn schedule_never_polls_at_or_after_expiry() {
        let mut sched = DevicePollSchedule::start(1_000, Some(30), 60);
        sched.on_pending(1_035);
        assert_eq!(sched.next_action(1_035), DevicePollAction::ExpireCode);
    }

    #[test]
    fn retry_after_parses_seconds_and_caps() {
        assert_eq!(parse_retry_after("12"), Some(12));
        assert_eq!(parse_retry_after(" 99999 "), Some(RETRY_AFTER_MAX_S));
        assert_eq!(parse_retry_after("Wed, 21 Oct 2026 07:28:00 GMT"), None);
        assert_eq!(parse_retry_after(""), None);
    }
}
