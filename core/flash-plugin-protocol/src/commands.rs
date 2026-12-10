//! Protocol v1 multi-command manifest declarations, inline arguments, background interval
//! schedules, live command metadata updates, and cross-extension launch payloads.

use std::collections::HashSet;

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::manifest::{Refusal, Setting, keyword_ok};
use crate::pages::WindowPreset;

/// Most commands one plugin manifest may declare.
pub const MAX_COMMANDS_PER_PLUGIN: usize = 32;
/// Most inline arguments one command may declare.
pub const MAX_COMMAND_ARGUMENTS: usize = 3;
/// Minimum background interval in minutes (`5` minutes).
pub const MIN_COMMAND_INTERVAL_MINUTES: u32 = 5;
/// Maximum background interval in minutes (`7` days).
pub const MAX_COMMAND_INTERVAL_MINUTES: u32 = 10_080;
/// Maximum UTF-8 bytes for a command subtitle / metadata subtitle.
pub const MAX_COMMAND_SUBTITLE_BYTES: usize = 128;
/// Maximum UTF-8 bytes for one command argument value.
pub const MAX_COMMAND_ARG_VALUE_BYTES: usize = 1024;
/// Maximum dropdown choices on one command argument.
pub const MAX_COMMAND_ARG_CHOICES: usize = 64;

/// How a declared plugin command executes when invoked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum CommandMode {
    /// Opens the plugin's interactive list/view scope (`Scope::Plugin`).
    #[default]
    View,
    /// Runs once in the background without opening a scope (may return follow-up or toast).
    NoView,
    /// Renders a menu-bar / tray item.
    MenuBar,
}

/// Input widget kind for a command's inline argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum CommandArgKind {
    /// Plain single-line text input.
    #[default]
    Text,
    /// Masked password input (never logged or persisted).
    Password,
    /// Fixed choice dropdown backed by [`CommandArgument::data`].
    Dropdown,
}

/// One option for a `dropdown` command argument.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommandArgChoice {
    /// Visible choice label (1-64 bytes).
    pub title: String,
    /// Value handed to the plugin (1-128 bytes).
    pub value: String,
}

/// One inline argument declared on a plugin command (at most 3 per command).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommandArgument {
    /// Argument identifier (`[a-zA-Z0-9_-]{1,32}`).
    pub name: String,
    /// Placeholder shown in the inline argument pill (1-64 bytes).
    pub placeholder: String,
    /// Widget kind (`"text"`, `"password"`, or `"dropdown"`).
    #[serde(default)]
    pub kind: CommandArgKind,
    /// Whether the user must provide a non-empty value before activating.
    #[serde(default)]
    pub required: bool,
    /// Dropdown options when `kind == "dropdown"`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<CommandArgChoice>,
}

/// One command entry declared inside `plugin.json`'s `commands` array.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommandSpec {
    /// Unique command identifier within this plugin (`[a-z0-9][a-z0-9_-]{0,63}`).
    pub id: String,
    /// Display title shown in the root launcher list (1-64 bytes).
    pub title: String,
    /// Optional default subtitle (overridable at runtime via `ctx.updateCommandMetadata`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// Optional root keyword (`1-16` letters, digits, or `-`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword: Option<String>,
    /// Execution mode (`"view"`, `"noView"`, or `"menuBar"`).
    #[serde(default)]
    pub mode: CommandMode,
    /// Optional background refresh schedule in minutes (`5..=10080`; `noView` or `menuBar` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_minutes: Option<u32>,
    /// Optional inline arguments (at most 3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<CommandArgument>,
    /// True to expose this command as a root fallback target (`Use "<query>" with…`).
    #[serde(default)]
    pub fallback: bool,
    /// Optional command-specific setting definitions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<Setting>,
    /// When true, typing `<keyword><space>` in the root launcher enters this view command immediately
    /// without pressing Enter (read-only commands only).
    #[serde(default)]
    pub instant: bool,
    /// Optional responsive launcher window size preset (`default`, `studio`, or `browser`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowPreset>,
}

/// Why a `command` RPC request was triggered on a `noView` / scheduled command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum CommandTrigger {
    /// Activated directly by the user in the launcher or via hotkey/deeplink.
    #[default]
    User,
    /// Fired by the command's periodic background `intervalMinutes` schedule.
    Interval,
    /// Invoked via `ctx.launchCommand`.
    Launch,
}

/// `command` JSON-RPC request params sent from Flash to a plugin for `noView` / scheduled runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommandRunParams {
    /// Target command id from `manifest.commands`.
    pub command: String,
    /// Positional inline argument values (at most 3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Invocation trigger (`"user"`, `"interval"`, or `"launch"`).
    #[serde(default)]
    pub trigger: CommandTrigger,
}

/// `command.updateMetadata` capability params (`ctx.updateCommandMetadata`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UpdateCommandMetadataParams {
    /// Target command id within the calling plugin (omitted = plugin root / current command).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// New live subtitle (empty string clears override and restores manifest default).
    #[serde(default)]
    pub subtitle: String,
}

