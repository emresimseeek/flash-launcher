//! Idle-free CPU epoch watchdog.
//!
//! Parks on a `Condvar` with no timeout while no guest code is running, so an idle helper incurs
//! zero wakeups. When guest code enters, arms a deadline for `min(cpu_ms, remaining call_cpu_ms)`
//! and increments the Wasmtime engine epoch if the guest does not yield or return in time.

#[cfg(feature = "test-hooks")]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use wasmtime::Engine;

struct WatchdogState {
    armed_deadline: Option<Instant>,
    entered_at: Option<Instant>,
    call_spent: Duration,
    stop: bool,
}

/// Manages the background epoch-increment thread for one running box instance.
pub struct CpuWatchdog {
    state: Arc<Mutex<WatchdogState>>,
    signal: Arc<Condvar>,
    cpu_budget: Duration,
    call_budget: Duration,
    handle: Option<thread::JoinHandle<()>>,
    #[cfg(feature = "test-hooks")]
    wakeups: Arc<AtomicUsize>,
}

impl CpuWatchdog {
    /// Spawns the idle-parked watchdog thread for `engine`.
    #[must_use]
    pub fn spawn(engine: Engine, cpu_budget: Duration, call_budget: Duration) -> Self {
        let state = Arc::new(Mutex::new(WatchdogState {
            armed_deadline: None,
            entered_at: None,
            call_spent: Duration::ZERO,
            stop: false,
        }));
        let signal = Arc::new(Condvar::new());
        #[cfg(feature = "test-hooks")]
        let wakeups = Arc::new(AtomicUsize::new(0));

        let st_bg = Arc::clone(&state);
        let sig_bg = Arc::clone(&signal);
        #[cfg(feature = "test-hooks")]
        let wake_bg = Arc::clone(&wakeups);

        let handle = thread::Builder::new()
            .name("flash-box-watchdog".to_owned())
            .spawn(move || {
                watchdog_loop(
                    &engine,
                    &st_bg,
                    &sig_bg,
                    #[cfg(feature = "test-hooks")]
                    &wake_bg,
                );
            })
            .ok();

        CpuWatchdog {
            state,
            signal,
            cpu_budget,
            call_budget,
            handle,
            #[cfg(feature = "test-hooks")]
            wakeups,
        }
    }

    /// Resets the per-call cumulative CPU counter at the start of a new export call.
    pub fn begin_call(&self) {
        if let Ok(mut g) = self.state.lock() {
            g.call_spent = Duration::ZERO;
        }
    }

    /// Arms the watchdog for one guest execution stretch.
    pub fn enter_guest(&self) {
        let now = Instant::now();
        if let Ok(mut g) = self.state.lock() {
            let remaining_call = self.call_budget.saturating_sub(g.call_spent);
            let slice = self.cpu_budget.min(remaining_call);
            g.entered_at = Some(now);
            g.armed_deadline = Some(now + slice);
            self.signal.notify_one();
        }
    }

    /// Disarms the watchdog when guest code awaits a host import or returns, adding elapsed time
    /// to the per-call cumulative budget.
    pub fn leave_guest(&self) {
        let now = Instant::now();
        if let Ok(mut g) = self.state.lock() {
            if let Some(started) = g.entered_at.take() {
                g.call_spent = g
                    .call_spent
                    .saturating_add(now.saturating_duration_since(started));
            }
            g.armed_deadline = None;
            self.signal.notify_one();
        }
    }

    /// Number of watchdog wakeups since creation (test-hooks only).
    #[cfg(feature = "test-hooks")]
    #[must_use]
    pub fn wakeups(&self) -> usize {
        self.wakeups.load(Ordering::Relaxed)
    }
}

impl Drop for CpuWatchdog {
    fn drop(&mut self) {
        if let Ok(mut g) = self.state.lock() {
            g.stop = true;
            g.armed_deadline = None;
            self.signal.notify_all();
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn watchdog_loop(
    engine: &Engine,
    state: &Mutex<WatchdogState>,
    signal: &Condvar,
    #[cfg(feature = "test-hooks")] wakeups: &AtomicUsize,
) {
    let Ok(mut g) = state.lock() else {
        return;
    };
    while !g.stop {
        let Some(deadline) = g.armed_deadline else {
            let Ok(ng) = signal.wait(g) else {
                return;
            };
            g = ng;
            continue;
        };
        let now = Instant::now();
        if now >= deadline {
            g.armed_deadline = None;
            engine.increment_epoch();
            continue;
        }
        let wait = deadline.saturating_duration_since(now);
        let Ok((ng, _)) = signal.wait_timeout(g, wait) else {
            return;
        };
        #[cfg(feature = "test-hooks")]
        wakeups.fetch_add(1, Ordering::Relaxed);
        g = ng;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::build_engine;

    #[test]
    fn idle_watchdog_incurs_zero_wakeups() {
        let engine = build_engine().unwrap();
        let watchdog = CpuWatchdog::spawn(
            engine,
            Duration::from_millis(200),
            Duration::from_millis(600),
        );
        thread::sleep(Duration::from_millis(80));
        #[cfg(feature = "test-hooks")]
        assert_eq!(watchdog.wakeups(), 0);
        drop(watchdog);
    }
}
