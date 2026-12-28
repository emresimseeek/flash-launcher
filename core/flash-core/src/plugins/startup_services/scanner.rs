//! Read-only startup item & `LaunchAgent` scanner (zero privilege escalation, zero system edits).

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// Maximum files scanned across all configured startup roots.
pub const MAX_STARTUP_ITEMS: usize = 512;

/// Maximum plist bytes read per file (1 MiB) to guard against malformed huge files.
const MAX_PLIST_BYTES: u64 = 1024 * 1024;

/// Which startup directory family a root represents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupRootKind {
    /// macOS `~/Library/LaunchAgents`
    MacUserLaunchAgents,
    /// macOS `/Library/LaunchAgents` (system-wide, read-only)
    MacSystemLaunchAgents,
    /// Windows `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup`
    WinUserStartup,
    /// Windows `%ProgramData%\Microsoft\Windows\Start Menu\Programs\Startup` (system-wide, read-only)
    WinCommonStartup,
    /// Linux `~/.config/autostart` XDG autostart desktop entries
    LinuxUserAutostart,
    /// Linux `/etc/xdg/autostart` system-wide autostart desktop entries (read-only)
    LinuxSystemAutostart,
    /// Linux `~/.config/systemd/user` user unit files
    LinuxUserSystemd,
}

impl StartupRootKind {
    /// True when the root belongs to system-wide locations (`[System · Read-Only]`).
    #[must_use]
    pub const fn is_system(self) -> bool {
        matches!(
            self,
            Self::MacSystemLaunchAgents | Self::WinCommonStartup | Self::LinuxSystemAutostart
        )
    }

    /// Short human-readable location label.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::MacUserLaunchAgents => "User LaunchAgent",
            Self::MacSystemLaunchAgents | Self::WinCommonStartup | Self::LinuxSystemAutostart => {
                "System · Read-Only"
            }
            Self::WinUserStartup => "User Startup",
            Self::LinuxUserAutostart => "XDG Autostart",
            Self::LinuxUserSystemd => "systemd --user",
        }
    }
}

/// Injectable startup directory root for deterministic cross-platform testing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupRoot {
    /// Directory path to inspect read-only.
    pub path: PathBuf,
    /// Root classification.
    pub kind: StartupRootKind,
}

/// One discovered startup item or `LaunchAgent` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupEntry {
    /// Service label (plist `Label`) or filename stem.
    pub label: String,
    /// Backing plist or startup file path.
    pub path: PathBuf,
    /// Resolved executable or command line, if present.
    pub program: String,
    /// Whether `RunAtLoad` is enabled (`true` by default for Windows Startup files).
    pub run_at_load: bool,
    /// Whether `Disabled` is set to `true` in a plist.
    pub disabled: bool,
    /// Originating root kind.
    pub kind: StartupRootKind,
}

impl StartupEntry {
    /// Concise status badge for list accessories.
    #[must_use]
    pub const fn status_badge(&self) -> &'static str {
        if self.disabled {
            "Disabled"
        } else if self.kind.is_system() {
            "System · Read-Only"
        } else if self.run_at_load {
            "RunAtLoad"
        } else {
            "On Demand"
        }
    }
}

/// Aggregated read-only startup scan report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupScanReport {
    /// Roots that were inspected.
    pub roots: Vec<StartupRoot>,
    /// Discovered startup items sorted by label.
    pub entries: Vec<StartupEntry>,
}

/// Returns the default OS-appropriate read-only startup directories.
#[must_use]
pub fn default_startup_roots() -> Vec<StartupRoot> {
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "windows", target_os = "linux")),
        expect(
            unused_mut,
            reason = "only macOS, Windows, and Linux populate default roots"
        )
    )]
    let mut roots = Vec::new();
    #[cfg(target_os = "linux")]
    {
        let config_home = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
        if let Some(cfg) = config_home {
            roots.push(StartupRoot {
                path: cfg.join("autostart"),
                kind: StartupRootKind::LinuxUserAutostart,
            });
            roots.push(StartupRoot {
                path: cfg.join("systemd").join("user"),
                kind: StartupRootKind::LinuxUserSystemd,
            });
        }
        roots.push(StartupRoot {
            path: PathBuf::from("/etc/xdg/autostart"),
            kind: StartupRootKind::LinuxSystemAutostart,
        });
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            roots.push(StartupRoot {
                path: PathBuf::from(home).join("Library").join("LaunchAgents"),
                kind: StartupRootKind::MacUserLaunchAgents,
            });
        }
        roots.push(StartupRoot {
            path: PathBuf::from("/Library/LaunchAgents"),
            kind: StartupRootKind::MacSystemLaunchAgents,
        });
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            roots.push(StartupRoot {
                path: PathBuf::from(appdata)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs")
                    .join("Startup"),
                kind: StartupRootKind::WinUserStartup,
            });
        }
        if let Some(program_data) = std::env::var_os("ProgramData") {
            roots.push(StartupRoot {
                path: PathBuf::from(program_data)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs")
                    .join("Startup"),
                kind: StartupRootKind::WinCommonStartup,
            });
        }
    }
    roots
}

