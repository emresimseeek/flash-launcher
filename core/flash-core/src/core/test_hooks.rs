//! Test hooks on `Core`: both the public bridge hooks and the crate-internal `#[cfg(test)]` hooks.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::thread;

use tracing::{error, info};

use super::{Core, Event, EventSink};
use crate::error::Error;
use crate::results::{AlignedBytes, BlockBuilder, dummy_block};
use crate::sync::lock;

fn fire_test_block(sink: Option<EventSink>, core_id: u64) {
    let run = catch_unwind(AssertUnwindSafe(|| {
        match dummy_block(&mut BlockBuilder::new()) {
            Ok(block) => {
                if let Some(sink) = sink {
                    sink(Event::Results(block));
                }
            }
            Err(err) => {
                error!(target: "flash::core", core_id, error = %err, "building the test block failed");
            }
        }
    }));
    if run.is_err() {
        error!(target: "flash::core", core_id, "the event callback panicked");
    }
}

impl Core {
    /// Unstable test hook: `now_ms > 0` fixes the clock there, 0 returns to the
    /// system clock, below 0 is [`Error::InvalidArgument`].
    pub fn test_set_clock(&self, now_ms: i64) -> Result<(), Error> {
        if now_ms < 0 {
            return Err(Error::InvalidArgument { what: "now_ms" });
        }
        self.clock.set_fake(now_ms);
        Ok(())
    }

    /// Builds the fixed test block.
    pub fn test_dummy_block(&self) -> Result<AlignedBytes, Error> {
        dummy_block(&mut BlockBuilder::new())
    }

    /// Sends the test block to the event sink from a new core thread and returns at once.
    ///
    /// Refused with [`Error::ShuttingDown`] once [`Core::shutdown`] has started.
    pub fn test_fire_event(&self) -> Result<(), Error> {
        let mut workers = lock(&self.workers);
        if workers.is_closing {
            return Err(Error::ShuttingDown);
        }
        info!(target: "flash::core", core_id = self.id, "test event fired");
        let sink = self.events.clone();
        let core_id = self.id;
        let handle = thread::Builder::new()
            .name("flash-test-event".to_owned())
            .spawn(move || fire_test_block(sink, core_id))
            .map_err(|source| Error::Io {
                context: "starting the test event thread",
                source,
            })?;
        // Finished threads are reaped here so a long-lived core does not collect handles forever.
        workers.handles.retain(|w| !w.is_finished());
        workers.handles.push(handle);
        Ok(())
    }
}

#[cfg(test)]
pub(crate) use cfg_test_hooks::HeldLock;

#[cfg(test)]
mod cfg_test_hooks {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    use super::super::start::Builtins;
    use super::super::{Core, CoreConfig};
    use crate::clock::days;
    use crate::error::Error;
    use crate::notice::Notice;
    use crate::plugin::Plugin;
    use crate::plugins::clipboard::ClipboardPlugin;
    use crate::plugins::files::FilesPlugin;
    use crate::search::LastBlock;
    use crate::sync::lock;
    use crate::watch::ConfigWatcher;
    use crate::writer;

    /// The locks [`Core::test_while_locked`] can hold.
    #[derive(Debug, Clone, Copy)]
    pub(crate) enum HeldLock {
        SettingsFile,
        QuicklinksWrite,
        SnippetsWrite,
        Clipboard,
        Ranking,
        WriterHandle,
        SearchSlot,
        Workers,
    }

    impl Core {
        /// A core with the given plugins instead of the built-ins, for tests.
        pub(crate) fn with_plugins(
            config: CoreConfig,
            plugins: Vec<Arc<dyn Plugin>>,
        ) -> Result<Core, Error> {
            Self::with_registry(config, plugins, Builtins::default())
        }

        /// Whether shutdown has signalled stop.
        pub(crate) fn test_indexer(&self) -> Option<crate::plugins::files::IndexerHandle> {
            lock(&self.indexer).as_ref().map(|(h, _)| h.clone())
        }

        /// How many dangling recounts ran, for the file-batch trigger's `targets_files` check.
        pub(crate) fn test_dangling_recounts(&self) -> usize {
            self.dangling.recounts.load(Ordering::Relaxed)
        }

        /// The files plugin of a `Core::new` core.
        pub(crate) fn test_files(&self) -> Option<Arc<FilesPlugin>> {
            self.files.clone()
        }

