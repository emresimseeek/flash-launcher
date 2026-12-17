//! Live settings service: loads, watches, edits and notifies plugins and the app.

use std::hash::{DefaultHasher, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use arc_swap::ArcSwap;
use tracing::warn;

use super::agents_schema::AGENTS_SCHEMA;
use super::edit::{Written, put_keeping_decor, section_table};
use super::late::{LATE_SECTIONS, late_section_entry};
use super::m4_schema::{AI_ROUTING_SCHEMA, AI_SCHEMA};
use super::m5_schema::MCP_SCHEMA;
use super::m6_schema::BROWSER_EXTENSION_SCHEMA;
use super::m7_schema::{
    BACKUP_SCHEMA, BYO_SYNC_SCHEMA, SYNC_E2EE_SCHEMA, THEME_STUDIO_SCHEMA, WIDGETS_LAYOUT_SCHEMA,
    WIDGETS_SCHEMA,
};
use super::parse::{
    SettingsSnapshot, Warning, default_file, not_utf8, parse, read, syntax_error, validate,
};
use super::schema::{
    CLOUD_SCHEMA, COMMANDS_SCHEMA, CORE_SCHEMA, HOME_SCHEMA, NETWORK_SCHEMA, ROOT_SCHEMA,
    SYNC_SCHEMA, Schema, SettingDescriptor, UI_SCHEMA,
};
use super::value::Value;
use super::{CONFIG_FILE, CONFIG_TMP};
use crate::abi::{MAX_SETTING_KEY_BYTES, MAX_SETTING_VALUE_BYTES};
use crate::cloud::CloudService;
use crate::core::DeveloperModeHook;
use crate::dangling::Dangling;
use crate::error::Error;
use crate::image_text::TEXT_IN_IMAGES_SCHEMA;
use crate::notice::Notice;
use crate::plugin::{Plugin, PluginEvent, Reply};
use crate::root::RootRulesHolder;
use crate::search::Shared;
use crate::shortcuts::Shortcuts;

/// Where a settings write came from, so sync echo-suppresses its own writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsOrigin {
    /// Typed edit, API edit, restore, or config.toml reload by the user.
    Local,
    /// Applied by the sync engine from a remote change or conflict resolution.
    Sync,
}

/// Callback invoked after `SettingsService::apply` with `(previous, current, origin)`.
pub(crate) type SyncSettingsHook =
    Arc<dyn Fn(&SettingsSnapshot, &SettingsSnapshot, SettingsOrigin) + Send + Sync>;
/// Callback invoked when `[text_in_images] enabled` changes.
pub(crate) type TextInImagesHook = Arc<dyn Fn(bool) + Send + Sync>;
/// Callback invoked when `[ai]` settings change.
pub(crate) type AiSettingsHook = Arc<dyn Fn(&SettingsSnapshot) + Send + Sync>;
/// Callback invoked when `[mcp]` settings change.
pub(crate) type McpSettingsHook = Arc<dyn Fn(&SettingsSnapshot) + Send + Sync>;
/// Callback invoked when `[browser]` settings change.
pub(crate) type BrowserSettingsHook = Arc<dyn Fn(&SettingsSnapshot) + Send + Sync>;
/// Callback invoked when any M7 studio section (`[theme_studio]`, `[widgets]`, `[backup]`,
/// `[byo_sync]`, `[sync_e2ee]`) changes.
pub(crate) type StudioSettingsHook = Arc<dyn Fn(&SettingsSnapshot) + Send + Sync>;
/// Callback invoked when `[agents]` settings change.
pub(crate) type AgentsSettingsHook = Arc<dyn Fn(&SettingsSnapshot) + Send + Sync>;

/// Typed `[sync]` switches read from a [`SettingsSnapshot`].
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the five independent boolean switches in [sync]"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SyncSettings {
    pub(crate) enabled: bool,
    pub(crate) settings: bool,
    pub(crate) snippets: bool,
    pub(crate) quicklinks: bool,
    pub(crate) plugins: bool,
}

impl Default for SyncSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            settings: true,
            snippets: true,
            quicklinks: true,
            plugins: true,
        }
    }
}

impl SyncSettings {
    pub(crate) fn from_snapshot(snapshot: &SettingsSnapshot) -> Self {
        let Some(table) = snapshot.section(SYNC_SCHEMA.section) else {
            return Self::default();
        };
        let get_bool =
            |key: &str, default: bool| table.get(key).and_then(Value::as_bool).unwrap_or(default);
        Self {
            enabled: get_bool("enabled", false),
            settings: get_bool("settings", true),
            snippets: get_bool("snippets", true),
            quicklinks: get_bool("quicklinks", true),
            plugins: get_bool("plugins", true),
        }
    }
}

