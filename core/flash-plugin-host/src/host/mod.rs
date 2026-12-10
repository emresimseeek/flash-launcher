//! [`ThreadHost`]: three std threads per running plugin (reader, writer, stderr drain), one lazy
//! supervisor for every deadline, and a short-lived prep thread per spawn.
//!
//! Lock order: the host lock (`Shared::core`), then a plugin's slot mutex, then a process's kill
//! cell; the writer queues and the plugin logs are leaf locks. No lock is held across a pipe write,
//! a child wait, a folder check or discovery, no thread is spawned under the host lock, and
//! [`HostEvents`] is called only with every lock released.

mod io;
mod prep;
mod process_host;
mod pump;
mod respond;
mod scripts;
mod state;
mod supervisor;

use std::collections::HashMap;
#[cfg(feature = "test-hooks")]
use std::sync::atomic::Ordering;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use flash_plugin_protocol::message::{FlashNotification, JsonRpc, SettingsParams};
use flash_plugin_protocol::system_caps::EnvInfo;
use serde_json::{Map, Value};

#[cfg(feature = "test-hooks")]
use crate::api::NodeFound;
use crate::api::{
    FolderCheck, HostClock, HostConfig, HostEvents, ManifestRead, NodeDiscovery, Spawn,
};
use crate::capability::{CapabilityServer, NoopCapabilityServer};
use crate::compile_queue::CompileQueue;

#[cfg(feature = "test-hooks")]
use self::prep::HostProbe;
use self::pump::ask_stop;
use self::state::{After, Core, Item, Phase, Plugin, Shared, Slot, lock};

/// What the host is given.
pub struct Deps {
    /// Starts processes.
    pub spawn: Arc<dyn Spawn>,
    /// Time.
    pub clock: Arc<dyn HostClock>,
    /// The folder hash check.
    pub folders: Arc<dyn FolderCheck>,
    /// The plugin.json reader.
    pub manifests: Arc<dyn ManifestRead>,
    /// Node discovery.
    pub node: Arc<dyn NodeDiscovery>,
}

/// The std-thread host.
pub struct ThreadHost {
    shared: Arc<Shared>,
}

/// What the host counted; flash-core logs these numbers, never a plugin's id or text.
#[derive(Debug, Default)]
pub struct Counts {
    /// Crashes of any kind.
    pub crashes: AtomicU64,
    /// Requests that ran past their deadline.
    pub timeouts: AtomicU64,
    /// Lines on stdout that were not JSON.
    pub not_json: AtomicU64,
    /// `run` actions replaced while one waited.
    pub dropped_runs: AtomicU64,
    /// Thread spawns that failed.
    pub thread_failures: AtomicU64,
    /// stderr and `log` lines dropped by the caps.
    pub dropped_output: AtomicU64,
    /// Rows and actions a reply lost to the checks.
    pub dropped_elements: AtomicU64,
}

impl ThreadHost {
    /// A host with nothing installed: no thread runs until a plugin is needed.
    #[must_use]
    pub fn new(config: HostConfig, deps: Deps, events: Arc<dyn HostEvents>) -> ThreadHost {
        ThreadHost {
            shared: Arc::new(Shared {
                config,
                deps,
                env: Mutex::new(EnvInfo::default()),
                capabilities: Mutex::new(Arc::new(NoopCapabilityServer)),
                compile_queue: CompileQueue::new(),
                events,
                events_on: AtomicBool::new(true),
                output_on: Arc::new(AtomicBool::new(false)),
                core: Mutex::new(Core {
                    plugins: Vec::new(),
                    supervisor_running: false,
                    supervisor: None,
                    wake_pending: false,
                    stopping: false,
                    threads: Vec::new(),
                    node: None,
                    last_probe: None,
                    discovering: false,
                    runner: None,
                    probes: Vec::new(),
                    scripts: Vec::new(),
                    script_runs: Vec::new(),
                    dropped_script_reaps: HashMap::new(),
                }),
                wake: Condvar::new(),
                exited: Condvar::new(),
                counts: Counts::default(),
                #[cfg(feature = "test-hooks")]
                hooks: crate::fake::Hooks::default(),
            }),
        }
    }

    /// Replaces the capability server used to handle protocol 1.1 capability requests.
    pub fn set_capabilities(&self, capabilities: Arc<dyn CapabilityServer>) {
        *lock(&self.shared.capabilities) = capabilities;
    }