/// Scans the given startup roots in pure read-only mode.
#[must_use]
pub fn scan_startup_roots(roots: &[StartupRoot]) -> StartupScanReport {
    let mut entries = Vec::new();
    for root in roots {
        if entries.len() >= MAX_STARTUP_ITEMS {
            break;
        }
        let Ok(read_dir) = fs::read_dir(&root.path) else {
            continue;
        };
        for item in read_dir.flatten() {
            if entries.len() >= MAX_STARTUP_ITEMS {
                break;
            }
            let path = item.path();
            if !path.is_file() {
                continue;
            }
            match root.kind {
                StartupRootKind::MacUserLaunchAgents | StartupRootKind::MacSystemLaunchAgents => {
                    if let Some(entry) = scan_plist_file(&path, root.kind) {
                        entries.push(entry);
                    }
                }
                StartupRootKind::WinUserStartup | StartupRootKind::WinCommonStartup => {
                    if let Some(entry) = scan_windows_startup_file(&path, root.kind) {
                        entries.push(entry);
                    }
                }
                StartupRootKind::LinuxUserAutostart | StartupRootKind::LinuxSystemAutostart => {
                    if let Some(entry) = scan_linux_desktop_autostart(&path, root.kind) {
                        entries.push(entry);
                    }
                }
                StartupRootKind::LinuxUserSystemd => {
                    if let Some(entry) = scan_linux_systemd_unit(&path, root.kind) {
                        entries.push(entry);
                    }
                }
            }
        }
    }

    entries.sort_by(|a, b| {
        a.label
            .to_ascii_lowercase()
            .cmp(&b.label.to_ascii_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });

    StartupScanReport {
        roots: roots.to_vec(),
        entries,
    }
}

/// Parsed fields extracted from a macOS `LaunchAgent` XML `.plist`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPlist {
    /// `<key>Label</key>` string value.
    pub label: Option<String>,
    /// `<key>Program</key>` or joined `<key>ProgramArguments</key>` strings.
    pub program: String,
    /// `<key>RunAtLoad</key>` boolean.
    pub run_at_load: bool,
    /// `<key>Disabled</key>` boolean.
    pub disabled: bool,
}

/// Parses a macOS XML `LaunchAgent` `.plist` using pure Rust with zero external crates.
#[must_use]
pub fn parse_launch_agent_plist(xml: &str) -> ParsedPlist {
    let label = extract_key_string(xml, "Label");
    let program_direct = extract_key_string(xml, "Program");
    let program_args = extract_key_string_array(xml, "ProgramArguments");
    let program = if let Some(prog) = program_direct
        && !prog.is_empty()
    {
        prog
    } else if !program_args.is_empty() {
        program_args.join(" ")
    } else {
        String::new()
    };
    let run_at_load = extract_key_bool(xml, "RunAtLoad").unwrap_or(false);
    let disabled = extract_key_bool(xml, "Disabled").unwrap_or(false);

    ParsedPlist {
        label,
        program,
        run_at_load,
        disabled,
    }
}

/// Formats a plain-text report suitable for `Copy Startup Report`.
#[must_use]
pub fn format_startup_report(report: &StartupScanReport) -> String {
    let system_count = report.entries.iter().filter(|e| e.kind.is_system()).count();
    let disabled_count = report.entries.iter().filter(|e| e.disabled).count();
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Flash Startup & Background Services Report ({} items, {} system read-only, {} disabled)",
        report.entries.len(),
        system_count,
        disabled_count,
    );
    for entry in &report.entries {
        let _ = writeln!(
            out,
            "- {} [{}] :: {} ({})",
            entry.label,
            entry.status_badge(),
            if entry.program.is_empty() {
                "-"
            } else {
                entry.program.as_str()
            },
            entry.path.display(),
        );
    }
    out
}

fn scan_plist_file(path: &Path, kind: StartupRootKind) -> Option<StartupEntry> {
    let ext = path.extension()?.to_str()?;
    if !ext.eq_ignore_ascii_case("plist") {
        return None;
    }
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_PLIST_BYTES {
        return None;
    }
    let fallback_label = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_owned();
    let Ok(bytes) = fs::read(path) else {
        return None;
    };
    let parsed = match std::str::from_utf8(&bytes) {
        Ok(xml) => parse_launch_agent_plist(xml),
        Err(_) => ParsedPlist {
            label: Some(fallback_label.clone()),
            program: "(binary plist)".to_owned(),
            run_at_load: false,
            disabled: false,
        },
    };
    Some(StartupEntry {
        label: parsed
            .label
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(fallback_label),
        path: path.to_path_buf(),
        program: parsed.program,
        run_at_load: parsed.run_at_load,
        disabled: parsed.disabled,
        kind,
    })
}

