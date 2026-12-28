//! The installed set as the core shows it: one entry per `[plugins] local` folder with its state
//! and the words that state needs, built from the config, the manifests read so far and the
//! host's states. It is rebuilt off the key path and published whole, so every reader sees one
//! consistent set.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use flash_plugin_check::{BrokenScript, ScriptMode, script_display_name, script_folder_id};
use flash_plugin_host::manifest_io::ManifestProblem;
use flash_plugin_host::{HostState, Installed, InstalledKind, InstalledScripts, PluginStatus};
use flash_plugin_protocol::manifest::Manifest;
use flash_plugin_protocol::message::Os;
use flash_search::fold;

use super::approval::read_approval;
use super::config::{PluginsConfig, folder_key};
use super::oauth::manifest_needs_sign_in;
use super::rows::RowsSlot;
use super::scripts::{ScriptFolders, format_broken_detail, format_script_description};
use super::secrets::SecretsStore;
use super::settings::evaluate_plugin_settings;
use crate::abi::PluginState;
use crate::settings::Table;

/// What one read of a folder's plugin.json gave.
pub type ManifestRead = Result<Arc<Manifest>, ManifestProblem>;

/// The manifests read so far, by folder key.
pub type Manifests = HashMap<String, ManifestRead>;

/// The OS a manifest's `exec` must name a program for.
pub const THIS_OS: flash_plugin_protocol::message::Os = if cfg!(windows) {
    flash_plugin_protocol::message::Os::Windows
} else {
    flash_plugin_protocol::message::Os::Macos
};

/// One installed folder.
#[derive(Debug, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the four independent PLUGIN_FLAG_* bits"
)]
pub struct PluginEntry {
    /// The folder, absolute, as `[plugins] local` spells it.
    pub folder: String,
    /// The plugin id; empty while its manifest is unknown.
    pub id: String,
    /// The display name; empty while its manifest is unknown.
    pub name: String,
    /// The keyword as written; empty when there is none or another plugin came first with it.
    pub keyword: String,
    /// The keyword folded like a query.
    pub keyword_folded: String,
    /// The description.
    pub description: String,
    /// The icon file, absolute; empty when there is none.
    pub icon_path: String,
    /// The state.
    pub state: PluginState,
    /// The state's words; empty when the plugin is ready.
    pub detail: String,
    /// Whether a process of it is alive now.
    pub is_running: bool,
    /// True when this entry is a script folder rather than a plugin.
    pub is_scripts: bool,
    /// True when this entry is a sandboxed box plugin (`[plugins] box`).
    pub is_box: bool,
    /// True when installed from a git URL into Flash's own git folder.
    pub is_git: bool,
    /// True when installed from the Flash Store (`[plugins] store`).
    pub is_store: bool,
    /// True when `plugin.json` declares a `menuBar` item.
    pub has_menu_bar: bool,
    /// True when the user enabled this plugin's menu-bar / tray item (`[plugins] menu_bar`).
    pub menu_bar_on: bool,
    /// Absolute path to the template menu-bar icon if declared; empty otherwise.
    pub menu_bar_icon_path: String,
    /// True when `plugin.json` declares `permissions.input` with `"selection"`.
    pub input_selection: bool,
    /// True when `plugin.json` declares `permissions.input` with `"clipboard"`.
    pub input_clipboard: bool,
    /// True when `[plugins] input` allows this plugin to receive invoke-time input.
    pub input_allowed: bool,
    /// True when this folder is listed in `[plugins] dev` (created by Create Plugin).
    pub is_dev: bool,
    /// True when `plugin.json` declares an `oauth` sign-in block.
    pub has_sign_in: bool,
    /// True when `plugin.json` declares `instant: true` for zero-Enter keyword activation.
    pub is_instant: bool,
    /// Responsive window preset declared in `plugin.json` (`default`, `studio`, or `browser`).
    pub window_preset: flash_plugin_protocol::pages::WindowPreset,
    /// True when M5 commands are enabled and this plugin exposes root command rows (`commands[]`).
    pub has_root_commands: bool,
    /// Plugin version from `plugin.json` (empty for scripts or while loading).
    pub version: String,
    /// Plugin author from `plugin.json` (empty for scripts or while loading).
    pub author: String,
    /// Git URL when `is_git` is true; empty otherwise.
    pub source: String,
    /// Title of the first missing required setting when `state == PluginState::NeedsSetup`.
    pub missing_setting_title: String,
    /// Its rows, for every entry with a readable manifest.
    pub rows: Option<Arc<RowsSlot>>,
}

