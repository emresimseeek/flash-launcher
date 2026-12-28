//! XDG `.desktop` application scanner, parser, detached launcher, and file watcher.

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, UNIX_EPOCH};

use flash_core::AppRecord;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

const MAX_DESKTOP_FILE_BYTES: u64 = 512 * 1024;
const MAX_ALT_NAMES: usize = 32;
const MAX_APP_STRING_BYTES: usize = 4096;

/// Parsed metadata for an installed desktop application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEntry {
    pub desktop_id: String,
    pub name: String,
    pub alt_names: Vec<String>,
    pub exec: String,
    pub icon: String,
    pub startup_wm_class: String,
    pub terminal: bool,
    pub path: PathBuf,
    pub modified_ms: i64,
    pub working_dir: Option<PathBuf>,
}

impl DesktopEntry {
    pub fn to_app_record(&self) -> AppRecord {
        let icon_key = if self.icon.is_empty() {
            String::new()
        } else {
            format!("xdg:{}", self.icon)
        };
        let mut alt_names = Vec::new();
        for alt in &self.alt_names {
            if alt_names.len() >= MAX_ALT_NAMES {
                break;
            }
            if !alt.is_empty() && alt.len() <= MAX_APP_STRING_BYTES {
                alt_names.push(alt.clone());
            }
        }
        AppRecord {
            stable_id: truncate_utf8(&self.desktop_id, MAX_APP_STRING_BYTES),
            name: truncate_utf8(&self.name, MAX_APP_STRING_BYTES),
            alt_names,
            launch: truncate_utf8(&self.path.to_string_lossy(), MAX_APP_STRING_BYTES),
            icon_key: truncate_utf8(&icon_key, MAX_APP_STRING_BYTES),
            modified_ms: self.modified_ms,
            reveal_path: truncate_utf8(&self.path.to_string_lossy(), MAX_APP_STRING_BYTES),
        }
    }
}

/// Returns XDG application directories in highest-to-lowest precedence order.
pub fn application_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let data_home = env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    if let Some(home) = data_home {
        dirs.push(home.join("applications"));
    }
    let data_dirs = env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
    for entry in data_dirs.split(':') {
        if !entry.is_empty() {
            dirs.push(PathBuf::from(entry).join("applications"));
        }
    }
    let mut seen = HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    dirs
}

/// Scans all XDG application directories, respecting override precedence by desktop id.
pub fn scan_applications() -> Vec<DesktopEntry> {
    let locales = current_locales();
    let desktops = current_desktops();
    let dirs = application_dirs();
    scan_dirs(&dirs, &locales, &desktops)
}

/// Scans explicit directories (used by tests and the live watcher).
pub fn scan_dirs(dirs: &[PathBuf], locales: &[String], desktops: &[String]) -> Vec<DesktopEntry> {
    let mut by_id: HashMap<String, Option<DesktopEntry>> = HashMap::new();
    for root in dirs {
        if !root.is_dir() {
            continue;
        }
        let mut files = Vec::new();
        collect_desktop_files(root, root, &mut files);
        files.sort_by(|a, b| a.0.cmp(&b.0));
        for (desktop_id, path) in files {
            // Higher-precedence XDG directory wins (including Hidden=true masks).
            if by_id.contains_key(&desktop_id) {
                continue;
            }
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if meta.len() > MAX_DESKTOP_FILE_BYTES {
                continue;
            }
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let modified_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .and_then(|d| i64::try_from(d.as_millis()).ok())
                .unwrap_or(0);
            let parsed =
                parse_desktop_file(&desktop_id, &path, &content, modified_ms, locales, desktops);
            // Record even filtered entries so a user `Hidden=true` masks system files.
            by_id.insert(desktop_id, parsed);
        }
    }
    let mut entries: Vec<DesktopEntry> = by_id.into_values().flatten().collect();
    entries.sort_by_key(|a| a.name.to_lowercase());
    entries
}

