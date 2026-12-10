//! Short-lived loader thread runner for integration scopes.
//!
//! Runs at most one `flash-load` thread per scope. When a load completes the thread exits, so
//! idle cores hold zero loader threads. Each run gets an independent per-run cancel flag, and a
//! new trigger while a load runs stores its latest work closure as `pending_work` rather than
//! clearing the active run's cancel flag or re-running a stale closure. Old views can also be
//! handed off to be dropped off the search and app threads.

use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use crate::sync::lock;

type WorkFn = Box<dyn FnOnce(&AtomicBool) + Send + 'static>;

/// Shared state of one scope's short-lived loader thread.
pub struct ScopeLoader {
    state: Arc<Mutex<LoaderState>>,
    closing: Arc<AtomicBool>,
}

struct LoaderState {
    running: bool,
    pending_work: Option<WorkFn>,
    active_cancel: Option<Arc<AtomicBool>>,
    handle: Option<JoinHandle<()>>,
    drop_queue: Vec<Box<dyn Any + Send>>,
}

impl ScopeLoader {
    /// Creates a new idle loader (starts no thread).
    #[must_use]
    pub fn new(closing: Arc<AtomicBool>) -> Self {
        Self {
            state: Arc::new(Mutex::new(LoaderState {
                running: false,
                pending_work: None,
                active_cancel: None,
                handle: None,
                drop_queue: Vec::new(),
            })),
            closing,
        }
    }

    /// Cancels any active or pending load (checked between sources and files).
    pub fn cancel(&self) {
        let mut st = lock(&self.state);
        if let Some(cancel) = &st.active_cancel {
            cancel.store(true, Ordering::Release);
        }
        st.pending_work = None;
    }

