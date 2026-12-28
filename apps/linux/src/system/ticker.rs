//! On-demand System Monitor ticker (`MonitorTicker.swift` parity).
//! Spawns zero threads and zero timers when no consumer is active (`idle cost = 0`).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use flash_core::Core;
use flash_core::plugins::monitor::MonitorSample;
use gtk4::glib;

use super::sampler::{LinuxSystemSampler, MonitorBentoSnapshot};

/// `MonitorTicker.interval` = 1 s; `MenuBarMonitorMetrics.sampleInterval` = 2 s.
const SCOPE_INTERVAL: Duration = Duration::from_secs(1);
const TRAY_INTERVAL: Duration = Duration::from_secs(2);
/// `MonitorTicker.slowEvery` = 5.
const SLOW_EVERY: u64 = 5;

/// Bitmask of active System Monitor consumers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorConsumer {
    Scope,
    Widget,
    Tray,
}

impl MonitorConsumer {
    const fn bit(self) -> u8 {
        match self {
            Self::Scope => 1,
            Self::Widget => 2,
            Self::Tray => 4,
        }
    }
}

struct SharedState {
    consumers: u8,
    generation: u64,
    stop_worker: bool,
    worker_running: bool,
}

type SnapshotCb = Arc<dyn Fn(MonitorBentoSnapshot, bool) + Send + Sync>;

/// Thread-safe handle driving `LinuxSystemSampler` strictly while at least one consumer is active.
#[derive(Clone)]
pub struct MonitorTicker {
    core: Arc<Core>,
    shared: Arc<(Mutex<SharedState>, Condvar)>,
    worker: Arc<Mutex<Option<JoinHandle<()>>>>,
    last_snapshot: Arc<Mutex<Option<MonitorBentoSnapshot>>>,
    error_reported: Arc<AtomicU64>,
    on_snapshot: Arc<Mutex<Option<SnapshotCb>>>,
}

impl MonitorTicker {
    pub fn new(core: Arc<Core>) -> Self {
        Self {
            core,
            shared: Arc::new((
                Mutex::new(SharedState {
                    consumers: 0,
                    generation: 0,
                    stop_worker: false,
                    worker_running: false,
                }),
                Condvar::new(),
            )),
            worker: Arc::new(Mutex::new(None)),
            last_snapshot: Arc::new(Mutex::new(None)),
            error_reported: Arc::new(AtomicU64::new(0)),
            on_snapshot: Arc::new(Mutex::new(None)),
        }
    }

    pub fn set_snapshot_callback(
        &self,
        cb: impl Fn(MonitorBentoSnapshot, bool) + Send + Sync + 'static,
    ) {
        if let Ok(mut slot) = self.on_snapshot.lock() {
            *slot = Some(Arc::new(cb));
        }
    }

    pub fn last_snapshot(&self) -> Option<MonitorBentoSnapshot> {
        self.last_snapshot.lock().ok().and_then(|g| g.clone())
    }

    pub fn set_active(&self, consumer: MonitorConsumer, active: bool) {
        let should_spawn;
        let cleared_scope;
        let should_join;
        {
            let (lock, cv) = &*self.shared;
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            let was = st.consumers & consumer.bit() != 0;
            if was == active {
                return;
            }
            if active {
                st.consumers |= consumer.bit();
                st.stop_worker = false;
                if consumer == MonitorConsumer::Scope {
                    st.generation = st.generation.wrapping_add(1);
                }
                should_spawn = !st.worker_running;
                if should_spawn {
                    st.worker_running = true;
                }
                cleared_scope = false;
                should_join = false;
            } else {
                st.consumers &= !consumer.bit();
                cleared_scope = consumer == MonitorConsumer::Scope;
                if cleared_scope {
                    st.generation = st.generation.wrapping_add(1);
                }
                should_spawn = false;
                if st.consumers == 0 && st.worker_running {
                    st.stop_worker = true;
                    should_join = true;
                } else {
                    should_join = false;
                }
            }
            cv.notify_all();
        }

        if cleared_scope {
            let _ = self.core.clear_monitor();
        }
        if should_spawn {
            self.join_previous_worker();
            self.spawn_worker();
        } else if should_join {
            // Do not block the GTK thread waiting on a slow sample; let the thread exit on notify.
            let worker = Arc::clone(&self.worker);
            let _ = thread::Builder::new()
                .name("flash-monitor-reap".to_owned())
                .spawn(move || {
                    if let Ok(mut g) = worker.lock()
                        && let Some(h) = g.take()
                    {
                        let _ = h.join();
                    }
                });
        }
    }

