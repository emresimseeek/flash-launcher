//! Shared state, per-plugin slots, writer queue, and post-lock event batching.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use flash_plugin_protocol::capability::CapId;
use flash_plugin_protocol::commands::CommandTrigger;
use flash_plugin_protocol::decode::SubmitOutcome;
use flash_plugin_protocol::frame::encode;
use flash_plugin_protocol::manifest::Manifest;
use flash_plugin_protocol::menu::{ActionOrigin, CheckedMenuBar, MenuId, MenuReason};
use flash_plugin_protocol::message::{ActionId, SubmitId, SuggestId, SuggestItem};
use flash_plugin_protocol::pages::FormValues;
use flash_plugin_protocol::system_caps::EnvInfo;
use serde_json::Value;

use crate::api::{
    ActionEnd, HostConfig, HostEvents, HostState, Installed, InstalledKind, InstalledScripts,
    NodeFound, PluginInput, PluginRows, PluginToast, ScriptOutcome,
};
use crate::capability::CapabilityServer;
use crate::compile_queue::CompileQueue;
use crate::plog::PluginLog;
use crate::secrets_gate::{KillCell, SecretsGate};

use super::pump::{initial_command_due, initial_menu_due};
use super::scripts::ActiveScriptRun;
use super::supervisor::supervise;
use super::{Counts, Deps};

pub(super) struct Shared {
    pub(super) config: HostConfig,
    pub(super) deps: Deps,
    pub(super) env: Mutex<EnvInfo>,
    pub(super) capabilities: Mutex<Arc<dyn CapabilityServer>>,
    pub(super) compile_queue: CompileQueue,
    pub(super) events: Arc<dyn HostEvents>,
    pub(super) events_on: AtomicBool,
    pub(super) output_on: Arc<AtomicBool>,
    pub(super) core: Mutex<Core>,
    // Paired with `core`; the flag `Core::wake_pending` makes a nudge between the supervisor's scan
    // and its wait impossible to lose.
    pub(super) wake: Condvar,
    pub(super) exited: Condvar,
    pub(super) counts: Counts,
    #[cfg(feature = "test-hooks")]
    pub(super) hooks: crate::fake::Hooks,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent flags of one lock's state"
)]
pub(super) struct Core {
    pub(super) plugins: Vec<Arc<Plugin>>,
    pub(super) supervisor_running: bool,
    pub(super) supervisor: Option<JoinHandle<()>>,
    pub(super) wake_pending: bool,
    pub(super) stopping: bool,
    pub(super) threads: Vec<Tracked>,
    pub(super) node: Option<NodeFound>,
    pub(super) last_probe: Option<Duration>,
    pub(super) discovering: bool,
    pub(super) runner: Option<PathBuf>,
    pub(super) probes: Vec<Arc<crate::program::RunStop>>,
    pub(super) scripts: Vec<InstalledScripts>,
    pub(super) script_runs: Vec<Arc<ActiveScriptRun>>,
    pub(super) dropped_script_reaps: HashMap<String, usize>,
}

pub(super) struct Tracked {
    pub(super) handle: JoinHandle<()>,
    pub(super) done: Arc<AtomicBool>,
}

pub(super) struct Plugin {
    pub(super) id: String,
    pub(super) slot: Mutex<Slot>,
    pub(super) log: PluginLog,
    pub(super) secrets: Arc<SecretsGate>,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent flags of one plugin's state"
)]
pub(super) struct Slot {
    pub(super) index: usize,
    pub(super) installed: Installed,
    // Bumped by every enable, disable, re-pin and drop, so a prep that started before one applies
    // nothing it found.
    pub(super) epoch: u64,
    pub(super) dropped: bool,
    pub(super) reaped_fired: bool,
    pub(super) state: HostState,
    pub(super) crashes: VecDeque<Duration>,
    pub(super) respawn_at: Duration,
    pub(super) spawn_wanted: bool,
    pub(super) prep: bool,
    pub(super) proc: Option<Proc>,
    pub(super) unreaped: u32,
    pub(super) generation: u64,
    pub(super) wanted: Option<Wanted>,
    pub(super) retry_at: Option<Duration>,
    pub(super) action_waiting: Option<PendingAction>,
    pub(super) submit_waiting: Option<WaitingSubmit>,
    pub(super) suggest_waiting: Option<WaitingSuggest>,
    pub(super) reprobe: bool,
    pub(super) stale_retried: bool,
    pub(super) held: bool,
    pub(super) input: Option<Arc<PluginInput>>,
    pub(super) menu_wanted: Option<MenuReason>,
    pub(super) menu_retry_at: Option<Duration>,
    pub(super) menu_failures: u8,
    pub(super) menu_due_at: Option<Duration>,
    pub(super) command_due: Vec<(String, Duration)>,
}

