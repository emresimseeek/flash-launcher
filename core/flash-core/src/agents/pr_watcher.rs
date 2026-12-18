//! Lazy zero-idle background Pull Request CI & review watcher (`flash-sparks-pr-watch`).
//!
//! Spawns a single daemon-free background thread only when `>= 1` local threads have
//! `pr_watch_enabled == true` and a linked PR URL. Exits automatically when all watches are
//! removed, merged, closed, or during service shutdown.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use flash_agents::{AgentEvent, DEFAULT_ENVIRONMENT_ID, PrStatusSnapshot};
use flash_plugin_host::program::RunStop;
use flash_store::WriteOp;
use tracing::warn;

use crate::error::Error;
use crate::sync::lock;

use super::convert::{event_to_row, thread_to_row};
use super::ops::StartRunOptions;
use super::pr_ops::{fetch_pr_snapshot_via_gh, pr_snapshot_same_state};
use super::{AgentsService, commit_op, emit_agents_changed_force};

/// Default interval between background `gh pr view` polls (30 seconds).
pub(super) const PR_WATCH_POLL_INTERVAL: Duration = Duration::from_secs(30);

/// Injectable PR status fetcher used to test watcher transitions without spawning `gh`.
pub(super) type PrStatusFetcher =
    Arc<dyn Fn(&str, &str, &RunStop) -> Result<PrStatusSnapshot, Error> + Send + Sync>;

struct PrWatcherState {
    watched_count: usize,
    running: bool,
    shutting_down: bool,
    poll_interval: Duration,
    stop: Arc<RunStop>,
    worker: Option<JoinHandle<()>>,
    last_wake_sig: HashMap<String, String>,
    fetcher: Option<PrStatusFetcher>,
}

impl Default for PrWatcherState {
    fn default() -> Self {
        Self {
            watched_count: 0,
            running: false,
            shutting_down: false,
            poll_interval: PR_WATCH_POLL_INTERVAL,
            stop: Arc::new(RunStop::new()),
            worker: None,
            last_wake_sig: HashMap::new(),
            fetcher: None,
        }
    }
}

/// Lazy single-thread PR polling supervisor owned by [`AgentsService`].
#[derive(Default)]
pub(in crate::agents) struct PrWatcher {
    state: Mutex<PrWatcherState>,
    cv: Condvar,
}

impl PrWatcher {
    #[must_use]
    pub(in crate::agents) fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub(in crate::agents) fn is_running(&self) -> bool {
        lock(&self.state).running
    }

    pub(in crate::agents) fn clear_thread_sig(&self, thread_id: &str) {
        lock(&self.state).last_wake_sig.remove(thread_id);
    }

    #[cfg(test)]
    pub(in crate::agents) fn set_test_hooks(&self, interval: Duration, fetcher: PrStatusFetcher) {
        let mut g = lock(&self.state);
        g.poll_interval = interval;
        g.fetcher = Some(fetcher);
        self.cv.notify_all();
    }

    /// Reconciles running state with `watched_count` (`0` stops thread; `> 0` spawns lazily).
    pub(in crate::agents) fn sync_watched(
        self: &Arc<Self>,
        watched_count: usize,
        service: Weak<AgentsService>,
    ) {
        let mut finished = None;
        {
            let mut g = lock(&self.state);
            g.watched_count = watched_count;
            if g.shutting_down || watched_count == 0 {
                g.stop.stop();
                self.cv.notify_all();
            } else {
                if g.stop.is_stopped() {
                    g.stop = Arc::new(RunStop::new());
                }
                if g.running {
                    self.cv.notify_all();
                } else {
                    if g.worker.as_ref().is_some_and(JoinHandle::is_finished) {
                        finished = g.worker.take();
                    }
                    // Guard against joining the currently executing watcher thread itself.
                    if let Some(old) = g.worker.take() {
                        finished = Some(old);
                    }
                    g.running = true;
                    let watcher = Arc::clone(self);
                    match thread::Builder::new()
                        .name("flash-sparks-pr-watch".to_owned())
                        .spawn(move || watcher_loop(&watcher, &service))
                    {
                        Ok(handle) => g.worker = Some(handle),
                        Err(err) => {
                            g.running = false;
                            warn!(
                                target: "flash::agents",
                                kind = ?err.kind(),
                                "failed to spawn PR watcher thread"
                            );
                        }
                    }
                }
            }
        }
        if let Some(h) = finished
            && h.thread().id() != thread::current().id()
        {
            let _ = h.join();
        }
    }

