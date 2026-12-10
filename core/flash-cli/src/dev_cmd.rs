//! `flash dev`: register a plugin folder for hot reload, watch edits, re-check, and stream logs.

use std::path::{Component, Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use flash_plugin_check::read_manifest;
use flash_plugin_host::pin::pin_folder;
use notify_debouncer_full::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{
    Config as DebounceConfig, DebounceEventResult, NoCache, new_debouncer_opt,
};

use crate::bundle_cmd::{has_npm_dependencies, run_local_bundle};
use crate::check_cmd::run_check;
use crate::logs_cmd::{follow_logs, newest_log_for_stem};
use crate::paths::{plugin_log_stem, plugin_logs_dir, register_dev_folder, resolve_data_dir};

const USAGE: &str =
    "usage: flash dev [folder] [--data-dir <dir>] [--no-logs] [--no-bundle] [--once]";
const WATCH_DEBOUNCE: Duration = Duration::from_millis(250);

/// Parses arguments and runs `flash dev`.
pub fn run_dev_args(rest: &[String]) -> i32 {
    let mut folder: Option<PathBuf> = None;
    let mut data_dir: Option<PathBuf> = None;
    let mut show_logs = true;
    let mut allow_bundle = true;
    let mut once = false;

    let mut idx = 0;
    while idx < rest.len() {
        let arg = rest[idx].as_str();
        match arg {
            "--data-dir" => {
                let Some(val) = rest.get(idx + 1) else {
                    eprintln!("{USAGE}");
                    return 2;
                };
                data_dir = Some(PathBuf::from(val));
                idx += 2;
            }
            "--no-logs" => {
                show_logs = false;
                idx += 1;
            }
            "--no-bundle" => {
                allow_bundle = false;
                idx += 1;
            }
            "--once" => {
                once = true;
                idx += 1;
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return 0;
            }
            other if folder.is_none() && !other.starts_with('-') => {
                folder = Some(PathBuf::from(other));
                idx += 1;
            }
            _ => {
                eprintln!("{USAGE}");
                return 2;
            }
        }
    }

    let dir = folder.unwrap_or_else(|| PathBuf::from("."));
    run_dev(&dir, data_dir.as_deref(), show_logs, allow_bundle, once)
}

fn run_dev(
    folder: &Path,
    explicit_data_dir: Option<&Path>,
    show_logs: bool,
    allow_bundle: bool,
    once: bool,
) -> i32 {
    let manifest = match read_manifest(folder) {
        Ok(m) => m,
        Err(problem) => {
            eprintln!("flash dev: cannot read plugin.json: {problem:?}");
            return 2;
        }
    };
    let Some(data_dir) = resolve_data_dir(explicit_data_dir) else {
        eprintln!("flash dev: could not determine Flash data directory (pass --data-dir)");
        return 2;
    };

    let use_bundle = allow_bundle && has_npm_dependencies(folder);
    let initial_ok = sync_once(folder, &data_dir, use_bundle);

    if once {
        return i32::from(!initial_ok);
    }

    if show_logs {
        let log_dir = plugin_logs_dir(&data_dir);
        let stem = plugin_log_stem(&manifest.id);
        let current = newest_log_for_stem(&log_dir, &stem);
        let offset = current
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok())
            .map_or(0, |m| m.len());
        let _ = thread::Builder::new()
            .name("flash-dev-logs".to_owned())
            .spawn(move || {
                let _ = follow_logs(&log_dir, &stem, current, offset);
            });
    }

    println!(
        "watching {} (id: {}) — press Ctrl+C to stop",
        folder.display(),
        manifest.id
    );
    watch_loop(folder, &data_dir, use_bundle)
}

fn sync_once(folder: &Path, data_dir: &Path, use_bundle: bool) -> bool {
    let target_dir = if use_bundle {
        match run_local_bundle(folder, None) {
            Ok(dist) => dist,
            Err(err) => {
                eprintln!("flash dev: bundle failed: {err}");
                return false;
            }
        }
    } else {
        folder.to_path_buf()
    };

    let pin = match pin_folder(&target_dir) {
        Ok(pin) => pin,
        Err(err) => {
            eprintln!("flash dev: failed to hash folder: {err:?}");
            return false;
        }
    };

    match register_dev_folder(data_dir, &target_dir, &pin) {
        Ok(res) => {
            if res.added_to_dev {
                println!(
                    "registered {} in [plugins] dev ({})",
                    target_dir.display(),
                    &pin[..20.min(pin.len())]
                );
            }
            if !res.developer_mode {
                eprintln!(
                    "flash dev: warning: core.developer_mode is off in config.toml; enable it in Flash Settings for hot reload and logs"
                );
            }
        }
        Err(err) => {
            eprintln!("flash dev: {err}");
            return false;
        }
    }

    run_check(
        folder,
        &crate::check_cmd::CheckOptions {
            is_box: false,
            store: false,
            source_only: false,
            format: crate::report::OutputFormat::Text,
            target_os: None,
            previous: None,
        },
    ) == 0
}

fn watch_loop(folder: &Path, data_dir: &Path, use_bundle: bool) -> i32 {
    let (tx, rx) = mpsc::channel::<()>();
    let mut debouncer = match new_debouncer_opt::<_, RecommendedWatcher, NoCache>(
        DebounceConfig::default().with_timeout(WATCH_DEBOUNCE),
        move |result: DebounceEventResult| {
            let Ok(events) = result else { return };
            let relevant = events
                .iter()
                .flat_map(|e| e.paths.iter())
                .any(|p| !is_ignored_path(p));
            if relevant {
                let _ = tx.send(());
            }
        },
        NoCache,
    ) {
        Ok(d) => d,
        Err(err) => {
            eprintln!("flash dev: could not start file watcher: {err}");
            return 1;
        }
    };

    if let Err(err) = debouncer.watch(folder, RecursiveMode::Recursive) {
        eprintln!("flash dev: could not watch {}: {err}", folder.display());
        return 1;
    }

    while rx.recv().is_ok() {
        while rx.try_recv().is_ok() {}
        println!("\n--- change detected, re-checking ---");
        let _ = sync_once(folder, data_dir, use_bundle);
    }
    0
}

fn is_ignored_path(path: &Path) -> bool {
    path.components().any(|c| match c {
        Component::Normal(seg) => {
            matches!(seg.to_str(), Some(".git" | "dist" | "node_modules"))
        }
        _ => false,
    })
}
