//! The installed local plugins of one core: install, remove, turning on and off, the published
//! view the two registry entries read, and the host that runs them.
//!
//! Lock order: the install/remove lock (`set`), then the publish lock, then the host's own. The
//! rows-slot map is a leaf. No lock is held across a manifest read or a hash, so a plugin folder
//! on a dead volume blocks only the call that reads it.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};

use arc_swap::{ArcSwap, ArcSwapOption};
use flash_plugin_host::{HostConfig, Installed, InstalledScripts, ProcessHost, RunStop};
use flash_plugin_protocol::commands::CommandMode;

use super::Attach;
use super::capabilities::CoreCapabilityServer;
use super::commands_meta::{
    CommandMetaStore, PendingCommandArgs, build_command_rows, same_command_row,
};
use super::config::{PluginsConfig, folder_key};
use super::entries::InstalledView;
use super::events::Events;
use super::hash::FolderHasher;
use super::installed::{
    EvalContext, Manifests, PluginEntry, THIS_OS, build_entries, host_script_set, host_set,
    same_script_row, same_shown,
};
use super::loader::Loader;
use super::rows::RowsSlot;
use super::scripts::{InlineOutputCache, ScriptFolderRead, ScriptFolders};
use super::secrets::SecretsStore;
use super::trust_service::StagedGit;
use super::wiring::{
    DiskManifests, FolderPin, HostFactory, HostWiring, ManifestSource, production_limits,
    thread_host,
};
use crate::clock::CoreClock;
use crate::dangling::Dangling;
use crate::error::Error;
use crate::notice::Notice;
use crate::search::Shared;
use crate::settings::{SettingsService, Table};

/// What the service reads plugin folders with and how its host is built.
pub struct ExternalDeps {
    /// Reads plugin.json.
    pub manifests: Arc<dyn ManifestSource>,
    /// Hashes a folder at install.
    pub pins: Arc<dyn FolderPin>,
    /// Builds the host.
    pub host: HostFactory,
}

impl ExternalDeps {
    /// The disk, the blake3 hash with its cache, and real processes.
    #[must_use]
    pub fn production() -> ExternalDeps {
        let hasher = Arc::new(FolderHasher::default());
        ExternalDeps {
            manifests: Arc::new(DiskManifests),
            pins: Arc::clone(&hasher) as Arc<dyn FolderPin>,
            host: thread_host(hasher),
        }
    }
}

pub(super) struct Wired {
    pub(super) host: Arc<dyn ProcessHost>,
    pub(super) capabilities: Arc<CoreCapabilityServer>,
    pub(super) host_gate: Arc<super::host_gate::HostGate>,
    pub(super) host_rpc: Arc<super::host_rpc::PluginHostRpc>,
    pub(super) core_caps: Arc<super::core_caps::CoreSystemCaps>,
    pub(super) search: Arc<Shared>,
    pub(super) settings: Weak<SettingsService>,
    pub(super) dangling: Weak<Dangling>,
    pub(super) data_dir: PathBuf,
    pub(super) core_id: u64,
}

impl Wired {
    pub(super) fn settings_arc(&self) -> Option<Arc<SettingsService>> {
        self.settings.upgrade()
    }
}

/// Guarded by the install/remove lock.
#[derive(Default)]
pub(super) struct SetState {
    pub(super) manifests: Manifests,
    pub(super) script_folders: ScriptFolders,
    pub(super) given: Vec<Installed>,
    pub(super) given_scripts: Vec<InstalledScripts>,
    pub(super) script_changed: HashSet<String>,
    // Plugins dropped from the host whose process is not reaped yet, by id: their data folder is
    // still a process's working directory.
    pub(super) awaiting_reap: HashMap<String, usize>,
    // Bumped by every manifest an install or a spawn read, by folder key: a loader read that
    // started before it is older and must not replace it.
    pub(super) read_epochs: HashMap<String, u64>,
    pub(super) script_read_epochs: HashMap<String, u64>,
}

impl SetState {
    /// Records a manifest read outside the loader, which a loader read in flight must not undo.
    pub(super) fn newer_read(&mut self, key: String, read: super::installed::ManifestRead) {
        *self.read_epochs.entry(key.clone()).or_default() += 1;
        self.manifests.insert(key, read);
    }