// In-process only and never persisted: it only has to tell "this content was already
// seen" apart within one run.
fn content_hash(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(bytes);
    hasher.finish()
}

fn write_atomic(dir: &Path, text: &str) -> Result<(), Error> {
    let tmp = dir.join(CONFIG_TMP);
    std::fs::write(&tmp, text).map_err(|source| Error::Io {
        context: "writing config.toml",
        source,
    })?;
    // Same folder, so the rename replaces the file atomically: a reader sees the old file or the
    // new one, never half. No `sync_all` is run here so typed edits stay fast.
    std::fs::rename(&tmp, dir.join(CONFIG_FILE)).map_err(|source| Error::Io {
        context: "writing config.toml",
        source,
    })
}

#[derive(Debug, Default)]
struct FileState {
    // The content the core last read or wrote, good or broken.
    last_hash: Option<u64>,
    has_warned_missing: bool,
}

/// Inputs to [`SettingsService::start`].
pub(crate) struct SettingsStart<'a> {
    pub(crate) dir: &'a Path,
    pub(crate) plugins: Arc<[Arc<dyn Plugin>]>,
    pub(crate) shared: Arc<Shared>,
    pub(crate) developer_mode: Option<DeveloperModeHook>,
    pub(crate) shortcuts: Arc<Shortcuts>,
    pub(crate) dangling: Arc<Dangling>,
    pub(crate) root_rules: Arc<RootRulesHolder>,
    pub(crate) core_id: u64,
}

/// The settings of one core: the snapshot, the file, and who hears about changes.
pub(crate) struct SettingsService {
    dir: PathBuf,
    schemas: Vec<&'static Schema>,
    // Index-aligned with `schemas`: the plugin that owns each section; `None` for the core-owned
    // `[core]` and `[commands]`.
    owners: Vec<Option<usize>>,
    descriptors: Vec<(String, &'static SettingDescriptor)>,
    current: ArcSwap<SettingsSnapshot>,
    // Serialises reloads and sets, so a reload never reads a set's file before its hash is stored.
    file: Mutex<FileState>,
    plugins: Arc<[Arc<dyn Plugin>]>,
    shared: Arc<Shared>,
    developer_mode: Option<DeveloperModeHook>,
    // The third core-owned listener: rebuilt from `[commands]` before its notice.
    shortcuts: Arc<Shortcuts>,
    // Recounted after every applied `[commands]` change, once its notice is posted.
    dangling: Arc<Dangling>,
    // Rebuilt from `[root]` before its notice so search and home read the new rules at once.
    root_rules: Arc<RootRulesHolder>,
    // Notified when `core`, `network`, or `cloud` changes.
    cloud: Mutex<Option<Arc<CloudService>>>,
    // Notified when `network` changes.
    rates: Mutex<Option<Arc<crate::rates::RatesService>>>,
    // Notified after every applied snapshot so sync marks local changes and notices `[sync]` flips.
    sync_hook: Mutex<Option<SyncSettingsHook>>,
    // Notified when `[text_in_images] enabled` changes.
    text_in_images_hook: Mutex<Option<TextInImagesHook>>,
    // Notified when `[ai]` changes.
    ai_hook: Mutex<Option<AiSettingsHook>>,
    // Notified when `[mcp]` changes.
    mcp_hook: Mutex<Option<McpSettingsHook>>,
    // Notified when `[browser]` changes.
    browser_hook: Mutex<Option<BrowserSettingsHook>>,
    // Notified when any M7 studio section changes.
    studio_hook: Mutex<Option<StudioSettingsHook>>,
    // Notified when `[agents]` changes.
    agents_hook: Mutex<Option<AgentsSettingsHook>>,
    core_id: u64,
}

fn log_warnings(core_id: u64, warnings: &[Warning]) {
    for w in warnings {
        warn!(target: "flash::core", core_id, key = %w.key_path, line = w.line, "unknown setting in config.toml");
    }
}

impl SettingsService {
    /// Runs `f` while this lock is held, for the key-path independence test.
    #[cfg(test)]
    pub(crate) fn test_while_locked(&self, f: impl FnOnce()) {
        let _held = self.lock();
        f();
    }