    /// Drops an old view off the caller's thread.
    ///
    /// While a load is running the value joins `drop_queue` for the loader thread to drain;
    /// when idle it is dropped immediately on a short-lived `flash-drop` thread so large views
    /// do not stay pinned in RAM between scope visits.
    pub fn defer_drop<T: Send + 'static>(&self, value: T) {
        let mut st = lock(&self.state);
        if st.running {
            st.drop_queue.push(Box::new(value));
            return;
        }
        let mut pending = std::mem::take(&mut st.drop_queue);
        pending.push(Box::new(value));
        drop(st);
        let _ = thread::Builder::new()
            .name("flash-drop".to_owned())
            .spawn(move || {
                drop(pending);
            });
    }

    /// Requests a load, running `work(cancel)` on a short-lived `flash-load` thread.
    ///
    /// Each run receives an independent cancel flag; triggering while a load is running replaces
    /// `pending_work` without clearing the active run's cancel flag.
    pub fn trigger<F>(&self, work: F)
    where
        F: FnOnce(&AtomicBool) + Send + 'static,
    {
        if self.closing.load(Ordering::Acquire) {
            return;
        }
        let mut st = lock(&self.state);
        if st.running {
            st.pending_work = Some(Box::new(work));
            return;
        }
        if let Some(old) = st.handle.take() {
            // Reap the already-finished thread handle before starting a new one.
            let _ = old.join();
        }
        let run_cancel = Arc::new(AtomicBool::new(false));
        st.running = true;
        st.pending_work = None;
        st.active_cancel = Some(Arc::clone(&run_cancel));
        let state = Arc::clone(&self.state);
        let closing = Arc::clone(&self.closing);
        let mut current_work: WorkFn = Box::new(work);
        let mut current_cancel = run_cancel;
        let spawned = thread::Builder::new()
            .name("flash-load".to_owned())
            .spawn(move || {
                loop {
                    let pre_drops = {
                        let mut guard = lock(&state);
                        std::mem::take(&mut guard.drop_queue)
                    };
                    drop(pre_drops);
                    if !closing.load(Ordering::Acquire) && !current_cancel.load(Ordering::Acquire) {
                        current_work(&current_cancel);
                    }
                    let post_drops;
                    let next = {
                        let mut guard = lock(&state);
                        post_drops = std::mem::take(&mut guard.drop_queue);
                        if !closing.load(Ordering::Acquire)
                            && let Some(next_work) = guard.pending_work.take()
                        {
                            let next_cancel = Arc::new(AtomicBool::new(false));
                            guard.active_cancel = Some(Arc::clone(&next_cancel));
                            Some((next_work, next_cancel))
                        } else {
                            guard.active_cancel = None;
                            guard.running = false;
                            None
                        }
                    };
                    drop(post_drops);
                    if let Some((next_work, next_cancel)) = next {
                        current_work = next_work;
                        current_cancel = next_cancel;
                        continue;
                    }
                    break;
                }
            });
        if let Ok(handle) = spawned {
            st.handle = Some(handle);
        } else {
            st.active_cancel = None;
            st.running = false;
        }
    }

    /// Cancels and joins any running loader thread (called on core shutdown).
    pub fn shutdown(&self) {
        let (handle, drops) = {
            let mut st = lock(&self.state);
            if let Some(cancel) = &st.active_cancel {
                cancel.store(true, Ordering::Release);
            }
            st.pending_work = None;
            let drops = std::mem::take(&mut st.drop_queue);
            (st.handle.take(), drops)
        };
        drop(drops);
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::ThreadId;
    use std::time::{Duration, Instant};

    use super::ScopeLoader;

    struct DropSentinel {
        dropped: Arc<AtomicBool>,
        drop_thread: Arc<std::sync::Mutex<Option<ThreadId>>>,
    }

    impl Drop for DropSentinel {
        fn drop(&mut self) {
            *self.drop_thread.lock().unwrap() = Some(std::thread::current().id());
            self.dropped.store(true, Ordering::Release);
        }
    }

    #[test]
    fn defer_drop_drains_promptly_when_idle() {
        let loader = ScopeLoader::new(Arc::new(AtomicBool::new(false)));
        let dropped = Arc::new(AtomicBool::new(false));
        let drop_thread = Arc::new(std::sync::Mutex::new(None));
        let caller = std::thread::current().id();

        loader.defer_drop(DropSentinel {
            dropped: Arc::clone(&dropped),
            drop_thread: Arc::clone(&drop_thread),
        });

        let deadline = Instant::now() + Duration::from_secs(2);
        while !dropped.load(Ordering::Acquire) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            dropped.load(Ordering::Acquire),
            "value must drop promptly when idle"
        );
        assert_ne!(
            *drop_thread.lock().unwrap(),
            Some(caller),
            "drop must run off the caller thread"
        );
    }

    #[test]
    fn retrigger_after_cancel_keeps_first_run_cancelled_and_runs_new_work() {
        use std::sync::mpsc;

        let loader = ScopeLoader::new(Arc::new(AtomicBool::new(false)));
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let first_cancel_after_retrigger = Arc::new(AtomicBool::new(false));
        let first_runs = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let second_runs = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let second_saw_cancelled = Arc::new(AtomicBool::new(true));
        let (done_tx, done_rx) = mpsc::channel();

        let f_cancel_out = Arc::clone(&first_cancel_after_retrigger);
        let f_runs = Arc::clone(&first_runs);
        loader.trigger(move |cancel| {
            f_runs.fetch_add(1, Ordering::AcqRel);
            entered_tx.send(()).unwrap();
            let _ = release_rx.recv();
            f_cancel_out.store(cancel.load(Ordering::Acquire), Ordering::Release);
        });

        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        loader.cancel();

        let s_runs = Arc::clone(&second_runs);
        let s_cancel = Arc::clone(&second_saw_cancelled);
        loader.trigger(move |cancel| {
            s_runs.fetch_add(1, Ordering::AcqRel);
            s_cancel.store(cancel.load(Ordering::Acquire), Ordering::Release);
            done_tx.send(()).unwrap();
        });

        release_tx.send(()).unwrap();
        done_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        loader.shutdown();

        assert!(
            first_cancel_after_retrigger.load(Ordering::Acquire),
            "trigger for Visit 2 must not clear Visit 1's active cancel flag"
        );
        assert_eq!(first_runs.load(Ordering::Acquire), 1);
        assert_eq!(second_runs.load(Ordering::Acquire), 1);
        assert!(!second_saw_cancelled.load(Ordering::Acquire));
    }

    #[test]
    fn cancel_clears_pending_work() {
        use std::sync::mpsc;

        let loader = ScopeLoader::new(Arc::new(AtomicBool::new(false)));
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let second_runs = Arc::new(std::sync::atomic::AtomicUsize::new(0));

        loader.trigger(move |_cancel| {
            entered_tx.send(()).unwrap();
            let _ = release_rx.recv();
        });

        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let s_runs = Arc::clone(&second_runs);
        loader.trigger(move |_cancel| {
            s_runs.fetch_add(1, Ordering::AcqRel);
        });
        loader.cancel();
        release_tx.send(()).unwrap();
        loader.shutdown();

        assert_eq!(second_runs.load(Ordering::Acquire), 0);
    }
}