    pub(in crate::agents) fn shutdown(&self) {
        let worker = {
            let mut g = lock(&self.state);
            g.shutting_down = true;
            g.watched_count = 0;
            g.stop.stop();
            g.last_wake_sig.clear();
            self.cv.notify_all();
            g.worker.take()
        };
        if let Some(h) = worker
            && h.thread().id() != thread::current().id()
        {
            let _ = h.join();
        }
    }
}

fn watcher_loop(watcher: &Arc<PrWatcher>, service: &Weak<AgentsService>) {
    loop {
        let (interval, fetcher, stop) = {
            let mut g = lock(&watcher.state);
            if g.shutting_down || g.watched_count == 0 {
                g.running = false;
                return;
            }
            (g.poll_interval, g.fetcher.clone(), Arc::clone(&g.stop))
        };
        let Some(svc) = service.upgrade() else {
            lock(&watcher.state).running = false;
            return;
        };
        pr_watch_tick(&svc, watcher, fetcher.as_ref(), &stop);
        {
            let mut g = lock(&watcher.state);
            if g.shutting_down || g.watched_count == 0 {
                g.running = false;
                return;
            }
            let (mut g_after, _) = watcher
                .cv
                .wait_timeout(g, interval)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if g_after.shutting_down || g_after.watched_count == 0 {
                g_after.running = false;
                return;
            }
        }
    }
}

fn pr_wake_signature(snap: &PrStatusSnapshot) -> String {
    format!(
        "{}|{}|{}|{}|{}",
        snap.head_sha, snap.checks_state, snap.review_decision, snap.checks_failed, snap.mergeable
    )
}

