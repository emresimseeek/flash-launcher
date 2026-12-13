//! Built-in command definitions for Flash MCP Hub (Gateway, Client Sync, Live Watch, ACL, Doctor).

use super::table::{RUN_COMMAND, grouped};
use super::{Command, CommandAction, CommandGroup};

pub(super) const MCP_HUB: Command = grouped(
    "mcp.hub",
    "MCP Hub",
    &[
        "MCP Gateway",
        "MCP Servers",
        "Model Context Protocol",
        "mcpgw",
    ],
    CommandAction::Flash("mcp_hub"),
    "Open MCP Hub",
    CommandGroup::SmallWins,
);
pub(super) const MCP_TOGGLE_GATEWAY: Command = grouped(
    "mcp.toggle_gateway",
    "Toggle MCP Gateway",
    &["Start MCP Gateway", "Stop MCP Gateway", "MCP Server Toggle"],
    CommandAction::Flash("mcp_toggle_gateway"),
    RUN_COMMAND,
    CommandGroup::SmallWins,
);
pub(super) const MCP_SYNC_CLIENTS: Command = grouped(
    "mcp.sync_clients",
    "Sync MCP Clients",
    &[
        "Sync Claude Code",
        "Sync Cursor",
        "Sync Codex",
        "Sync Windsurf",
        "MCP Sync",
    ],
    CommandAction::Flash("mcp_sync_clients"),
    "Open Client Sync",
    CommandGroup::SmallWins,
);
pub(super) const MCP_WATCH: Command = grouped(
    "mcp.watch",
    "MCP Live Watch",
    &["MCP Traffic", "Watch MCP Calls", "MCP Audit Log"],
    CommandAction::Flash("mcp_watch"),
    "Open Live Watch",
    CommandGroup::SmallWins,
);
pub(super) const MCP_ACL: Command = grouped(
    "mcp.acl",
    "MCP Access Control",
    &[
        "MCP Permissions",
        "MCP Tool Rules",
        "MCP ACL",
        "Tool Allowlist",
    ],
    CommandAction::Flash("mcp_acl"),
    "Open Access Control",
    CommandGroup::SmallWins,
);
pub(super) const MCP_DOCTOR: Command = grouped(
    "mcp.doctor",
    "MCP Doctor",
    &["Diagnose MCP", "MCP Health Check", "Check MCP Config"],
    CommandAction::Flash("mcp_doctor"),
    "Run MCP Doctor",
    CommandGroup::SmallWins,
);
pub(super) const MCP_ADD_SERVER: Command = grouped(
    "mcp.add_server",
    "Add MCP Server",
    &["New MCP Server", "Connect MCP Server", "Register MCP"],
    CommandAction::Flash("mcp_add_server"),
    "Add MCP Server",
    CommandGroup::SmallWins,
);
pub(super) const MCP_SETTINGS: Command = grouped(
    "mcp.settings",
    "MCP Hub Settings",
    &["MCP Preferences", "MCP Config", "Gateway Settings"],
    CommandAction::Flash("mcp_settings"),
    "Open MCP Settings",
    CommandGroup::SmallWins,
);
