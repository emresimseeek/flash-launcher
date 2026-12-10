//! A fake process host that records every call and lets a test play the host's events, and the
//! fixtures the local-plugin tests share.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use flash_plugin_host::manifest_io::ManifestProblem;
use flash_plugin_host::{
    HostEvents, HostState, Installed, PluginRows, PluginStatus, ProcessHost, RichQuery,
};
use flash_plugin_protocol::manifest::Manifest;
use flash_plugin_protocol::row::{QueryResult, check_rows};
use flash_testkit::Scratch;
use serde_json::Value;

use super::hash::FolderHasher;
use super::service::ExternalDeps;
use super::wiring::{FolderPin, ManifestSource};
use crate::abi::Scope;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig};
use crate::search::SearchRequest;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::start::{T0, config};

/// One call the core made into the host.
#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    Installed(Vec<(String, bool)>),
    Want(String, u64, String),
    Prewarm(String),
    Run(String, String, String, Option<Value>),
    Refresh(String, u64),
    SetEnabled(String, bool),
    SettingsChanged(String),
    Output(bool),
    MaskLogToken(String, String),
    BeginStop,
    FinishStop,
}

/// Records calls; the test sets states and fires events.
#[derive(Default)]
pub struct FakeHost {
    pub calls: Mutex<Vec<Call>>,
    // The `multiline` flag of each query, by query number, kept beside `calls` so the many tests
    // that match `Call::Want` stay as they are.
    multiline: Mutex<Vec<(u64, bool)>>,
    statuses: Mutex<Vec<PluginStatus>>,
    events: OnceLock<Arc<dyn HostEvents>>,
    capabilities: OnceLock<Arc<dyn flash_plugin_host::capability::CapabilityServer>>,
    changed: Condvar,
}

impl FakeHost {
    fn record(&self, call: Call) {
        self.calls.lock().unwrap().push(call);
        self.changed.notify_all();
    }

    pub fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }

    /// The `multiline` flag the core sent with query `query_no`.
    pub fn multiline_of(&self, query_no: u64) -> Option<bool> {
        let flags = self.multiline.lock().unwrap();
        flags
            .iter()
            .find(|(n, _)| *n == query_no)
            .map(|(_, on)| *on)
    }

    /// Waits until a recorded call matches.
    pub fn wait_for(&self, what: &str, matches: impl Fn(&Call) -> bool) -> Call {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut calls = self.calls.lock().unwrap();
        loop {
            if let Some(call) = calls.iter().find(|c| matches(c)) {
                return call.clone();
            }
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "no {what} call: {calls:?}");
            calls = self.changed.wait_timeout(calls, left).unwrap().0;
        }
    }

    pub fn events(&self) -> Arc<dyn HostEvents> {
        Arc::clone(self.events.get().expect("the core built its host"))
    }

    pub fn capabilities(&self) -> Arc<dyn flash_plugin_host::capability::CapabilityServer> {
        Arc::clone(self.capabilities.get().expect("the core built its host"))
    }

    /// Sets one plugin's state as the host decides it, then tells the core.
    pub fn set_state(&self, id: &str, state: HostState, running: bool) {
        {
            let mut statuses = self.statuses.lock().unwrap();
            if let Some(s) = statuses.iter_mut().find(|s| s.id == id) {
                s.state = state;
                s.running = running;
            }
        }
        self.events().states_changed();
    }

    /// A reply with these `(row id, title)` rows for query `query_no`.
    pub fn reply(&self, id: &str, query_no: u64, rows: &str) {
        self.events().rows(id, Arc::new(rows_of(query_no, rows)));
    }
}

/// Checked rows from a JSON `rows` array, as the host hands them over.
pub fn rows_of(query_no: u64, rows: &str) -> PluginRows {
    let result: QueryResult = serde_json::from_str(&format!("{{\"rows\":{rows}}}")).unwrap();
    PluginRows {
        query_no,
        text: String::new(),
        rows: check_rows(result),
    }
}

impl ProcessHost for FakeHost {
    fn set_installed(&self, installed: Vec<Installed>) {
        {
            let mut statuses = self.statuses.lock().unwrap();
            let old = std::mem::take(&mut *statuses);
            *statuses = installed
                .iter()
                .map(|i| {
                    let kept = old.iter().find(|s| s.id == i.id);
                    PluginStatus {
                        id: i.id.clone(),
                        // As the thread host does: a plugin turned on is ready again.
                        state: match kept.map(|s| &s.state) {
                            _ if !i.enabled => HostState::Off,
                            Some(HostState::Off) | None => HostState::Ready,
                            Some(state) => state.clone(),
                        },
                        running: kept.is_some_and(|s| s.running),
                    }
                })
                .collect();
        }
        self.record(Call::Installed(
            installed
                .iter()
                .map(|i| (i.id.clone(), i.enabled))
                .collect(),
        ));
        // As the thread host does: every call reports a state change, with no lock held.
        self.events().states_changed();
    }