    /// Records a script folder read outside the loader.
    pub(super) fn newer_script_read(&mut self, key: String, read: ScriptFolderRead) {
        *self.script_read_epochs.entry(key.clone()).or_default() += 1;
        self.script_folders.insert(key, read);
    }

    /// Forgets a removed folder's manifest; a loader read in flight must not bring it back.
    pub(super) fn forget(&mut self, key: &str) {
        *self.read_epochs.entry(key.to_owned()).or_default() += 1;
        self.manifests.remove(key);
    }

    /// Forgets a removed script folder.
    pub(super) fn forget_scripts(&mut self, key: &str, id: &str) {
        *self.script_read_epochs.entry(key.to_owned()).or_default() += 1;
        self.script_folders.remove(key);
        self.script_changed.remove(id);
    }
}

/// Cached effective settings map and `NEEDS_SETUP` flag per plugin id for reload diffing.
pub(super) type EffectiveSnapshot = (serde_json::Map<String, serde_json::Value>, bool);

/// The installed local plugins of one core.
pub struct ExternalPlugins {
    pub(super) view: ArcSwap<InstalledView>,
    pub(super) config: ArcSwap<PluginsConfig>,
    // The manifests as of the last change under the install/remove lock, for rebuilds that run
    // on a host thread inside a call that holds that lock.
    pub(super) read: ArcSwap<Manifests>,
    pub(super) read_scripts: ArcSwap<ScriptFolders>,
    pub(super) script_changed_view: ArcSwap<HashSet<String>>,
    pub(super) node: Arc<ArcSwapOption<PathBuf>>,
    pub(super) set: Mutex<SetState>,
    publish: Mutex<()>,
    pub(super) slots: Mutex<HashMap<String, Arc<RowsSlot>>>,
    pub(super) manifests: Arc<dyn ManifestSource>,
    pub(super) pins: Arc<dyn FolderPin>,
    pub(super) factory: Mutex<Option<HostFactory>>,
    pub(super) wired: OnceLock<Wired>,
    pub(super) output_on: AtomicBool,
    pub(super) loader: Loader,
    pub(super) secrets: Mutex<SecretsStore>,
    pub(super) secrets_enabled: AtomicBool,
    pub(super) staged_git: Mutex<HashMap<String, StagedGit>>,
    pub(super) git_bin: Mutex<Option<PathBuf>>,
    pub(super) active_git_stops: Mutex<Vec<Arc<RunStop>>>,
    pub(super) git_fetches_in_flight: AtomicUsize,
    pub(super) last_effective_settings: Mutex<HashMap<String, EffectiveSnapshot>>,
    pub(super) store_revoked: Mutex<std::collections::BTreeSet<String>>,
    pub(super) on_store_presence: OnceLock<Arc<dyn Fn(bool) + Send + Sync>>,
    pub(super) pages: Arc<super::pages::PageStore>,
    pub(super) images: super::images::ImageResolver,
    pub(super) views_enabled: AtomicBool,
    pub(super) menu_bar_enabled: AtomicBool,
    pub(super) create_plugin_enabled: AtomicBool,
    pub(super) menus: super::menu::PluginMenus,
    pub(super) last_input_source: Mutex<HashMap<String, flash_plugin_protocol::menu::InputSource>>,
    pub(super) dev_watch: Arc<dyn super::dev_watch::DevWatch>,
    pub(super) pending_repins: Mutex<Vec<PathBuf>>,
    pub(super) clock: OnceLock<Arc<CoreClock>>,
    pub(super) web_panel_enabled: AtomicBool,
    pub(super) plugin_oauth_enabled: AtomicBool,
    pub(super) commands_enabled: AtomicBool,
    pub(super) rich_ui_enabled: AtomicBool,
    pub(super) visuals_enabled: AtomicBool,
    pub(super) command_meta: Arc<CommandMetaStore>,
    pub(super) pending_command_args: Arc<PendingCommandArgs>,
    pub(super) active_commands: Mutex<HashMap<String, Option<String>>>,
    pub(super) oauth: OnceLock<Arc<crate::oauth::OAuthService>>,
    pub(super) inline_cache: Arc<InlineOutputCache>,
}