fn collect_desktop_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_desktop_files(root, &path, out);
        } else if path.extension().is_some_and(|ext| ext == "desktop")
            && let Ok(rel) = path.strip_prefix(root)
        {
            let id = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("-");
            out.push((id, path));
        }
    }
}

/// Parses one `.desktop` file according to the Desktop Entry Specification.
pub fn parse_desktop_file(
    desktop_id: &str,
    path: &Path,
    content: &str,
    modified_ms: i64,
    locales: &[String],
    desktops: &[String],
) -> Option<DesktopEntry> {
    let mut in_entry = false;
    let mut fields: HashMap<String, String> = HashMap::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            fields.insert(k.trim().to_owned(), v.trim().to_owned());
        }
    }

    if fields.get("Type").map(String::as_str) != Some("Application") {
        return None;
    }
    if parse_bool(fields.get("Hidden")) || parse_bool(fields.get("NoDisplay")) {
        return None;
    }
    if !desktop_allowed(&fields, desktops) {
        return None;
    }
    if let Some(try_exec) = fields.get("TryExec").filter(|s| !s.is_empty())
        && !executable_exists(try_exec)
    {
        return None;
    }

    let raw_name = fields.get("Name").map(String::as_str).unwrap_or("");
    let localized_name = localized_value(&fields, "Name", locales).unwrap_or(raw_name);
    let name = unescape_value(localized_name);
    if name.is_empty() {
        return None;
    }

    let exec = fields.get("Exec").cloned().unwrap_or_default();
    if exec.is_empty() {
        return None;
    }

    let icon = fields.get("Icon").cloned().unwrap_or_default();
    let startup_wm_class = fields.get("StartupWMClass").cloned().unwrap_or_default();
    let terminal = parse_bool(fields.get("Terminal"));
    let working_dir = fields
        .get("Path")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);

    let mut alt_names = Vec::new();
    let mut seen_alt = HashSet::new();
    seen_alt.insert(name.to_lowercase());
    let mut add_alt = |val: &str| {
        let cleaned = unescape_value(val);
        let trimmed = cleaned.trim();
        if !trimmed.is_empty() && seen_alt.insert(trimmed.to_lowercase()) {
            alt_names.push(trimmed.to_owned());
        }
    };

    if !raw_name.is_empty() {
        add_alt(raw_name);
    }
    if let Some(gen_name) = localized_value(&fields, "GenericName", locales) {
        add_alt(gen_name);
    }
    // `Keywords` stay out: the core ranks every alternate name like the title, so "s" would list an
    // app whose keyword is "system" above the commands and apps that start with "s".
    if let Some(exec_bin) = first_exec_basename(&exec) {
        add_alt(&exec_bin);
    }

    Some(DesktopEntry {
        desktop_id: desktop_id.to_owned(),
        name,
        alt_names,
        exec,
        icon,
        startup_wm_class,
        terminal,
        path: path.to_path_buf(),
        modified_ms,
        working_dir,
    })
}

/// Returns the basename of the first executable in a `.desktop` `Exec` line.
pub fn exec_program_basename(exec: &str) -> Option<String> {
    first_exec_basename(exec)
}

/// Launches a `.desktop` file detached from Flash (new session/process group).
pub fn launch_desktop_file(path: &Path) -> Result<(), String> {
    let content = fs::read_to_string(path).map_err(|e| format!("Could not read launcher: {e}"))?;
    let locales = current_locales();
    let desktops = Vec::new();
    let id = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let entry = parse_desktop_file(&id, path, &content, 0, &locales, &desktops)
        .ok_or_else(|| "Application entry is unavailable".to_owned())?;
    launch_entry(&entry)
}

