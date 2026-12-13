//! Canonical `mcpgw` path resolution and atomic permission-hardened file helpers.
//!
//! Layout (identical across macOS, Linux, and Windows):
//! - Config: explicit override -> `$MCPGW_CONFIG` -> `$XDG_CONFIG_HOME/mcpgw/config.toml` -> `~/.config/mcpgw/config.toml`
//! - State (`0700`): `$MCPGW_STATE_DIR` -> `$XDG_DATA_HOME/mcpgw` -> `~/.local/share/mcpgw`
//!   - `gateway.token` (`0600`)
//!   - `gateway-{port}.json` (`0600`)
//!   - `managed.json` (`0600`)
//!   - `backups/<client>/`
//!   - `pins/<server>.json`
//!   - `traffic/YYYY-MM-DD.jsonl`

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::McpError;

/// Resolved filesystem paths for canonical `mcpgw` config and state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpPaths {
    /// Path to `config.toml`.
    pub config_path: PathBuf,
    /// Path to state directory (`gateway.token`, `managed.json`, `pins/`, `backups/`, `traffic/`).
    pub state_dir: PathBuf,
    /// Optional synthetic home directory used by hermetic tests for client sync paths.
    pub home_override: Option<PathBuf>,
}

impl McpPaths {
    /// Resolves paths using an optional explicit `config_path` override, then `MCPGW_CONFIG` /
    /// `MCPGW_STATE_DIR` environment variables, then canonical XDG / home locations.
    #[must_use]
    pub fn resolve(config_override: Option<&str>) -> Self {
        let home = home_dir().unwrap_or_else(|| PathBuf::from("."));
        let config_path = config_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(expand_tilde)
            .or_else(|| {
                std::env::var_os("MCPGW_CONFIG")
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from)
            })
            .unwrap_or_else(|| {
                if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
                    PathBuf::from(xdg).join("mcpgw").join("config.toml")
                } else {
                    home.join(".config").join("mcpgw").join("config.toml")
                }
            });

        let state_dir = std::env::var_os("MCPGW_STATE_DIR")
            .filter(|v| !v.is_empty())
            .map_or_else(
                || {
                    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
                        PathBuf::from(xdg).join("mcpgw")
                    } else {
                        home.join(".local").join("share").join("mcpgw")
                    }
                },
                PathBuf::from,
            );

        Self {
            config_path,
            state_dir,
            home_override: None,
        }
    }

    /// Creates a hermetic path layout rooted inside `root` (for tests).
    #[must_use]
    pub fn in_temp_root(root: &Path) -> Self {
        Self {
            config_path: root.join("config").join("mcpgw").join("config.toml"),
            state_dir: root.join("state").join("mcpgw"),
            home_override: Some(root.join("home")),
        }
    }

    /// Returns the effective user home directory (respecting test `home_override`).
    #[must_use]
    pub fn effective_home(&self) -> PathBuf {
        self.home_override
            .clone()
            .or_else(home_dir)
            .unwrap_or_else(|| PathBuf::from("."))
    }

    /// Path to `gateway.token`.
    #[must_use]
    pub fn token_path(&self) -> PathBuf {
        self.state_dir.join("gateway.token")
    }

    /// Path to `gateway-{port}.json`.
    #[must_use]
    pub fn gateway_meta_path(&self, port: u16) -> PathBuf {
        self.state_dir.join(format!("gateway-{port}.json"))
    }

    /// Path to `managed.json`.
    #[must_use]
    pub fn managed_path(&self) -> PathBuf {
        self.state_dir.join("managed.json")
    }

    /// Directory containing client sync backups (`backups/<client>/`).
    #[must_use]
    pub fn backups_dir(&self, client: &str) -> PathBuf {
        self.state_dir
            .join("backups")
            .join(sanitize_segment(client))
    }

    /// Directory containing tool pins (`pins/`).
    #[must_use]
    pub fn pins_dir(&self) -> PathBuf {
        self.state_dir.join("pins")
    }

    /// Path to one server's pin file (`pins/<server>.json`).
    #[must_use]
    pub fn pin_path(&self, server: &str) -> PathBuf {
        self.pins_dir()
            .join(format!("{}.json", sanitize_segment(server)))
    }

    /// Directory containing daily JSONL traffic logs (`traffic/`).
    #[must_use]
    pub fn traffic_dir(&self) -> PathBuf {
        self.state_dir.join("traffic")
    }

    /// Ensures the config parent and state subdirectories exist with restrictive permissions.
    pub fn ensure_dirs(&self) -> Result<(), McpError> {
        if let Some(parent) = self.config_path.parent() {
            ensure_dir_secure(parent)?;
        }
        ensure_dir_secure(&self.state_dir)?;
        ensure_dir_secure(&self.pins_dir())?;
        ensure_dir_secure(&self.traffic_dir())?;
        Ok(())
    }
}

