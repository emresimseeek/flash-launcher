//! Host-wide FIFO compile queue ensuring at most one `flash-box compile` runs at a time.
//!
//! Each `QuickJS` Cranelift compile peaks near 100 MB, so serializing compiles prevents memory
//! spikes when multiple box plugins recompile after a Flash update.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::thread;

type CompileJob = Box<dyn FnOnce() + Send + 'static>;

#[derive(Default)]
struct QueueState {
    pending: VecDeque<CompileJob>,
    running: bool,
}

/// Non-blocking FIFO queue that runs at most one compile job at a time on a short-lived thread
/// that exits once the queue drains (zero idle threads).
#[derive(Clone, Default)]
pub struct CompileQueue {
    state: Arc<Mutex<QueueState>>,
}

impl CompileQueue {
    /// Creates an empty compile queue.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Enqueues `job` without blocking the caller.
    pub fn enqueue(&self, job: impl FnOnce() + Send + 'static) {
        let mut spawn_needed = false;
        if let Ok(mut g) = self.state.lock() {
            g.pending.push_back(Box::new(job));
            if !g.running {
                g.running = true;
                spawn_needed = true;
            }
        }
        if spawn_needed {
            let state = Arc::clone(&self.state);
            let _ = thread::Builder::new()
                .name("flash-box-compile-q".to_owned())
                .spawn(move || drain_queue(&state));
        }
    }
}

fn drain_queue(state: &Mutex<QueueState>) {
    loop {
        let next = {
            let Ok(mut g) = state.lock() else {
                return;
            };
            if let Some(job) = g.pending.pop_front() {
                job
            } else {
                g.running = false;
                return;
            }
        };
        next();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn three_queued_compiles_never_overlap_and_run_in_fifo_order() {
        let queue = CompileQueue::new();
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let order = Arc::new(Mutex::new(Vec::new()));
        let (done_tx, done_rx) = mpsc::channel();

        for id in 1..=3usize {
            let active = Arc::clone(&active);
            let max_active = Arc::clone(&max_active);
            let order = Arc::clone(&order);
            let done_tx = done_tx.clone();
            queue.enqueue(move || {
                let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                max_active.fetch_max(now, Ordering::SeqCst);
                thread::sleep(Duration::from_millis(15));
                order.lock().unwrap().push(id);
                active.fetch_sub(1, Ordering::SeqCst);
                let _ = done_tx.send(id);
            });
        }

        for _ in 0..3 {
            done_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        }
        assert_eq!(max_active.load(Ordering::SeqCst), 1);
        assert_eq!(*order.lock().unwrap(), vec![1, 2, 3]);
    }
}
