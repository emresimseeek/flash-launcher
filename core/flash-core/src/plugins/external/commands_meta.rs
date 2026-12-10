//! Protocol v1.11 multi-command rows, persisted live subtitle overrides (`plugin_command_meta`),
//! inline command arguments, and `command.updateMetadata` / `command.launch` capability handlers.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use arc_swap::ArcSwap;
use flash_plugin_capabilities::CapError;
use flash_plugin_capabilities::system::SystemCapContext;
use flash_plugin_host::ProcessHost;
use flash_plugin_protocol::capability::CapMethod;
use flash_plugin_protocol::commands::{
    CommandArgument, CommandMode, CommandTrigger, LaunchCommandParams, MAX_COMMAND_ARG_VALUE_BYTES,
    MAX_COMMAND_ARGUMENTS, MAX_COMMAND_SUBTITLE_BYTES, UpdateCommandMetadataParams,
    is_valid_command_id,
};
use flash_plugin_protocol::manifest::Manifest;
use flash_search::fold;
use flash_store::{PluginCommandMetaRow, WriteOp};
use serde_json::{Value, json};

use super::config::folder_key;
use super::core_caps::parse_required_params;
use super::installed::{Manifests, PluginEntry};
use super::service::ExternalPlugins;
use crate::abi::{PLUGIN_ACTION_ORIGIN_SCOPE, Pick, PluginState};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::home::{NEVER_LINKED, NEVER_SUGGESTED};
use crate::notice::Notice;
use crate::plugin::Plugin;
use crate::plugins::commands::CommandsPlugin;
use crate::plugins::snippets::ArgumentSpec;
use crate::search::Shared;
use crate::sync::lock;
use crate::writer::WriterHandle;

/// One declared plugin command row in the root launcher list (`plugins:<plugin_id>#<cmd_id>`).
#[derive(Debug, Clone)]
pub struct CommandRowEntry {
    /// Owning plugin id (`author/name`).
    pub plugin_id: String,
    /// Declared command id inside the plugin.
    pub command_id: String,
    /// Stable id `<plugin_id>#<command_id>`.
    pub stable_id: String,
    /// Command display title.
    pub title: String,
    /// Effective subtitle (live override -> manifest subtitle -> plugin name).
    pub subtitle: String,
    /// Keyword as written (empty if absent or lost to collision).
    pub keyword: String,
    /// Folded keyword for root matching.
    pub keyword_folded: String,
    /// Execution mode (`View` or `NoView`).
    pub mode: CommandMode,
    /// True when eligible as a root fallback target.
    pub fallback: bool,
    /// Declared inline arguments (at most 3).
    pub arguments: Vec<CommandArgument>,
    /// Owning plugin's state.
    pub state: PluginState,
    /// Owning plugin's state words when not ready.
    pub state_detail: String,
}

impl CommandRowEntry {
    /// Converts declared inline arguments into Core's shared [`ArgumentSpec`] format.
    #[must_use]
    pub fn argument_specs(&self) -> Vec<ArgumentSpec> {
        self.arguments
            .iter()
            .map(|arg| ArgumentSpec {
                name: if arg.placeholder.is_empty() {
                    arg.name.clone()
                } else {
                    arg.placeholder.clone()
                },
                default_value: String::new(),
                options: arg.data.iter().map(|c| c.value.clone()).collect(),
                is_required: arg.required,
            })
            .collect()
    }
}

/// Lock-free RAM mirror + SQLite writer for live command subtitle overrides.
#[derive(Default)]
pub struct CommandMetaStore {
    overrides: ArcSwap<HashMap<String, String>>,
    write_lock: Mutex<()>,
    writer: OnceLock<WriterHandle>,
}

impl CommandMetaStore {
    /// Creates an empty metadata store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads persisted subtitle overrides read at startup from `flash.db`.
    pub fn load_initial(&self, rows: Vec<PluginCommandMetaRow>) {
        let _guard = lock(&self.write_lock);
        let mut map = HashMap::with_capacity(rows.len());
        for row in rows {
            if !row.subtitle.is_empty() {
                map.insert(meta_key(&row.plugin_id, &row.command_id), row.subtitle);
            }
        }
        self.overrides.store(Arc::new(map));
    }

    /// Attaches the core's writer thread handle for persistence.
    pub(crate) fn attach_writer(&self, writer: WriterHandle) {
        let _ = self.writer.set(writer);
    }

