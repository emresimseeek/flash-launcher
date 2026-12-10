//! Single-thread timer scheduler for `flash-box` guest `sleep` calls.
//!
//! Replaces per-sleep OS thread spawning with one idle-parked timer thread backed by a min-heap
//! (`BinaryHeap` + `Condvar`), a hard cap on concurrent sleeps, and immediate wakeup on
//! cancellation.

use std::cmp::Ordering as CmpOrdering;
use std::collections::{BinaryHeap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::{Duration, Instant};

/// Hard cap on concurrent in-flight guest `sleep` timers inside one `flash-box` helper.
pub const MAX_CONCURRENT_SLEEPS: usize = 64;

/// Failure returned when a scheduled sleep cannot complete normally.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepError {
    /// Cancelled before its deadline (call ended, `cancel`, or `shutdown`).
    Cancelled,
    /// Rejected because [`MAX_CONCURRENT_SLEEPS`] (or configured cap) timers are already active.
    TooMany,
    /// The timer thread was unavailable.
    Unavailable,
}

struct AsyncSlot<T> {
    outcome: Option<T>,
    waker: Option<Waker>,
}

/// Thread-safe one-shot completion slot polled by [`WaitFuture`].
pub struct AsyncWaiter<T> {
    inner: Mutex<AsyncSlot<T>>,
}

impl<T> AsyncWaiter<T> {
    /// Allocates an unresolved waiter.
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(AsyncSlot {
                outcome: None,
                waker: None,
            }),
        })
    }

    /// Resolves the waiter with `value` if not already completed, waking any registered waker.
    pub fn complete(&self, value: T) {
        let waker = if let Ok(mut g) = self.inner.lock() {
            if g.outcome.is_none() {
                g.outcome = Some(value);
                g.waker.take()
            } else {
                None
            }
        } else {
            None
        };
        if let Some(w) = waker {
            w.wake();
        }
    }
}

/// Future resolving from either an immediate value or an [`AsyncWaiter`].
pub struct WaitFuture<T> {
    waiter: Option<Arc<AsyncWaiter<T>>>,
    immediate: Option<T>,
}

impl<T> Unpin for WaitFuture<T> {}

impl<T> WaitFuture<T> {
    /// Returns a future that resolves immediately on its first poll.
    #[must_use]
    pub fn ready(value: T) -> Self {
        Self {
            waiter: None,
            immediate: Some(value),
        }
    }

    /// Returns a future backed by `waiter`.
    #[must_use]
    pub fn pending(waiter: Arc<AsyncWaiter<T>>) -> Self {
        Self {
            waiter: Some(waiter),
            immediate: None,
        }
    }
}

impl<T> Future for WaitFuture<T> {
    type Output = T;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        if let Some(val) = self.immediate.take() {
            return Poll::Ready(val);
        }
        let Some(waiter) = self.waiter.as_ref() else {
            return Poll::Pending;
        };
        if let Ok(mut g) = waiter.inner.lock() {
            if let Some(val) = g.outcome.take() {
                return Poll::Ready(val);
            }
            g.waker = Some(cx.waker().clone());
        }
        Poll::Pending
    }
}

/// Waiter resolved by [`SleepScheduler`].
pub type SleepWaiter = AsyncWaiter<Result<(), SleepError>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TimerEntry {
    deadline: Instant,
    id: u64,
}

impl Ord for TimerEntry {
    fn cmp(&self, other: &Self) -> CmpOrdering {
        // Reversed so `BinaryHeap` pops the earliest deadline first.
        other
            .deadline
            .cmp(&self.deadline)
            .then_with(|| other.id.cmp(&self.id))
    }
}

impl PartialOrd for TimerEntry {
    fn partial_cmp(&self, other: &Self) -> Option<CmpOrdering> {
        Some(self.cmp(other))
    }
}

struct SchedulerState {
    heap: BinaryHeap<TimerEntry>,
    waiters: HashMap<u64, (String, Arc<SleepWaiter>)>,
    stop: bool,
}