#[expect(
    clippy::too_many_lines,
    reason = "polls watched PRs, updates state, persists events, deduplicates wakes, and auto-unwatches"
)]
fn pr_watch_tick(
    svc: &Arc<AgentsService>,
    watcher: &PrWatcher,
    custom_fetcher: Option<&PrStatusFetcher>,
    stop: &RunStop,
) {
    let targets: Vec<(String, String, String, Option<PrStatusSnapshot>)> = {
        let g = lock(&svc.inner);
        if g.shutting_down || !g.settings.enabled {
            return;
        }
        g.threads
            .iter()
            .filter(|t| {
                t.environment_id == DEFAULT_ENVIRONMENT_ID
                    && !t.archived
                    && t.pr_watch_enabled
                    && t.linked_pr_url.is_some()
            })
            .filter_map(|t| {
                let url = t.linked_pr_url.clone()?;
                let proj_root = g
                    .projects
                    .iter()
                    .find(|p| p.id == t.project_id)
                    .map(|p| p.root_path.clone());
                let cwd = t.worktree_path.clone().or(proj_root)?;
                let prev = t
                    .pr_last_state_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<PrStatusSnapshot>(s).ok());
                Some((t.id.clone(), url, cwd, prev))
            })
            .collect()
    };

    let mut any_auto_unwatched = false;
    for (thread_id, pr_url, cwd, prev_snap) in targets {
        if stop.is_stopped() {
            return;
        }
        let now_ms = svc.clock.now_ms();
        let fetched = if let Some(fetcher) = custom_fetcher {
            fetcher(&pr_url, &cwd, stop)
        } else {
            fetch_pr_snapshot_via_gh(std::path::Path::new(&cwd), &pr_url, now_ms, stop)
        };
        let Ok(snapshot) = fetched else {
            continue;
        };
        let changed = prev_snap
            .as_ref()
            .is_none_or(|prev| !pr_snapshot_same_state(prev, &snapshot));
        let terminal = matches!(snapshot.state.as_str(), "MERGED" | "CLOSED");
        let snapshot_json = serde_json::to_string(&snapshot).unwrap_or_default();

        // Compute wake candidacy under `svc.inner`, then drop `svc.inner` before touching
        // `watcher.state` so the two mutexes are never nested.
        let (writer, shared, updated_row, wake_candidate) = {
            let mut g = lock(&svc.inner);
            if g.shutting_down {
                return;
            }
            let Some(thread_idx) = g.threads.iter().position(|t| t.id == thread_id) else {
                continue;
            };
            let t_mut = &mut g.threads[thread_idx];
            if !changed && !terminal {
                continue;
            }
            t_mut.pr_last_state_json = Some(snapshot_json);
            if terminal && t_mut.pr_watch_enabled {
                t_mut.pr_watch_enabled = false;
                any_auto_unwatched = true;
            }
            t_mut.updated_at_ms = now_ms;
            let row = thread_to_row(t_mut);
            let latest_run_id = g
                .runs
                .iter()
                .filter(|r| r.thread_id == thread_id)
                .max_by_key(|r| r.started_at_ms)
                .map(|r| r.id.clone());
            if let Some(rid) = latest_run_id {
                let ev = AgentEvent::PrStatusChanged {
                    thread_id: thread_id.clone(),
                    state: snapshot.state.clone(),
                    checks_state: snapshot.checks_state.clone(),
                    review_decision: snapshot.review_decision.clone(),
                };
                g.live_events
                    .entry(rid.clone())
                    .or_default()
                    .push(ev.clone());
                if let (Some(w), Some(ev_row)) = (
                    g.writer.as_ref(),
                    event_to_row(&rid, &thread_id, now_ms, &ev, now_ms),
                ) {
                    w.send(WriteOp::AgentEventPut(ev_row));
                }
            }
            let is_idle = !g.active_runs.values().any(|h| h.thread_id == thread_id);
            let should_wake = !terminal
                && is_idle
                && (snapshot.checks_state == "failure"
                    || snapshot.review_decision == "CHANGES_REQUESTED");
            let candidate = should_wake.then(|| {
                let sig = pr_wake_signature(&snapshot);
                let failed = if snapshot.failed_checks.is_empty() {
                    String::new()
                } else {
                    format!("\nFailed checks: {}", snapshot.failed_checks.join(", "))
                };
                let prompt = format!(
                    "Watched pull request update ({}, checks: {}, review: {}).{failed}\nInspect the failure or requested changes and continue.",
                    snapshot.state, snapshot.checks_state, snapshot.review_decision
                );
                (sig, prompt)
            });
            (g.writer.clone(), g.shared.clone(), row, candidate)
        };

        let _ = commit_op(writer, WriteOp::AgentThreadPut(updated_row));
        emit_agents_changed_force(shared.as_ref());

        if let Some((sig, prompt)) = wake_candidate {
            let should_start = {
                let mut wg = lock(&watcher.state);
                if wg.last_wake_sig.get(&thread_id).map(String::as_str) == Some(sig.as_str()) {
                    false
                } else {
                    wg.last_wake_sig.insert(thread_id.clone(), sig);
                    true
                }
            };
            if should_start {
                let _ = svc.start_run_internal(&thread_id, &prompt, StartRunOptions::default());
            }
        }
    }

    if any_auto_unwatched {
        svc.sync_pr_watcher();
    }
}

impl AgentsService {
    /// Reconciles the lazy PR watcher thread count with currently watched local threads.
    pub(super) fn sync_pr_watcher(self: &Arc<Self>) {
        let count = {
            let g = lock(&self.inner);
            if g.settings.enabled && !g.shutting_down {
                g.threads
                    .iter()
                    .filter(|t| {
                        t.environment_id == DEFAULT_ENVIRONMENT_ID
                            && !t.archived
                            && t.pr_watch_enabled
                            && t.linked_pr_url.is_some()
                    })
                    .count()
            } else {
                0
            }
        };
        self.pr_watcher.sync_watched(count, Arc::downgrade(self));
    }
}