    /// Snapshot of current subtitle overrides; lock-free.
    #[must_use]
    pub fn snapshot(&self) -> Arc<HashMap<String, String>> {
        self.overrides.load_full()
    }

    /// Sets or clears (`""`) a command's live subtitle override in RAM and SQLite.
    pub fn set(&self, plugin_id: &str, command_id: &str, subtitle: &str, now_ms: i64) {
        let key = meta_key(plugin_id, command_id);
        {
            let _guard = lock(&self.write_lock);
            let mut next = (**self.overrides.load()).clone();
            if subtitle.is_empty() {
                next.remove(&key);
            } else {
                next.insert(key, subtitle.to_owned());
            }
            self.overrides.store(Arc::new(next));
        }
        if let Some(writer) = self.writer.get() {
            if subtitle.is_empty() {
                writer.send(WriteOp::PluginCommandMetaDelete {
                    plugin_id: plugin_id.to_owned(),
                    command_id: command_id.to_owned(),
                });
            } else {
                writer.send(WriteOp::PluginCommandMetaPut {
                    plugin_id: plugin_id.to_owned(),
                    command_id: command_id.to_owned(),
                    subtitle: subtitle.to_owned(),
                    updated_at: now_ms,
                });
            }
        }
    }

    /// Removes all subtitle overrides belonging to an uninstalled plugin.
    pub fn clear_plugin(&self, plugin_id: &str) {
        let prefix = format!("{plugin_id}#");
        {
            let _guard = lock(&self.write_lock);
            let current = self.overrides.load();
            if !current.contains_key(plugin_id) && !current.keys().any(|k| k.starts_with(&prefix)) {
                return;
            }
            let mut next = (**current).clone();
            next.remove(plugin_id);
            next.retain(|k, _| !k.starts_with(&prefix));
            self.overrides.store(Arc::new(next));
        }
        if let Some(writer) = self.writer.get() {
            writer.send(WriteOp::PluginCommandMetaClearPlugin {
                plugin_id: plugin_id.to_owned(),
            });
        }
    }
}

/// Canonical lookup key in [`CommandMetaStore`].
#[must_use]
pub fn meta_key(plugin_id: &str, command_id: &str) -> String {
    if command_id.is_empty() {
        plugin_id.to_owned()
    } else {
        format!("{plugin_id}#{command_id}")
    }
}

/// Ephemeral in-RAM inline argument values attached to an active `Scope::Plugin` command session.
#[derive(Default)]
pub struct PendingCommandArgs {
    map: Mutex<HashMap<String, Vec<String>>>,
}

impl PendingCommandArgs {
    /// Stores inline argument values for `<plugin_id>#<command_id>` (empty clears).
    pub fn set(&self, target: &str, args: Vec<String>) {
        let mut map = lock(&self.map);
        if args.is_empty() {
            map.remove(target);
        } else {
            map.insert(target.to_owned(), args);
        }
    }

    /// Reads the current inline argument values for `<plugin_id>#<command_id>`.
    #[must_use]
    pub fn get(&self, target: &str) -> Vec<String> {
        lock(&self.map).get(target).cloned().unwrap_or_default()
    }

    /// Clears every active session's inline argument values (called on `scope_left(Scope::Plugin)`).
    pub fn clear_all(&self) {
        lock(&self.map).clear();
    }
}

