//! Shutdown barrier guarding Core-backed plugin capability workers (`apps`, `files`, `clipboard`,
//! and async OS RPC) so `Core::shutdown` drains every in-flight worker BEFORE tearing down
//! memory-mapped index views, SQLite readers, and the writer thread.

use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

#[derive(Debug, Default)]
struct GateState {
    closed: bool,
    in_flight: usize,
}

/// Coordinates safe entry and bounded shutdown draining for Core-backed capability calls.
#[derive(Debug, Default)]
pub(crate) struct HostGate {
    state: Mutex<GateState>,
    drained: Condvar,
}

/// RAII guard decrementing [`HostGate`]'s in-flight count on drop.
pub(crate) struct HostGateGuard<'a> {
    gate: &'a HostGate,
}

impl Drop for HostGateGuard<'_> {
    fn drop(&mut self) {
        let mut guard = self
            .gate
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        guard.in_flight = guard.in_flight.saturating_sub(1);
        if guard.closed && guard.in_flight == 0 {
            self.gate.drained.notify_all();
        }
    }
}

impl HostGate {
    /// Creates an open gate.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Enters the gate if still open, returning an RAII guard; returns `None` once closing.
    pub(crate) fn try_enter(&self) -> Option<HostGateGuard<'_>> {
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.closed {
            return None;
        }
        guard.in_flight = guard.in_flight.saturating_add(1);
        Some(HostGateGuard { gate: self })
    }

    /// Marks the gate closed (refusing new entries) and waits until all active workers finish or
    /// `deadline` expires. Returns `true` when fully drained.
    pub(crate) fn close_and_drain(&self, deadline: Instant) -> bool {
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.closed = true;
        while guard.in_flight > 0 {
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let wait = deadline
                .saturating_duration_since(now)
                .min(Duration::from_millis(50));
            let (next, _) = self
                .drained
                .wait_timeout(guard, wait)
                .unwrap_or_else(PoisonError::into_inner);
            guard = next;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::HostGate;

    #[test]
    fn close_and_drain_blocks_until_active_guard_drops_and_refuses_new_entries() {
        let gate = Arc::new(HostGate::new());
        let g = gate.try_enter().expect("open gate allows entry");
        let gate_bg = Arc::clone(&gate);
        let handle =
            thread::spawn(move || gate_bg.close_and_drain(Instant::now() + Duration::from_secs(2)));

        thread::sleep(Duration::from_millis(25));
        assert!(
            gate.try_enter().is_none(),
            "closed gate refuses new entries"
        );
        drop(g);
        assert!(handle.join().unwrap(), "gate drained once guard dropped");
    }
}
