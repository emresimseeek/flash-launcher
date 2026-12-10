//! Read-only system hosts parser, profile store (`hosts_profiles.json`), and managed-block builder.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const PROFILES_FILE: &str = "hosts_profiles.json";
const MAX_HOSTS_BYTES: u64 = 2 * 1024 * 1024;
const BLOCK_START_PREFIX: &str = "# >>> Flash Managed Profile:";
const BLOCK_END_PREFIX: &str = "# <<< Flash Managed Profile:";

/// One parsed line from the system `hosts` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HostsEntry {
    pub(crate) ip: String,
    pub(crate) hostnames: Vec<String>,
    pub(crate) comment: String,
    pub(crate) enabled: bool,
    pub(crate) line_no: usize,
}

/// One IP-to-hostname mapping inside a user-defined hosts profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostsMapping {
    /// IPv4 or IPv6 address.
    pub ip: String,
    /// Hostnames mapped to `ip`.
    pub hostnames: Vec<String>,
    /// Optional inline comment.
    #[serde(default)]
    pub comment: String,
}

/// A named set of hosts mappings stored in `hosts_profiles.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostsProfile {
    /// Stable profile identifier.
    pub id: String,
    /// Human-readable profile name.
    pub name: String,
    /// Optional description.
    #[serde(default)]
    pub description: String,
    /// Mappings included in this profile.
    #[serde(default)]
    pub entries: Vec<HostsMapping>,
}

/// Returns the default OS system hosts file path.
#[must_use]
pub(crate) fn default_hosts_path() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let root = std::env::var_os("SystemRoot")
            .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        root.join("System32")
            .join("drivers")
            .join("etc")
            .join("hosts")
    }
    #[cfg(not(target_os = "windows"))]
    {
        PathBuf::from("/etc/hosts")
    }
}

/// Reads the system hosts file with a bounded size limit; returns `Err` cleanly on missing/unreadable files.
pub(crate) fn read_hosts_file(path: &Path) -> io::Result<String> {
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_HOSTS_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "hosts file exceeds 2 MiB safety cap",
        ));
    }
    fs::read_to_string(path)
}

/// Parses active and commented-out IPv4/IPv6 host mappings from raw `hosts` file text.
#[must_use]
pub(crate) fn parse_hosts_content(content: &str) -> Vec<HostsEntry> {
    let mut entries = Vec::new();
    for (idx, raw_line) in content.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (enabled, body) = if let Some(rest) = trimmed.strip_prefix('#') {
            (false, rest.trim())
        } else {
            (true, trimmed)
        };
        if body.is_empty() {
            continue;
        }
        let (mapping_part, comment) = match body.find('#') {
            Some(pos) => (body[..pos].trim(), body[pos + 1..].trim().to_owned()),
            None => (body, String::new()),
        };
        let mut tokens = mapping_part.split_whitespace();
        let Some(first) = tokens.next() else {
            continue;
        };
        if first.parse::<IpAddr>().is_err() {
            continue;
        }
        let hostnames: Vec<String> = tokens.map(str::to_owned).collect();
        if hostnames.is_empty() {
            continue;
        }
        entries.push(HostsEntry {
            ip: first.to_owned(),
            hostnames,
            comment,
            enabled,
            line_no: idx + 1,
        });
    }
    entries
}

/// Built-in starter profiles seeded when `hosts_profiles.json` does not yet exist.
#[must_use]
pub(crate) fn default_profiles() -> Vec<HostsProfile> {
    vec![
        HostsProfile {
            id: "local-dev".to_owned(),
            name: "Local Dev".to_owned(),
            description: "Route local development domains to loopback".to_owned(),
            entries: vec![
                HostsMapping {
                    ip: "127.0.0.1".to_owned(),
                    hostnames: vec!["app.local".to_owned(), "api.local".to_owned()],
                    comment: "local dev".to_owned(),
                },
                HostsMapping {
                    ip: "::1".to_owned(),
                    hostnames: vec!["app.local".to_owned()],
                    comment: "ipv6 loopback".to_owned(),
                },
            ],
        },
        HostsProfile {
            id: "staging".to_owned(),
            name: "Staging".to_owned(),
            description: "Route staging domains to local proxy".to_owned(),
            entries: vec![HostsMapping {
                ip: "127.0.0.1".to_owned(),
                hostnames: vec!["staging.local".to_owned(), "admin.staging.local".to_owned()],
                comment: "staging proxy".to_owned(),
            }],
        },
        HostsProfile {
            id: "focus-block".to_owned(),
            name: "Focus Block".to_owned(),
            description: "Null-route distracting sites during deep work".to_owned(),
            entries: vec![HostsMapping {
                ip: "0.0.0.0".to_owned(),
                hostnames: vec![
                    "news.ycombinator.com".to_owned(),
                    "reddit.com".to_owned(),
                    "x.com".to_owned(),
                ],
                comment: "focus mode".to_owned(),
            }],
        },
    ]
}

