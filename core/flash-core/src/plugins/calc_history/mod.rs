//! Calculator history plugin: records copied/pasted calculation results and lists them in
//! `Scope::Calculator`, newest first.
//!
//! Nothing here logs expressions, answers, hashes, or item keys; log lines carry counts only.

mod mirror;
mod rows;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use flash_store::{CalcHistoryPut, WriteOp};

use crate::abi::{Pick, PluginId, Scope};
use crate::action::Action;
use crate::clock::{CoreClock, UseClock};
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Speed};
use crate::plugins::calculator::is_number_copy;
use crate::row_actions::{ActionsOut, RowPlace, Shortcut, shortcuts_of};
use crate::sync::lock;
use crate::writer::WriterHandle;

pub use self::mirror::CalcHistoryView;
use self::mirror::{CalcHistoryEntry, MirrorState};
use self::rows::{ACTIONS, parse_item_key};

/// Maximum calculator history entries retained on disk and in the RAM mirror.
pub const MAX_HISTORY_ENTRIES: usize = 1000;
/// Longest trimmed expression saved to history; longer queries are not stored.
pub const MAX_HISTORY_EXPRESSION_BYTES: usize = 1024;
/// Maximum rows emitted for one query in the Calculator History scope (matches the sink cap).
pub const HISTORY_SCOPE_ROWS: usize = 50;
/// Activations buffered in RAM before the first scope load. When full, the oldest pending entry
/// leaves because its queued write has long committed unless its batch was Busy-dropped.
pub const PENDING_HISTORY_SLOTS: usize = 8;

struct Attached {
    writer: WriterHandle,
    stamps: UseClock,
}

/// The calculator history plugin (`Scope::Calculator`).
pub struct CalcHistoryPlugin {
    enabled: bool,
    // Controlled by `[calculator] history`; defaults to `true`.
    record_enabled: AtomicBool,
    clock: Arc<CoreClock>,
    mirror: Arc<MirrorState>,
    attached: OnceLock<Attached>,
}

impl CalcHistoryPlugin {
    /// Creates an unattached calculator history plugin.
    #[must_use]
    pub fn new(enabled: bool, clock: Arc<CoreClock>, core_id: u64) -> Self {
        Self {
            enabled,
            record_enabled: AtomicBool::new(true),
            clock,
            mirror: Arc::new(MirrorState::new(core_id)),
            attached: OnceLock::new(),
        }
    }

    /// Attaches the writer handle and lazy database directory before `Core::new` returns.
    pub(crate) fn attach(&self, writer: WriterHandle, db_dir: PathBuf) {
        self.mirror.attach_reader(db_dir);
        let _ = self.attached.set(Attached {
            writer,
            stamps: UseClock::new(Arc::clone(&self.clock), i64::MIN),
        });
    }

    /// Closes the read-only connection before the writer stops so the WAL checkpoints cleanly.
    pub(crate) fn detach_reader(&self) {
        self.mirror.detach_reader();
    }

    #[cfg(test)]
    pub(crate) fn is_reader_open(&self) -> bool {
        self.mirror.is_reader_open()
    }

    /// Updates whether `[calculator] history` allows recording new activations.
    pub(crate) fn set_recording(&self, on: bool) {
        self.record_enabled.store(on, Ordering::Release);
    }

