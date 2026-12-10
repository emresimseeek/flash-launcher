//! The plugin loader: a short-lived thread that reads every installed folder's plugin.json, so a
//! plugin folder on a dead network volume never blocks launch or a config reload. At most one
//! runs; a load asked for while it runs follows it. A load that changes nothing tells nobody.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;

use tracing::warn;

use super::config::folder_key;
use super::scripts::read_script_folder;
use super::service::{ExternalPlugins, lock};

#[derive(Default)]
struct LoaderState {
    is_running: bool,
    is_queued: bool,
    handle: Option<JoinHandle<()>>,
}

/// The loader's run state and its stop flag.
#[derive(Default)]
pub struct Loader {
    state: Mutex<LoaderState>,
    idle: Condvar,
    stopped: AtomicBool,
}

impl Loader {
    /// Whether the core's free began: nothing more is changed, deleted or posted.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    /// Sets the stop flag; the loader checks it before every change.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
    }

    /// Waits until no load runs or `deadline` passes; a loader still blocked in a read is then
    /// detached, never joined.
    pub fn wait_idle(&self, deadline: Instant) {
        let mut state = lock(&self.state);
        while state.is_running {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            state = self
                .idle
                .wait_timeout(state, deadline - now)
                .map_or_else(|e| e.into_inner().0, |(s, _)| s);
        }
        if let Some(handle) = state.handle.take()
            && handle.is_finished()
        {
            let _ = handle.join();
        }
    }
}

impl ExternalPlugins {
    /// Asks for a load: starts the loader, or queues one behind the running one.
    pub(super) fn queue_load(self: &Arc<Self>) {
        if self.loader.is_stopped() || self.wired.get().is_none() {
            return;
        }
        let mut state = lock(&self.loader.state);
        if state.is_running {
            state.is_queued = true;
            return;
        }
        state.is_running = true;
        let service = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("flash-plugins-load".to_owned())
            .spawn(move || service.load_until_idle());
        match spawned {
            Ok(handle) => {
                // A finished loader's handle is dropped here; it never joins on this caller.
                state.handle = Some(handle);
            }
            Err(err) => {
                state.is_running = false;
                let core_id = self.wired.get().map_or(0, |w| w.core_id);
                warn!(target: "flash::plugins", core_id, kind = ?err.kind(), "the plugin loader did not start");
            }
        }
    }

    fn load_until_idle(&self) {
        loop {
            self.drain_dev_repins();
            self.load_once();
            self.drain_dev_repins();
            let mut state = lock(&self.loader.state);
            if state.is_queued && !self.loader.is_stopped() {
                state.is_queued = false;
                continue;
            }
            state.is_running = false;
            drop(state);
            self.loader.idle.notify_all();
            return;
        }
    }

    /// One load: the set follows the config at once, then each manifest read in config order
    /// updates it, and the orphan data folders go once every entry was read.
    fn load_once(&self) {
        let Some(wired) = self.wired.get() else {
            return;
        };
        let config = {
            let mut set = self.set_state();
            if self.loader.is_stopped() {
                return;
            }
            // Read under the lock, so no install or remove that returned before is undone.
            let config = self.config.load_full();
            let store_folders =
                super::installed::store_folder_entries(&config, Some(&wired.data_dir));
            let kept_plugins: std::collections::HashSet<String> = config
                .local
                .iter()
                .chain(config.box_plugins.iter())
                .map(|(f, _)| folder_key(f))
                .chain(store_folders.iter().map(|(_, f, _)| folder_key(f)))
                .collect();
            let kept_scripts: std::collections::HashSet<String> =
                config.scripts.iter().map(|(f, _)| folder_key(f)).collect();
            set.manifests
                .retain(|folder, _| kept_plugins.contains(folder));
            set.script_folders
                .retain(|folder, _| kept_scripts.contains(folder));
            self.sync_host(&mut set);
            config
        };
        self.refresh();
        let store_folders = super::installed::store_folder_entries(&config, Some(&wired.data_dir));
        for (folder, is_box) in config
            .local
            .iter()
            .map(|(f, _)| (f.as_str(), false))
            .chain(config.box_plugins.iter().map(|(f, _)| (f.as_str(), true)))
            .chain(store_folders.iter().map(|(_, f, _)| (f.as_str(), true)))
        {
            if self.loader.is_stopped() {
                return;
            }
            let key = folder_key(folder);
            let epoch = self.set_state().read_epochs.get(&key).copied();
            let read = if is_box {
                self.manifests.read_box(Path::new(folder))
            } else {
                self.manifests.read(Path::new(folder))
            }
            .map(Arc::new);
            let mut set = self.set_state();
            if self.loader.is_stopped() {
                return;
            }
            let overtaken = set.read_epochs.get(&key).copied() != epoch;
            if overtaken || set.manifests.get(&key) == Some(&read) {
                continue;
            }
            set.manifests.insert(key, read);
            self.sync_host(&mut set);
            drop(set);
            self.refresh();
        }
        for (folder, _) in &config.scripts {
            if self.loader.is_stopped() {
                return;
            }
            let key = folder_key(folder);
            let epoch = self.set_state().script_read_epochs.get(&key).copied();
            let read = read_script_folder(Path::new(folder));
            let mut set = self.set_state();
            if self.loader.is_stopped() {
                return;
            }
            let overtaken = set.script_read_epochs.get(&key).copied() != epoch;
            if overtaken {
                continue;
            }
            if let Ok(ref report) = read
                && report.other_os_count > 0
            {
                tracing::debug!(
                    target: "flash::plugins",
                    core_id = wired.core_id,
                    other_os = report.other_os_count,
                    "skipped script commands for another OS"
                );
            }
            set.script_folders.insert(key, read);
            self.sync_host(&mut set);
            drop(set);
            self.refresh();
        }
        let set = self.set_state();
        if !self.loader.is_stopped() {
            self.sweep_orphans(wired, &set);
        }
        drop(set);
        if !self.loader.is_stopped() {
            self.restore_enabled_menus();
        }
    }
}