/// Spawns `entry` detached from Flash so closing or quitting Flash never kills it.
pub fn launch_entry(entry: &DesktopEntry) -> Result<(), String> {
    let args = split_exec(&entry.exec, entry);
    let (program, rest) = args
        .split_first()
        .ok_or_else(|| "Application has an empty Exec line".to_owned())?;

    // `setsid -f` answers before the program runs, so a missing one is reported here or never.
    if !executable_exists(program) {
        return Err(format!("{} is not installed: {program}", entry.name));
    }

    let mut cmd = if entry.terminal {
        let preferred = env::var("TERMINAL").ok();
        let (term, takes_flag) = find_terminal(preferred.as_deref(), executable_exists)
            .ok_or_else(|| format!("{} needs a terminal and none was found", entry.name))?;
        let mut c = Command::new(term);
        if takes_flag {
            c.arg("-e");
        }
        c.arg(program).args(rest);
        c
    } else {
        let mut c = Command::new(program);
        c.args(rest);
        c
    };

    if let Some(dir) = &entry.working_dir
        && dir.is_dir()
    {
        cmd.current_dir(dir);
    }

    // Wrap via `setsid` when present so the child runs in its own session without unsafe pre_exec.
    let has_setsid = executable_exists("setsid");
    let mut final_cmd = if has_setsid {
        let mut s = Command::new("setsid");
        s.arg("-f").arg(cmd.get_program());
        s.args(cmd.get_args());
        if let Some(dir) = cmd.get_current_dir() {
            s.current_dir(dir);
        }
        s
    } else {
        cmd
    };

    let failed = |e: std::io::Error| format!("Failed to launch {}: {e}", entry.name);
    let mut child = final_cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(failed)?;
    // Every child has to be waited for, or it stays as a zombie while Flash runs. `setsid -f` ends
    // at once; without it the child is the app itself and ends whenever the user closes it.
    if has_setsid {
        let status = child.wait().map_err(failed)?;
        if !status.success() {
            return Err(format!("Failed to launch {}: {status}", entry.name));
        }
    } else {
        std::thread::spawn(move || child.wait());
    }
    Ok(())
}

/// Finds the user's preferred or first installed terminal emulator.
pub fn find_terminal_program(preferred: Option<&str>) -> Option<(String, bool)> {
    find_terminal(preferred, executable_exists)
}

/// The terminal that runs a `Terminal=true` app, and whether it takes the command after `-e`.
fn find_terminal(preferred: Option<&str>, exists: impl Fn(&str) -> bool) -> Option<(String, bool)> {
    const KNOWN: [(&str, bool); 8] = [
        ("xdg-terminal-exec", false),
        ("kitty", true),
        ("ghostty", true),
        ("foot", true),
        ("alacritty", true),
        ("konsole", true),
        ("wezterm", true),
        ("xterm", true),
    ];
    if let Some(term) = preferred.filter(|t| !t.is_empty() && exists(t)) {
        return Some((term.to_owned(), term != "xdg-terminal-exec"));
    }
    KNOWN
        .iter()
        .find(|(name, _)| exists(name))
        .map(|(name, flag)| ((*name).to_owned(), *flag))
}

/// Splits a Desktop Entry `Exec` string, handling quoting and field codes.
pub fn split_exec(exec: &str, entry: &DesktopEntry) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut chars = exec.chars().peekable();

    while let Some(ch) = chars.next() {
        match quote {
            Some('"') => match ch {
                '"' => quote = None,
                '\\' => {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                }
                _ => current.push(ch),
            },
            Some(other) => {
                if ch == other {
                    quote = None;
                } else {
                    current.push(ch);
                }
            }
            None => match ch {
                '"' | '\'' => {
                    quote = Some(ch);
                    in_token = true;
                }
                '\\' => {
                    in_token = true;
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                }
                c if c.is_ascii_whitespace() => {
                    if in_token {
                        push_expanded_token(&mut tokens, &current, entry);
                        current.clear();
                        in_token = false;
                    }
                }
                _ => {
                    in_token = true;
                    current.push(ch);
                }
            },
        }
    }
    if in_token {
        push_expanded_token(&mut tokens, &current, entry);
    }
    tokens
}