    /// Reads `config.toml` at start-up, writing the commented default file when it is missing.
    /// A broken file gives defaults in RAM, stays untouched, and queues one notice.
    pub(crate) fn start(start: SettingsStart<'_>) -> Result<SettingsService, Error> {
        let SettingsStart {
            dir,
            plugins,
            shared,
            developer_mode,
            shortcuts,
            dangling,
            root_rules,
            core_id,
        } = start;
        let mut schemas: Vec<&'static Schema> = vec![&CORE_SCHEMA, &COMMANDS_SCHEMA];
        let mut owners = vec![None, None];
        let mut add = |schema: &'static Schema, owner: Option<usize>| {
            if schemas.iter().any(|s| s.section == schema.section) {
                return Err(Error::Internal {
                    message: format!("two schemas declare [{}]", schema.section),
                });
            }
            schemas.push(schema);
            owners.push(owner);
            Ok(())
        };
        let plugin_schemas: Vec<(&'static Schema, usize)> = plugins
            .iter()
            .enumerate()
            .filter_map(|(index, plugin)| plugin.settings().map(|schema| (schema, index)))
            .collect();
        for &(schema, index) in &plugin_schemas {
            if !LATE_SECTIONS.contains(&schema.section) {
                add(schema, Some(index))?;
            }
        }
        // After the early plugins, so the describe index of every key that existed before stays
        // where the apps already found it; late sections follow in explicit merge order.
        for schema in [&UI_SCHEMA, &HOME_SCHEMA] {
            add(schema, None)?;
        }
        for &section in LATE_SECTIONS {
            if let Some((schema, owner)) = late_section_entry(section, &plugin_schemas) {
                add(schema, owner)?;
            }
        }
        let descriptors = schemas
            .iter()
            .flat_map(|s| {
                s.settings
                    .iter()
                    .map(|d| (format!("{}.{}", s.section, d.key), d))
            })
            .collect();
        let (defaults, _) = parse("", &schemas)?;
        let service = SettingsService {
            dir: dir.to_owned(),
            schemas,
            owners,
            descriptors,
            current: ArcSwap::from_pointee(defaults),
            file: Mutex::new(FileState::default()),
            plugins,
            shared,
            developer_mode,
            shortcuts,
            dangling,
            root_rules,
            cloud: Mutex::new(None),
            rates: Mutex::new(None),
            sync_hook: Mutex::new(None),
            text_in_images_hook: Mutex::new(None),
            ai_hook: Mutex::new(None),
            mcp_hook: Mutex::new(None),
            browser_hook: Mutex::new(None),
            studio_hook: Mutex::new(None),
            agents_hook: Mutex::new(None),
            core_id,
        };
        service.load_initial();
        let initial = service.snapshot();
        service.rebuild_shortcuts(&initial);
        service.root_rules.rebuild(&initial);
        Ok(service)
    }

    /// Registers a callback invoked when `[text_in_images] enabled` changes.
    pub(crate) fn set_text_in_images_hook(&self, hook: TextInImagesHook) {
        *crate::sync::lock(&self.text_in_images_hook) = Some(hook);
    }

    /// Registers a callback invoked when `[ai]` settings change.
    pub(crate) fn set_ai_hook(&self, hook: AiSettingsHook) {
        *crate::sync::lock(&self.ai_hook) = Some(hook);
    }

    /// Registers a callback invoked when `[mcp]` settings change.
    pub(crate) fn set_mcp_hook(&self, hook: McpSettingsHook) {
        *crate::sync::lock(&self.mcp_hook) = Some(hook);
    }

    /// Registers a callback invoked when `[browser]` settings change.
    pub(crate) fn set_browser_hook(&self, hook: BrowserSettingsHook) {
        *crate::sync::lock(&self.browser_hook) = Some(hook);
    }

    /// Registers a callback invoked when any M7 studio section changes.
    pub(crate) fn set_studio_hook(&self, hook: StudioSettingsHook) {
        *crate::sync::lock(&self.studio_hook) = Some(hook);
    }

    /// Registers a callback invoked when `[agents]` settings change.
    pub(crate) fn set_agents_hook(&self, hook: AgentsSettingsHook) {
        *crate::sync::lock(&self.agents_hook) = Some(hook);
    }