#[derive(Clone)]
pub(super) struct Wanted {
    pub(super) id: u64,
    pub(super) text: String,
    pub(super) command: Option<String>,
    pub(super) args: Vec<String>,
    pub(super) filter: Option<String>,
    pub(super) cursor: Option<String>,
    pub(super) view: Option<String>,
    pub(super) input_gen: Option<u64>,
    pub(super) sent_at: Option<Duration>,
    pub(super) failures: u8,
    pub(super) done: bool,
}

#[derive(Clone)]
pub(super) struct RunAction {
    pub(super) origin: ActionOrigin,
    pub(super) command: Option<String>,
    pub(super) row: String,
    pub(super) view: Option<String>,
    pub(super) action: String,
    pub(super) data: Option<Value>,
}

#[derive(Clone)]
pub(super) struct RunCommand {
    pub(super) command: String,
    pub(super) args: Vec<String>,
    pub(super) trigger: CommandTrigger,
}

#[derive(Clone)]
pub(super) enum PendingAction {
    Action(RunAction),
    Command(RunCommand),
}

#[derive(Clone)]
pub(super) struct WaitingSubmit {
    pub(super) view: String,
    pub(super) values: FormValues,
}

#[derive(Clone)]
pub(super) struct WaitingSuggest {
    pub(super) view: String,
    pub(super) field: String,
    pub(super) text: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    Starting { deadline: Duration },
    Ready,
    Stopping { kill_at: Duration },
}

pub(super) struct Proc {
    pub(super) generation: u64,
    pub(super) phase: Phase,
    pub(super) stop_asked: bool,
    pub(super) menu_only: bool,
    pub(super) handles_settings_changed: bool,
    pub(super) sent_input_gen: Option<u64>,
    pub(super) writer: Arc<WriterQueue>,
    pub(super) kill: Arc<KillCell>,
    pub(super) query: Option<InFlight>,
    pub(super) action: Option<InFlightAction>,
    pub(super) submit: Option<InFlightSubmit>,
    pub(super) suggest: Option<InFlightSuggest>,
    pub(super) menu: Option<InFlightMenu>,
    pub(super) next_action: u64,
    pub(super) next_submit: u64,
    pub(super) next_suggest: u64,
    pub(super) next_menu: u64,
    pub(super) last_sent: Duration,
    pub(super) in_flight_caps: Arc<Mutex<HashSet<CapId>>>,
}

pub(super) struct InFlightMenu {
    pub(super) id: MenuId,
    pub(super) taken_at: Option<Duration>,
    pub(super) loading: bool,
    pub(super) cancel_sent: bool,
    pub(super) timed_out_at: Option<Duration>,
}

pub(super) struct InFlight {
    pub(super) id: u64,
    pub(super) text: String,
    pub(super) taken_at: Option<Duration>,
    pub(super) loading: bool,
    pub(super) cancel_sent: bool,
    pub(super) timed_out_at: Option<Duration>,
    pub(super) updates: usize,
    pub(super) last_update: Option<Duration>,
}

pub(super) struct InFlightAction {
    pub(super) id: ActionId,
    pub(super) origin: ActionOrigin,
    pub(super) interactive: bool,
    pub(super) taken_at: Option<Duration>,
    pub(super) timed_out_at: Option<Duration>,
}

pub(super) struct InFlightSubmit {
    pub(super) id: SubmitId,
    pub(super) taken_at: Option<Duration>,
    pub(super) timed_out_at: Option<Duration>,
}

pub(super) struct InFlightSuggest {
    pub(super) id: SuggestId,
    pub(super) view: String,
    pub(super) field: String,
    pub(super) taken_at: Option<Duration>,
}

pub(super) enum Item {
    Line(Vec<u8>),
    Request {
        request: Taken,
        line: Vec<u8>,
    },
    Close,
    #[cfg(feature = "test-hooks")]
    Pad,
}

#[derive(Clone, Copy)]
pub(super) enum Taken {
    Start,
    Query(u64),
    Action(ActionId),
    Submit(SubmitId),
    Suggest(SuggestId),
    Menu(MenuId),
}

/// The writer's control queue; a leaf lock.
pub(super) struct WriterQueue {
    pub(super) items: Mutex<VecDeque<Item>>,
    pub(super) ready: Condvar,
}

