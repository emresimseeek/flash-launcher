//! One-time database seeding for default web-search quicklinks.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::thread;

use tracing::{error, info, warn};

use super::Core;
use crate::error::Error;
use crate::notice::Notice;
use crate::settings::{SettingsSnapshot, fallback_lists, home_lists, root_lists};
use crate::shortcuts::ShortcutsSnapshot;
use crate::sync::lock;
use crate::writer::WriterHandle;

/// The seed set the web-search quicklinks belong to, marked once per database.
pub(super) const WEB_SEARCHES: &str = "web_searches";

/// The quicklinks a core with `seed_web_searches` adds once per database.
const SEEDED_WEB_SEARCHES: [(&str, &str); 2] = [
    ("Google Search", "https://www.google.com/search?q={query}"),
    ("DuckDuckGo Search", "https://duckduckgo.com/?q={query}"),
];

/// Every item key something outside flash.db names: aliases and hotkeys, the empty window's pins
/// and hidden suggestions, and the fallback lists. They outlive the database, so a new quicklink
/// or snippet id stays above all of them and an id one of them holds never comes back as another
/// item.
pub(crate) fn named_item_keys<'a>(
    shortcuts: &'a ShortcutsSnapshot,
    settings: &'a SettingsSnapshot,
) -> impl Iterator<Item = &'a str> {
    let (pins, hidden) = home_lists(settings);
    let (order, unshown) = fallback_lists(settings);
    let (_, _, disabled) = root_lists(settings);
    shortcuts
        .item_keys()
        .chain(pins)
        .chain(hidden)
        .chain(order)
        .chain(unshown)
        .chain(disabled)
}

impl Core {
    // The seed commits synchronously like a user's add, which must not hold up the caller of
    // `Core::new` (the app's main thread at launch), so it runs on a short-lived worker.
    pub(super) fn start_seed(&self, writer: WriterHandle) -> Result<(), Error> {
        let Some(quicklinks) = self.quicklinks.clone() else {
            return Ok(());
        };
        let mut workers = lock(&self.workers);
        let shortcuts = Arc::clone(&self.shortcuts);
        let settings = Arc::clone(&self.settings);
        let search = Arc::clone(&self.search);
        let dangling = Arc::clone(&self.dangling);
        let core_id = self.id;
        let handle = thread::Builder::new()
            .name("flash-seed".to_owned())
            .spawn(move || {
                let run = catch_unwind(AssertUnwindSafe(|| {
                    let shortcuts = shortcuts.snapshot();
                    let settings = settings.snapshot();
                    let named = named_item_keys(&shortcuts, &settings);
                    match quicklinks.seed(WEB_SEARCHES, &SEEDED_WEB_SEARCHES, named, |ops| {
                        writer.commit(ops)
                    }) {
                        Ok(added) => {
                            info!(target: "flash::core", core_id, added, "web searches seeded");
                            if added > 0 {
                                search.mark_stale();
                                dangling.recount();
                            }
                        }
                        // Not marked, so the next start tries again.
                        Err(err) => {
                            warn!(target: "flash::core", core_id, kind = ?err.kind(), "seeding the web searches failed");
                            search.post(Notice::Error(err));
                        }
                    }
                }));
                if run.is_err() {
                    error!(target: "flash::core", core_id, "the seed worker panicked");
                }
            })
            .map_err(|source| Error::Io {
                context: "starting the seed thread",
                source,
            })?;
        workers.handles.push(handle);
        Ok(())
    }
}