    /// What the host counted so far.
    #[must_use]
    pub fn counts(&self) -> &Counts {
        &self.shared.counts
    }

    /// Runs `update` on the plugin's slot under the lock order, then wakes or starts the
    /// supervisor; the supervisor is spawned only after both locks are released.
    fn with_slot(
        &self,
        id: &str,
        update: impl FnOnce(&Shared, &Plugin, &mut Slot, Duration, &mut After) -> bool,
    ) {
        let shared = &self.shared;
        let mut after = After::default();
        let start = {
            let mut core = lock(&shared.core);
            if core.stopping {
                return;
            }
            let Some(plugin) = Shared::find(&core, id) else {
                return;
            };
            let now = shared.now();
            let wake = {
                let mut slot = lock(&plugin.slot);
                update(shared, &plugin, &mut slot, now, &mut after)
            };
            wake && shared.wake_locked(&mut core)
        };
        if start {
            shared.start_supervisor();
        }
        shared.fire(after);
    }

    #[cfg(feature = "test-hooks")]
    /// Test hooks: the fake clock's view, thread counts and the writer pad.
    #[must_use]
    pub fn hooks(&self) -> crate::fake::HostView<'_> {
        crate::fake::HostView { host: self }
    }

    #[cfg(feature = "test-hooks")]
    pub(crate) fn live_threads(&self) -> (bool, usize) {
        let core = lock(&self.shared.core);
        let live = core
            .threads
            .iter()
            .filter(|t| !t.done.load(Ordering::Acquire))
            .count();
        (core.supervisor_running, live)
    }

    #[cfg(feature = "test-hooks")]
    pub(crate) fn shared_hooks(&self) -> &crate::fake::Hooks {
        &self.shared.hooks
    }

    #[cfg(feature = "test-hooks")]
    pub(crate) fn discover_with(&self, discovery: &dyn NodeDiscovery) -> NodeFound {
        let probe = HostProbe {
            shared: &self.shared,
        };
        discovery.discover(&probe, self.shared.limits())
    }

    #[cfg(feature = "test-hooks")]
    pub(crate) fn any_probe_in_slow_phase(&self) -> bool {
        let core = lock(&self.shared.core);
        core.probes.iter().any(|p| p.is_in_slow_phase())
    }

    #[cfg(feature = "test-hooks")]
    pub(crate) fn pad(&self, id: &str) {
        let core = lock(&self.shared.core);
        if let Some(plugin) = Shared::find(&core, id)
            && let Some(proc) = lock(&plugin.slot).proc.as_ref()
        {
            proc.writer.push(Item::Pad);
        }
    }
}

impl ThreadHost {
    fn apply_settings_change(
        &self,
        plugin_id: &str,
        settings: Arc<Map<String, Value>>,
        secret_values: Vec<String>,
        secrets_needs_setup: Option<bool>,
    ) {
        let shared = &self.shared;
        let mut after = After::default();
        let wake = {
            let mut core = lock(&shared.core);
            let Some(plugin) = core
                .plugins
                .iter()
                .find(|p| p.id == plugin_id && !lock(&p.slot).dropped)
                .cloned()
            else {
                return;
            };
            plugin.log.set_secrets(secret_values);
            let now = shared.now();
            let mut slot = lock(&plugin.slot);
            slot.installed.settings = settings;
            let stop = if secrets_needs_setup == Some(true) {
                plugin.secrets.provide(true);
                true
            } else {
                if secrets_needs_setup == Some(false) {
                    plugin.secrets.provide(false);
                }
                if let Some(proc) = slot.proc.as_ref() {
                    if proc.handles_settings_changed && matches!(proc.phase, Phase::Ready) {
                        if let Some(line) = shared.line(&FlashNotification::SettingsChanged {
                            jsonrpc: JsonRpc::V2,
                            params: SettingsParams {
                                settings: (*slot.installed.settings).clone(),
                            },
                        }) {
                            proc.writer.push(Item::Line(line));
                        }
                        false
                    } else {
                        true
                    }
                } else {
                    false
                }
            };
            if stop {
                ask_stop(shared, &plugin.id, &mut slot, now, &mut after);
            }
            drop(slot);
            stop && shared.wake_locked(&mut core)
        };
        if wake {
            shared.start_supervisor();
        }
        shared.fire(after);
    }
}