impl WriterQueue {
    pub(super) fn push(&self, item: Item) {
        lock(&self.items).push_back(item);
        self.ready.notify_one();
    }

    pub(super) fn pop(&self) -> Item {
        let mut items = lock(&self.items);
        loop {
            if let Some(item) = items.pop_front() {
                return item;
            }
            items = self
                .ready
                .wait(items)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

pub(super) fn has_box_helper(config: &HostConfig) -> bool {
    config.box_helper.as_ref().is_some_and(|p| p.is_file())
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a locked section found to do once every lock is released.
#[derive(Default)]
pub(super) struct After {
    pub(super) preps: Vec<Arc<Plugin>>,
    pub(super) query_failed: Vec<(String, u64)>,
    pub(super) rows: Vec<(String, Arc<PluginRows>)>,
    pub(super) follow_ups: Vec<(String, Option<flash_plugin_protocol::row::FollowUp>, bool)>,
    pub(super) action_messages: Vec<(String, String)>,
    pub(super) action_done: Vec<(String, ActionEnd)>,
    pub(super) submit_done: Vec<(String, Result<SubmitOutcome, ()>)>,
    pub(super) suggest_done: Vec<(String, String, String, Vec<SuggestItem>)>,
    pub(super) manifests: Vec<(String, Arc<Manifest>)>,
    pub(super) reaped: Vec<String>,
    pub(super) script_finished: Vec<(String, String, ScriptOutcome)>,
    pub(super) menus: Vec<(String, Arc<CheckedMenuBar>)>,
    pub(super) menu_failed: Vec<String>,
    pub(super) menu_follow_ups: Vec<(String, Option<flash_plugin_protocol::row::FollowUp>, bool)>,
    pub(super) toasts: Vec<(String, PluginToast)>,
    pub(super) stop_caps: Vec<String>,
    pub(super) states_changed: bool,
}

impl After {
    pub(super) fn has_events(&self) -> bool {
        !self.query_failed.is_empty()
            || !self.rows.is_empty()
            || !self.action_done.is_empty()
            || !self.action_messages.is_empty()
            || !self.submit_done.is_empty()
            || !self.suggest_done.is_empty()
            || !self.script_finished.is_empty()
            || !self.menus.is_empty()
            || !self.menu_failed.is_empty()
            || !self.menu_follow_ups.is_empty()
            || !self.toasts.is_empty()
            || self.states_changed
            || !self.reaped.is_empty()
    }
}

impl Shared {
    pub(super) fn now(&self) -> Duration {
        self.deps.clock.now()
    }

    pub(super) fn limits(&self) -> &flash_plugin_protocol::Limits {
        &self.config.limits
    }

    pub(super) fn line<T: serde::Serialize>(&self, message: &T) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        encode(message, self.limits().message_bytes, &mut out).ok()?;
        Some(out)
    }

    /// Wakes the supervisor, starting it when it is not running. Called with the host lock held;
    /// returns true when the caller must spawn it after releasing the lock.
    pub(super) fn wake_locked(&self, core: &mut Core) -> bool {
        if core.supervisor_running {
            core.wake_pending = true;
            self.wake.notify_all();
            false
        } else {
            core.supervisor_running = true;
            core.wake_pending = true;
            true
        }
    }

    /// Wakes a running supervisor and anyone in `finish_stop`; starts nothing.
    pub(super) fn poke(&self) {
        let mut core = lock(&self.core);
        if core.supervisor_running {
            core.wake_pending = true;
            self.wake.notify_all();
        }
        self.exited.notify_all();
    }

    pub(super) fn nudge(self: &Arc<Self>) {
        let start = {
            let mut core = lock(&self.core);
            self.wake_locked(&mut core)
        };
        if start {
            self.start_supervisor();
        }
    }

    pub(super) fn start_supervisor(self: &Arc<Self>) {
        let shared = Arc::clone(self);
        let spawned = if self.injected_thread_failure() {
            Err(std::io::Error::other("injected thread spawn failure"))
        } else {
            std::thread::Builder::new()
                .name("flash-plugin-supervisor".to_owned())
                .spawn(move || supervise(&shared))
        };
        let mut core = lock(&self.core);
        // An exited supervisor's handle is dropped, never joined: this usually runs on the search
        // thread.
        if let Ok(handle) = spawned {
            core.supervisor = Some(handle);
        } else {
            core.supervisor_running = false;
            self.counts.thread_failures.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[cfg(feature = "test-hooks")]
    pub(super) fn injected_thread_failure(&self) -> bool {
        self.hooks.take_thread_failure()
    }

    #[cfg(not(feature = "test-hooks"))]
    #[expect(clippy::unused_self, reason = "the test-hooks twin reads self")]
    pub(super) fn injected_thread_failure(&self) -> bool {
        false
    }

    pub(super) fn fire(&self, after: After) {
        if !self.events_on.load(Ordering::Acquire) {
            return;
        }
        for (plugin, query_no) in after.query_failed {
            self.events.query_failed(&plugin, query_no);
        }
        for (plugin, rows) in after.rows {
            self.events.rows(&plugin, rows);
        }
        for (plugin, follow_up, refresh) in after.follow_ups {
            self.events.follow_up(&plugin, follow_up, refresh);
        }
        for (plugin, msg) in after.action_messages {
            self.events.action_message(&plugin, msg);
        }
        for (plugin, end) in after.action_done {
            self.events.action_done(&plugin, end);
        }
        for (plugin, outcome) in after.submit_done {
            self.events.submit_done(&plugin, outcome);
        }
        for (plugin, view, field, items) in after.suggest_done {
            self.events.suggest_done(&plugin, &view, &field, items);
        }
        for (plugin, manifest) in after.manifests {
            self.events.manifest(&plugin, manifest);
        }
        for plugin in after.reaped {
            self.events.reaped(&plugin);
        }
        for (plugin, file, outcome) in after.script_finished {
            self.events.script_finished(&plugin, &file, outcome);
        }
        for (plugin, menu) in after.menus {
            self.events.menu(&plugin, menu);
        }
        for plugin in after.menu_failed {
            self.events.menu_failed(&plugin);
        }
        for (plugin, follow_up, refresh) in after.menu_follow_ups {
            self.events.menu_follow_up(&plugin, follow_up, refresh);
        }
        for (plugin, toast) in after.toasts {
            self.events.plugin_toast(&plugin, toast);
        }
        if !after.stop_caps.is_empty() {
            let caps = Arc::clone(&lock(&self.capabilities));
            for plugin in after.stop_caps {
                caps.stop_plugin(&plugin);
            }
        }
        if after.states_changed {
            self.events.states_changed();
        }
    }

    pub(super) fn find(core: &Core, id: &str) -> Option<Arc<Plugin>> {
        core.plugins
            .iter()
            .find(|p| p.id == id && !lock(&p.slot).dropped)
            .cloned()
    }

    pub(super) fn spawn_tracked(
        self: &Arc<Self>,
        name: &str,
        work: impl FnOnce() + Send + 'static,
    ) -> Result<(), ()> {
        let done = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&done);
        if self.injected_thread_failure() {
            self.counts.thread_failures.fetch_add(1, Ordering::Relaxed);
            return Err(());
        }
        let shared = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                work();
                let _core = lock(&shared.core);
                flag.store(true, Ordering::Release);
                shared.exited.notify_all();
                shared.wake.notify_all();
            });
        if let Ok(handle) = spawned {
            let mut core = lock(&self.core);
            core.threads.retain(|t| !t.handle.is_finished());
            core.threads.push(Tracked { handle, done });
            Ok(())
        } else {
            self.counts.thread_failures.fetch_add(1, Ordering::Relaxed);
            Err(())
        }
    }
}

impl Slot {
    pub(super) fn new(
        index: usize,
        installed: Installed,
        has_box_helper: bool,
        menu_bar_enabled: bool,
        commands_enabled: bool,
        now: Duration,
    ) -> Slot {
        let state = if !installed.enabled {
            HostState::Off
        } else if installed.kind == InstalledKind::Box && !has_box_helper {
            HostState::NoBox
        } else {
            HostState::Ready
        };
        let menu_due_at = initial_menu_due(&installed, menu_bar_enabled, now);
        let command_due = initial_command_due(&installed, commands_enabled, now);
        Slot {
            index,
            installed,
            epoch: 0,
            dropped: false,
            reaped_fired: false,
            state,
            crashes: VecDeque::new(),
            respawn_at: Duration::ZERO,
            spawn_wanted: false,
            prep: false,
            proc: None,
            unreaped: 0,
            generation: 0,
            wanted: None,
            retry_at: None,
            action_waiting: None,
            submit_waiting: None,
            suggest_waiting: None,
            reprobe: false,
            stale_retried: false,
            held: false,
            input: None,
            menu_wanted: None,
            menu_retry_at: None,
            menu_failures: 0,
            menu_due_at,
            command_due,
        }
    }

    pub(super) fn running(&self) -> bool {
        self.proc.is_some()
    }

    pub(super) fn can_run(&self) -> bool {
        self.state == HostState::Ready && !self.dropped
    }
}