/// Builds root [`CommandRowEntry`] rows for all installed plugins declaring `commands[]` when
/// `commands_enabled` is true. Also marks `entry.has_root_commands` and applies root subtitle
/// overrides on legacy single-entry plugins.
pub fn build_command_rows<HMap: std::hash::BuildHasher, HSet: std::hash::BuildHasher>(
    entries: &mut [PluginEntry],
    manifests: &Manifests,
    commands_enabled: bool,
    meta_overrides: &HashMap<String, String, HMap>,
    keywords: &mut HashSet<String, HSet>,
) -> Vec<CommandRowEntry> {
    let mut out = Vec::new();
    for entry in entries.iter_mut() {
        if entry.is_scripts
            || entry.id.is_empty()
            || matches!(entry.state, PluginState::Duplicate | PluginState::OtherOs)
        {
            continue;
        }
        if let Some(root_sub) = meta_overrides.get(&entry.id)
            && !root_sub.is_empty()
        {
            entry.description.clone_from(root_sub);
        }
        if !commands_enabled {
            continue;
        }
        let Some(Ok(manifest)) = manifests.get(&folder_key(&entry.folder)) else {
            continue;
        };
        if manifest.commands.is_empty() {
            continue;
        }
        let mut added_root = false;
        for cmd in &manifest.commands {
            if cmd.mode == CommandMode::MenuBar {
                continue;
            }
            let is_first_root = !added_root;
            added_root = true;
            let stable_id = format!("{}#{}", entry.id, cmd.id);
            let mut kw = cmd.keyword.clone().unwrap_or_default();
            if kw.is_empty()
                && is_first_root
                && let Some(top_kw) = manifest.keyword.as_deref()
                && !top_kw.is_empty()
            {
                top_kw.clone_into(&mut kw);
            }
            let mut kw_folded = if kw.is_empty() {
                String::new()
            } else {
                fold(&kw)
            };
            if !kw_folded.is_empty() && !keywords.insert(kw_folded.clone()) {
                kw.clear();
                kw_folded.clear();
            }
            let subtitle = meta_overrides
                .get(&stable_id)
                .filter(|s| !s.is_empty())
                .cloned()
                .or_else(|| cmd.subtitle.clone().filter(|s| !s.is_empty()))
                .unwrap_or_else(|| entry.name.clone());
            out.push(CommandRowEntry {
                plugin_id: entry.id.clone(),
                command_id: cmd.id.clone(),
                stable_id,
                title: cmd.title.clone(),
                subtitle,
                keyword: kw,
                keyword_folded: kw_folded,
                mode: cmd.mode,
                fallback: cmd.fallback,
                arguments: cmd.arguments.clone(),
                state: entry.state,
                state_detail: entry.detail.clone(),
            });
        }
        entry.has_root_commands = added_root;
    }
    out
}

/// Whether two command rows display identically.
#[must_use]
pub fn same_command_row(a: &CommandRowEntry, b: &CommandRowEntry) -> bool {
    (
        &a.stable_id,
        &a.title,
        &a.subtitle,
        &a.keyword,
        a.mode,
        a.fallback,
        &a.arguments,
        a.state,
        &a.state_detail,
    ) == (
        &b.stable_id,
        &b.title,
        &b.subtitle,
        &b.keyword,
        b.mode,
        b.fallback,
        &b.arguments,
        b.state,
        &b.state_detail,
    )
}

/// References attached for M5 command capability execution (`command.updateMetadata`, `command.launch`).
pub(crate) struct CommandCapsRefs {
    pub(crate) commands_enabled: bool,
    pub(crate) external: Weak<ExternalPlugins>,
    pub(crate) commands: Option<Arc<CommandsPlugin>>,
    pub(crate) search: Arc<Shared>,
    pub(crate) clock: Arc<CoreClock>,
}

/// Handles `command.updateMetadata` and `command.launch` capabilities inside `CoreSystemCaps`.
pub(crate) fn call_command_cap(
    refs: &CommandCapsRefs,
    host: &Arc<dyn ProcessHost>,
    ctx: &SystemCapContext<'_>,
    method: CapMethod,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    if !refs.commands_enabled {
        return Err(CapError::denied("plugin commands capability disabled"));
    }
    let ext = refs
        .external
        .upgrade()
        .ok_or_else(|| CapError::denied("core shutting down"))?;
    match method {
        CapMethod::CommandUpdateMetadata => {
            handle_update_metadata(&ext, &refs.clock, ctx, params_json)
        }
        CapMethod::CommandLaunch => handle_launch_command(
            &ext,
            refs.commands.as_ref(),
            &refs.search,
            host,
            ctx,
            params_json,
        ),
        _ => Err(CapError::denied("not a command capability")),
    }
}

fn handle_update_metadata(
    ext: &ExternalPlugins,
    clock: &CoreClock,
    ctx: &SystemCapContext<'_>,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: UpdateCommandMetadataParams = parse_required_params(params_json)?;
    if params.subtitle.len() > MAX_COMMAND_SUBTITLE_BYTES
        || params.subtitle.chars().any(char::is_control)
    {
        return Err(CapError::invalid_params(
            "subtitle exceeds 128 bytes or has control characters",
        ));
    }
    let command_id = match params.command.as_deref() {
        Some(cmd) if !cmd.is_empty() => {
            if !is_valid_command_id(cmd) {
                return Err(CapError::invalid_params("invalid command id"));
            }
            if !plugin_has_command(ext, ctx.plugin_id, cmd) {
                return Err(CapError::not_found("command not found in plugin manifest"));
            }
            cmd
        }
        _ => "",
    };
    ext.command_meta()
        .set(ctx.plugin_id, command_id, &params.subtitle, clock.now_ms());
    ext.refresh_from_cap();
    Ok(json!({}))
}