    pub fn stop_all(&self) {
        {
            let (lock, cv) = &*self.shared;
            if let Ok(mut st) = lock.lock() {
                st.consumers = 0;
                st.generation = st.generation.wrapping_add(1);
                st.stop_worker = true;
                cv.notify_all();
            }
        }
        let _ = self.core.clear_monitor();
        self.join_previous_worker();
    }

    fn join_previous_worker(&self) {
        if let Ok(mut g) = self.worker.lock()
            && let Some(h) = g.take()
        {
            let _ = h.join();
        }
    }

    fn spawn_worker(&self) {
        let core = Arc::clone(&self.core);
        let shared = Arc::clone(&self.shared);
        let last_snapshot = Arc::clone(&self.last_snapshot);
        let error_reported = Arc::clone(&self.error_reported);
        let on_snapshot = Arc::clone(&self.on_snapshot);

        let handle = thread::Builder::new()
            .name("flash-monitor".to_owned())
            .spawn(move || {
                let mut sampler = LinuxSystemSampler::new();
                let mut prev: Option<MonitorSample> = None;
                let mut ticks = 0u64;

                loop {
                    let (consumers, generation) = {
                        let (lock, _) = &*shared;
                        let st = lock.lock().unwrap_or_else(|e| e.into_inner());
                        if st.stop_worker || st.consumers == 0 {
                            break;
                        }
                        (st.consumers, st.generation)
                    };

                    let include_slow = ticks.is_multiple_of(SLOW_EVERY);
                    let (sample, temp) = sampler.sample(include_slow);
                    ticks = ticks.wrapping_add(1);

                    let (still_active, scope_active, same_gen) = {
                        let (lock, _) = &*shared;
                        let st = lock.lock().unwrap_or_else(|e| e.into_inner());
                        if st.stop_worker || st.consumers == 0 {
                            break;
                        }
                        (
                            true,
                            st.consumers & MonitorConsumer::Scope.bit() != 0,
                            st.generation == generation,
                        )
                    };
                    if !still_active {
                        break;
                    }

                    if scope_active
                        && same_gen
                        && let Err(err) = core.set_monitor_sample(sample.clone())
                        && error_reported.swap(1, Ordering::Relaxed) == 0
                    {
                        crate::panel::report_core_error("set_monitor_sample", &err);
                    }

                    let snap = MonitorBentoSnapshot::from_samples(prev.as_ref(), &sample, temp);
                    prev = Some(sample);

                    if let Ok(mut slot) = last_snapshot.lock() {
                        *slot = Some(snap.clone());
                    }

                    if let Some(cb) = on_snapshot.lock().ok().and_then(|g| g.clone()) {
                        let snap_cb = snap.clone();
                        glib::MainContext::default().invoke(move || {
                            cb(snap_cb, scope_active);
                        });
                    }

                    let wait = if consumers
                        & (MonitorConsumer::Scope.bit() | MonitorConsumer::Widget.bit())
                        != 0
                    {
                        SCOPE_INTERVAL
                    } else {
                        TRAY_INTERVAL
                    };

                    let (lock, cv) = &*shared;
                    let st = lock.lock().unwrap_or_else(|e| e.into_inner());
                    if st.stop_worker || st.consumers == 0 {
                        break;
                    }
                    let _ = cv.wait_timeout(st, wait);
                }

                let (lock, cv) = &*shared;
                let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
                st.worker_running = false;
                cv.notify_all();
            })
            .inspect_err(|err| eprintln!("flash-linux: could not start monitor thread: {err}"))
            .ok();

        if handle.is_none() {
            let (lock, _) = &*self.shared;
            if let Ok(mut st) = lock.lock() {
                st.worker_running = false;
            }
        } else if let Ok(mut g) = self.worker.lock() {
            *g = handle;
        }
    }
}
