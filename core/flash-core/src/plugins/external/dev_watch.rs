//! Recursive file watcher for Create Plugin dev folders (`[plugins] dev`).
//!
//! Uses `notify_debouncer_full::new_debouncer_opt` with `NoCache` so watching a folder never walks
//! its tree or follows symlinks into unrelated directories. Events under `.git/` are ignored;
//! events under `node_modules/` are kept because that code executes.

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use notify_debouncer_full::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{
    Config as DebounceConfig, DebounceEventResult, Debouncer, NoCache, new_debouncer_opt,
};
use tracing::{error, warn};

use crate::sync::lock;

/// Quiet time after the last filesystem event before queuing a re-pin: one save is one reload.
pub const DEV_RELOAD_QUIET: Duration = Duration::from_millis(250);

/// Callback invoked when one or more watched dev folders changed on disk.
pub type DevChangeCallback = Arc<dyn Fn(PathBuf) + Send + Sync>;

/// Seam for watching dev plugin folders so unit tests can inject a fake watcher without waiting
/// on OS filesystem events.
pub trait DevWatch: Send + Sync {
    /// Replaces the watched folder set; an empty slice stops the watcher and joins its threads.
    fn set_folders(&self, folders: Vec<PathBuf>, on_change: DevChangeCallback);
    /// Stops the watcher and joins its threads.
    fn stop(&self);
}

/// Production dev watcher backed by `notify-debouncer-full` with `NoCache`.
#[derive(Default)]
pub struct FsDevWatch {
    active: Mutex<Option<ActiveWatch>>,
}

/// One watched dev folder root paired with its canonical path (macOS `FSEvents` reports canonical
/// paths such as `/private/var/...` even when watched via `/var/...` or a symlink).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchedRoot {
    /// Original folder path as configured in `[plugins] dev`.
    pub original: PathBuf,
    /// Canonicalized folder path (falls back to `original` if canonicalization fails).
    pub canonical: PathBuf,
}

impl WatchedRoot {
    /// Builds a `WatchedRoot` by resolving `original` via `std::fs::canonicalize`.
    #[must_use]
    pub fn from_path(original: PathBuf) -> Self {
        let canonical = std::fs::canonicalize(&original).unwrap_or_else(|_| original.clone());
        Self {
            original,
            canonical,
        }
    }
}

struct ActiveWatch {
    folders: Vec<PathBuf>,
    debouncer: Debouncer<RecommendedWatcher, NoCache>,
}

impl FsDevWatch {
    /// Creates an idle dev watcher (no threads started until `set_folders` receives non-empty).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl DevWatch for FsDevWatch {
    fn set_folders(&self, mut folders: Vec<PathBuf>, on_change: DevChangeCallback) {
        folders.sort();
        folders.dedup();
        let mut guard = lock(&self.active);
        if let Some(active) = guard.as_ref()
            && active.folders == folders
        {
            return;
        }
        if let Some(old) = guard.take() {
            old.debouncer.stop();
        }
        if folders.is_empty() {
            return;
        }
        let watched: Vec<WatchedRoot> = folders
            .iter()
            .cloned()
            .map(WatchedRoot::from_path)
            .collect();
        let cb = Arc::clone(&on_change);
        let debouncer_res = new_debouncer_opt::<_, RecommendedWatcher, NoCache>(
            DebounceConfig::default().with_timeout(DEV_RELOAD_QUIET),
            move |result: DebounceEventResult| {
                let events = match result {
                    Ok(events) => events,
                    Err(errors) => {
                        warn!(
                            target: "flash::plugins",
                            count = errors.len(),
                            "dev watcher reported errors"
                        );
                        return;
                    }
                };
                let mut touched: HashSet<PathBuf> = HashSet::new();
                for path in events.iter().flat_map(|e| e.paths.iter()) {
                    if let Some(root) = matching_dev_root(path, &watched) {
                        touched.insert(root.to_path_buf());
                    }
                }
                for root in touched {
                    if catch_unwind(AssertUnwindSafe(|| cb(root))).is_err() {
                        error!(target: "flash::plugins", "dev watcher callback panicked");
                    }
                }
            },
            NoCache,
        );
        let mut debouncer = match debouncer_res {
            Ok(d) => d,
            Err(err) => {
                warn!(
                    target: "flash::plugins",
                    kind = notify_error_kind(&err.kind),
                    "could not start dev watcher"
                );
                return;
            }
        };
        let mut watched_ok = Vec::new();
        for folder in folders {
            if debouncer.watch(&folder, RecursiveMode::Recursive).is_ok() {
                watched_ok.push(folder);
            }
        }
        if watched_ok.is_empty() {
            debouncer.stop();
            return;
        }
        *guard = Some(ActiveWatch {
            folders: watched_ok,
            debouncer,
        });
    }

