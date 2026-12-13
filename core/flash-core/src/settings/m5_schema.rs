//! Core-owned Flash MCP Hub (`[mcp]`) settings schema.
//!
//! Appended as a late section after `[ai]` so no earlier setting index shifts.

use crate::abi::SettingKind;

use super::schema::{Schema, SettingDescriptor, SyncRule};
use super::value::Value;

const MAX_CONFIG_PATH_BYTES: usize = 512;

/// Allowed traffic capture modes for `[mcp].capture_mode`.
pub const ALLOWED_MCP_CAPTURE_MODES: &[&str] = &["off", "redacted"];

/// The `[mcp]` section for Flash MCP Hub (canonical `mcpgw` gateway, client sync, local server,
/// and approval-gated Flash AI tool bridge).
pub const MCP_SCHEMA: Schema = Schema {
    section: "mcp",
    settings: &[
        SettingDescriptor {
            key: "enabled",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Enable Flash MCP Hub commands, client sync, and gateway integration.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "gateway_autostart",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Automatically start or attach to the loopback MCP gateway when Flash launches.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "bind_host",
            kind: SettingKind::String,
            default: "\"127.0.0.1\"",
            doc: "Loopback host for the embedded MCP gateway (127.0.0.1, localhost, or ::1).",
            check: Some(check_loopback_host),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "port",
            kind: SettingKind::Integer,
            default: "8137",
            doc: "Loopback TCP port for the MCP gateway (canonical mcpgw default: 8137).",
            check: Some(check_port),
            sync: SyncRule::Never,
        },
        SettingDescriptor {
            key: "require_auth",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Require Authorization: Bearer <token> from gateway.token on gateway requests.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "local_server_enabled",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Expose the built-in Flash Local MCP Server (Notes, Tasks, Calendar, Clipboard, Snippets, Files, Windows).",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "local_server_write_enabled",
            kind: SettingKind::Bool,
            default: "false",
            doc: "Allow mutating write tools (creating/updating Notes & Tasks) on the Flash Local MCP Server.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "ai_tools_enabled",
            kind: SettingKind::Bool,
            default: "true",
            doc: "Allow Flash AI @mcp prompts to invoke ACL-filtered MCP tools with explicit per-call approval.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "capture_mode",
            kind: SettingKind::String,
            default: "\"redacted\"",
            doc: "Live Watch traffic capture mode: \"off\" or \"redacted\" (redacts secrets before 2048B truncation).",
            check: Some(check_capture_mode),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "config_path",
            kind: SettingKind::String,
            default: "\"\"",
            doc: "Optional custom path to mcpgw config.toml (empty uses canonical ~/.config/mcpgw/config.toml).",
            check: Some(check_config_path),
            sync: SyncRule::Never,
        },
    ],
    check: None,
};

fn check_loopback_host(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if flash_mcp::token::is_loopback_host(s) => Ok(()),
        _ => Err("must be a loopback address: \"127.0.0.1\", \"localhost\", or \"::1\""),
    }
}

fn check_port(val: &Value) -> Result<(), &'static str> {
    match val.as_integer() {
        Some(p) if (1024..=65535).contains(&p) => Ok(()),
        _ => Err("port must be an integer between 1024 and 65535"),
    }
}

fn check_capture_mode(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if ALLOWED_MCP_CAPTURE_MODES.contains(&s) => Ok(()),
        _ => Err("must be \"off\" or \"redacted\""),
    }
}

fn check_config_path(val: &Value) -> Result<(), &'static str> {
    match val.as_str() {
        Some(s) if s.len() <= MAX_CONFIG_PATH_BYTES && !s.chars().any(char::is_control) => Ok(()),
        _ => Err("config_path must be a single-line path of at most 512 bytes"),
    }
}