    /// Records one activated calculation (Primary copy or Alternate paste).
    /// Non-blocking: updates the RAM mirror or pending list and queues one writer op.
    pub(crate) fn record(&self, expression: &str, answer: &str) {
        if !self.enabled || !self.record_enabled.load(Ordering::Acquire) {
            return;
        }
        let expr = expression.trim();
        if expr.is_empty() || answer.is_empty() || expr.len() > MAX_HISTORY_EXPRESSION_BYTES {
            return;
        }
        let Some(att) = self.attached.get() else {
            return;
        };
        let hash = *blake3::hash(expr.as_bytes()).as_bytes();
        let used_at = att.stamps.next();
        let entry = CalcHistoryEntry::new(hash, expr.to_owned(), answer.to_owned(), used_at);
        // Hold mirror lock across both the RAM update and writer enqueue so any entry visible in
        // RAM is already in the writer's FIFO queue ahead of any subsequent delete or clear.
        let mut state = lock(&self.mirror.lock);
        self.mirror.record_ram(entry, &mut state);
        att.writer.send(WriteOp::CalcHistoryPut(CalcHistoryPut {
            hash,
            expression: expr.to_owned(),
            answer: answer.to_owned(),
            used_at,
            max_entries: MAX_HISTORY_ENTRIES,
        }));
    }

    /// Deletes the entry named by `item_key` (`calc_history:history:<64-char hex>`), committing
    /// synchronously before updating RAM.
    pub(crate) fn delete(&self, item_key: &str) -> Result<(), Error> {
        let hash = parse_item_key(item_key)?;
        let att = self.attached.get().ok_or_else(|| Error::Internal {
            message: "calculator history plugin was used before it was attached".to_owned(),
        })?;
        // Hold mirror lock across the synchronous commit; the writer never takes this lock.
        let mut state = lock(&self.mirror.lock);
        let removed_disk = att.writer.delete_calc_history(hash)?;
        let removed_ram = self.mirror.remove_ram(&hash, &mut state);
        if removed_disk || removed_ram {
            Ok(())
        } else {
            Err(Error::NotFound {
                what: "calc_history",
            })
        }
    }

    /// Deletes every entry on disk and in RAM, returning how many rows were removed.
    pub(crate) fn clear(&self) -> Result<u64, Error> {
        let att = self.attached.get().ok_or_else(|| Error::Internal {
            message: "calculator history plugin was used before it was attached".to_owned(),
        })?;
        let mut state = lock(&self.mirror.lock);
        let removed_disk = att.writer.clear_calc_history()?;
        let removed_ram = self.mirror.clear_ram(&mut state);
        Ok(removed_disk.max(removed_ram))
    }

    /// Current entry count in the loaded mirror (or pending list if not loaded), for tests.
    #[cfg(test)]
    pub(crate) fn test_ram_counts(&self) -> (bool, usize, usize) {
        let state = lock(&self.mirror.lock);
        let loaded = self.mirror.loaded.load_full().map_or(0, |v| v.len());
        (state.is_loaded, loaded, state.pending.len())
    }
}

impl Plugin for CalcHistoryPlugin {
    fn id(&self) -> u16 {
        PluginId::CALC_HISTORY
    }

    fn name(&self) -> &'static str {
        "calc_history"
    }

    fn speed(&self) -> Speed {
        Speed::FastThenSlow
    }

    fn slow_on_browse(&self) -> bool {
        self.mirror.loaded.load().is_none()
    }

    fn scope(&self) -> Scope {
        Scope::Calculator
    }

    fn row_cap(&self, scope: Scope) -> Option<usize> {
        (scope == Scope::Calculator).then_some(HISTORY_SCOPE_ROWS)
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(CalcHistoryView::new(
            Arc::clone(&self.mirror),
            Arc::clone(&self.clock),
        ))
    }

    fn row_actions(&self, _stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        out.extend(ACTIONS);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(ACTIONS, out);
    }

    fn activate(&self, _stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if pick == Pick::PlainText {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let (answer, expr) = arg.split_once('\n').unwrap_or((arg, ""));
        if answer.is_empty() {
            return Err(Error::NotFound {
                what: "calc_history",
            });
        }
        if !expr.is_empty() {
            self.record(expr, answer);
        }
        Ok(if pick == Pick::Alternate {
            if is_number_copy(answer) {
                Action::PasteCalcResult(answer.to_owned())
            } else {
                Action::PasteText(answer.to_owned())
            }
        } else {
            Action::CopyText(answer.to_owned())
        })
    }

    fn learns(&self) -> bool {
        false
    }
}