    fn want(&self, plugin: &str, query_no: u64, text: &str) {
        self.record(Call::Want(plugin.to_owned(), query_no, text.to_owned()));
    }

    fn want_rich(&self, plugin: &str, query_no: u64, text: &str, opts: RichQuery<'_>) {
        self.multiline
            .lock()
            .unwrap()
            .push((query_no, opts.multiline));
        self.want(plugin, query_no, text);
    }

    fn prewarm(&self, plugin: &str) {
        self.record(Call::Prewarm(plugin.to_owned()));
    }

    fn run(&self, plugin: &str, row: &str, action: &str, data: Option<Value>) {
        self.record(Call::Run(
            plugin.to_owned(),
            row.to_owned(),
            action.to_owned(),
            data,
        ));
    }

    fn refresh(&self, plugin: &str, query_no: u64) {
        self.record(Call::Refresh(plugin.to_owned(), query_no));
    }

    fn set_enabled(&self, plugin: &str, enabled: bool) {
        if !enabled {
            let mut statuses = self.statuses.lock().unwrap();
            if let Some(s) = statuses.iter_mut().find(|s| s.id == plugin) {
                s.running = false;
                s.state = HostState::Off;
            }
        }
        self.record(Call::SetEnabled(plugin.to_owned(), enabled));
    }

    fn settings_changed(
        &self,
        plugin: &str,
        _settings: Arc<serde_json::Map<String, Value>>,
        _secret_values: Vec<String>,
    ) {
        self.record(Call::SettingsChanged(plugin.to_owned()));
    }

    fn set_plugin_output(&self, on: bool) {
        self.record(Call::Output(on));
    }

    fn mask_log_token(&self, plugin: &str, token: &str) {
        self.record(Call::MaskLogToken(plugin.to_owned(), token.to_owned()));
    }

    fn states(&self) -> Vec<PluginStatus> {
        self.statuses.lock().unwrap().clone()
    }

    fn begin_stop(&self) {
        self.record(Call::BeginStop);
    }

    fn finish_stop(&self, _within: Duration) {
        self.record(Call::FinishStop);
    }
}

/// A manifest reader that blocks on a gate the test opens, and counts the threads it ran on.
#[derive(Default)]
pub struct GatedManifests {
    pub open: Mutex<bool>,
    opened: Condvar,
    pub readers: Mutex<Vec<std::thread::ThreadId>>,
}

impl GatedManifests {
    pub fn release(&self) {
        *self.open.lock().unwrap() = true;
        self.opened.notify_all();
    }
}

impl ManifestSource for GatedManifests {
    fn read(&self, folder: &Path) -> Result<Manifest, ManifestProblem> {
        self.readers
            .lock()
            .unwrap()
            .push(std::thread::current().id());
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.opened.wait(open).unwrap();
        }
        drop(open);
        flash_plugin_host::manifest_io::read_manifest(folder)
    }
}

/// One core over a fake host.
pub struct Fixture {
    pub core: Core,
    pub rx: Receiver<Got>,
    pub host: Arc<FakeHost>,
    pub data: Scratch,
    pub plugins: Scratch,
}

/// Deps with this host and manifest reader; the hash is the real one.
pub fn deps(host: &Arc<FakeHost>, manifests: Arc<dyn ManifestSource>) -> ExternalDeps {
    let fake = Arc::clone(host);
    ExternalDeps {
        manifests,
        pins: Arc::new(FolderHasher::default()) as Arc<dyn FolderPin>,
        host: Box::new(move |wiring| {
            let _ = fake.events.set(wiring.events);
            let _ = fake.capabilities.set(wiring.capabilities);
            fake as Arc<dyn ProcessHost>
        }),
    }
}

/// A core whose data folder may hold `config` first.
pub fn fixture_with(name: &str, config_toml: &str, manifests: Arc<dyn ManifestSource>) -> Fixture {
    fixture_configured(name, config_toml, manifests, |_| {})
}

/// A core with plugin views and visuals on, as an app that shows the multiline editor runs it.
pub fn visuals_fixture(name: &str) -> Fixture {
    fixture_configured(name, "", Arc::new(super::wiring::DiskManifests), |config| {
        config.plugin_views = true;
        config.plugin_visuals = true;
    })
}