/// One script command row in the root list.
#[derive(Debug, Clone)]
pub struct ScriptRowEntry {
    /// Owning folder id (`scripts/<slug>`).
    pub folder_id: String,
    /// Absolute path to the script file.
    pub script_path: String,
    /// Script file name inside the folder.
    pub file: String,
    /// Stable id `<folder_id>#<file>`.
    pub stable_id: String,
    /// Header title.
    pub title: String,
    /// Header description, or the folder's display name.
    pub subtitle: String,
    /// Keyword as written (empty if absent or lost to a collision).
    pub keyword: String,
    /// Folded keyword for matching.
    pub keyword_folded: String,
    /// Whether the script declares `@flash.argument` or `@flash.argument1`.
    pub has_argument: bool,
    /// Declared positional arguments (`$1..$3`).
    pub arguments: Vec<flash_plugin_check::ScriptArgument>,
    /// Refresh interval in seconds for `inline` mode.
    pub refresh_time_secs: Option<u64>,
    /// Output mode (`compact`, `silent`, `fullOutput`, or `inline`).
    pub mode: ScriptMode,
    /// Owning folder's state.
    pub state: PluginState,
    /// State words when the folder is not ready.
    pub state_detail: String,
}

impl PluginEntry {
    /// Whether it has a plugin entry row: its manifest is known, it is not a script folder, and
    /// its id is its own.
    #[must_use]
    pub fn has_entry_row(&self) -> bool {
        !self.is_scripts
            && !self.has_root_commands
            && !self.id.is_empty()
            && !matches!(self.state, PluginState::Duplicate | PluginState::OtherOs)
    }

    /// Whether its scope sends queries: Ready, and the two Node states, where a query only asks
    /// for Node to be looked for again.
    #[must_use]
    pub fn takes_queries(&self) -> bool {
        matches!(
            self.state,
            PluginState::Ready | PluginState::NoNode | PluginState::OldNode
        )
    }
}

/// The words a state needs said, from one table both apps read through the plugin list and the
/// entry rows; `specifics` is the field, the version or the API the state is about.
#[must_use]
pub fn state_words(state: PluginState, specifics: &str) -> String {
    let words = match state {
        PluginState::Ready => return String::new(),
        PluginState::Off => "Turned off",
        PluginState::Crashed => "Stopped after repeated crashes",
        PluginState::Changed => "Changed since it was installed",
        PluginState::Invalid => "Its plugin.json has a problem",
        PluginState::NoNode | PluginState::OldNode => "Needs Node.js 24.12 or newer",
        PluginState::NeedsNewerFlash => "Needs a newer version of Flash",
        PluginState::NoBuildForOs if cfg!(target_os = "windows") => "Not built for Windows",
        PluginState::NoBuildForOs if cfg!(target_os = "macos") => "Not built for macOS",
        PluginState::NoBuildForOs => "Not built for Linux",
        PluginState::Duplicate => "Another plugin has the same id",
        PluginState::Loading => "Loading\u{2026}",
        PluginState::Preparing => "Preparing\u{2026}",
        PluginState::NoBox => "The plugin sandbox is not available",
        PluginState::NeedsSetup => {
            return if specifics.is_empty() {
                "Needs setup".to_owned()
            } else if specifics.starts_with("Needs sign-in") {
                specifics.to_owned()
            } else {
                format!("Needs setup: {specifics}")
            };
        }
        PluginState::OtherOs => {
            return if specifics.is_empty() {
                THIS_OS.other_os_message().to_owned()
            } else {
                specifics.to_owned()
            };
        }
        PluginState::Downloading => "Downloading\u{2026}",
        PluginState::Revoked => "Removed from the store for safety",
        PluginState::StartFailed => {
            return if specifics.is_empty() {
                "Could not start".to_owned()
            } else {
                format!("Could not start: {specifics}")
            };
        }
    };
    if specifics.is_empty() {
        words.to_owned()
    } else {
        format!("{words} ({specifics})")
    }
}

