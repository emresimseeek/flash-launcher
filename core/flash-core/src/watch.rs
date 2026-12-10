//! Live reload of config.toml.
//!
//! The data folder is watched, not the file: editors that save by writing a temp file and renaming
//! it over the original replace the file's identity, and a watch on the old file would go quiet.
//! Events for any other name are ignored. The watch is not recursive and the database lives in
//! `db/`, so commits never wake this thread.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use notify_debouncer_full::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{
    DebounceEventResult, DebouncedEvent, Debouncer, RecommendedCache, new_debouncer,
};
use tracing::{error, warn};

use crate::settings::{CONFIG_FILE, CONFIG_TMP, SettingsService};

/// Quiet time after the last event before a reload: one save is one reload.
pub(crate) const DEBOUNCE: Duration = Duration::from_millis(250);

/// The running watcher; `stop()` joins its threads.
pub(crate) struct ConfigWatcher {
    debouncer: Debouncer<RecommendedWatcher, RecommendedCache>,
    // Event paths that were not config.toml or its temp file: proves the database's writes
    // stay out of this thread. Relaxed: a counter nobody synchronises on.
    #[cfg(test)]
    others: Arc<AtomicU64>,
    #[cfg(test)]
    reloads: Arc<AtomicU64>,
}

impl ConfigWatcher {
    /// Stops the watcher and joins its threads.
    pub(crate) fn stop(self) {
        self.debouncer.stop();
    }

    /// How many event paths so far named something other than the config file.
    #[cfg(test)]
    pub(crate) fn other_paths(&self) -> u64 {
        self.others.load(Ordering::Relaxed)
    }

    /// How many debounced config reloads have finished so far.
    #[cfg(test)]
    pub(crate) fn reloads(&self) -> u64 {
        self.reloads.load(Ordering::Acquire)
    }
}

fn names_config(events: &[DebouncedEvent], #[cfg(test)] counted: &AtomicU64) -> bool {
    let mut touched = false;
    for path in events.iter().flat_map(|event| event.paths.iter()) {
        match path.file_name() {
            Some(n) if n == CONFIG_FILE => touched = true,
            Some(n) if n == CONFIG_TMP => {}
            _ => {
                #[cfg(test)]
                counted.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    touched
}

/// Starts watching `dir` for changes to config.toml. The handler runs on the debouncer's own
/// thread and only re-reads the file and posts notices; it never calls the app.
pub(crate) fn start(
    dir: &Path,
    settings: Arc<SettingsService>,
    core_id: u64,
) -> Result<ConfigWatcher, notify_debouncer_full::notify::Error> {
    #[cfg(test)]
    let others = Arc::new(AtomicU64::new(0));
    #[cfg(test)]
    let counted = Arc::clone(&others);
    #[cfg(test)]
    let reloads = Arc::new(AtomicU64::new(0));
    #[cfg(test)]
    let reloads_counted = Arc::clone(&reloads);
    let mut debouncer = new_debouncer(DEBOUNCE, None, move |result: DebounceEventResult| {
        let events = match result {
            Ok(events) => events,
            Err(errors) => {
                warn!(target: "flash::core", core_id, count = errors.len(), "config watcher reported errors");
                return;
            }
        };
        #[cfg(test)]
        let touched = names_config(&events, &counted);
        #[cfg(not(test))]
        let touched = names_config(&events);
        if !touched {
            return;
        }
        // A panic here would kill the debouncer thread and live reload with it.
        if catch_unwind(AssertUnwindSafe(|| settings.reload())).is_err() {
            error!(target: "flash::core", core_id, "config reload panicked");
        }
        #[cfg(test)]
        reloads_counted.fetch_add(1, Ordering::Release);
    })?;
    debouncer.watch(dir, RecursiveMode::NonRecursive)?;
    Ok(ConfigWatcher {
        debouncer,
        #[cfg(test)]
        others,
        #[cfg(test)]
        reloads,
    })
}