fn fixture_configured(
    name: &str,
    config_toml: &str,
    manifests: Arc<dyn ManifestSource>,
    configure: impl FnOnce(&mut CoreConfig),
) -> Fixture {
    let data = Scratch::new("flash-core-plugins", name);
    let plugins = Scratch::new("flash-core-plugin-folders", name);
    if !config_toml.is_empty() {
        std::fs::write(data.path().join("config.toml"), config_toml).unwrap();
    }
    let host = Arc::new(FakeHost::default());
    let (sink, rx) = channel_sink();
    let clock = Arc::new(CoreClock::fixed(T0));
    let mut core_config = config(data.path(), Some(sink), &clock);
    configure(&mut core_config);
    let core = Core::with_external(core_config, deps(&host, manifests)).unwrap();
    Fixture {
        core,
        rx,
        host,
        data,
        plugins,
    }
}

pub fn fixture(name: &str) -> Fixture {
    fixture_with(name, "", Arc::new(super::wiring::DiskManifests))
}

/// Writes a plugin folder `name` with this plugin.json and a main file.
pub fn plugin_folder(root: &Path, name: &str, manifest: &str) -> PathBuf {
    let folder = root.join(name);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("plugin.json"), manifest).unwrap();
    std::fs::write(folder.join("main.mts"), "export default {};\n").unwrap();
    folder
}

/// A valid manifest for `id` with `keyword`.
pub fn manifest(id: &str, name: &str, keyword: &str) -> String {
    format!(
        r#"{{"id":"{id}","name":"{name}","version":"1.0.0","description":"About {name}","api":"1.0","keyword":"{keyword}","runtime":"node","main":"main.mts"}}"#
    )
}

pub fn path_str(path: &Path) -> &str {
    path.to_str().unwrap()
}

impl Fixture {
    /// Installs a fresh plugin folder and returns it.
    pub fn install(&self, name: &str, id: &str, keyword: &str) -> PathBuf {
        let folder = plugin_folder(self.plugins.path(), name, &manifest(id, name, keyword));
        self.core.plugin_install(path_str(&folder)).unwrap();
        folder
    }

    /// Runs a search and returns its block's query and block numbers and titles.
    pub fn search(&self, text: &str, scope: Scope, plugin: &str) -> (u64, u64, Vec<String>) {
        let n = self
            .core
            .search(&SearchRequest {
                text,
                scope,
                limit: 0,
                offset: 0,
                plugin,
                clip_kinds: 0,
                tag: "",
            })
            .unwrap();
        self.wait_block(n)
    }

    pub fn wait_block(&self, n: u64) -> (u64, u64, Vec<String>) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match self
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(Got::Results {
                    query_no,
                    block_no,
                    titles,
                    ..
                }) if query_no == n => return (query_no, block_no, titles),
                Ok(_) => {}
                Err(e) => panic!("no block for query {n}: {e}"),
            }
        }
    }

    /// Waits for an event the test names.
    pub fn wait_got(&self, what: &str, matches: impl Fn(&Got) -> bool) -> Got {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match self
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(got) if matches(&got) => return got,
                Ok(_) => {}
                Err(e) => panic!("no {what}: {e}"),
            }
        }
    }

    /// The plugin list as `(state, flags, id, detail)`.
    pub fn list(&self) -> Vec<(u32, u32, String, String)> {
        let block = self.core.plugin_list().unwrap();
        list_records(&block)
    }

    /// Waits until the list says what `matches` wants.
    pub fn wait_list(&self, what: &str, matches: impl Fn(&[(u32, u32, String, String)]) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !matches(&self.list()) {
            assert!(
                Instant::now() < deadline,
                "list never {what}: {:?}",
                self.list()
            );
            std::thread::yield_now();
        }
    }
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// `(state, flags, id, detail)` of every record of a plugin list block.
pub fn list_records(block: &[u8]) -> Vec<(u32, u32, String, String)> {
    let count = u32_at(block, 4) as usize;
    let size = u32_at(block, 8) as usize;
    let text = u32_at(block, 16) as usize;
    let read = |at: usize| {
        let (off, len) = (u32_at(block, at) as usize, u32_at(block, at + 4) as usize);
        String::from_utf8(block[text + off..text + off + len].to_vec()).unwrap()
    };
    (0..count)
        .map(|i| {
            let r = crate::lists::LIST_HEADER_LEN + i * size;
            (
                u32_at(block, r),
                u32_at(block, r + 4),
                read(r + 8),
                read(r + 56),
            )
        })
        .collect()
}