/// The host's state as the list's.
fn from_host(state: &HostState) -> (PluginState, &str) {
    match state {
        HostState::Ready => (PluginState::Ready, ""),
        HostState::Off => (PluginState::Off, ""),
        HostState::Crashed => (PluginState::Crashed, ""),
        HostState::Changed => (PluginState::Changed, ""),
        HostState::Invalid(field) => (PluginState::Invalid, field),
        HostState::NoNode => (PluginState::NoNode, ""),
        HostState::OldNode(version) => (PluginState::OldNode, version),
        HostState::NoBuildForOs => (PluginState::NoBuildForOs, ""),
        HostState::Preparing => (PluginState::Preparing, ""),
        HostState::NoBox => (PluginState::NoBox, ""),
        HostState::StartFailed(detail) => (PluginState::StartFailed, detail.as_str()),
    }
}

/// Extra context used to evaluate plugin settings, OS support, and git provenance.
pub struct EvalContext<'a> {
    /// Stored `[plugin_settings."<id>"]` tables from `config.toml`.
    pub stored_settings: &'a BTreeMap<String, Table>,
    /// RAM-only secrets provided by the app.
    pub secrets: &'a SecretsStore,
    /// True when the core was created with `FLASH_CONFIG_FLAG_PLUGIN_SECRETS`.
    pub secrets_enabled: bool,
    /// Core data folder for reading `approved.json` git provenance (optional in unit tests).
    pub data_root: Option<&'a Path>,
    /// Target OS judged against `platforms`.
    pub os: Os,
    /// Store plugin ids revoked by a verified kill list.
    pub revoked_store_ids: &'a BTreeSet<String>,
    /// Shared OAuth service used to evaluate `oauth.required` sign-in state.
    pub oauth: Option<&'a Arc<crate::oauth::OAuthService>>,
    /// True when the core was created with `FLASH_CONFIG_FLAG_PLUGIN_OAUTH`.
    pub plugin_oauth_enabled: bool,
    /// Whether developer mode is currently enabled.
    pub developer_mode: bool,
    /// Active Flash Cloud API origin (for relay OAuth registrations).
    pub api_origin: Option<crate::cloud::Origin>,
}

impl Default for EvalContext<'_> {
    fn default() -> Self {
        static EMPTY_STORED: BTreeMap<String, Table> = BTreeMap::new();
        static EMPTY_SECRETS: std::sync::OnceLock<SecretsStore> = std::sync::OnceLock::new();
        static EMPTY_REVOKED: BTreeSet<String> = BTreeSet::new();
        Self {
            stored_settings: &EMPTY_STORED,
            secrets: EMPTY_SECRETS.get_or_init(SecretsStore::default),
            secrets_enabled: false,
            data_root: None,
            os: THIS_OS,
            revoked_store_ids: &EMPTY_REVOKED,
            oauth: None,
            plugin_oauth_enabled: false,
            developer_mode: false,
            api_origin: None,
        }
    }
}

/// Resolves `[plugins] store` entries to `(id, folder, pin)` using `data_root`.
#[must_use]
pub fn store_folder_entries(
    config: &PluginsConfig,
    data_root: Option<&Path>,
) -> Vec<(String, String, String)> {
    let Some(root) = data_root else {
        return Vec::new();
    };
    config
        .store
        .iter()
        .map(|(id, raw)| {
            let folder = crate::store::install::store_package_dir(root, id)
                .to_string_lossy()
                .into_owned();
            let pin = crate::store::catalog::parse_store_config_value(raw)
                .map_or_else(String::new, |(_, _, pin)| pin);
            (id.clone(), folder, pin)
        })
        .collect()
}