/// `command.launch` capability params (`ctx.launchCommand`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LaunchCommandParams {
    /// Target plugin id (`author/name`) or `"commands"` for a built-in command; omitted = self.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    /// Target command id (within target plugin or built-in command stable id).
    pub command: String,
    /// Optional inline argument values (at most 3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Optional initial search text for `view` commands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// Validates a command identifier: `1..=64` ASCII bytes, starting with `[a-z0-9]`, rest `[a-z0-9_-]`.
#[must_use]
pub fn is_valid_command_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return false;
    }
    (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes
            .iter()
            .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Splits a `Scope::Plugin` target (`"author/name"` or `"author/name#cmd"`) into `(plugin_id, Option<cmd_id>)`.
#[must_use]
pub fn split_plugin_command(target: &str) -> (&str, Option<&str>) {
    match target.split_once('#') {
        Some((plugin, cmd)) if !plugin.is_empty() && !cmd.is_empty() => (plugin, Some(cmd)),
        _ => (target, None),
    }
}

fn is_valid_arg_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 32
        && bytes
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Validates `manifest.commands[]` entries without touching the file system.
pub fn check_commands(commands: &[CommandSpec]) -> Result<(), Refusal> {
    if commands.len() > MAX_COMMANDS_PER_PLUGIN {
        return Err(Refusal::Invalid {
            field: "commands",
            reason: "at most 32 commands per plugin",
        });
    }
    let mut seen_ids = HashSet::with_capacity(commands.len());
    for cmd in commands {
        if !is_valid_command_id(&cmd.id) {
            return Err(Refusal::Invalid {
                field: "commands",
                reason: "command id must be 1-64 lowercase letters, digits, - or _",
            });
        }
        if !seen_ids.insert(cmd.id.as_str()) {
            return Err(Refusal::Invalid {
                field: "commands",
                reason: "duplicate command id",
            });
        }
        if cmd.title.is_empty() || cmd.title.len() > 64 || cmd.title.chars().any(char::is_control) {
            return Err(Refusal::Invalid {
                field: "commands",
                reason: "command title must be 1-64 bytes without control characters",
            });
        }
        if let Some(sub) = &cmd.subtitle
            && (sub.len() > MAX_COMMAND_SUBTITLE_BYTES || sub.chars().any(char::is_control))
        {
            return Err(Refusal::Invalid {
                field: "commands",
                reason: "command subtitle exceeds 128 bytes or has control characters",
            });
        }
        if let Some(kw) = &cmd.keyword
            && !keyword_ok(kw)
        {
            return Err(Refusal::Invalid {
                field: "commands",
                reason: "command keyword must be 1-16 letters, digits or -",
            });
        }
        if let Some(mins) = cmd.interval_minutes {
            if !(MIN_COMMAND_INTERVAL_MINUTES..=MAX_COMMAND_INTERVAL_MINUTES).contains(&mins) {
                return Err(Refusal::Invalid {
                    field: "commands",
                    reason: "intervalMinutes must be between 5 and 10080",
                });
            }
            if cmd.mode == CommandMode::View {
                return Err(Refusal::Invalid {
                    field: "commands",
                    reason: "intervalMinutes is only allowed on noView or menuBar commands",
                });
            }
        }
        if cmd.fallback && cmd.mode == CommandMode::MenuBar {
            return Err(Refusal::Invalid {
                field: "commands",
                reason: "menuBar commands cannot be fallbacks",
            });
        }
        check_command_arguments(&cmd.arguments)?;
    }
    Ok(())
}

fn check_command_arguments(args: &[CommandArgument]) -> Result<(), Refusal> {
    if args.len() > MAX_COMMAND_ARGUMENTS {
        return Err(Refusal::Invalid {
            field: "commands",
            reason: "at most 3 arguments per command",
        });
    }
    let mut seen = HashSet::with_capacity(args.len());
    for arg in args {
        if !is_valid_arg_name(&arg.name) || !seen.insert(arg.name.as_str()) {
            return Err(Refusal::Invalid {
                field: "commands",
                reason: "command argument names must be unique 1-32 ASCII identifiers",
            });
        }
        if arg.placeholder.is_empty()
            || arg.placeholder.len() > 64
            || arg.placeholder.chars().any(char::is_control)
        {
            return Err(Refusal::Invalid {
                field: "commands",
                reason: "command argument placeholder must be 1-64 bytes without control characters",
            });
        }
        if arg.kind == CommandArgKind::Dropdown {
            if arg.data.is_empty() || arg.data.len() > MAX_COMMAND_ARG_CHOICES {
                return Err(Refusal::Invalid {
                    field: "commands",
                    reason: "dropdown argument needs 1-64 choices",
                });
            }
            for choice in &arg.data {
                if choice.title.is_empty()
                    || choice.title.len() > 64
                    || choice.value.is_empty()
                    || choice.value.len() > 128
                    || choice.title.chars().any(char::is_control)
                    || choice.value.chars().any(char::is_control)
                {
                    return Err(Refusal::Invalid {
                        field: "commands",
                        reason: "invalid dropdown argument choice",
                    });
                }
            }
        } else if !arg.data.is_empty() {
            return Err(Refusal::Invalid {
                field: "commands",
                reason: "argument data is only allowed for dropdown arguments",
            });
        }
    }
    Ok(())
}
