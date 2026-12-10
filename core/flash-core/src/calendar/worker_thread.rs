//! The calendar worker thread: spawning it on demand, running its queue, and the bounded wait
//! shutdown gives it.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tracing::{error, warn};

use crate::sync::lock;

use super::model::CALENDAR_WORKER_LINGER_S;
use super::service::{CalendarService, WorkerCmd};

/// How long shutdown waits for the worker to finish the task it is running. A task can sit on
/// a network request for its whole timeout and quitting never waits for the network, so this
/// stays well under the writer's 2 s drain cap that the rest of shutdown shares.
const WORKER_JOIN_WAIT: Duration = Duration::from_millis(500);

/// A spawned worker. The thread drops the only sender of `ended` as it returns, which lets
/// shutdown wait for it with a deadline before it joins; `JoinHandle` has no timed join.
pub(super) struct WorkerThread {
    handle: JoinHandle<()>,
    ended: Receiver<()>,
}

impl CalendarService {
    pub(super) fn enqueue(self: &Arc<Self>, cmd: WorkerCmd) {
        let mut st = lock(&self.state);
        // Checked under the lock shutdown takes the worker under, so every worker spawned here
        // is one shutdown sees.
        if self.is_closing() {
            return;
        }
        let cmd = match &st.worker_tx {
            Some(tx) => match tx.send(cmd) {
                Ok(()) => return,
                Err(mpsc::SendError(returned)) => returned,
            },
            None => cmd,
        };
        st.worker_tx = None;
        let (tx, rx) = mpsc::channel();
        let _ = tx.send(cmd);
        st.worker_gen = st.worker_gen.wrapping_add(1);
        let my_gen = st.worker_gen;
        let (ended_tx, ended_rx) = mpsc::channel::<()>();
        let svc = Arc::clone(self);
        self.worker_spawn_count.fetch_add(1, Ordering::AcqRel);
        let spawned = thread::Builder::new()
            .name("flash.calendar".to_owned())
            .spawn(move || {
                svc.run_worker_loop(&rx, my_gen);
                drop(ended_tx);
            });
        let Ok(handle) = spawned else {
            return;
        };
        st.worker_tx = Some(tx);
        let earlier = st.worker_thread.replace(WorkerThread {
            handle,
            ended: ended_rx,
        });
        drop(st);
        // An earlier worker has already let go of its queue and is only returning; reap it when
        // it is done, or let it end on its own rather than block this caller.
        if let Some(earlier) = earlier
            && earlier.handle.is_finished()
            && earlier.handle.join().is_err()
        {
            error!("calendar_worker_panicked");
        }
    }

    /// Runs one queued command; a panic in it costs that command only, and the worker goes on
    /// to the next one instead of dying with the commands still queued.
    fn run_task(&self, cmd: WorkerCmd) -> bool {
        let run = catch_unwind(AssertUnwindSafe(|| self.handle_worker_cmd(cmd)));
        run.unwrap_or_else(|_| {
            // The panic message can quote the text that failed, so only the event is logged.
            error!("calendar_task_panicked");
            true
        })
    }

    fn run_worker_loop(self: Arc<Self>, rx: &Receiver<WorkerCmd>, my_gen: u64) {
        self.worker_live_count.fetch_add(1, Ordering::AcqRel);
        let linger = Duration::from_secs(CALENDAR_WORKER_LINGER_S);
        let mut pending: Option<WorkerCmd> = None;
        loop {
            if self.is_closing() {
                break;
            }
            let cmd = match pending.take() {
                Some(c) => Some(c),
                None => match rx.recv_timeout(linger) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                },
            };
            if let Some(c) = cmd {
                // A command taken after shutdown began is dropped: no new work starts then.
                if self.is_closing() {
                    break;
                }
                if self.run_task(c) {
                    continue;
                }
                if self.is_closing() {
                    break;
                }
            }
            // Under lock, drain any command that arrived in the timeout/exit race window before
            // detaching this worker generation so no enqueued command is ever lost.
            let mut st = lock(&self.state);
            if !self.is_closing()
                && let Ok(c) = rx.try_recv()
            {
                drop(st);
                pending = Some(c);
                continue;
            }
            if st.worker_gen == my_gen {
                st.worker_tx = None;
            }
            drop(st);
            self.worker_live_count.fetch_sub(1, Ordering::AcqRel);
            return;
        }
        let mut st = lock(&self.state);
        if st.worker_gen == my_gen {
            st.worker_tx = None;
        }
        drop(st);
        self.worker_live_count.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(super) fn join_worker(worker: WorkerThread) {
    // Shutdown reached from a callback on the worker itself would wait on its own thread.
    if worker.handle.thread().id() == thread::current().id() {
        return;
    }
    match worker.ended.recv_timeout(WORKER_JOIN_WAIT) {
        Err(RecvTimeoutError::Disconnected) => {
            if worker.handle.join().is_err() {
                error!("calendar_worker_panicked");
            }
        }
        Ok(()) | Err(RecvTimeoutError::Timeout) => warn!("calendar_worker_left_running"),
    }
}