fn empty_plugin_entry(folder: &str, is_box: bool, store_id: Option<&str>) -> PluginEntry {
    PluginEntry {
        folder: folder.to_owned(),
        id: store_id.unwrap_or_default().to_owned(),
        name: String::new(),
        keyword: String::new(),
        keyword_folded: String::new(),
        description: String::new(),
        icon_path: String::new(),
        state: PluginState::Loading,
        detail: String::new(),
        is_running: false,
        is_scripts: false,
        is_box,
        is_git: false,
        is_store: store_id.is_some(),
        has_menu_bar: false,
        menu_bar_on: false,
        menu_bar_icon_path: String::new(),
        input_selection: false,
        input_clipboard: false,
        input_allowed: false,
        is_dev: false,
        has_sign_in: false,
        is_instant: false,
        window_preset: flash_plugin_protocol::pages::WindowPreset::Default,
        has_root_commands: false,
        version: String::new(),
        author: String::new(),
        source: String::new(),
        missing_setting_title: String::new(),
        rows: None,
    }
}

fn try_push_store_special(
    entry: &mut PluginEntry,
    store_id: Option<&str>,
    pin: &str,
    revoked_store_ids: &std::collections::BTreeSet<String>,
    ids: &mut HashSet<String>,
    out: &mut Vec<PluginEntry>,
) -> bool {
    let Some(sid) = store_id else {
        return false;
    };
    if revoked_store_ids.contains(sid) {
        ids.insert(sid.to_owned());
        entry.state = PluginState::Revoked;
        entry.detail = state_words(PluginState::Revoked, "");
        out.push(entry.clone());
        return true;
    }
    if pin.is_empty() {
        ids.insert(sid.to_owned());
        entry.state = PluginState::Invalid;
        "Install it again from the Store".clone_into(&mut entry.detail);
        out.push(entry.clone());
        return true;
    }
    false
}

fn collect_plugin_sources<'a>(
    config: &'a PluginsConfig,
    store_entries: &'a [(String, String, String)],
) -> Vec<(&'a str, &'a str, bool, Option<&'a str>)> {
    config
        .local
        .iter()
        .map(|(f, p)| (f.as_str(), p.as_str(), false, None))
        .chain(
            config
                .box_plugins
                .iter()
                .map(|(f, p)| (f.as_str(), p.as_str(), true, None)),
        )
        .chain(
            store_entries
                .iter()
                .map(|(id, f, p)| (f.as_str(), p.as_str(), true, Some(id.as_str()))),
        )
        .collect()
}

fn apply_menu_and_input_flags(
    entry: &mut PluginEntry,
    config: &PluginsConfig,
    folder: &str,
    manifest: &Manifest,
    is_box: bool,
    store_id: Option<&str>,
) {
    entry.is_dev = !is_box && store_id.is_none() && config.is_dev_folder(folder);
    entry.has_sign_in = manifest.oauth.is_some();
    entry.is_instant = manifest.instant;
    entry.window_preset = manifest.window.unwrap_or_default();
    entry.has_menu_bar = manifest.menu_bar.is_some();
    entry.menu_bar_on = entry.has_menu_bar && config.is_menu_bar_on(&manifest.id);
    if let Some(mb) = &manifest.menu_bar
        && let Some(icon) = &mb.icon
    {
        entry.menu_bar_icon_path = Path::new(folder).join(icon).to_string_lossy().into_owned();
    }
    if let Some(perms) = &manifest.permissions {
        entry.input_selection = perms
            .input
            .contains(&flash_plugin_protocol::menu::InputSource::Selection);
        entry.input_clipboard = perms
            .input
            .contains(&flash_plugin_protocol::menu::InputSource::Clipboard);
    }
    entry.input_allowed =
        (entry.input_selection || entry.input_clipboard) && config.is_input_allowed(&manifest.id);
}

