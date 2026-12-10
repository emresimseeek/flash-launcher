//! The slow phase: older clips and words past a mirror key, from the contentless FTS5 index.

#[cfg(test)]
use std::sync::atomic::Ordering;

use flash_search::{Hit, NO_KEY, Query, Sink, Tier};
use tracing::warn;

use super::DISK_SLOT;
use super::mirror::ClipView;
use crate::abi::PluginId;
use crate::fts::build_query;

/// Rows between two cancel checks while matches stream in: keeps SQLite streaming tight while
/// staying responsive to superseded queries.
pub(super) const CHECK_EVERY_ROWS: u64 = 256;

/// The slow phase of one query on the view the fast phase used.
pub(crate) fn search<'v>(view: &'v ClipView, q: &Query<'_>, out: &mut Sink<'v>, clip_kinds: u32) {
    if q.folded.is_empty() {
        return;
    }
    let disk = view.disk();
    let mut guard = disk.lock();
    let state = &mut *guard;
    if !build_query(q.folded, &mut state.query) {
        return;
    }
    // Every unpinned FTS hit is Substring, so a sink full of better rows makes the phase pointless
    // unless a pinned clip whose text runs past its 4 KB key could still arrive at Tier::Pinned.
    if !out.accepts(Tier::Substring) && !view.has_fts_only_pin(clip_kinds) {
        #[cfg(test)]
        disk.skipped_phases.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let Some(reader) = state.reader.as_ref() else {
        return;
    };
    let mut rows = 0_u64;
    let mut too_large = 0_u64;
    let result = reader.clip_fts_each(&state.query, clip_kinds, |id, last_used_at, hash| {
        rows += 1;
        #[cfg(test)]
        disk.on_row(rows);
        if rows.is_multiple_of(CHECK_EVERY_ROWS) && out.cancelled() {
            return false;
        }
        let Ok(hash) = <[u8; 32]>::try_from(hash) else {
            return true;
        };
        if view.push_fts_hit(&hash, out) {
            return true;
        }
        let Some(slot) = u32::try_from(id).ok().filter(|&id| id < DISK_SLOT) else {
            too_large += 1;
            return true;
        };
        #[expect(
            clippy::cast_precision_loss,
            reason = "Unix ms stay below 2^53, so the f64 is exact"
        )]
        let frecency = last_used_at as f64;
        out.push(Hit {
            tier: Tier::Substring,
            score: 0,
            title_len: 0,
            key: "",
            plugin: PluginId::CLIPBOARD,
            slot: DISK_SLOT | slot,
            key_index: NO_KEY,
            pick: f64::NEG_INFINITY,
            frecency,
            exactness: 0,
        });
        true
    });
    #[cfg(test)]
    disk.rows_streamed.fetch_add(
        usize::try_from(rows).unwrap_or(usize::MAX),
        Ordering::Relaxed,
    );
    if too_large > 0 {
        warn!(target: "flash::core", skipped = too_large, "clipboard rows with ids past 2^31 skipped");
    }
    drop(guard);
    if let Err(err) = result {
        disk.report(&err);
    }
}