pub(super) use crate::sync::lock;

/// A plugin data folder's name: the id with `/` as `_`, which no id holds, so it maps back.
#[must_use]
pub fn data_folder_name(id: &str) -> String {
    id.replace('/', "_")
}

impl ExternalPlugins {
    /// A service with nothing installed and no host yet.
    #[must_use]
    pub fn new(deps: ExternalDeps) -> Arc<ExternalPlugins> {
        Arc::new(ExternalPlugins {
            view: ArcSwap::from_pointee(InstalledView::build(Vec::new(), Vec::new(), None)),
            config: ArcSwap::from_pointee(PluginsConfig::default()),
            read: ArcSwap::from_pointee(Manifests::new()),
            read_scripts: ArcSwap::from_pointee(ScriptFolders::new()),
            script_changed_view: ArcSwap::from_pointee(HashSet::new()),
            node: Arc::new(ArcSwapOption::empty()),
            set: Mutex::new(SetState::default()),
            publish: Mutex::new(()),
            slots: Mutex::new(HashMap::new()),
            manifests: deps.manifests,
            pins: deps.pins,
            factory: Mutex::new(Some(deps.host)),
            wired: OnceLock::new(),
            output_on: AtomicBool::new(false),
            loader: Loader::default(),
            secrets: Mutex::new(SecretsStore::default()),
            secrets_enabled: AtomicBool::new(false),
            staged_git: Mutex::new(HashMap::new()),
            git_bin: Mutex::new(None),
            active_git_stops: Mutex::new(Vec::new()),
            git_fetches_in_flight: AtomicUsize::new(0),
            last_effective_settings: Mutex::new(HashMap::new()),
            store_revoked: Mutex::new(std::collections::BTreeSet::new()),
            on_store_presence: OnceLock::new(),
            pages: Arc::new(super::pages::PageStore::default()),
            images: super::images::ImageResolver::new(),
            views_enabled: AtomicBool::new(false),
            menu_bar_enabled: AtomicBool::new(false),
            create_plugin_enabled: AtomicBool::new(false),
            menus: super::menu::PluginMenus::new(),
            last_input_source: Mutex::new(HashMap::new()),
            dev_watch: Arc::new(super::dev_watch::FsDevWatch::new()),
            pending_repins: Mutex::new(Vec::new()),
            clock: OnceLock::new(),
            web_panel_enabled: AtomicBool::new(false),
            plugin_oauth_enabled: AtomicBool::new(false),
            commands_enabled: AtomicBool::new(false),
            rich_ui_enabled: AtomicBool::new(false),
            visuals_enabled: AtomicBool::new(false),
            command_meta: Arc::new(CommandMetaStore::new()),
            pending_command_args: Arc::new(PendingCommandArgs::default()),
            active_commands: Mutex::new(HashMap::new()),
            oauth: OnceLock::new(),
            inline_cache: Arc::new(InlineOutputCache::default()),
        })
    }

    pub(super) fn secrets_enabled(&self) -> bool {
        self.secrets_enabled.load(Ordering::Acquire)
    }