/// Renders the managed hosts block for `profile`.
#[must_use]
pub(crate) fn render_managed_block(profile: &HostsProfile) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{BLOCK_START_PREFIX} {} ({})",
        profile.name, profile.id
    );
    for m in &profile.entries {
        if m.ip.parse::<IpAddr>().is_err() || m.hostnames.is_empty() {
            continue;
        }
        out.push_str(&m.ip);
        out.push('\t');
        out.push_str(&m.hostnames.join(" "));
        if !m.comment.is_empty() {
            out.push_str(" # ");
            out.push_str(&m.comment);
        }
        out.push('\n');
    }
    let _ = writeln!(out, "{BLOCK_END_PREFIX} {}", profile.id);
    out
}

/// Merges `profile`'s managed block into `existing_hosts`, replacing any prior block for the same profile id.
#[must_use]
pub(crate) fn merge_managed_block(existing_hosts: &str, profile: &HostsProfile) -> String {
    let start_tag = format!("({})", profile.id);
    let end_marker = format!("{BLOCK_END_PREFIX} {}", profile.id);
    let mut kept = Vec::new();
    let mut skipping = false;

    for line in existing_hosts.lines() {
        let trimmed = line.trim();
        if !skipping && trimmed.starts_with(BLOCK_START_PREFIX) && trimmed.ends_with(&start_tag) {
            skipping = true;
            continue;
        }
        if skipping {
            if trimmed == end_marker {
                skipping = false;
            }
            continue;
        }
        kept.push(line);
    }

    while kept.last().is_some_and(|l| l.trim().is_empty()) {
        kept.pop();
    }

    let mut merged = kept.join("\n");
    if !merged.is_empty() {
        merged.push_str("\n\n");
    }
    merged.push_str(&render_managed_block(profile));
    merged
}

/// Dry-run diff summary comparing `profile` against `existing_hosts`.
#[must_use]
pub(crate) fn preview_diff_summary(existing_hosts: &str, profile: &HostsProfile) -> String {
    let end_marker = format!("{BLOCK_END_PREFIX} {}", profile.id);
    let already_present = existing_hosts.lines().any(|l| l.trim() == end_marker);
    let count = profile.entries.len();
    let noun = if count == 1 { "mapping" } else { "mappings" };
    if already_present {
        format!("{count} {noun} · updates managed block")
    } else {
        format!("{count} {noun} · +{count} in managed block")
    }
}

/// Loads user profiles from `hosts_profiles.json` or falls back safely to starter defaults.
#[must_use]
pub(crate) fn load_profiles(data_dir: &Path) -> Vec<HostsProfile> {
    let path = data_dir.join(PROFILES_FILE);
    match fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<Vec<HostsProfile>>(&text) {
            Ok(list) if !list.is_empty() => list,
            _ => default_profiles(),
        },
        Err(_) => default_profiles(),
    }
}

/// Atomically writes `profiles` to `hosts_profiles.json` in `data_dir`.
pub(crate) fn save_profiles_atomic(data_dir: &Path, profiles: &[HostsProfile]) -> io::Result<()> {
    fs::create_dir_all(data_dir)?;
    let target = data_dir.join(PROFILES_FILE);
    let tmp = data_dir.join(format!("{PROFILES_FILE}.tmp"));
    let json = serde_json::to_string_pretty(profiles)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    fs::write(&tmp, json)?;
    if let Err(err) = fs::rename(&tmp, &target) {
        let _ = fs::remove_file(&target);
        if let Err(err2) = fs::rename(&tmp, &target) {
            let _ = fs::remove_file(&tmp);
            return Err(io::Error::new(err2.kind(), format!("{err}; {err2}")));
        }
    }
    Ok(())
}