fn push_expanded_token(tokens: &mut Vec<String>, token: &str, entry: &DesktopEntry) {
    match token {
        "%f" | "%F" | "%u" | "%U" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
        "%i" => {
            if !entry.icon.is_empty() {
                tokens.push("--icon".to_owned());
                tokens.push(entry.icon.clone());
            }
        }
        "%c" => tokens.push(entry.name.clone()),
        "%k" => tokens.push(entry.path.to_string_lossy().into_owned()),
        _ => {
            let mut out = String::with_capacity(token.len());
            let mut chars = token.chars().peekable();
            while let Some(ch) = chars.next() {
                if ch == '%' {
                    match chars.next() {
                        Some('%') => out.push('%'),
                        Some('c') => out.push_str(&entry.name),
                        Some('k') => out.push_str(&entry.path.to_string_lossy()),
                        Some(_) | None => {}
                    }
                } else {
                    out.push(ch);
                }
            }
            if !out.is_empty() {
                tokens.push(out);
            }
        }
    }
}

/// Watches XDG application folders and sends `()` on `tx` when `.desktop` files change.
pub fn start_watcher(dirs: Vec<PathBuf>, tx: mpsc::Sender<()>) -> Option<RecommendedWatcher> {
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(event) = res else {
            return;
        };
        let relevant = matches!(
            event.kind,
            EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
        ) && event
            .paths
            .iter()
            .any(|p| p.extension().is_some_and(|e| e == "desktop") || p.is_dir());
        if relevant {
            let _ = tx.send(());
        }
    })
    .ok()?;
    for dir in dirs {
        if dir.is_dir() {
            let _ = watcher.watch(&dir, RecursiveMode::Recursive);
        }
    }
    Some(watcher)
}

/// Debounce duration for grouping burst package-manager updates.
pub const WATCH_DEBOUNCE: Duration = Duration::from_millis(350);

fn current_locales() -> Vec<String> {
    let raw = env::var("LC_ALL")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| env::var("LC_MESSAGES").ok().filter(|v| !v.is_empty()))
        .or_else(|| env::var("LANG").ok().filter(|v| !v.is_empty()))
        .unwrap_or_default();
    if raw.is_empty() || raw == "C" || raw == "POSIX" {
        return Vec::new();
    }
    // Strip encoding (`UTF-8`), keep modifier if present.
    let (base, modifier) = match raw.split_once('@') {
        Some((b, m)) => (b, Some(m)),
        None => (raw.as_str(), None),
    };
    let base = base.split('.').next().unwrap_or(base);
    let mut candidates = Vec::new();
    if let Some(m) = modifier {
        candidates.push(format!("{base}@{m}"));
    }
    candidates.push(base.to_owned());
    if let Some((lang, _region)) = base.split_once('_') {
        if let Some(m) = modifier {
            candidates.push(format!("{lang}@{m}"));
        }
        candidates.push(lang.to_owned());
    }
    candidates
}

fn current_desktops() -> Vec<String> {
    env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn localized_value<'a>(
    fields: &'a HashMap<String, String>,
    key: &str,
    locales: &[String],
) -> Option<&'a str> {
    for loc in locales {
        let full_key = format!("{key}[{loc}]");
        if let Some(val) = fields.get(&full_key)
            && !val.is_empty()
        {
            return Some(val.as_str());
        }
    }
    fields
        .get(key)
        .map(String::as_str)
        .filter(|s| !s.is_empty())
}

fn parse_bool(value: Option<&String>) -> bool {
    value.is_some_and(|v| v.eq_ignore_ascii_case("true"))
}

fn desktop_allowed(fields: &HashMap<String, String>, desktops: &[String]) -> bool {
    if let Some(only) = fields.get("OnlyShowIn").filter(|s| !s.is_empty()) {
        if desktops.is_empty() {
            return false;
        }
        let matches = only
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .any(|item| desktops.iter().any(|d| d.eq_ignore_ascii_case(item)));
        if !matches {
            return false;
        }
    }
    if let Some(not_in) = fields.get("NotShowIn").filter(|s| !s.is_empty())
        && not_in
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .any(|item| desktops.iter().any(|d| d.eq_ignore_ascii_case(item)))
    {
        return false;
    }
    true
}