/// Manages one background timer thread for all guest `sleep` requests in a `flash-box` instance.
pub struct SleepScheduler {
    state: Arc<Mutex<SchedulerState>>,
    signal: Arc<Condvar>,
    max_concurrent: usize,
    thread_alive: bool,
    handle: Option<thread::JoinHandle<()>>,
}

impl SleepScheduler {
    /// Spawns the timer thread with the default [`MAX_CONCURRENT_SLEEPS`] cap.
    #[must_use]
    pub fn spawn() -> Self {
        Self::spawn_with_cap(MAX_CONCURRENT_SLEEPS)
    }

    /// Spawns the timer thread with an explicit concurrency cap.
    #[must_use]
    pub fn spawn_with_cap(max_concurrent: usize) -> Self {
        let state = Arc::new(Mutex::new(SchedulerState {
            heap: BinaryHeap::new(),
            waiters: HashMap::new(),
            stop: false,
        }));
        let signal = Arc::new(Condvar::new());
        let st_bg = Arc::clone(&state);
        let sig_bg = Arc::clone(&signal);
        let handle = thread::Builder::new()
            .name("flash-box-timer".to_owned())
            .spawn(move || timer_loop(&st_bg, &sig_bg))
            .ok();
        let thread_alive = handle.is_some();
        Self {
            state,
            signal,
            max_concurrent,
            thread_alive,
            handle,
        }
    }

    /// Registers a sleep expiring after `duration` under `id` (untagged).
    pub fn schedule(&self, id: u64, duration: Duration) -> Result<Arc<SleepWaiter>, SleepError> {
        self.schedule_tagged(id, String::new(), duration)
    }

    /// Registers a sleep expiring after `duration` under `id`, associated with request `tag`.
    pub fn schedule_tagged(
        &self,
        id: u64,
        tag: String,
        duration: Duration,
    ) -> Result<Arc<SleepWaiter>, SleepError> {
        if !self.thread_alive {
            return Err(SleepError::Unavailable);
        }
        let mut g = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if g.stop {
            return Err(SleepError::Cancelled);
        }
        if g.waiters.len() >= self.max_concurrent {
            return Err(SleepError::TooMany);
        }
        let deadline = Instant::now() + duration;
        let waiter = SleepWaiter::new();
        g.waiters.insert(id, (tag, Arc::clone(&waiter)));
        g.heap.push(TimerEntry { deadline, id });
        self.signal.notify_one();
        Ok(waiter)
    }

    /// Cancels only pending sleeps whose tag equals `tag`.
    pub fn cancel_tag(&self, tag: &str) {
        let mut matched: Vec<Arc<SleepWaiter>> = Vec::new();
        {
            let mut g = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            g.waiters.retain(|_, (entry_tag, waiter)| {
                if entry_tag == tag {
                    matched.push(Arc::clone(waiter));
                    false
                } else {
                    true
                }
            });
            if !matched.is_empty() {
                self.signal.notify_all();
            }
        }
        for waiter in matched {
            waiter.complete(Err(SleepError::Cancelled));
        }
    }

    /// Cancels every pending sleep immediately and wakes the timer thread so it drops cleared
    /// entries without waiting for their original deadlines.
    pub fn cancel_all(&self) {
        let drained: Vec<Arc<SleepWaiter>> = {
            let mut g = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            g.heap.clear();
            let waiters = g.waiters.drain().map(|(_, (_, w))| w).collect();
            self.signal.notify_all();
            waiters
        };
        for waiter in drained {
            waiter.complete(Err(SleepError::Cancelled));
        }
    }

    /// Number of currently active pending sleeps.
    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .waiters
            .len()
    }
}

