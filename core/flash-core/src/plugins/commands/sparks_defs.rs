//! Built-in command definitions for Flash Sparks (autonomous multi-agent coding workspace).

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const SPARKS_OPEN: Command = grouped(
    "sparks.open",
    "Flash Sparks",
    &[
        "Sparks",
        "Agents",
        "Coding Agents",
        "Agent Workspace",
        "Open Sparks",
    ],
    CommandAction::Flash("sparks_open"),
    "Open Flash Sparks",
    CommandGroup::SmallWins,
);

pub(super) const SPARKS_NEW: Command = grouped(
    "sparks.new",
    "New Sparks Thread",
    &["New Agent Thread", "Start Agent", "Sparks New"],
    CommandAction::Flash("sparks_new"),
    "New Thread",
    CommandGroup::SmallWins,
);

pub(super) const SPARKS_AUTOMATIONS: Command = grouped(
    "sparks.automations",
    "Sparks Automations",
    &["Agent Automations", "Scheduled Agents", "Cron Agents"],
    CommandAction::Flash("sparks_automations"),
    "Open Automations",
    CommandGroup::SmallWins,
);

pub(super) const SPARKS_MCP: Command = grouped(
    "sparks.mcp",
    "Sparks MCP Scope",
    &["Sparks MCP", "Project MCP", "Repo MCP Trust"],
    CommandAction::Flash("sparks_mcp"),
    "Open MCP Scope",
    CommandGroup::SmallWins,
);