        /// Runs `f` while one of the locks the key path must never take is held.
        pub(crate) fn test_while_locked(&self, which: HeldLock, f: impl FnOnce()) {
            match which {
                HeldLock::SettingsFile => self.settings.test_while_locked(f),
                HeldLock::QuicklinksWrite => {
                    if let Some(q) = &self.quicklinks {
                        q.ids.while_locked(f);
                    }
                }
                HeldLock::SnippetsWrite => {
                    if let Some(s) = &self.snippets {
                        s.ids.while_locked(f);
                    }
                }
                HeldLock::Clipboard => {
                    if let Some(c) = &self.clipboard {
                        c.test_while_locked(f);
                    }
                }
                HeldLock::Ranking => self.ranking.test_while_locked(f),
                HeldLock::WriterHandle => {
                    let _held = lock(&self.writer);
                    f();
                }
                HeldLock::SearchSlot => self.search.test_while_locked(f),
                HeldLock::Workers => {
                    let _held = lock(&self.workers);
                    f();
                }
            }
        }

        /// The clipboard plugin of a `Core::new` core.
        pub(crate) fn test_clipboard(&self) -> Option<Arc<ClipboardPlugin>> {
            self.clipboard.clone()
        }

        // Lets a test callback wait until shutdown has really started instead of guessing with sleeps.
        pub(in crate::core) fn is_workers_closing(&self) -> bool {
            lock(&self.workers).is_closing
        }

        /// The writer's counters and slowdown knob.
        pub(crate) fn writer_stats(&self) -> Option<Arc<writer::WriterStats>> {
            lock(&self.writer)
                .as_ref()
                .map(|(w, _)| Arc::clone(&w.stats))
        }

        /// A clone of the writer's sending side, as `commit` takes one.
        pub(crate) fn test_writer(&self) -> Option<writer::WriterHandle> {
            lock(&self.writer).as_ref().map(|(w, _)| w.clone())
        }

        /// The current ranking mirror.
        pub(crate) fn ranking_snapshot(&self) -> Arc<crate::ranking::RankSnapshot> {
            self.ranking.snapshot()
        }

        /// One use of `item_key` now, as a hotkey launch records it.
        pub(crate) fn test_use(&self, item_key: &str) {
            self.ranking
                .record_use(item_key, days(self.clock.now_ms()), |ops| {
                    self.send_writes(ops);
                });
        }

        /// Takes an empty-window query number without building a block.
        pub(crate) fn test_begin_home(&self) -> u64 {
            self.search.begin_home().unwrap_or(0)
        }

        /// Numbers and keeps a home block built by hand, as `home` does.
        pub(crate) fn test_keep_home(&self, block: &mut [u8], last: &mut LastBlock) -> u64 {
            self.search.keep_home(block, last)
        }

        /// The effective settings.
        pub(crate) fn test_settings_snapshot(&self) -> Arc<crate::settings::SettingsSnapshot> {
            self.settings.snapshot()
        }

        /// The plugin registry.
        pub(crate) fn test_plugins(&self) -> Arc<[Arc<dyn Plugin>]> {
            Arc::clone(&self.plugins)
        }

        /// Pauses every search delivery right before its keep (see `Shared::test_pause_delivery`).
        pub(crate) fn test_pause_delivery(&self, pause: Option<Arc<dyn Fn() + Send + Sync>>) {
            self.search.test_pause_delivery(pause);
        }

        /// Queues one raw write, as `activate` does.
        pub(crate) fn test_write(&self, op: flash_store::WriteOp) {
            self.send_writes([op]);
        }

        /// Queues a notice, as the writer and the watcher do.
        pub(crate) fn test_post(&self, notice: Notice) {
            self.search.post(notice);
        }

        /// The watcher's count of event paths that were not the config file.
        pub(crate) fn watcher_other_paths(&self) -> Option<u64> {
            lock(&self.watcher).as_ref().map(ConfigWatcher::other_paths)
        }

        /// The watcher's count of finished debounced config reloads.
        pub(crate) fn watcher_reloads(&self) -> Option<u64> {
            lock(&self.watcher).as_ref().map(ConfigWatcher::reloads)
        }

        /// Whether a submitted query is still queued in the search slot.
        pub(crate) fn has_pending_query(&self) -> bool {
            self.search.has_pending_query()
        }

        /// Triggers a config.toml reload synchronously, as the file watcher does.
        pub(crate) fn reload_settings(&self) {
            self.settings.reload();
        }
    }
}
