//! Rolling 1-minute disk write rate budget on an injected clock.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;

use flash_plugin_protocol::limits::CAP_WRITE_BYTES_PER_MIN;

use crate::CapError;

const WINDOW_MS: u64 = 60_000;

/// Monotonic millisecond clock for the rolling write budget.
pub trait CapClock: Send + Sync + 'static {
    /// Current monotonic timestamp in milliseconds.
    fn now_ms(&self) -> u64;
}

/// Real monotonic clock anchored at creation.
#[derive(Debug)]
pub struct SystemCapClock {
    origin: Instant,
}

impl Default for SystemCapClock {
    fn default() -> Self {
        SystemCapClock {
            origin: Instant::now(),
        }
    }
}

impl CapClock for SystemCapClock {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// Tracks disk bytes written by one plugin over a rolling 60-second window.
pub struct WriteBudget {
    clock: Arc<dyn CapClock>,
    cap_bytes: u64,
    events: VecDeque<(u64, u64)>,
    used: u64,
}

impl WriteBudget {
    /// Creates a rolling-minute write budget with the production `CAP_WRITE_BYTES_PER_MIN` cap.
    #[must_use]
    pub fn new(clock: Arc<dyn CapClock>) -> Self {
        WriteBudget {
            clock,
            cap_bytes: CAP_WRITE_BYTES_PER_MIN,
            events: VecDeque::new(),
            used: 0,
        }
    }

    /// Creates a budget with a custom cap (for tests).
    #[must_use]
    pub fn with_cap(clock: Arc<dyn CapClock>, cap_bytes: u64) -> Self {
        WriteBudget {
            clock,
            cap_bytes,
            events: VecDeque::new(),
            used: 0,
        }
    }

    /// Checks whether `bytes` fits in the rolling minute and reserves it; returns `BUSY` without
    /// modifying the budget if it would overflow.
    pub fn try_charge(&mut self, bytes: u64) -> Result<(), CapError> {
        let now = self.clock.now_ms();
        while let Some(&(ts, sz)) = self.events.front() {
            if now.saturating_sub(ts) >= WINDOW_MS {
                self.events.pop_front();
                self.used = self.used.saturating_sub(sz);
            } else {
                break;
            }
        }
        if self.used.saturating_add(bytes) > self.cap_bytes {
            return Err(CapError::busy("write rate limit exceeded"));
        }
        if bytes > 0 {
            self.events.push_back((now, bytes));
            self.used = self.used.saturating_add(bytes);
        }
        Ok(())
    }
}