    /// Builds the host and reads the start settings; starts the loader only when a folder is
    /// installed, so a core with nothing installed starts no thread.
    pub(crate) fn attach(self: &Arc<Self>, attach: Attach) {
        let Some(factory) = lock(&self.factory).take() else {
            return;
        };
        let capabilities = Arc::new(CoreCapabilityServer::new(
            env!("CARGO_PKG_VERSION").to_owned(),
            attach.proxy_resolver,
        ));
        self.secrets_enabled
            .store(attach.secrets_enabled, Ordering::Release);
        self.views_enabled
            .store(attach.views_enabled, Ordering::Release);
        self.menu_bar_enabled
            .store(attach.menu_bar_enabled, Ordering::Release);
        self.create_plugin_enabled
            .store(attach.create_plugin_enabled, Ordering::Release);
        let _ = self.clock.set(Arc::clone(&attach.clock));
        self.web_panel_enabled
            .store(attach.web_panel_enabled, Ordering::Release);
        self.plugin_oauth_enabled
            .store(attach.plugin_oauth_enabled, Ordering::Release);
        self.commands_enabled
            .store(attach.plugin_commands_enabled, Ordering::Release);
        self.rich_ui_enabled
            .store(attach.plugin_rich_ui_enabled, Ordering::Release);
        self.visuals_enabled
            .store(attach.plugin_visuals_enabled, Ordering::Release);
        if let Some(oauth) = attach.oauth {
            self.wire_oauth(oauth, attach.plugin_oauth_enabled, &capabilities);
        }
        let clock_for_rpc = Arc::clone(&attach.clock);
        let host = factory(HostWiring {
            config: HostConfig {
                data_root: attach.data_dir.clone(),
                flash_version: env!("CARGO_PKG_VERSION").to_owned(),
                limits: production_limits(),
                box_helper: attach.box_helper,
                secrets_enabled: attach.secrets_enabled,
                views_enabled: attach.views_enabled,
                menu_bar_enabled: attach.menu_bar_enabled,
                commands_enabled: attach.plugin_commands_enabled,
                rich_ui_enabled: attach.plugin_rich_ui_enabled,
            },
            events: Arc::new(Events::new(Arc::downgrade(self))),
            node: Arc::clone(&self.node),
            clock: attach.clock,
            capabilities: Arc::clone(&capabilities)
                as Arc<dyn flash_plugin_host::capability::CapabilityServer>,
        });
        host.set_plugin_output(self.output_on.load(Ordering::Acquire));
        let host_gate = Arc::new(super::host_gate::HostGate::new());
        let host_rpc = Arc::new(super::host_rpc::PluginHostRpc::new(
            Arc::clone(&attach.search),
            clock_for_rpc,
        ));
        let core_caps = Arc::new(super::core_caps::CoreSystemCaps::new(
            attach.plugin_core_caps_enabled,
            Arc::clone(&host_gate),
            Arc::clone(&host_rpc),
            Arc::clone(&host),
        ));
        capabilities.set_system_provider(Arc::clone(&core_caps)
            as Arc<dyn flash_plugin_capabilities::system::SystemCapsProvider>);
        let _ = self.wired.set(Wired {
            host,
            capabilities,
            host_gate,
            host_rpc,
            core_caps,
            search: attach.search,
            settings: attach.settings,
            dangling: attach.dangling,
            data_dir: attach.data_dir,
            core_id: attach.core_id,
        });
        let config = attach
            .start
            .as_ref()
            .map_or_else(PluginsConfig::default, PluginsConfig::from_table);
        let any = !config.local.is_empty()
            || !config.box_plugins.is_empty()
            || !config.store.is_empty()
            || !config.scripts.is_empty();
        self.store_config(config);
        if any {
            self.refresh();
            self.queue_load();
        }
    }

    fn wire_oauth(
        self: &Arc<Self>,
        oauth: Arc<crate::oauth::OAuthService>,
        plugin_oauth_enabled: bool,
        capabilities: &CoreCapabilityServer,
    ) {
        let _ = self.oauth.set(Arc::clone(&oauth));
        let ext_for_spec = Arc::downgrade(self);
        let provider = Arc::new(super::oauth::PluginOAuthProvider::new(
            oauth,
            plugin_oauth_enabled,
            Arc::new(move |plugin_id: &str| {
                ext_for_spec
                    .upgrade()
                    .and_then(|ext| ext.oauth_grant_spec_current(plugin_id))
            }),
        ));
        let ext_for_mask = Arc::downgrade(self);
        provider.set_on_token_issued(Arc::new(move |plugin_id: &str, token: &str| {
            if let Some(ext) = ext_for_mask.upgrade()
                && let Some(wired) = ext.wired.get()
            {
                wired.host.mask_log_token(plugin_id, token);
            }
        }));
        capabilities.set_auth_provider(provider);
    }

    pub(super) fn store_config(&self, config: PluginsConfig) {
        let has_store = !config.store.is_empty();
        self.node
            .store((!config.node.is_empty()).then(|| Arc::new(PathBuf::from(config.node.clone()))));
        self.config.store(Arc::new(config));
        if let Some(cb) = self.on_store_presence.get() {
            cb(has_store);
        }
    }