    fn stop(&self) {
        if let Some(old) = lock(&self.active).take() {
            old.debouncer.stop();
        }
    }
}

/// Returns the configured dev folder root containing `path`, or `None` if `path` is outside all
/// watched folders or lives inside `.git/`. Matches against both canonical and original roots so
/// macOS `FSEvents` canonicalized paths resolve back to the configured folder key.
#[must_use]
pub fn matching_dev_root<'a>(path: &Path, roots: &'a [WatchedRoot]) -> Option<&'a Path> {
    for root in roots {
        if let Ok(rel) = path
            .strip_prefix(&root.canonical)
            .or_else(|_| path.strip_prefix(&root.original))
        {
            if is_inside_git(rel) {
                return None;
            }
            return Some(root.original.as_path());
        }
    }
    None
}

fn notify_error_kind(kind: &notify::ErrorKind) -> &'static str {
    match kind {
        notify::ErrorKind::Generic(_) => "generic",
        notify::ErrorKind::Io(_) => "io",
        notify::ErrorKind::PathNotFound => "path_not_found",
        notify::ErrorKind::WatchNotFound => "watch_not_found",
        notify::ErrorKind::InvalidConfig(_) => "invalid_config",
        notify::ErrorKind::MaxFilesWatch => "max_files_watch",
        _ => "other",
    }
}

fn is_inside_git(rel: &Path) -> bool {
    rel.components().any(|c| match c {
        Component::Normal(name) => name == ".git",
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_testkit::Scratch;
    use std::sync::Condvar;

    #[test]
    fn git_events_are_ignored() {
        let root = PathBuf::from("/tmp/dev-plugin");
        let roots = vec![WatchedRoot {
            original: root.clone(),
            canonical: PathBuf::from("/private/tmp/dev-plugin"),
        }];
        assert_eq!(
            matching_dev_root(&root.join("main.ts"), &roots),
            Some(root.as_path())
        );
        assert_eq!(
            matching_dev_root(Path::new("/private/tmp/dev-plugin/main.ts"), &roots),
            Some(root.as_path())
        );
        assert_eq!(
            matching_dev_root(&root.join("node_modules/pkg/index.js"), &roots),
            Some(root.as_path())
        );
        assert_eq!(matching_dev_root(&root.join(".git/index"), &roots), None);
        assert_eq!(
            matching_dev_root(
                Path::new("/private/tmp/dev-plugin/.git/objects/ab/cd"),
                &roots
            ),
            None
        );
    }

    #[test]
    fn dev_watch_sees_a_save() {
        let scratch = Scratch::new("dev-watch", "save");
        let folder = scratch.path().join("demo");
        std::fs::create_dir_all(&folder).unwrap();
        let canonical = std::fs::canonicalize(&folder).unwrap_or(folder);
        let seen = Arc::new((Mutex::new(false), Condvar::new()));
        let seen_cb = Arc::clone(&seen);
        let watcher = FsDevWatch::new();
        watcher.set_folders(
            vec![canonical.clone()],
            Arc::new(move |_| {
                let mut flag = seen_cb.0.lock().unwrap();
                *flag = true;
                seen_cb.1.notify_all();
            }),
        );
        std::fs::write(canonical.join("main.ts"), "export default {};").unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut flag = seen.0.lock().unwrap();
        while !*flag {
            let now = std::time::Instant::now();
            assert!(now < deadline, "dev watcher did not observe save within 5s");
            let (guard, _) = seen.1.wait_timeout(flag, deadline - now).unwrap();
            flag = guard;
        }
        drop(flag);
        watcher.stop();
    }
}
