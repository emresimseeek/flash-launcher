//! Per-plugin secrets readiness gate and process-tree kill cell.

use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use crate::api::{HostClock, Kill};

/// Outcome of waiting for the app to supply a plugin's secrets before spawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretsWait {
    /// Secrets were provided and every required secret is present.
    Ready,
    /// Secrets were provided, and at least one required secret is missing.
    NeedsSetup,
    /// The app did not answer within the wait deadline.
    TimedOut,
    /// Host shutdown began while waiting.
    Stopped,
}

#[derive(Default)]
struct GateState {
    answered: bool,
    needs_setup: bool,
    stopping: bool,
}

/// Condvar gate letting a prep thread wait boundedly for the app to provide plugin secrets.
#[derive(Default)]
pub struct SecretsGate {
    state: Mutex<GateState>,
    changed: Condvar,
}

impl SecretsGate {
    /// True once the app has provided a complete secrets answer for this plugin.
    #[must_use]
    pub fn is_answered(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .answered
    }

    /// Records the complete answer and wakes any waiting prep thread.
    pub fn provide(&self, needs_setup: bool) {
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        s.answered = true;
        s.needs_setup = needs_setup;
        self.changed.notify_all();
    }

    /// Wakes any waiting prep thread on host shutdown.
    pub fn stop(&self) {
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        s.stopping = true;
        self.changed.notify_all();
    }

    /// Waits up to `timeout` (using `clock`) for [`Self::provide`] or [`Self::stop`].
    pub fn wait(&self, clock: &dyn HostClock, timeout: Duration) -> SecretsWait {
        let deadline = clock.now() + timeout;
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if s.stopping {
                return SecretsWait::Stopped;
            }
            if s.answered {
                return if s.needs_setup {
                    SecretsWait::NeedsSetup
                } else {
                    SecretsWait::Ready
                };
            }
            let now = clock.now();
            if now >= deadline {
                return SecretsWait::TimedOut;
            }
            let wait_for = clock
                .real_wait(Some(deadline))
                .unwrap_or_else(|| deadline.saturating_sub(now));
            if wait_for.is_zero() {
                continue;
            }
            let (guard, _) = self
                .changed
                .wait_timeout(s, wait_for)
                .unwrap_or_else(PoisonError::into_inner);
            s = guard;
        }
    }
}

/// The tree kill of one process; the kill and the reaper's take run under its lock, so no kill is
/// ever sent after the reap.
pub(crate) struct KillCell {
    inner: Mutex<(Option<Box<dyn Kill>>, bool)>,
}

impl KillCell {
    pub(crate) fn new(kill: Box<dyn Kill>) -> KillCell {
        KillCell {
            inner: Mutex::new((Some(kill), false)),
        }
    }

    /// One non-blocking kill, unless the process was reaped.
    pub(crate) fn kill(&self) {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if !inner.1
            && let Some(kill) = &inner.0
        {
            let _ = kill.kill();
        }
    }

    /// The reaper's last kill, after which no kill is sent; the handle is closed after the reap.
    pub(crate) fn take_for_reap(&self) -> Option<Box<dyn Kill>> {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(kill) = &inner.0 {
            let _ = kill.kill();
        }
        inner.1 = true;
        inner.0.take()
    }
}
