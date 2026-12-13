//! Pure-Rust MCP Hub engine for Flash with 100% canonical `mcpgw` config, state, and wire
//! compatibility.
//!
//! - Zero `tokio`, `hyper`, `toml`, `openssl`, or `aws-lc-sys` dependencies.
//! - Speaks `~/.config/mcpgw/config.toml` (comment-preserving via `toml_edit`) and
//!   `~/.local/share/mcpgw/` (`gateway.token`, `gateway-{port}.json`, `managed.json`,
//!   `backups/`, `pins/`, `traffic/YYYY-MM-DD.jsonl`).
//! - Hybrid Embedded / Attached coexistence: detects a live external `mcpgw` daemon before
//!   binding so Flash never conflicts on port `:8137`.
//! - Never logs bearer tokens, env values, headers, OAuth secrets, or raw tool arguments.
#![forbid(unsafe_code)]

pub mod acl;
pub mod clients;
pub mod config;
pub mod doctor;
pub mod gateway;
pub mod paths;
pub mod token;
pub mod traffic;
pub mod upstream;

#[cfg(test)]
mod tests;

use thiserror::Error;

/// Errors returned by `flash-mcp`.
#[derive(Debug, Error)]
pub enum McpError {
    /// Filesystem or socket I/O error.
    #[error("mcp I/O error during {op}: {detail}")]
    Io {
        /// Operation label.
        op: &'static str,
        /// Sanitized error message.
        detail: String,
    },
    /// Invalid configuration or request argument.
    #[error("invalid MCP configuration: {0}")]
    InvalidConfig(String),
    /// Security invariant violation (non-loopback without auth, DNS rebinding, ACL deny).
    #[error("MCP security policy denied: {0}")]
    Security(String),
    /// Server or tool was not found.
    #[error("MCP resource not found: {0}")]
    NotFound(String),
    /// Feature or server is currently disabled.
    #[error("MCP feature disabled: {0}")]
    Disabled(String),
    /// Upstream server error.
    #[error("MCP upstream error: {0}")]
    Upstream(String),
    /// Upstream or gateway call timed out.
    #[error("MCP timeout: {0}")]
    Timeout(String),
    /// Internal serialization or state error.
    #[error("MCP internal error: {0}")]
    Internal(String),
}