fn plugin_has_command(ext: &ExternalPlugins, plugin_id: &str, command_id: &str) -> bool {
    ext.manifest_for_plugin(plugin_id)
        .is_some_and(|m: Arc<Manifest>| m.commands.iter().any(|c| c.id == command_id))
}

fn handle_launch_command(
    ext: &ExternalPlugins,
    builtin_commands: Option<&Arc<CommandsPlugin>>,
    search: &Shared,
    host: &Arc<dyn ProcessHost>,
    ctx: &SystemCapContext<'_>,
    params_json: Option<&str>,
) -> Result<Value, CapError> {
    let params: LaunchCommandParams = parse_required_params(params_json)?;
    if params.args.len() > MAX_COMMAND_ARGUMENTS
        || params
            .args
            .iter()
            .any(|a| a.len() > MAX_COMMAND_ARG_VALUE_BYTES || a.contains('\0'))
    {
        return Err(CapError::invalid_params("invalid launch arguments"));
    }
    if let Some(text) = &params.text
        && (text.len() > 4096 || text.contains('\0'))
    {
        return Err(CapError::invalid_params("invalid launch text"));
    }
    let target_plugin = params.plugin.as_deref().unwrap_or(ctx.plugin_id);
    if target_plugin != ctx.plugin_id && !ctx.can_launch_external {
        return Err(CapError::denied("commands:launch permission required"));
    }
    if target_plugin == "commands" {
        return launch_builtin_command(
            builtin_commands,
            search,
            ctx.plugin_id,
            &params.command,
            params.text.as_deref().unwrap_or(""),
        );
    }
    let view = ext.view();
    let Some(entry) = view.by_id(target_plugin) else {
        return Err(CapError::not_found("target plugin not found"));
    };
    if entry.state != PluginState::Ready {
        return Err(CapError::busy("target plugin is not ready"));
    }
    if params.command.is_empty() {
        let text = params.text.unwrap_or_default();
        search.post(Notice::PluginAction {
            plugin: ctx.plugin_id.to_owned(),
            action: Action::OpenPlugin(format!("{target_plugin}\n{text}")),
            origin: PLUGIN_ACTION_ORIGIN_SCOPE,
        });
        return Ok(json!({}));
    }
    let stable_id = format!("{target_plugin}#{}", params.command);
    let Some(cmd) = view.command_by_id(&stable_id) else {
        return Err(CapError::not_found("target command not found"));
    };
    match cmd.mode {
        CommandMode::View => {
            ext.pending_command_args().set(&stable_id, params.args);
            let text = params.text.unwrap_or_default();
            search.post(Notice::PluginAction {
                plugin: ctx.plugin_id.to_owned(),
                action: Action::OpenPlugin(format!("{stable_id}\n{text}")),
                origin: PLUGIN_ACTION_ORIGIN_SCOPE,
            });
            Ok(json!({}))
        }
        CommandMode::NoView => {
            host.run_command(
                target_plugin,
                &params.command,
                params.args,
                CommandTrigger::Launch,
            );
            Ok(json!({}))
        }
        CommandMode::MenuBar => Err(CapError::denied("menuBar commands cannot be launched")),
    }
}

fn launch_builtin_command(
    builtin_commands: Option<&Arc<CommandsPlugin>>,
    search: &Shared,
    caller_plugin: &str,
    command_id: &str,
    text: &str,
) -> Result<Value, CapError> {
    if command_id.is_empty() || command_id.contains('\0') {
        return Err(CapError::invalid_params("invalid command id"));
    }
    let item_key = format!("commands:{command_id}");
    if NEVER_SUGGESTED.contains(&item_key.as_str()) || NEVER_LINKED.contains(&item_key.as_str()) {
        return Err(CapError::denied(
            "destructive or session-ending command cannot be launched by plugins",
        ));
    }
    let cmds = builtin_commands.ok_or_else(|| CapError::not_found("commands unavailable"))?;
    let action = cmds
        .activate(command_id, text, Pick::Primary)
        .map_err(|_| CapError::not_found("built-in command not found"))?;
    search.post(Notice::PluginAction {
        plugin: caller_plugin.to_owned(),
        action,
        origin: PLUGIN_ACTION_ORIGIN_SCOPE,
    });
    Ok(json!({}))
}