    /// Returns whether `[text_in_images] enabled` is currently true.
    #[must_use]
    pub(crate) fn text_in_images_enabled(&self) -> bool {
        self.current
            .load()
            .section(TEXT_IN_IMAGES_SCHEMA.section)
            .and_then(|t| t.get("enabled"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    fn notify_text_in_images(&self, current: &SettingsSnapshot) {
        if let Some(hook) = crate::sync::lock(&self.text_in_images_hook).clone() {
            let enabled = current
                .section(TEXT_IN_IMAGES_SCHEMA.section)
                .and_then(|t| t.get("enabled"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            hook(enabled);
        }
    }

    fn lock(&self) -> MutexGuard<'_, FileState> {
        crate::sync::lock(&self.file)
    }

    fn path(&self) -> PathBuf {
        self.dir.join(CONFIG_FILE)
    }

    fn load_initial(&self) {
        let mut state = self.lock();
        match std::fs::read(self.path()) {
            Ok(bytes) => {
                state.last_hash = Some(content_hash(&bytes));
                match self.parse_bytes(&bytes) {
                    Ok(snapshot) => self.current.store(Arc::new(snapshot)),
                    Err(err) => self.report(err),
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                let text = default_file(&self.schemas);
                state.last_hash = Some(content_hash(text.as_bytes()));
                // Not fatal: the defaults are already in RAM, and a set or a hand edit can still
                // create the file later.
                if let Err(err) = write_atomic(&self.dir, &text) {
                    self.report(err);
                }
            }
            Err(source) => self.report(Error::Io {
                context: "reading config.toml",
                source,
            }),
        }
    }

    fn parse_bytes(&self, bytes: &[u8]) -> Result<SettingsSnapshot, Error> {
        let text = std::str::from_utf8(bytes).map_err(|e| not_utf8(bytes, e.valid_up_to()))?;
        let (snapshot, warnings) = parse(text, &self.schemas)?;
        log_warnings(self.core_id, &warnings);
        Ok(snapshot)
    }

    fn report(&self, err: Error) {
        match &err {
            Error::ConfigInvalid { line, column, .. } => {
                warn!(target: "flash::core", core_id = self.core_id, line, column, "config.toml is invalid; the last good settings stay");
            }
            other => {
                warn!(target: "flash::core", core_id = self.core_id, kind = ?other.kind(), "config.toml could not be read");
            }
        }
        self.shared.post(Notice::Error(err));
    }

    /// The effective settings; lock-free.
    pub(crate) fn snapshot(&self) -> Arc<SettingsSnapshot> {
        self.current.load_full()
    }

    /// Descriptors in schema order with their `section.key` paths, built once per core.
    pub(crate) fn descriptors(&self) -> &[(String, &'static SettingDescriptor)] {
        &self.descriptors
    }

    fn descriptor(&self, key_path: &str) -> Result<(usize, &'static SettingDescriptor), Error> {
        if key_path.len() > MAX_SETTING_KEY_BYTES {
            return Err(Error::InvalidArgument { what: "key" });
        }
        let (section, key) = key_path
            .split_once('.')
            .filter(|(s, k)| !s.is_empty() && !k.is_empty())
            .ok_or(Error::InvalidArgument { what: "key" })?;
        let index = self
            .schemas
            .iter()
            .position(|s| s.section == section)
            .ok_or(Error::NotFound { what: "setting" })?;
        let desc = self.schemas[index]
            .settings
            .iter()
            .find(|d| d.key == key)
            .ok_or(Error::NotFound { what: "setting" })?;
        Ok((index, desc))
    }

    /// The effective value of `section.key`.
    pub(crate) fn get(&self, key_path: &str) -> Result<String, Error> {
        self.descriptor(key_path)?;
        self.snapshot()
            .get(key_path)
            .ok_or(Error::NotFound { what: "setting" })
    }

    /// Sets `section.key` to the fragment `value` in config.toml, keeping the user's comments
    /// and order.
    pub(crate) fn set(&self, key_path: &str, value: &str) -> Result<(), Error> {
        self.set_with_origin(key_path, value, SettingsOrigin::Local)
    }

    /// Sets `section.key` from the sync engine without marking a local pending change.
    pub(crate) fn set_from_sync(&self, key_path: &str, value: &str) -> Result<(), Error> {
        self.set_with_origin(key_path, value, SettingsOrigin::Sync)
    }

    /// Removes `section.key` from `config.toml` so it returns to its default, applied with
    /// `SettingsOrigin::Sync` so no echo mark is written.
    pub(crate) fn reset_from_sync(&self, key_path: &str) -> Result<(), Error> {
        let (index, desc) = self.descriptor(key_path)?;
        let section = self.schemas[index].section;
        self.edit_file_with_origin(Written::NOTHING, SettingsOrigin::Sync, |doc, _| {
            let Some(table) = doc
                .get_mut(section)
                .and_then(toml_edit::Item::as_table_like_mut)
            else {
                return Ok(false);
            };
            Ok(table.remove(desc.key).is_some())
        })
    }

    fn set_with_origin(
        &self,
        key_path: &str,
        value: &str,
        origin: SettingsOrigin,
    ) -> Result<(), Error> {
        let (index, desc) = self.descriptor(key_path)?;
        if value.len() > MAX_SETTING_VALUE_BYTES {
            return Err(Error::InvalidArgument { what: "value" });
        }
        let section = self.schemas[index].section;
        let mut edit: toml_edit::Value = value
            .parse()
            .map_err(|_| Error::InvalidArgument { what: "value" })?;
        validate(section, desc, Value::from_edit(&edit))
            .map_err(|_| Error::InvalidArgument { what: "value" })?;
        edit.decor_mut().clear();
        self.edit_file_with_origin(Written(section, desc.key), origin, |doc, _| {
            let table = section_table(doc, section)?;
            put_keeping_decor(table, desc.key, edit);
            Ok(true)
        })
    }

    pub(super) fn edit_file(
        &self,
        written: Written,
        change: impl FnOnce(&mut toml_edit::DocumentMut, &SettingsSnapshot) -> Result<bool, Error>,
    ) -> Result<(), Error> {
        self.edit_file_with_origin(written, SettingsOrigin::Local, change)
    }

    fn edit_file_with_origin(
        &self,
        written: Written,
        origin: SettingsOrigin,
        change: impl FnOnce(&mut toml_edit::DocumentMut, &SettingsSnapshot) -> Result<bool, Error>,
    ) -> Result<(), Error> {
        let mut state = self.lock();
        let text = match std::fs::read(self.path()) {
            Ok(bytes) => String::from_utf8(bytes)
                .map_err(|e| not_utf8(e.as_bytes(), e.utf8_error().valid_up_to()))?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => default_file(&self.schemas),
            Err(source) => {
                return Err(Error::Io {
                    context: "reading config.toml",
                    source,
                });
            }
        };
        // The user's broken file is never overwritten.
        let checked =
            toml_edit::Document::parse(text.as_str()).map_err(|e| syntax_error(&text, &e))?;
        let (on_file, _) = read(checked.as_table(), &text, &self.schemas)?;
        let mut doc = checked.into_mut();
        if !change(&mut doc, &on_file)? {
            return Ok(());
        }
        let (snapshot, _) = read(doc.as_table(), "", &self.schemas).map_err(|err| match err {
            Error::ConfigInvalid { .. } => Error::InvalidArgument { what: "value" },
            other => other,
        })?;
        let mut new_text = doc.to_string();
        written.drop_commented_default(&mut new_text, &self.schemas);
        write_atomic(&self.dir, &new_text)?;
        state.last_hash = Some(content_hash(new_text.as_bytes()));
        self.apply(snapshot, origin);
        Ok(())
    }

    /// Edits `[plugin_settings."<plugin_id>"]` in config.toml under the file lock, keeping comments
    /// and order. `value = Some(v)` sets `key = v`; `value = None` removes `key`.
    pub(crate) fn edit_plugin_setting(
        &self,
        plugin_id: &str,
        key: &str,
        value: Option<toml_edit::Value>,
    ) -> Result<(), Error> {
        self.edit_file(Written("plugin_settings", ""), |doc, _| {
            if let Some(mut edit) = value {
                edit.decor_mut().clear();
                let root_entry = doc.entry("plugin_settings").or_insert_with(|| {
                    let mut t = toml_edit::Table::new();
                    t.set_implicit(true);
                    toml_edit::Item::Table(t)
                });
                if let Some(t) = root_entry.as_table_mut() {
                    t.set_implicit(true);
                }
                let Some(root_tbl) = root_entry.as_table_like_mut() else {
                    return Err(Error::InvalidArgument {
                        what: "plugin_settings",
                    });
                };
                let sub = root_tbl
                    .entry(plugin_id)
                    .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()));
                let Some(sub_tbl) = sub.as_table_like_mut() else {
                    return Err(Error::InvalidArgument {
                        what: "plugin_settings",
                    });
                };
                put_keeping_decor(sub_tbl, key, edit);
                Ok(true)
            } else {
                let Some(root_tbl) = doc
                    .get_mut("plugin_settings")
                    .and_then(toml_edit::Item::as_table_like_mut)
                else {
                    return Ok(false);
                };
                let Some(sub_tbl) = root_tbl
                    .get_mut(plugin_id)
                    .and_then(toml_edit::Item::as_table_like_mut)
                else {
                    return Ok(false);
                };
                Ok(sub_tbl.remove(key).is_some())
            }
        })
    }

    /// Removes `folder` from `[plugins].<map_key>`, `id` from `[plugins].disabled`, and
    /// `[plugin_settings."<id>"]` in one atomic config write.
    pub(crate) fn remove_plugin_entry(
        &self,
        map_key: &'static str,
        folder: &str,
        id: &str,
    ) -> Result<(), Error> {
        self.edit_file(Written("plugins", ""), |doc, _| {
            let table = section_table(doc, "plugins")?;
            if let Some(map) = table
                .get_mut(map_key)
                .and_then(toml_edit::Item::as_table_like_mut)
            {
                map.remove(folder);
            }
            for list_key in ["disabled", "menu_bar", "input"] {
                if let Some(list) = table
                    .get_mut(list_key)
                    .and_then(toml_edit::Item::as_array_mut)
                {
                    list.retain(|v| v.as_str() != Some(id));
                }
            }
            if let Some(list) = table.get_mut("dev").and_then(toml_edit::Item::as_array_mut) {
                let target_key = crate::plugins::external::config::folder_key(folder);
                list.retain(|v| {
                    v.as_str().is_none_or(|f| {
                        crate::plugins::external::config::folder_key(f) != target_key
                    })
                });
            }
            if let Some(root_tbl) = doc
                .get_mut("plugin_settings")
                .and_then(toml_edit::Item::as_table_like_mut)
            {
                root_tbl.remove(id);
            }
            Ok(true)
        })
    }

    /// Edits `[section]` of config.toml in place under the file lock, keeping every comment;
    /// `change` gets the section (created when missing) and says whether it changed anything.
    /// `key` is the key whose commented default line the edit drops.
    pub(crate) fn edit_section(
        &self,
        section: &'static str,
        key: &'static str,
        change: impl FnOnce(&mut dyn toml_edit::TableLike) -> Result<bool, Error>,
    ) -> Result<(), Error> {
        self.edit_file(Written(section, key), |doc, _| {
            change(section_table(doc, section)?)
        })
    }

    /// Re-reads config.toml after a file event; runs on the watcher thread.
    pub(crate) fn reload(&self) {
        let mut state = self.lock();
        let bytes = match std::fs::read(self.path()) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                if !state.has_warned_missing {
                    state.has_warned_missing = true;
                    warn!(target: "flash::core", core_id = self.core_id, "config.toml is gone; the last good settings stay");
                }
                return;
            }
            Err(source) => {
                self.report(Error::Io {
                    context: "reading config.toml",
                    source,
                });
                return;
            }
        };
        state.has_warned_missing = false;
        let hash = content_hash(&bytes);
        if state.last_hash == Some(hash) {
            return;
        }
        state.last_hash = Some(hash);
        match self.parse_bytes(&bytes) {
            Ok(snapshot) => self.apply(snapshot, SettingsOrigin::Local),
            Err(err) => self.report(err),
        }
    }

    fn notify_plugins(&self, changed: &[usize], current: &SettingsSnapshot) {
        for &i in changed {
            let section = self.schemas[i].section;
            let (Some(Some(owner)), Some(values)) = (self.owners.get(i), current.section(section))
            else {
                continue;
            };
            let Some(plugin) = self.plugins.get(*owner) else {
                continue;
            };
            match plugin.on_event(&PluginEvent::SettingsChanged { section, values }) {
                Ok(Reply::Changed) => self.shared.mark_stale(),
                // Only a key can expand; a settings event never does.
                Ok(
                    Reply::None
                    | Reply::Expand(_)
                    | Reply::ExpandTemplate { .. }
                    | Reply::ExpandThenKey { .. }
                    | Reply::ExpandTemplateThenKey { .. }
                    | Reply::ExpandArguments { .. }
                    | Reply::ExpandArgumentsThenKey { .. },
                ) => {}
                Err(err) => {
                    warn!(target: "flash::core", core_id = self.core_id, plugin = plugin.name(), kind = ?err.kind(), "plugin refused its new settings");
                }
            }
        }
    }

    /// Swaps in `next` and tells everyone whose section changed: the developer-mode hook, the
    /// owning plugin, then the app through one notice per section in descriptor order.
    /// Called with the file lock held, so two changes never interleave.
    #[expect(
        clippy::too_many_lines,
        reason = "dispatches settings updates across core services, plugins, and feature hooks"
    )]
    fn apply(&self, next: SettingsSnapshot, origin: SettingsOrigin) {
        let previous = self.current.swap(Arc::new(next));
        let current = self.current.load_full();
        if previous.core().developer_mode != current.core().developer_mode
            && let Some(hook) = &self.developer_mode
        {
            hook(current.core().developer_mode);
        }
        let changed: Vec<usize> = (0..self.schemas.len())
            .filter(|&i| {
                let name = self.schemas[i].section;
                previous.section(name) != current.section(name)
            })
            .collect();
        let commands_changed =
            previous.section(COMMANDS_SCHEMA.section) != current.section(COMMANDS_SCHEMA.section);
        if commands_changed {
            // Before the notice, so an app that re-reads the lists on it sees the new ones; the
            // shown results may depend on an alias.
            self.rebuild_shortcuts(&current);
            self.shared.mark_stale();
        }
        let root_changed =
            previous.section(ROOT_SCHEMA.section) != current.section(ROOT_SCHEMA.section);
        if root_changed {
            self.root_rules.rebuild(&current);
            self.shared.mark_stale();
        }
        let cloud_relevant = changed
            .iter()
            .any(|&i| matches!(self.schemas[i].section, "core" | "network" | "cloud"));
        if cloud_relevant && let Some(cloud) = crate::sync::lock(&self.cloud).clone() {
            let (dev_mode, dev_origin, proxy_setting) = cloud_settings_from(&current);
            cloud.settings_changed(dev_mode, dev_origin, proxy_setting);
        }
        let network_changed = changed
            .iter()
            .any(|&i| self.schemas[i].section == NETWORK_SCHEMA.section);
        if network_changed && let Some(rates) = crate::sync::lock(&self.rates).clone() {
            let (_, _, proxy_setting) = cloud_settings_from(&current);
            rates.set_proxy_setting(proxy_setting);
        }
        if changed
            .iter()
            .any(|&i| self.schemas[i].section == TEXT_IN_IMAGES_SCHEMA.section)
        {
            self.notify_text_in_images(&current);
        }
        if changed.iter().any(|&i| {
            let s = self.schemas[i].section;
            s == AI_SCHEMA.section || s == AI_ROUTING_SCHEMA.section
        }) && let Some(hook) = crate::sync::lock(&self.ai_hook).clone()
        {
            hook(&current);
        }
        if changed
            .iter()
            .any(|&i| self.schemas[i].section == MCP_SCHEMA.section)
            && let Some(hook) = crate::sync::lock(&self.mcp_hook).clone()
        {
            hook(&current);
        }
        if changed
            .iter()
            .any(|&i| self.schemas[i].section == BROWSER_EXTENSION_SCHEMA.section)
            && let Some(hook) = crate::sync::lock(&self.browser_hook).clone()
        {
            hook(&current);
        }
        if changed.iter().any(|&i| {
            let s = self.schemas[i].section;
            s == THEME_STUDIO_SCHEMA.section
                || s == WIDGETS_SCHEMA.section
                || s == WIDGETS_LAYOUT_SCHEMA.section
                || s == BACKUP_SCHEMA.section
                || s == BYO_SYNC_SCHEMA.section
                || s == SYNC_E2EE_SCHEMA.section
        }) && let Some(hook) = crate::sync::lock(&self.studio_hook).clone()
        {
            hook(&current);
        }
        if changed
            .iter()
            .any(|&i| self.schemas[i].section == AGENTS_SCHEMA.section)
            && let Some(hook) = crate::sync::lock(&self.agents_hook).clone()
        {
            hook(&current);
        }
        self.notify_plugins(&changed, &current);
        let empty_plugin_settings = super::value::Table::new();
        let plugin_settings_changed = previous.plugin_settings() != current.plugin_settings();
        if plugin_settings_changed
            && let Some(idx) = self.schemas.iter().position(|s| s.section == "plugins")
            && let Some(Some(owner)) = self.owners.get(idx)
            && let Some(plugin) = self.plugins.get(*owner)
            && let Ok(Reply::Changed) = plugin.on_event(&PluginEvent::SettingsChanged {
                section: "plugin_settings",
                values: &empty_plugin_settings,
            })
        {
            self.shared.mark_stale();
        }
        for &i in &changed {
            self.shared
                .post(Notice::SettingsChanged(self.schemas[i].section));
        }
        if plugin_settings_changed {
            self.shared.post(Notice::SettingsChanged("plugin_settings"));
        }
        let integrations_changed = changed.iter().any(|&i| {
            matches!(
                self.schemas[i].section,
                "projects" | "obsidian" | "contacts" | "reminders" | "app_notes"
            )
        });
        if commands_changed || integrations_changed {
            // After SETTINGS_CHANGED is queued, so the app hears the change first.
            self.dangling.recount();
        }
        if let Some(hook) = crate::sync::lock(&self.sync_hook).clone() {
            hook(&previous, &current, origin);
        }
    }