/// Ensures `dir` exists and has `0700` permissions on Unix.
pub fn ensure_dir_secure(dir: &Path) -> Result<(), McpError> {
    fs::create_dir_all(dir).map_err(|e| McpError::Io {
        op: "create_dir_all",
        detail: e.to_string(),
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Atomically writes `bytes` to `path` via a sibling temp file with `0600` permissions before
/// rename on Unix.
pub fn write_atomic_secure(path: &Path, bytes: &[u8]) -> Result<(), McpError> {
    if let Some(parent) = path.parent() {
        ensure_dir_secure(parent)?;
    }
    let tmp = temp_sibling(path);
    {
        let mut opts = OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp).map_err(|e| McpError::Io {
            op: "create_tmp",
            detail: e.to_string(),
        })?;
        file.write_all(bytes).map_err(|e| McpError::Io {
            op: "write_tmp",
            detail: e.to_string(),
        })?;
        let _ = file.sync_all();
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        McpError::Io {
            op: "rename_atomic",
            detail: e.to_string(),
        }
    })?;
    Ok(())
}

/// Atomically writes `bytes` to `path` with standard permissions (for non-secret client configs).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), McpError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| McpError::Io {
            op: "create_dir_all",
            detail: e.to_string(),
        })?;
    }
    let tmp = temp_sibling(path);
    {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)
            .map_err(|e| McpError::Io {
                op: "create_tmp",
                detail: e.to_string(),
            })?;
        file.write_all(bytes).map_err(|e| McpError::Io {
            op: "write_tmp",
            detail: e.to_string(),
        })?;
        let _ = file.sync_all();
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        McpError::Io {
            op: "rename_atomic",
            detail: e.to_string(),
        }
    })?;
    Ok(())
}

/// Checks if a file has safe owner-only (`0600`) permissions on Unix. Always returns `true` on
/// non-Unix platforms.
#[must_use]
pub fn is_mode_0600(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).is_ok_and(|m| m.permissions().mode().trailing_zeros() >= 6)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        true
    }
}

/// Sanitizes a server or client name into a safe single path segment.
#[must_use]
pub fn sanitize_segment(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    if clean.is_empty() {
        "unnamed".to_owned()
    } else {
        clean
    }
}

fn temp_sibling(path: &Path) -> PathBuf {
    let mut rand_bytes = [0_u8; 6];
    let _ = getrandom::fill(&mut rand_bytes);
    let mut hex = String::with_capacity(12);
    for b in rand_bytes {
        let _ = std::fmt::Write::write_fmt(&mut hex, format_args!("{b:02x}"));
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    path.with_file_name(format!(".{name}.{hex}.tmp"))
}

fn expand_tilde(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = home_dir()
    {
        return home.join(rest);
    }
    if raw == "~"
        && let Some(home) = home_dir()
    {
        return home;
    }
    PathBuf::from(raw)
}

pub(crate) fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}
