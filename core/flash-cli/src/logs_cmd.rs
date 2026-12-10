//! `flash logs`: view or follow a plugin's developer-mode log file.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use flash_plugin_check::read_manifest;

use crate::paths::{plugin_log_stem, plugin_logs_dir, resolve_data_dir};

const USAGE: &str =
    "usage: flash logs [plugin-id | folder] [--data-dir <dir>] [-n|--lines <n>] [-f|--follow]";
const DEFAULT_LINES: usize = 50;
const FOLLOW_POLL: Duration = Duration::from_millis(200);

/// Parses arguments and runs `flash logs`.
pub fn run_logs_args(rest: &[String]) -> i32 {
    let mut target: Option<String> = None;
    let mut data_dir: Option<PathBuf> = None;
    let mut lines = DEFAULT_LINES;
    let mut follow = false;

    let mut idx = 0;
    while idx < rest.len() {
        let arg = rest[idx].as_str();
        match arg {
            "-f" | "--follow" => {
                follow = true;
                idx += 1;
            }
            "-n" | "--lines" => {
                let Some(val) = rest.get(idx + 1).and_then(|s| s.parse::<usize>().ok()) else {
                    eprintln!("{USAGE}");
                    return 2;
                };
                lines = val;
                idx += 2;
            }
            "--data-dir" => {
                let Some(val) = rest.get(idx + 1) else {
                    eprintln!("{USAGE}");
                    return 2;
                };
                data_dir = Some(PathBuf::from(val));
                idx += 2;
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return 0;
            }
            other if target.is_none() && !other.starts_with('-') => {
                target = Some(other.to_owned());
                idx += 1;
            }
            _ => {
                eprintln!("{USAGE}");
                return 2;
            }
        }
    }

    let Some(data) = resolve_data_dir(data_dir.as_deref()) else {
        eprintln!("flash logs: could not determine Flash data directory (pass --data-dir)");
        return 2;
    };
    let stem = match resolve_stem(target.as_deref()) {
        Ok(stem) => stem,
        Err(msg) => {
            eprintln!("flash logs: {msg}");
            return 2;
        }
    };

    let log_dir = plugin_logs_dir(&data);
    let Some(latest) = newest_log_for_stem(&log_dir, &stem) else {
        if follow {
            eprintln!(
                "waiting for plugin logs in {} (stem: {stem})...",
                log_dir.display()
            );
            return follow_logs(&log_dir, &stem, None, 0);
        }
        eprintln!(
            "flash logs: no log file found for {stem} in {}",
            log_dir.display()
        );
        return 1;
    };

    let offset = match print_tail(&latest, lines) {
        Ok(pos) => pos,
        Err(err) => {
            eprintln!("flash logs: cannot read {}: {err}", latest.display());
            return 1;
        }
    };
    if follow {
        return follow_logs(&log_dir, &stem, Some(latest), offset);
    }
    0
}

fn resolve_stem(target: Option<&str>) -> Result<String, String> {
    let raw = target.unwrap_or(".");
    let as_path = Path::new(raw);
    if as_path.is_dir() && as_path.join("plugin.json").is_file() {
        let manifest = read_manifest(as_path)
            .map_err(|problem| format!("cannot read plugin.json in {raw}: {problem:?}"))?;
        return Ok(plugin_log_stem(&manifest.id));
    }
    if target.is_none() {
        return Err("no plugin.json in current folder; pass a plugin id or folder".to_owned());
    }
    Ok(plugin_log_stem(raw))
}

/// Returns the newest `<stem>.YYYY-MM-DD.log` file in `log_dir`, if any.
pub(crate) fn newest_log_for_stem(log_dir: &Path, stem: &str) -> Option<PathBuf> {
    let prefix = format!("{stem}.");
    let entries = fs::read_dir(log_dir).ok()?;
    let mut matches: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("log"))
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|name| name.starts_with(&prefix))
        })
        .collect();
    matches.sort();
    matches.pop()
}

fn print_tail(path: &Path, max_lines: usize) -> io::Result<u64> {
    let bytes = fs::read(path)?;
    let offset = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    let text = String::from_utf8_lossy(&bytes);
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(max_lines);
    let stdout = io::stdout();
    let mut out = stdout.lock();
    for line in &all[start..] {
        writeln!(out, "{line}")?;
    }
    out.flush()?;
    Ok(offset)
}

/// Streams newly appended bytes from a plugin's log file (following date rollover).
pub(crate) fn follow_logs(
    log_dir: &Path,
    stem: &str,
    mut current: Option<PathBuf>,
    mut offset: u64,
) -> i32 {
    let mut buf = Vec::new();
    loop {
        if let Some(latest) = newest_log_for_stem(log_dir, stem)
            && current.as_ref() != Some(&latest)
        {
            current = Some(latest);
            offset = 0;
        }
        if let Some(ref path) = current
            && let Ok(mut file) = File::open(path)
        {
            let len = file.metadata().map_or(0, |m| m.len());
            if len < offset {
                offset = 0;
            }
            if len > offset && file.seek(SeekFrom::Start(offset)).is_ok() {
                buf.clear();
                if let Ok(read) = file.read_to_end(&mut buf)
                    && read > 0
                {
                    offset = offset.saturating_add(u64::try_from(read).unwrap_or(0));
                    let stdout = io::stdout();
                    let mut out = stdout.lock();
                    if out.write_all(&buf).is_err() || out.flush().is_err() {
                        return 0;
                    }
                }
            }
        }
        thread::sleep(FOLLOW_POLL);
    }
}