    /// Reads the current `config.toml` bytes as UTF-8, or returns the default file when missing.
    pub(crate) fn read_raw(&self) -> Result<String, Error> {
        let _state = self.lock();
        match std::fs::read(self.path()) {
            Ok(bytes) => String::from_utf8(bytes)
                .map_err(|e| not_utf8(e.as_bytes(), e.utf8_error().valid_up_to())),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                Ok(default_file(&self.schemas))
            }
            Err(source) => Err(Error::Io {
                context: "reading config.toml",
                source,
            }),
        }
    }

    /// Validates `text` as a `config.toml` document without touching disk or live state.
    pub(crate) fn validate_toml(&self, text: &str) -> Result<SettingsSnapshot, Error> {
        let (snapshot, _) = parse(text, &self.schemas)?;
        Ok(snapshot)
    }

    /// Replaces `config.toml` atomically with validated `text`, updates the watcher hash, and
    /// applies the new snapshot to plugins and listeners.
    pub(crate) fn replace_raw(&self, text: &str) -> Result<(), Error> {
        let mut state = self.lock();
        let (snapshot, warnings) = parse(text, &self.schemas)?;
        log_warnings(self.core_id, &warnings);
        write_atomic(&self.dir, text)?;
        state.last_hash = Some(content_hash(text.as_bytes()));
        state.has_warned_missing = false;
        self.apply(snapshot, SettingsOrigin::Local);
        Ok(())
    }