/// Builds every entry in config order (local plugins first, then script folders) and every
/// script command row. `rows` gives each plugin id its rows slot.
#[must_use]
pub fn build_entries<S: std::hash::BuildHasher>(
    config: &PluginsConfig,
    manifests: &Manifests,
    script_folders: &ScriptFolders,
    script_changed: &HashSet<String, S>,
    statuses: &[PluginStatus],
    eval: &EvalContext<'_>,
    mut rows: impl FnMut(&str, bool) -> Arc<RowsSlot>,
) -> (Vec<PluginEntry>, Vec<ScriptRowEntry>) {
    let mut ids = HashSet::new();
    let mut keywords = HashSet::new();
    let store_entries = store_folder_entries(config, eval.data_root);
    let mut out = Vec::with_capacity(
        config.local.len() + config.box_plugins.len() + store_entries.len() + config.scripts.len(),
    );
    for (folder, pin, is_box, store_id) in collect_plugin_sources(config, &store_entries) {
        let mut entry = empty_plugin_entry(folder, is_box, store_id);
        if try_push_store_special(
            &mut entry,
            store_id,
            pin,
            eval.revoked_store_ids,
            &mut ids,
            &mut out,
        ) {
            continue;
        }
        let specifics = match manifests.get(&folder_key(folder)) {
            None => String::new(),
            Some(Err(ManifestProblem::Missing)) => {
                entry.state = PluginState::Invalid;
                "no plugin.json".to_owned()
            }
            Some(Err(ManifestProblem::Invalid(field))) => {
                entry.state = PluginState::Invalid;
                field.clone()
            }
            Some(Err(ManifestProblem::NeedsNewerFlash(api))) => {
                entry.state = PluginState::NeedsNewerFlash;
                format!("plugin API {api}")
            }
            Some(Ok(manifest)) => apply_manifest_entry(
                &mut entry,
                config,
                folder,
                pin,
                is_box,
                store_id,
                manifest,
                statuses,
                eval,
                &mut ids,
                &mut keywords,
                &mut rows,
            ),
        };
        entry.detail = if entry.state == PluginState::Changed && entry.is_dev {
            "Changed while Flash was not watching. Save a file to reload it.".to_owned()
        } else {
            state_words(entry.state, &specifics)
        };
        out.push(entry);
    }

    let mut script_rows = Vec::new();
    for (folder, pin) in &config.scripts {
        build_script_folder_entry(
            config,
            folder,
            pin,
            script_folders,
            script_changed,
            eval.data_root,
            &mut ids,
            &mut keywords,
            &mut out,
            &mut script_rows,
        );
    }
    (out, script_rows)
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal helper populating one PluginEntry from a parsed manifest"
)]
fn apply_manifest_entry(
    entry: &mut PluginEntry,
    config: &PluginsConfig,
    folder: &str,
    pin: &str,
    is_box: bool,
    store_id: Option<&str>,
    manifest: &Manifest,
    statuses: &[PluginStatus],
    eval: &EvalContext<'_>,
    ids: &mut HashSet<String>,
    keywords: &mut HashSet<String>,
    rows: &mut impl FnMut(&str, bool) -> Arc<RowsSlot>,
) -> String {
    let duplicate = !ids.insert(manifest.id.clone());
    let status = statuses.iter().find(|s| s.id == manifest.id);
    let evaluated = evaluate_plugin_settings(
        manifest,
        eval.stored_settings.get(&manifest.id),
        eval.secrets.view(&manifest.id).as_ref(),
        eval.secrets_enabled,
    );
    let sign_in_subtitle = manifest_needs_sign_in(
        manifest,
        eval.stored_settings.get(&manifest.id),
        eval.oauth,
        eval.plugin_oauth_enabled,
        eval.developer_mode,
        eval.api_origin.clone(),
    );
    let setup_specifics = evaluated
        .first_missing_title
        .as_deref()
        .or(sign_in_subtitle.as_deref());
    let (state, specifics) = known_state(
        config,
        manifest,
        pin,
        is_box,
        duplicate,
        status.map(|s| &s.state),
        setup_specifics,
        eval.os,
    );
    entry.state = state;
    entry.is_running = !duplicate && status.is_some_and(|s| s.running);
    if state == PluginState::NeedsSetup {
        entry.missing_setting_title = evaluated.first_missing_title.unwrap_or_default();
    }
    if let Some(root) = eval.data_root
        && let Some(rec) = read_approval(root, &manifest.id)
        && let Some(src) = rec.source
    {
        entry.is_git = true;
        entry.source = src.url;
    }
    describe(entry, folder, manifest, keywords, duplicate);
    apply_menu_and_input_flags(entry, config, folder, manifest, is_box, store_id);
    entry.rows = (!duplicate).then(|| rows(&manifest.id, state == PluginState::Off));
    specifics
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal helper sharing the id and keyword sets with build_entries"
)]
fn build_script_folder_entry<S: std::hash::BuildHasher>(
    config: &PluginsConfig,
    folder: &str,
    pin: &str,
    script_folders: &ScriptFolders,
    script_changed: &HashSet<String, S>,
    data_root: Option<&Path>,
    ids: &mut HashSet<String>,
    keywords: &mut HashSet<String>,
    out: &mut Vec<PluginEntry>,
    script_rows: &mut Vec<ScriptRowEntry>,
) {
    let folder_path = Path::new(folder);
    let id = script_folder_id(folder_path);
    let name = script_display_name(folder_path);
    let duplicate = !ids.insert(id.clone());
    let source = data_root
        .and_then(|root| read_approval(root, &id))
        .and_then(|rec| rec.source)
        .map_or_default(|s| s.url);

    let mut entry = PluginEntry {
        folder: folder.to_owned(),
        id: id.clone(),
        name: name.clone(),
        keyword: String::new(),
        keyword_folded: String::new(),
        description: String::new(),
        icon_path: String::new(),
        state: PluginState::Loading,
        detail: String::new(),
        is_running: false,
        is_scripts: true,
        is_box: false,
        is_git: !source.is_empty(),
        is_store: false,
        has_menu_bar: false,
        menu_bar_on: false,
        menu_bar_icon_path: String::new(),
        input_selection: false,
        input_clipboard: false,
        input_allowed: false,
        is_dev: false,
        has_sign_in: false,
        is_instant: false,
        window_preset: flash_plugin_protocol::pages::WindowPreset::Default,
        has_root_commands: false,
        version: String::new(),
        author: String::new(),
        source,
        missing_setting_title: String::new(),
        rows: None,
    };

    if duplicate {
        entry.state = PluginState::Duplicate;
        entry.detail = state_words(PluginState::Duplicate, "");
        out.push(entry);
        return;
    }

    let Some(read) = script_folders.get(&folder_key(folder)) else {
        entry.detail = state_words(PluginState::Loading, "");
        out.push(entry);
        return;
    };

    let report = match read {
        Ok(report) => report,
        Err(why) => {
            entry.state = PluginState::Invalid;
            entry.detail = state_words(PluginState::Invalid, why);
            out.push(entry);
            return;
        }
    };

    entry.state = if config.is_disabled(&id) {
        PluginState::Off
    } else if pin.is_empty() || script_changed.contains(&id) {
        PluginState::Changed
    } else {
        PluginState::Ready
    };

    let mut broken: Vec<BrokenScript> = report.broken.clone();
    let mut runnable = 0_usize;
    let state_detail = state_words(entry.state, "");

    for cmd in &report.commands {
        if let Some(row) = build_script_row(
            cmd,
            &id,
            &name,
            folder_path,
            entry.state,
            &state_detail,
            keywords,
            &mut broken,
        ) {
            runnable += 1;
            script_rows.push(row);
        }
    }

    entry.description = format_script_description(runnable);
    entry.detail = if entry.state == PluginState::Ready {
        format_broken_detail(&broken)
    } else {
        state_detail
    };
    out.push(entry);
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal helper constructing one ScriptRowEntry while checking keyword uniqueness"
)]
fn build_script_row(
    cmd: &flash_plugin_check::ScriptCommand,
    folder_id: &str,
    folder_name: &str,
    folder_path: &Path,
    state: PluginState,
    state_detail: &str,
    keywords: &mut HashSet<String>,
    broken: &mut Vec<BrokenScript>,
) -> Option<ScriptRowEntry> {
    let mut kw = cmd.header.keyword.clone().unwrap_or_default();
    let mut kw_folded = if kw.is_empty() {
        String::new()
    } else {
        fold(&kw)
    };
    if !kw_folded.is_empty() && !keywords.insert(kw_folded.clone()) {
        // A command that declares `argument` cannot take one without its keyword, so skip it.
        if cmd.header.argument.is_some() {
            broken.push(BrokenScript {
                file: cmd.file.clone(),
                reason: "keyword already used".to_owned(),
            });
            return None;
        }
        kw.clear();
        kw_folded.clear();
    }
    let subtitle = cmd
        .header
        .description
        .clone()
        .filter(|d| !d.is_empty())
        .or_else(|| cmd.header.package_name.clone())
        .unwrap_or_else(|| folder_name.to_owned());
    Some(ScriptRowEntry {
        folder_id: folder_id.to_owned(),
        script_path: folder_path.join(&cmd.file).to_string_lossy().into_owned(),
        file: cmd.file.clone(),
        stable_id: format!("{folder_id}#{}", cmd.file),
        title: cmd.header.title.clone(),
        subtitle,
        keyword: kw,
        keyword_folded: kw_folded,
        has_argument: !cmd.header.arguments.is_empty(),
        arguments: cmd.header.arguments.clone(),
        refresh_time_secs: cmd.header.refresh_time_secs,
        mode: cmd.header.mode,
        state,
        state_detail: state_detail.to_owned(),
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal state classifier combining config, manifest, host, settings, and OS"
)]
fn known_state(
    config: &PluginsConfig,
    manifest: &Manifest,
    pin: &str,
    is_box: bool,
    duplicate: bool,
    host: Option<&HostState>,
    missing_setting_title: Option<&str>,
    os: Os,
) -> (PluginState, String) {
    if duplicate {
        return (PluginState::Duplicate, String::new());
    }
    if !manifest.supports_os(os) {
        return (PluginState::OtherOs, os.other_os_message().to_owned());
    }
    if !is_box && manifest.entry(os).is_none() {
        return (PluginState::NoBuildForOs, String::new());
    }
    if config.is_disabled(&manifest.id) {
        return (PluginState::Off, String::new());
    }
    if pin.is_empty() {
        return (PluginState::Changed, String::new());
    }
    let (state, specifics) = host.map_or((PluginState::Ready, String::new()), |state| {
        let (state, specifics) = from_host(state);
        (state, specifics.to_owned())
    });
    if let Some(missing) = missing_setting_title
        && matches!(
            state,
            PluginState::Ready
                | PluginState::Off
                | PluginState::NoNode
                | PluginState::OldNode
                | PluginState::Preparing
        )
    {
        return (PluginState::NeedsSetup, missing.to_owned());
    }
    (state, specifics)
}

fn describe(
    entry: &mut PluginEntry,
    folder: &str,
    manifest: &Manifest,
    keywords: &mut HashSet<String>,
    duplicate: bool,
) {
    entry.id.clone_from(&manifest.id);
    entry.name.clone_from(&manifest.name);
    entry.description.clone_from(&manifest.description);
    entry.version.clone_from(&manifest.version);
    entry.author.clone_from(&manifest.author);
    if let Some(icon) = &manifest.icon {
        entry.icon_path = std::path::Path::new(folder)
            .join(icon)
            .to_string_lossy()
            .into_owned();
    }
    let keyword = manifest.keyword.as_deref().map_or_else(String::new, fold);
    // A keyword another plugin already uses is lost by the later one in config order.
    if !duplicate && !keyword.is_empty() && keywords.insert(keyword.clone()) {
        entry.keyword = manifest.keyword.clone().unwrap_or_default();
        entry.keyword_folded = keyword;
    }
}

/// The plugins the host runs: a readable manifest, an id of its own, a program for this OS and a
/// pin. Disabled ones are given too, so the host stops them.
#[must_use]
pub fn host_set(
    config: &PluginsConfig,
    manifests: &Manifests,
    eval: &EvalContext<'_>,
) -> Vec<Installed> {
    let store_entries = store_folder_entries(config, eval.data_root);
    let mut ids = HashSet::new();
    config
        .local
        .iter()
        .map(|(f, p)| (f.as_str(), p.as_str(), InstalledKind::Local, None))
        .chain(
            config
                .box_plugins
                .iter()
                .map(|(f, p)| (f.as_str(), p.as_str(), InstalledKind::Box, None)),
        )
        .chain(store_entries.iter().map(|(id, f, p)| {
            (
                f.as_str(),
                p.as_str(),
                InstalledKind::Box,
                Some(id.as_str()),
            )
        }))
        .filter_map(|(folder, pin, kind, store_id)| {
            if let Some(sid) = store_id
                && eval.revoked_store_ids.contains(sid)
            {
                return None;
            }
            let manifest = manifests.get(&folder_key(folder))?.as_ref().ok()?;
            let os_ok = manifest.supports_os(eval.os)
                && (kind == InstalledKind::Box || manifest.entry(eval.os).is_some());
            let runs = ids.insert(manifest.id.clone()) && os_ok && !pin.is_empty();
            if !runs {
                return None;
            }
            let evaluated = evaluate_plugin_settings(
                manifest,
                eval.stored_settings.get(&manifest.id),
                eval.secrets.view(&manifest.id).as_ref(),
                eval.secrets_enabled,
            );
            let sign_in_missing = manifest_needs_sign_in(
                manifest,
                eval.stored_settings.get(&manifest.id),
                eval.oauth,
                eval.plugin_oauth_enabled,
                eval.developer_mode,
                eval.api_origin.clone(),
            )
            .is_some();
            let enabled = !config.is_disabled(&manifest.id)
                && evaluated.first_missing_title.is_none()
                && !sign_in_missing;
            let is_dev =
                kind == InstalledKind::Local && store_id.is_none() && config.is_dev_folder(folder);
            let menu_bar_on = manifest.menu_bar.is_some() && config.is_menu_bar_on(&manifest.id);
            Some(Installed {
                id: manifest.id.clone(),
                folder: folder.into(),
                pin: pin.to_owned(),
                manifest: Arc::clone(manifest),
                enabled,
                kind,
                settings: evaluated.effective.map,
                is_dev,
                menu_bar_on,
            })
        })
        .collect()
}

/// The script folders the host can run: unique id, readable, and pinned.
#[must_use]
pub fn host_script_set(
    config: &PluginsConfig,
    manifests: &Manifests,
    script_folders: &ScriptFolders,
) -> Vec<InstalledScripts> {
    let mut ids: HashSet<String> = config
        .local
        .iter()
        .chain(config.box_plugins.iter())
        .filter_map(|(f, _)| Some(manifests.get(&folder_key(f))?.as_ref().ok()?.id.clone()))
        .collect();
    config
        .scripts
        .iter()
        .filter_map(|(folder, pin)| {
            let id = script_folder_id(Path::new(folder));
            let ok = ids.insert(id.clone())
                && script_folders
                    .get(&folder_key(folder))
                    .is_some_and(Result::is_ok)
                && !pin.is_empty();
            ok.then(|| InstalledScripts {
                id: id.clone(),
                folder: folder.into(),
                pin: pin.clone(),
                enabled: !config.is_disabled(&id),
            })
        })
        .collect()
}

/// Whether two script rows show the same.
#[must_use]
pub(super) fn same_script_row(a: &ScriptRowEntry, b: &ScriptRowEntry) -> bool {
    (
        &a.stable_id,
        &a.title,
        &a.subtitle,
        &a.keyword,
        a.has_argument,
        a.mode,
        a.state,
        &a.state_detail,
    ) == (
        &b.stable_id,
        &b.title,
        &b.subtitle,
        &b.keyword,
        b.has_argument,
        b.mode,
        b.state,
        &b.state_detail,
    )
}

/// Whether two entries show the same: every field but the running flag.
#[must_use]
pub(super) fn same_shown(a: &PluginEntry, b: &PluginEntry) -> bool {
    (
        &a.folder,
        &a.id,
        &a.name,
        &a.keyword,
        &a.description,
        &a.icon_path,
        a.state,
        &a.detail,
        &a.source,
    ) == (
        &b.folder,
        &b.id,
        &b.name,
        &b.keyword,
        &b.description,
        &b.icon_path,
        b.state,
        &b.detail,
        &b.source,
    ) && (
        a.is_box,
        a.is_git,
        a.is_store,
        a.has_menu_bar,
        a.menu_bar_on,
        a.input_selection,
        a.input_clipboard,
        a.input_allowed,
        a.is_dev,
        a.has_sign_in,
    ) == (
        b.is_box,
        b.is_git,
        b.is_store,
        b.has_menu_bar,
        b.menu_bar_on,
        b.input_selection,
        b.input_clipboard,
        b.input_allowed,
        b.is_dev,
        b.has_sign_in,
    )
}
