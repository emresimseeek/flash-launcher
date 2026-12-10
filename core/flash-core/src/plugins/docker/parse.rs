//! Pure-Rust parser and binary resolver for `docker ps -a --format json`.
//!
//! Zero unsafe code and zero external crate dependencies beyond workspace `serde`/`serde_json`.
//! Handles newline-delimited JSON objects (standard Docker CLI output) as well as JSON arrays,
//! and enforces strict container-identifier validation before any CLI invocation.

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// Maximum length of a container ID or name passed to `docker` CLI arguments.
const MAX_CONTAINER_ID_LEN: usize = 128;

/// Lifecycle state of a Docker container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ContainerState {
    /// Actively running (`running`).
    Running,
    /// Restarting (`restarting`).
    Restarting,
    /// Paused (`paused`).
    Paused,
    /// Stopped / exited / created / dead.
    Stopped,
}

impl ContainerState {
    /// Parses Docker's lowercase `State` string (falling back to `Status` prefix).
    #[must_use]
    pub fn parse(state: &str, status: &str) -> Self {
        let lower = state.trim().to_ascii_lowercase();
        match lower.as_str() {
            "running" => Self::Running,
            "restarting" => Self::Restarting,
            "paused" => Self::Paused,
            "exited" | "created" | "dead" | "removing" => Self::Stopped,
            _ => {
                let st = status.trim().to_ascii_lowercase();
                if st.starts_with("up ") || st == "up" {
                    if st.contains("(paused)") {
                        Self::Paused
                    } else {
                        Self::Running
                    }
                } else if st.starts_with("restarting") {
                    Self::Restarting
                } else {
                    Self::Stopped
                }
            }
        }
    }

    /// Short display badge shown in the row accessory column.
    #[must_use]
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Restarting => "Restarting",
            Self::Paused => "Paused",
            Self::Stopped => "Stopped",
        }
    }

    /// True when the container can accept `docker exec`.
    #[must_use]
    pub const fn is_running(self) -> bool {
        matches!(self, Self::Running)
    }
}

/// One parsed Docker container from `docker ps -a --format json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockerContainer {
    /// Full or short container ID returned by Docker.
    pub id: String,
    /// 12-char short container ID for display and Copy Container ID.
    pub short_id: String,
    /// Primary container display name (leading `/` stripped).
    pub name: String,
    /// Container image name/tag.
    pub image: String,
    /// Parsed lifecycle state.
    pub state: ContainerState,
    /// Human status line (e.g. `"Up 2 hours"`, `"Exited (0) 3 days ago"`).
    pub status: String,
    /// Published port mappings summary (may be empty).
    pub ports: String,
}

impl DockerContainer {
    /// Formats a compact single-line subtitle: `<image> · <ports>` or `<image> · <status>`.
    #[must_use]
    pub fn subtitle(&self) -> String {
        let mut parts = Vec::with_capacity(3);
        if !self.image.is_empty() {
            parts.push(self.image.as_str());
        }
        if !self.ports.is_empty() {
            parts.push(self.ports.as_str());
        } else if !self.status.is_empty() {
            parts.push(self.status.as_str());
        }
        if parts.is_empty() {
            self.short_id.clone()
        } else {
            parts.join(" \u{00b7} ")
        }
    }
}

#[derive(Debug, Deserialize)]
struct RawDockerRow {
    #[serde(rename = "ID", alias = "Id", default)]
    id: String,
    #[serde(rename = "Names", alias = "Name", default)]
    names: RawNames,
    #[serde(rename = "Image", default)]
    image: String,
    #[serde(rename = "State", default)]
    state: String,
    #[serde(rename = "Status", default)]
    status: String,
    #[serde(rename = "Ports", default)]
    ports: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(untagged)]
enum RawNames {
    #[default]
    Empty,
    Single(String),
    List(Vec<String>),
}