    /// Attaches the cloud service so changes to `core`, `network`, and `cloud` reach it.
    pub(crate) fn set_cloud(&self, cloud: Arc<CloudService>) {
        *crate::sync::lock(&self.cloud) = Some(cloud);
    }

    /// Wires the rates service so live `[network] proxy` changes reach it.
    pub(crate) fn set_rates(&self, rates: Arc<crate::rates::RatesService>) {
        *crate::sync::lock(&self.rates) = Some(rates);
    }

    /// Attaches the sync change hook so local edits mark pending sync items and `[sync]` changes
    /// notify the sync engine.
    pub(crate) fn set_sync_hook(&self, hook: SyncSettingsHook) {
        *crate::sync::lock(&self.sync_hook) = Some(hook);
    }

    /// Reads the current `[sync]` switches from the settings snapshot.
    pub(crate) fn sync_settings(&self) -> SyncSettings {
        SyncSettings::from_snapshot(&self.snapshot())
    }

    /// All registered schemas in descriptor order.
    pub(crate) fn schemas(&self) -> &[&'static Schema] {
        &self.schemas
    }

    /// Reads `(developer_mode, cloud.origin, network.proxy)` from the current settings snapshot.
    pub(crate) fn cloud_settings(&self) -> (bool, String, flash_http::ProxySetting) {
        cloud_settings_from(&self.snapshot())
    }

    /// The effective developer mode, for the start-up hook call.
    pub(crate) fn developer_mode(&self) -> bool {
        self.snapshot().core().developer_mode
    }

    fn rebuild_shortcuts(&self, snapshot: &SettingsSnapshot) {
        if let Some(commands) = snapshot.section(COMMANDS_SCHEMA.section) {
            self.shortcuts.rebuild(commands);
        }
    }
}

fn cloud_settings_from(snapshot: &SettingsSnapshot) -> (bool, String, flash_http::ProxySetting) {
    let dev_mode = snapshot.core().developer_mode;
    let dev_origin = snapshot
        .section(CLOUD_SCHEMA.section)
        .and_then(|t| t.get("origin"))
        .and_then(|v| match v {
            Value::String(s) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_default();
    let proxy_setting = snapshot
        .section(NETWORK_SCHEMA.section)
        .and_then(|t| t.get("proxy"))
        .and_then(|v| match v {
            Value::String(s) => flash_http::parse_network_proxy_setting(s).ok(),
            _ => None,
        })
        .unwrap_or_default();
    (dev_mode, dev_origin, proxy_setting)
}