impl Drop for SleepScheduler {
    fn drop(&mut self) {
        let drained: Vec<Arc<SleepWaiter>> = {
            let mut g = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            g.stop = true;
            g.heap.clear();
            let waiters = g.waiters.drain().map(|(_, (_, w))| w).collect();
            self.signal.notify_all();
            waiters
        };
        for waiter in drained {
            waiter.complete(Err(SleepError::Cancelled));
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn timer_loop(state: &Mutex<SchedulerState>, signal: &Condvar) {
    let mut ready: Vec<Arc<SleepWaiter>> = Vec::new();
    let mut g = state.lock().unwrap_or_else(PoisonError::into_inner);
    while !g.stop {
        let Some(&next) = g.heap.peek() else {
            g = signal.wait(g).unwrap_or_else(PoisonError::into_inner);
            continue;
        };
        let now = Instant::now();
        if now >= next.deadline {
            while let Some(&entry) = g.heap.peek() {
                if entry.deadline > now {
                    break;
                }
                g.heap.pop();
                if let Some((_, waiter)) = g.waiters.remove(&entry.id) {
                    ready.push(waiter);
                }
            }
            if !ready.is_empty() {
                drop(g);
                for waiter in ready.drain(..) {
                    waiter.complete(Ok(()));
                }
                g = state.lock().unwrap_or_else(PoisonError::into_inner);
            }
            continue;
        }
        let wait = next.deadline.saturating_duration_since(now);
        let (ng, _) = signal
            .wait_timeout(g, wait)
            .unwrap_or_else(PoisonError::into_inner);
        g = ng;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::Wake;

    struct ThreadWaker(thread::Thread);

    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
        let mut cx = Context::from_waker(&waker);
        let mut pinned = std::pin::pin!(future);
        loop {
            match pinned.as_mut().poll(&mut cx) {
                Poll::Ready(v) => return v,
                Poll::Pending => thread::park(),
            }
        }
    }

    #[test]
    fn fires_timers_in_deadline_order_on_one_thread() {
        let sched = SleepScheduler::spawn();
        let long = sched.schedule(1, Duration::from_millis(300)).unwrap();
        let short = sched.schedule(2, Duration::from_millis(10)).unwrap();
        let started = Instant::now();
        assert_eq!(block_on(WaitFuture::pending(short)), Ok(()));
        let short_elapsed = started.elapsed();
        assert_eq!(
            sched.pending_count(),
            1,
            "shorter deadline must fire while longer deadline is still pending"
        );
        assert_eq!(block_on(WaitFuture::pending(long)), Ok(()));
        let long_elapsed = started.elapsed();
        assert!(
            short_elapsed < long_elapsed,
            "short ({short_elapsed:?}) must complete before long ({long_elapsed:?})"
        );
        assert_eq!(sched.pending_count(), 0);
    }

    #[test]
    fn enforces_hard_concurrency_cap_and_recovers_after_cancel() {
        let sched = SleepScheduler::spawn_with_cap(3);
        let w1 = sched.schedule(1, Duration::from_secs(30)).unwrap();
        let w2 = sched.schedule(2, Duration::from_secs(30)).unwrap();
        let w3 = sched.schedule(3, Duration::from_secs(30)).unwrap();
        assert_eq!(
            sched.schedule(4, Duration::from_secs(30)).err(),
            Some(SleepError::TooMany)
        );
        assert_eq!(sched.pending_count(), 3);

        let started = Instant::now();
        sched.cancel_all();
        assert_eq!(
            block_on(WaitFuture::pending(w1)),
            Err(SleepError::Cancelled)
        );
        assert_eq!(
            block_on(WaitFuture::pending(w2)),
            Err(SleepError::Cancelled)
        );
        assert_eq!(
            block_on(WaitFuture::pending(w3)),
            Err(SleepError::Cancelled)
        );
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "cancel_all must wake pending sleeps immediately"
        );
        assert_eq!(sched.pending_count(), 0);

        let w5 = sched.schedule(5, Duration::from_millis(5)).unwrap();
        assert_eq!(block_on(WaitFuture::pending(w5)), Ok(()));
    }
}
