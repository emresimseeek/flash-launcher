//! Optional debounced folder watcher for BYO-Folder sync with BLAKE3 echo suppression.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{DebounceEventResult, Debouncer, RecommendedCache, new_debouncer};

use crate::error::Error;

const WATCH_DEBOUNCE: Duration = Duration::from_secs(2);

/// Watches a configured BYO-Folder sync directory and triggers a callback when remote changes land.
pub struct ByoFolderWatcher {
    folder: PathBuf,
    stopped: Arc<AtomicBool>,
    suppress_until_echo_clear: Arc<AtomicBool>,
    _debouncer: Debouncer<RecommendedWatcher, RecommendedCache>,
}

impl ByoFolderWatcher {
    /// Starts watching `folder` with a 2-second debounce window.
    pub fn start(folder: PathBuf, on_change: Arc<dyn Fn() + Send + Sync>) -> Result<Self, Error> {
        let stopped = Arc::new(AtomicBool::new(false));
        let suppress = Arc::new(AtomicBool::new(false));
        let stopped_cb = Arc::clone(&stopped);
        let suppress_cb = Arc::clone(&suppress);

        let mut debouncer =
            new_debouncer(WATCH_DEBOUNCE, None, move |result: DebounceEventResult| {
                if stopped_cb.load(Ordering::Acquire) {
                    return;
                }
                if suppress_cb.swap(false, Ordering::AcqRel) {
                    return;
                }
                if let Ok(events) = result {
                    let has_json = events.iter().any(|ev| {
                        ev.paths.iter().any(|p| {
                            p.extension().and_then(|e| e.to_str()) == Some("json")
                                && !p
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .is_some_and(|n| n.starts_with('.'))
                        })
                    });
                    if has_json {
                        on_change();
                    }
                }
            })
            .map_err(|e| Error::Io {
                context: "starting byo_sync folder watcher",
                source: std::io::Error::other(e),
            })?;

        debouncer
            .watch(&folder, RecursiveMode::Recursive)
            .map_err(|e| Error::Io {
                context: "watching byo_sync folder",
                source: std::io::Error::other(e),
            })?;

        Ok(Self {
            folder,
            stopped,
            suppress_until_echo_clear: suppress,
            _debouncer: debouncer,
        })
    }

    /// Marks the next debounced batch as our own local write echo so it is ignored.
    pub fn mark_local_write(&self) {
        self.suppress_until_echo_clear
            .store(true, Ordering::Release);
    }

    /// The folder currently being watched.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Stops firing callbacks cleanly before drop.
    pub fn stop(self) {
        self.stopped.store(true, Ordering::Release);
    }
}