fn scan_windows_startup_file(path: &Path, kind: StartupRootKind) -> Option<StartupEntry> {
    let ext = path.extension()?.to_str()?;
    if !is_windows_startup_ext(ext) {
        return None;
    }
    let label = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_owned();
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_owned();
    Some(StartupEntry {
        label,
        path: path.to_path_buf(),
        program: file_name,
        run_at_load: true,
        disabled: false,
        kind,
    })
}

fn is_windows_startup_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "lnk" | "exe" | "bat" | "cmd" | "vbs" | "ps1"
    )
}

fn find_key_value_slice<'a>(xml: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("<key>{key}</key>");
    let start = xml.find(&needle)? + needle.len();
    Some(xml[start..].trim_start())
}

fn extract_key_string(xml: &str, key: &str) -> Option<String> {
    let rest = find_key_value_slice(xml, key)?;
    let after_open = rest.strip_prefix("<string>")?;
    let end = after_open.find("</string>")?;
    Some(unescape_xml(&after_open[..end]))
}

fn extract_key_bool(xml: &str, key: &str) -> Option<bool> {
    let rest = find_key_value_slice(xml, key)?;
    if rest.starts_with("<true/>") || rest.starts_with("<true />") {
        Some(true)
    } else if rest.starts_with("<false/>") || rest.starts_with("<false />") {
        Some(false)
    } else {
        None
    }
}

fn extract_key_string_array(xml: &str, key: &str) -> Vec<String> {
    let Some(rest) = find_key_value_slice(xml, key) else {
        return Vec::new();
    };
    let Some(after_open) = rest.strip_prefix("<array>") else {
        return Vec::new();
    };
    let Some(end) = after_open.find("</array>") else {
        return Vec::new();
    };
    let mut slice = &after_open[..end];
    let mut out = Vec::new();
    while let Some(pos) = slice.find("<string>") {
        let after = &slice[pos + "<string>".len()..];
        let Some(close) = after.find("</string>") else {
            break;
        };
        out.push(unescape_xml(&after[..close]));
        slice = &after[close + "</string>".len()..];
    }
    out
}

fn unescape_xml(raw: &str) -> String {
    raw.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn scan_linux_desktop_autostart(path: &Path, kind: StartupRootKind) -> Option<StartupEntry> {
    let ext = path.extension()?.to_str()?;
    if !ext.eq_ignore_ascii_case("desktop") {
        return None;
    }
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_PLIST_BYTES {
        return None;
    }
    let content = fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut name: Option<String> = None;
    let mut exec = String::new();
    let mut hidden = false;
    let mut gnome_enabled = true;
    for raw in content.lines() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some(val) = line.strip_prefix("Name=") {
            if name.is_none() && !val.trim().is_empty() {
                name = Some(val.trim().to_owned());
            }
        } else if let Some(val) = line.strip_prefix("Exec=") {
            val.trim().clone_into(&mut exec);
        } else if let Some(val) = line.strip_prefix("Hidden=") {
            hidden = val.trim().eq_ignore_ascii_case("true");
        } else if let Some(val) = line.strip_prefix("X-GNOME-Autostart-enabled=") {
            gnome_enabled = !val.trim().eq_ignore_ascii_case("false");
        }
    }
    let fallback_label = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_owned();
    let disabled = hidden || !gnome_enabled;
    Some(StartupEntry {
        label: name.unwrap_or(fallback_label),
        path: path.to_path_buf(),
        program: exec,
        run_at_load: !disabled,
        disabled,
        kind,
    })
}

fn scan_linux_systemd_unit(path: &Path, kind: StartupRootKind) -> Option<StartupEntry> {
    let ext = path.extension()?.to_str()?;
    if !matches!(ext, "service" | "timer" | "path" | "socket") {
        return None;
    }
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_PLIST_BYTES {
        return None;
    }
    let content = fs::read_to_string(path).ok()?;
    let mut desc: Option<String> = None;
    let mut exec = String::new();
    for raw in content.lines() {
        let line = raw.trim();
        if let Some(val) = line.strip_prefix("Description=") {
            if desc.is_none() && !val.trim().is_empty() {
                desc = Some(val.trim().to_owned());
            }
        } else if let Some(val) = line.strip_prefix("ExecStart=")
            && exec.is_empty()
        {
            val.trim().clone_into(&mut exec);
        }
    }
    let fallback_label = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_owned();
    Some(StartupEntry {
        label: desc.unwrap_or(fallback_label),
        path: path.to_path_buf(),
        program: exec,
        run_at_load: false,
        disabled: false,
        kind,
    })
}