    /// The published installed set; lock-free.
    #[must_use]
    pub fn view(&self) -> Arc<InstalledView> {
        self.view.load_full()
    }

    /// The host, once attached.
    #[must_use]
    pub fn host(&self) -> Option<Arc<dyn ProcessHost>> {
        self.wired.get().map(|w| Arc::clone(&w.host))
    }

    /// The core's data directory, once attached.
    pub(super) fn data_dir(&self) -> Option<PathBuf> {
        self.wired.get().map(|w| w.data_dir.clone())
    }

    /// The developer-mode switch of the plugin log: a store, no lock.
    pub fn set_plugin_output(self: &Arc<Self>, on: bool) {
        self.output_on.store(on, Ordering::Release);
        if let Some(wired) = self.wired.get() {
            wired.host.set_plugin_output(on);
        }
        self.sync_dev_watcher();
    }

    /// `[plugins]` changed (a hand edit or the core's own write): the loader reads it, since this
    /// runs under the settings file lock and must not wait for the install/remove lock.
    pub fn config_changed(self: &Arc<Self>, values: &Table) {
        let prev_cfg = self.config.load();
        let next_cfg = PluginsConfig::from_table(values);
        for id in &prev_cfg.input {
            if !next_cfg.is_input_allowed(id) {
                self.set_host_input(id, None);
            }
        }
        self.store_config(next_cfg);
        self.sync_dev_watcher();
        self.queue_load();
    }

    /// Refreshes host enablement and installed plugin states after an OAuth grant change.
    pub fn on_oauth_changed(&self) {
        let mut set = self.set_state();
        self.sync_host(&mut set);
        drop(set);
        self.refresh();
    }