fn executable_exists(name: &str) -> bool {
    let p = Path::new(name);
    if p.is_absolute() {
        return is_executable(p);
    }
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path_var).any(|dir| is_executable(&dir.join(name)))
}

fn is_executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
}

fn first_exec_basename(exec: &str) -> Option<String> {
    let first = exec.split_whitespace().next()?.trim_matches(['"', '\'']);
    Path::new(first)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
}

fn unescape_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('s') => out.push(' '),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        s.to_owned()
    } else {
        s[..s.floor_char_boundary(max_bytes)].to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_localized_name_and_respects_visibility_flags() {
        let content = "[Desktop Entry]\nType=Application\nName=Files\nName[tr]=Dosyalar\nGenericName[tr]=Dosya Yöneticisi\nKeywords=folder;explorer;\nExec=/usr/bin/nautilus --new-window %U\nIcon=org.gnome.Nautilus\n";
        let locales = vec!["tr_TR".to_owned(), "tr".to_owned()];
        let desktops = vec!["Hyprland".to_owned()];
        let entry = parse_desktop_file(
            "org.gnome.Nautilus.desktop",
            Path::new("/usr/share/applications/org.gnome.Nautilus.desktop"),
            content,
            100,
            &locales,
            &desktops,
        )
        .expect("valid desktop entry");
        assert_eq!(entry.name, "Dosyalar");
        assert_eq!(entry.icon, "org.gnome.Nautilus");
        assert!(entry.alt_names.iter().any(|a| a == "Files"));
        assert!(entry.alt_names.iter().any(|a| a == "Dosya Yöneticisi"));
        assert!(!entry.alt_names.iter().any(|a| a == "folder"));
        assert_eq!(
            split_exec(&entry.exec, &entry),
            vec!["/usr/bin/nautilus", "--new-window"]
        );

        let hidden = "[Desktop Entry]\nType=Application\nName=X\nExec=x\nHidden=true\n";
        assert!(
            parse_desktop_file("x.desktop", Path::new("x.desktop"), hidden, 0, &[], &[]).is_none()
        );

        let no_display = "[Desktop Entry]\nType=Application\nName=X\nExec=x\nNoDisplay=true\n";
        assert!(
            parse_desktop_file("x.desktop", Path::new("x.desktop"), no_display, 0, &[], &[])
                .is_none()
        );

        let only_kde = "[Desktop Entry]\nType=Application\nName=X\nExec=x\nOnlyShowIn=KDE;\n";
        assert!(
            parse_desktop_file(
                "x.desktop",
                Path::new("x.desktop"),
                only_kde,
                0,
                &[],
                &desktops
            )
            .is_none()
        );
        assert!(
            parse_desktop_file(
                "x.desktop",
                Path::new("x.desktop"),
                only_kde,
                0,
                &[],
                &["KDE".to_owned()]
            )
            .is_some()
        );
    }

    #[test]
    fn user_hidden_file_masks_system_entry() {
        let base = env::temp_dir().join(format!("flash-linux-desktop-test-{}", std::process::id()));
        let user_dir = base.join("user");
        let sys_dir = base.join("sys");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&user_dir).unwrap();
        fs::create_dir_all(&sys_dir).unwrap();
        fs::write(
            sys_dir.join("demo.desktop"),
            "[Desktop Entry]\nType=Application\nName=Demo\nExec=/bin/true\n",
        )
        .unwrap();
        fs::write(
            user_dir.join("demo.desktop"),
            "[Desktop Entry]\nType=Application\nName=Demo\nExec=/bin/true\nHidden=true\n",
        )
        .unwrap();
        let found = scan_dirs(&[user_dir, sys_dir], &[], &[]);
        let _ = fs::remove_dir_all(&base);
        assert!(found.is_empty());
    }

    #[test]
    fn missing_programs_are_reported_and_a_terminal_is_found() {
        let content = "[Desktop Entry]\nType=Application\nName=Gone\nExec=flash-no-such-program\n";
        let entry =
            parse_desktop_file("g.desktop", Path::new("g.desktop"), content, 0, &[], &[]).unwrap();
        assert!(launch_entry(&entry).unwrap_err().contains("not installed"));

        let only_kitty = |name: &str| name == "kitty";
        let kitty = Some(("kitty".to_owned(), true));
        assert_eq!(find_terminal(None, only_kitty), kitty);
        assert_eq!(find_terminal(Some("removed-terminal"), only_kitty), kitty);
        assert_eq!(find_terminal(None, |_| false), None);
    }

    #[test]
    fn search_activate_and_launch_detached_with_spaces_and_field_codes() {
        use std::sync::Arc;
        use std::thread;

        use flash_core::abi::{Pick, Scope};
        use flash_core::{Core, CoreConfig, Event, SearchRequest};

        use crate::actions::{self, ActionOutcome};
        use crate::block::ResultBlock;

        let base = env::temp_dir().join(format!(
            "flash-linux-e2e-launch-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let apps_dir = base.join("xdg_data/applications");
        let core_dir = base.join("core_data");
        let script_path = base.join("marker.sh");
        let marker_path = base.join("launched.txt");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&apps_dir).unwrap();
        fs::create_dir_all(&core_dir).unwrap();

        let script = format!(
            "#!/bin/sh\nsleep 0.25\nprintf '%s\\n%s\\n%s\\n' \"$1\" \"$2\" \"$3\" > \"{}\"\n",
            marker_path.display()
        );
        fs::write(&script_path, script).unwrap();
        let mut perms = fs::metadata(&script_path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script_path, perms).unwrap();

        let desktop_path = apps_dir.join("flash-marker-probe.desktop");
        let desktop_content = format!(
            "[Desktop Entry]\nType=Application\nName=FlashMarkerProbe\nExec=\"{}\" \"hello world\" %c %k %U\n",
            script_path.display()
        );
        fs::write(&desktop_path, desktop_content).unwrap();

        let (tx, rx) = mpsc::channel();
        let core = Core::new(CoreConfig {
            data_dir: core_dir,
            events: Some(Arc::new(move |ev| {
                if let Event::Results(bytes) = ev {
                    let _ = tx.send(bytes);
                }
            })),
            ..Default::default()
        })
        .expect("core starts");

        let found = scan_dirs(&[apps_dir], &[], &[]);
        assert_eq!(found.len(), 1);
        let records: Vec<_> = found.iter().map(DesktopEntry::to_app_record).collect();
        core.apps_sync(&records).expect("apps_sync succeeds");

        let qno = core
            .search(&SearchRequest {
                text: "FlashMarkerProbe",
                scope: Scope::Root,
                limit: 0,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .expect("search queued");

        let mut matched_block = None;
        for _ in 0..20 {
            let bytes = rx
                .recv_timeout(Duration::from_secs(2))
                .expect("results arrive");
            let decoded = ResultBlock::decode(&bytes).expect("block decodes");
            if decoded.query_no == qno && !decoded.rows.is_empty() {
                matched_block = Some(decoded);
                break;
            }
        }
        let block = matched_block.expect("found FlashMarkerProbe result");
        let row_idx = block
            .rows
            .iter()
            .position(|r| r.title == "FlashMarkerProbe")
            .expect("row present");

        let action = core
            .activate(
                block.query_no,
                block.block_no,
                row_idx as u32,
                Pick::Primary,
            )
            .expect("activate succeeds");
        let outcome = actions::execute(action, None);
        assert_eq!(outcome, ActionOutcome::Hide);

        // Wait for the detached child to outlive execute() and write the marker file.
        let mut content = None;
        for _ in 0..30 {
            if let Ok(txt) = fs::read_to_string(&marker_path) {
                content = Some(txt);
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = fs::remove_dir_all(&base);
        let lines: Vec<&str> = content
            .as_deref()
            .expect("marker file written by detached child")
            .lines()
            .collect();
        assert_eq!(lines[0], "hello world");
        assert_eq!(lines[1], "FlashMarkerProbe");
        assert_eq!(lines[2], desktop_path.to_string_lossy());
    }
}