impl RawNames {
    fn first_name(&self) -> String {
        let raw = match self {
            Self::Empty => "",
            Self::Single(s) => s.split(',').next().unwrap_or(""),
            Self::List(list) => list.first().map_or("", String::as_str),
        };
        raw.trim().trim_start_matches('/').to_owned()
    }
}

/// Validates a Docker container ID before passing it to `docker` CLI commands.
///
/// Rejects empty strings, leading dashes (option injection), whitespace, and shell metacharacters.
#[must_use]
pub fn is_valid_container_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_CONTAINER_ID_LEN {
        return false;
    }
    if !bytes[0].is_ascii_alphanumeric() {
        return false;
    }
    bytes
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// Parses `docker ps -a --format json` output (NDJSON or JSON array) into sorted containers.
///
/// Running containers are ordered first, then alphabetically by container name.
///
/// # Errors
/// Returns an error description when non-empty output contains malformed JSON.
pub fn parse_ps_json(bytes: &[u8]) -> Result<Vec<DockerContainer>, String> {
    let text = String::from_utf8_lossy(bytes);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let raw_rows: Vec<RawDockerRow> = if trimmed.starts_with('[') {
        serde_json::from_str(trimmed).map_err(|e| format!("invalid docker JSON array: {e}"))?
    } else {
        let mut rows = Vec::new();
        for (line_idx, line) in trimmed.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let row: RawDockerRow = serde_json::from_str(line)
                .map_err(|e| format!("invalid docker JSON on line {}: {e}", line_idx + 1))?;
            rows.push(row);
        }
        rows
    };

    let mut containers = Vec::with_capacity(raw_rows.len());
    for raw in raw_rows {
        let id = raw.id.trim().to_owned();
        if !is_valid_container_id(&id) {
            continue;
        }
        let short_id: String = id.chars().take(12).collect();
        let name = {
            let parsed = raw.names.first_name();
            if parsed.is_empty() {
                short_id.clone()
            } else {
                parsed
            }
        };
        let state = ContainerState::parse(&raw.state, &raw.status);
        containers.push(DockerContainer {
            id,
            short_id,
            name,
            image: raw.image.trim().to_owned(),
            state,
            status: raw.status.trim().to_owned(),
            ports: normalize_ports(raw.ports.trim()),
        });
    }

    containers.sort_unstable_by(|a, b| {
        a.state
            .cmp(&b.state)
            .then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(containers)
}

fn normalize_ports(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let mut compact = Vec::new();
    for part in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let cleaned = part
            .strip_prefix("0.0.0.0:")
            .or_else(|| part.strip_prefix(":::"))
            .unwrap_or(part);
        if !compact.iter().any(|c| c == cleaned) {
            compact.push(cleaned.to_owned());
        }
        if compact.len() >= 3 {
            break;
        }
    }
    compact.join(", ")
}

/// Resolves the local `docker` CLI executable path across standard macOS, Linux, and Windows locations.
#[must_use]
pub fn find_docker_binary(home: Option<&Path>) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        let mut candidates: Vec<PathBuf> = vec![
            PathBuf::from("/usr/local/bin/docker"),
            PathBuf::from("/opt/homebrew/bin/docker"),
            PathBuf::from("/Applications/Docker.app/Contents/Resources/bin/docker"),
        ];
        if let Some(h) = home {
            candidates.push(h.join(".orbstack/bin/docker"));
            candidates.push(h.join(".rd/bin/docker"));
            candidates.push(h.join(".docker/bin/docker"));
        }
        for path in candidates {
            if path.is_file() {
                return path;
            }
        }
        PathBuf::from("docker")
    }
    #[cfg(target_os = "windows")]
    {
        let _ = home;
        let standard = PathBuf::from(r"C:\Program Files\Docker\Docker\resources\bin\docker.exe");
        if standard.is_file() {
            return standard;
        }
        PathBuf::from("docker.exe")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = home;
        for path in ["/usr/bin/docker", "/usr/local/bin/docker"] {
            let p = PathBuf::from(path);
            if p.is_file() {
                return p;
            }
        }
        PathBuf::from("docker")
    }
}