    pub(super) fn set_state(&self) -> MutexGuard<'_, SetState> {
        lock(&self.set)
    }

    pub(super) fn try_set_state(&self) -> Option<MutexGuard<'_, SetState>> {
        match self.set.try_lock() {
            Ok(guard) => Some(guard),
            Err(std::sync::TryLockError::Poisoned(err)) => Some(err.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        }
    }

    /// Publishes the manifests, then hands the host the plugins it runs when that set changed;
    /// under the install/remove lock.
    pub(super) fn sync_host(&self, set: &mut SetState) {
        self.read.store(Arc::new(set.manifests.clone()));
        self.read_scripts
            .store(Arc::new(set.script_folders.clone()));
        self.script_changed_view
            .store(Arc::new(set.script_changed.clone()));
        let Some(wired) = self.wired.get() else {
            return;
        };
        let config = self.config.load();
        let snap = wired.settings.upgrade().map(|s| s.snapshot());
        let empty_stored = std::collections::BTreeMap::new();
        let stored_settings = snap.as_ref().map_or(&empty_stored, |s| s.plugin_settings());
        let secrets_guard = lock(&self.secrets);
        let revoked_guard = lock(&self.store_revoked);
        let (developer_mode, api_origin) = self.current_oauth_runtime_context();
        let eval = EvalContext {
            stored_settings,
            secrets: &secrets_guard,
            secrets_enabled: self.secrets_enabled(),
            data_root: Some(&wired.data_dir),
            os: THIS_OS,
            revoked_store_ids: &revoked_guard,
            oauth: self.oauth.get(),
            plugin_oauth_enabled: self.plugin_oauth_enabled.load(Ordering::Acquire),
            developer_mode,
            api_origin,
        };
        let wanted = host_set(&config, &set.manifests, &eval);
        self.record_effective_settings(&set.manifests, &eval);
        drop(revoked_guard);
        drop(secrets_guard);
        if wanted != set.given {
            for dropped in set
                .given
                .iter()
                .filter(|old| !wanted.iter().any(|new| new.id == old.id))
            {
                *set.awaiting_reap.entry(dropped.id.clone()).or_default() += 1;
            }
            set.given.clone_from(&wanted);
            wired.capabilities.sync_installed(&wanted, &wired.data_dir);
            wired.host.set_installed(wanted);
        }
        let wanted_scripts = host_script_set(&config, &set.manifests, &set.script_folders);
        if wanted_scripts != set.given_scripts {
            for dropped in set
                .given_scripts
                .iter()
                .filter(|old| !wanted_scripts.iter().any(|new| new.id == old.id))
            {
                *set.awaiting_reap.entry(dropped.id.clone()).or_default() += 1;
            }
            set.given_scripts.clone_from(&wanted_scripts);
            wired.host.set_scripts(wanted_scripts);
        }
    }

    /// Rebuilds the published view from the config, the manifests and the host's states, and
    /// tells the app when it differs. Takes no install/remove lock: the host may call it inside a
    /// call that holds it.
    pub(super) fn refresh(&self) {
        let Some(wired) = self.wired.get() else {
            return;
        };
        let (list_changed, rows_changed) = {
            let manifests = self.read.load_full();
            let script_folders = self.read_scripts.load_full();
            let script_changed = self.script_changed_view.load_full();
            let _order = lock(&self.publish);
            let config = self.config.load_full();
            let statuses = wired.host.states();
            let snap = wired.settings.upgrade().map(|s| s.snapshot());
            let empty_stored = std::collections::BTreeMap::new();
            let stored_settings = snap.as_ref().map_or(&empty_stored, |s| s.plugin_settings());
            let secrets_guard = lock(&self.secrets);
            let revoked_guard = lock(&self.store_revoked);
            let (developer_mode, api_origin) = self.current_oauth_runtime_context();
            let eval = EvalContext {
                stored_settings,
                secrets: &secrets_guard,
                secrets_enabled: self.secrets_enabled(),
                data_root: Some(&wired.data_dir),
                os: THIS_OS,
                revoked_store_ids: &revoked_guard,
                oauth: self.oauth.get(),
                plugin_oauth_enabled: self.plugin_oauth_enabled.load(Ordering::Acquire),
                developer_mode,
                api_origin,
            };
            let (mut entries, script_rows) = build_entries(
                &config,
                &manifests,
                &script_folders,
                &script_changed,
                &statuses,
                &eval,
                |id, clear| {
                    let slot = Arc::clone(
                        lock(&self.slots)
                            .entry(id.to_owned())
                            .or_insert_with(|| Arc::new(RowsSlot::new(id))),
                    );
                    if clear {
                        slot.clear();
                    }
                    slot
                },
            );
            let commands_enabled = self.commands_enabled.load(Ordering::Acquire);
            let mut used_keywords =
                collect_used_keywords(&entries, &script_rows, &manifests, commands_enabled);
            let meta_overrides = self.command_meta.snapshot();
            let command_rows = build_command_rows(
                &mut entries,
                &manifests,
                commands_enabled,
                &meta_overrides,
                &mut used_keywords,
            );
            let old = self.view.load();
            let same = |f: fn(&PluginEntry, &PluginEntry) -> bool| {
                old.entries.len() == entries.len()
                    && old.entries.iter().zip(&entries).all(|(a, b)| f(a, b))
            };
            let script_rows_changed = old.script_rows.len() != script_rows.len()
                || old
                    .script_rows
                    .iter()
                    .zip(&script_rows)
                    .any(|(a, b)| !same_script_row(a, b));
            let command_rows_changed = old.command_rows.len() != command_rows.len()
                || old
                    .command_rows
                    .iter()
                    .zip(&command_rows)
                    .any(|(a, b)| !same_command_row(a, b));
            let rows_changed = !same(same_shown) || script_rows_changed || command_rows_changed;
            let list_changed = rows_changed || !same(|a, b| a.is_running == b.is_running);
            if list_changed {
                self.view.store(Arc::new(InstalledView::build_full(
                    entries,
                    script_rows,
                    command_rows,
                    Some(Arc::clone(&wired.host)),
                    Arc::clone(&self.inline_cache),
                    self.clock.get().cloned(),
                )));
            }
            (list_changed, rows_changed)
        };
        if list_changed {
            wired.search.post(Notice::PluginsChanged);
        }
        // Only what an entry row shows makes a shown root list stale; the running flag is the
        // list's alone.
        if rows_changed {
            wired.search.mark_stale();
        }
    }

    pub(super) fn settings(&self) -> Result<(Arc<SettingsService>, &Wired), Error> {
        let wired = self.wired.get().ok_or(Error::ShuttingDown)?;
        let settings = wired.settings.upgrade().ok_or(Error::ShuttingDown)?;
        Ok((settings, wired))
    }

    /// Returns the live command metadata override store.
    #[must_use]
    pub fn command_meta(&self) -> &CommandMetaStore {
        &self.command_meta
    }

    /// Returns the active session inline argument holder.
    #[must_use]
    pub fn pending_command_args(&self) -> &PendingCommandArgs {
        &self.pending_command_args
    }

    /// Records the currently active command id for `plugin_id`'s open scope.
    pub(super) fn set_active_command(&self, plugin_id: &str, command_id: Option<&str>) {
        lock(&self.active_commands).insert(plugin_id.to_owned(), command_id.map(ToOwned::to_owned));
    }

    /// Returns the last active command id for `plugin_id`'s open scope.
    #[must_use]
    pub(super) fn active_command_for(&self, plugin_id: &str) -> Option<String> {
        lock(&self.active_commands)
            .get(plugin_id)
            .cloned()
            .flatten()
    }

    /// Returns the loaded manifest for `plugin_id`, if installed and valid.
    #[must_use]
    pub(super) fn manifest_for_plugin(
        &self,
        plugin_id: &str,
    ) -> Option<Arc<flash_plugin_protocol::manifest::Manifest>> {
        let view = self.view.load();
        let folder = &view.by_id(plugin_id)?.folder;
        self.read
            .load()
            .get(&super::config::folder_key(folder))?
            .as_ref()
            .ok()
            .cloned()
    }

    /// Triggers an immediate view refresh after a capability updates command metadata.
    pub(super) fn refresh_from_cap(&self) {
        self.refresh();
    }

    /// Returns inline argument specs for `stable_id` (`<plugin_id>#<cmd_id>`).
    #[must_use]
    pub fn command_arguments(
        &self,
        stable_id: &str,
    ) -> Vec<crate::plugins::snippets::ArgumentSpec> {
        self.view.load().command_by_id(stable_id).map_or_else(
            Vec::new,
            super::commands_meta::CommandRowEntry::argument_specs,
        )
    }

    /// Runs a declared plugin command (`view` or `noView`) with validated inline arguments.
    pub fn run_plugin_command(
        &self,
        plugin_id: &str,
        command_id: &str,
        args: &[&str],
    ) -> Result<crate::action::Action, Error> {
        use flash_plugin_protocol::commands::{
            CommandMode, CommandTrigger, MAX_COMMAND_ARG_VALUE_BYTES, MAX_COMMAND_ARGUMENTS,
        };
        if !self.commands_enabled.load(Ordering::Acquire) {
            return Err(Error::InvalidArgument {
                what: "plugin_commands",
            });
        }
        if args.len() > MAX_COMMAND_ARGUMENTS
            || args
                .iter()
                .any(|a| a.len() > MAX_COMMAND_ARG_VALUE_BYTES || a.contains('\0'))
        {
            return Err(Error::InvalidArgument { what: "arguments" });
        }
        let stable_id = format!("{plugin_id}#{command_id}");
        let view = self.view.load();
        let cmd = view
            .command_by_id(&stable_id)
            .ok_or(Error::NotFound { what: "command" })?;
        if cmd.state == crate::abi::PluginState::NeedsSetup {
            return Ok(crate::action::Action::OpenPluginSettings(
                cmd.plugin_id.clone(),
            ));
        }
        if cmd.state != crate::abi::PluginState::Ready {
            return Ok(crate::action::Action::ShowMessage(cmd.state_detail.clone()));
        }
        for (idx, spec) in cmd.arguments.iter().enumerate() {
            if spec.required && args.get(idx).is_none_or(|v| v.trim().is_empty()) {
                return Err(Error::InvalidArgument {
                    what: "required argument",
                });
            }
        }
        let owned_args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        match cmd.mode {
            CommandMode::View => {
                self.pending_command_args.set(&stable_id, owned_args);
                Ok(crate::action::Action::OpenPlugin(format!("{stable_id}\n")))
            }
            CommandMode::NoView => {
                if let Some(wired) = self.wired.get() {
                    wired.host.run_command(
                        &cmd.plugin_id,
                        &cmd.command_id,
                        owned_args,
                        CommandTrigger::User,
                    );
                }
                Ok(crate::action::Action::Pending)
            }
            CommandMode::MenuBar => Err(Error::NotFound { what: "command" }),
        }
    }

    /// Activates a plugin command registered as a root fallback target with `arg`.
    pub fn activate_command_fallback(
        &self,
        stable_id: &str,
        arg: &str,
    ) -> Result<crate::action::Action, Error> {
        use flash_plugin_protocol::commands::{CommandMode, CommandTrigger};
        let view = self.view.load();
        let cmd = view
            .command_by_id(stable_id)
            .filter(|c| c.fallback)
            .ok_or(Error::NotFound { what: "fallback" })?;
        if cmd.state == crate::abi::PluginState::NeedsSetup {
            return Ok(crate::action::Action::OpenPluginSettings(
                cmd.plugin_id.clone(),
            ));
        }
        if cmd.state != crate::abi::PluginState::Ready {
            return Ok(crate::action::Action::ShowMessage(cmd.state_detail.clone()));
        }
        match cmd.mode {
            CommandMode::View => Ok(crate::action::Action::OpenPlugin(format!(
                "{}\n{arg}",
                cmd.stable_id
            ))),
            CommandMode::NoView => {
                let args = if arg.is_empty() {
                    Vec::new()
                } else {
                    vec![arg.to_owned()]
                };
                if let Some(wired) = self.wired.get() {
                    wired.host.run_command(
                        &cmd.plugin_id,
                        &cmd.command_id,
                        args,
                        CommandTrigger::User,
                    );
                }
                Ok(crate::action::Action::Pending)
            }
            CommandMode::MenuBar => Err(Error::NotFound { what: "fallback" }),
        }
    }
}

