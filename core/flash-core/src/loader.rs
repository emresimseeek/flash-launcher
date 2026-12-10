//! On-demand single-flight background loader (`flash-load`).
//!
//! Spawns a worker thread only when a load is scheduled, coalesces concurrent requests into at
//! most one follow-up pass, exits as soon as no work remains (zero idle threads), and joins
//! cleanly during core shutdown.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use crate::core::Workers;
use crate::sync::lock;

type LoadJob = Box<dyn FnOnce(&AtomicBool) + Send + 'static>;

#[derive(Default)]
struct State {
    in_flight: bool,
    pending: Option<LoadJob>,
}

/// Coalescing on-demand background loader tied to a core's shutdown lifecycle.
pub(crate) struct BackgroundLoader {
    is_closing: Arc<AtomicBool>,
    workers: Arc<Mutex<Workers>>,
    state: Mutex<State>,
}

impl BackgroundLoader {
    pub(crate) fn new(is_closing: Arc<AtomicBool>, workers: Arc<Mutex<Workers>>) -> Self {
        Self {
            is_closing,
            workers,
            state: Mutex::new(State::default()),
        }
    }

    /// Schedules `job` to run on `flash-load`. If a job is already running, replaces any queued
    /// follow-up job with `job` so at most one more pass runs after the current one.
    pub(crate) fn schedule<F>(self: &Arc<Self>, job: F)
    where
        F: FnOnce(&AtomicBool) + Send + 'static,
    {
        if self.is_closing.load(Ordering::Acquire) {
            return;
        }
        {
            let mut state = lock(&self.state);
            if state.in_flight {
                state.pending = Some(Box::new(job));
                return;
            }
            state.in_flight = true;
        }

        let loader = Arc::clone(self);
        let spawn = {
            let mut workers = lock(&self.workers);
            if workers.is_closing {
                let mut state = lock(&self.state);
                state.in_flight = false;
                state.pending = None;
                return;
            }
            let handle = thread::Builder::new()
                .name("flash-load".to_owned())
                .spawn(move || {
                    let mut current: Option<LoadJob> = Some(Box::new(job));
                    while let Some(task) = current {
                        if !loader.is_closing.load(Ordering::Acquire) {
                            task(&loader.is_closing);
                        }
                        let mut state = lock(&loader.state);
                        if loader.is_closing.load(Ordering::Acquire) {
                            state.in_flight = false;
                            state.pending = None;
                            break;
                        }
                        current = state.pending.take();
                        if current.is_none() {
                            state.in_flight = false;
                        }
                    }
                });
            match handle {
                Ok(h) => {
                    workers.handles.retain(|w| !w.is_finished());
                    workers.handles.push(h);
                    Ok(())
                }
                Err(_) => Err(()),
            }
        };
        if spawn.is_err() {
            let mut state = lock(&self.state);
            state.in_flight = false;
            state.pending = None;
        }
    }
}
