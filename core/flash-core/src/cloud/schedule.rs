//! Pure scheduling decisions for the cloud worker (device polling, account refresh cadence,
//! retry-after, and code expiry).

pub use crate::net::device_poll::{
    ACCESS_TOKEN_DEFAULT_S, DEVICE_EXPIRES_MAX_S, DEVICE_EXPIRES_MIN_S, POLL_INTERVAL_MAX_S,
    POLL_INTERVAL_MIN_S, REFRESH_LEEWAY_S, RETRY_AFTER_MAX_S, backoff_poll_interval,
    clamp_device_expires, clamp_poll_interval, needs_proactive_refresh, parse_retry_after,
};

/// Delay after a signed-in start before the first `GET /v1/account` request (keeps launch and
/// first-show off the network).
pub const ACCOUNT_START_DELAY_S: i64 = 10;
/// Periodic account read cadence while signed in (6 hours).
pub const ACCOUNT_READ_PERIOD_S: i64 = 6 * 3600;
/// Minimum interval between explicit `flash_account_refresh` network requests (1 minute).
pub const ACCOUNT_REFRESH_MIN_GAP_S: i64 = 60;

/// What the cloud worker should do at the next deadline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduledAction {
    /// Nothing scheduled; park until a command arrives.
    Idle,
    /// Expire the active device code without making a network request.
    ExpireCode,
    /// Poll `/oauth/token` for the active device code.
    PollDevice,
    /// Perform the scheduled `GET /v1/account` read.
    ReadAccount,
    /// Run a scheduled sync push/pull cycle for pending local changes.
    SyncPush,
}

/// Inputs to the pure [`next_action`] scheduler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleState {
    /// No active sign-in and not signed in.
    SignedOut,
    /// Waiting for browser approval.
    AwaitingApproval {
        /// Next poll timestamp (Unix seconds).
        next_poll_at: i64,
        /// Device code expiry timestamp (Unix seconds).
        expires_at: i64,
    },
    /// Signed in and waiting for the next scheduled account read or sync push.
    SignedIn {
        /// Next account read timestamp (Unix seconds).
        next_read_at: i64,
        /// Optional pending sync push deadline (Unix seconds).
        sync_push_at: Option<i64>,
    },
}

/// Pure schedule step: returns `(action, deadline_unix_s)`.
///
/// When `deadline <= Some(now)`, the caller executes `action` immediately; otherwise it waits on
/// its command channel until `deadline - now`.
#[must_use]
pub fn next_action(state: ScheduleState, now_s: i64) -> (ScheduledAction, Option<i64>) {
    match state {
        ScheduleState::SignedOut => (ScheduledAction::Idle, None),
        ScheduleState::AwaitingApproval {
            next_poll_at,
            expires_at,
        } => {
            if now_s >= expires_at || next_poll_at >= expires_at {
                (ScheduledAction::ExpireCode, Some(expires_at))
            } else {
                (ScheduledAction::PollDevice, Some(next_poll_at))
            }
        }
        ScheduleState::SignedIn {
            next_read_at,
            sync_push_at,
        } => match sync_push_at {
            Some(push_at) if push_at < next_read_at => (ScheduledAction::SyncPush, Some(push_at)),
            _ => (ScheduledAction::ReadAccount, Some(next_read_at)),
        },
    }
}

/// Returns true if an explicit refresh is allowed given the last read timestamp.
#[must_use]
pub fn refresh_allowed(last_read_at: Option<i64>, now_s: i64) -> bool {
    match last_read_at {
        None => true,
        Some(prev) => now_s.saturating_sub(prev) >= ACCOUNT_REFRESH_MIN_GAP_S,
    }
}