pub use super::trust_service::{data_root, state_root};

impl ExternalPlugins {
    /// The first step of the core's free: the loader changes nothing more.
    pub fn stop_loader(&self) {
        self.loader.stop();
        self.cancel_git_fetches();
    }

    /// Asks every plugin to stop and cuts the host's events off; never blocks.
    pub fn begin_stop(&self) {
        self.loader.stop();
        self.dev_watch.stop();
        self.cancel_git_fetches();
        if let Some(wired) = self.wired.get() {
            wired.host.begin_stop();
        }
    }

    /// Ends the stop by `deadline`: waits for the plugins, kills what is left and detaches
    /// whatever is still not done, the loader included.
    pub fn finish_stop(&self, deadline: std::time::Instant) {
        if let Some(wired) = self.wired.get() {
            wired
                .host
                .finish_stop(deadline.saturating_duration_since(std::time::Instant::now()));
        }
        self.loader.wait_idle(deadline);
    }
}

fn entry_will_have_root_commands(
    entry: &PluginEntry,
    manifests: &Manifests,
    commands_enabled: bool,
) -> bool {
    if !commands_enabled
        || entry.is_scripts
        || entry.id.is_empty()
        || matches!(
            entry.state,
            crate::abi::PluginState::Duplicate | crate::abi::PluginState::OtherOs
        )
    {
        return false;
    }
    manifests
        .get(&folder_key(&entry.folder))
        .and_then(|res| res.as_ref().ok())
        .is_some_and(|m| m.commands.iter().any(|c| c.mode != CommandMode::MenuBar))
}

fn collect_used_keywords(
    entries: &[PluginEntry],
    script_rows: &[super::installed::ScriptRowEntry],
    manifests: &Manifests,
    commands_enabled: bool,
) -> HashSet<String> {
    entries
        .iter()
        .filter(|e| {
            !e.keyword_folded.is_empty()
                && e.has_entry_row()
                && !entry_will_have_root_commands(e, manifests, commands_enabled)
        })
        .map(|e| e.keyword_folded.clone())
        .chain(
            script_rows
                .iter()
                .filter(|s| !s.keyword_folded.is_empty())
                .map(|s| s.keyword_folded.clone()),
        )
        .collect()
}

#[cfg(test)]
impl ExternalPlugins {
    /// Waits until no load runs.
    pub(crate) fn test_wait_loaded(&self) {
        self.loader
            .wait_idle(std::time::Instant::now() + std::time::Duration::from_secs(5));
    }
}
