//! Root-state rules, reachability records and persistence of `files.roots`.

use std::sync::Arc;

use flash_index::roots as root_file;
use flash_index::{IndexView, MAX_ROOTS, Reach, RootLook, RootRecord, RootState, VolumeProbe};
use tracing::warn;

use super::super::INDEX_FLAG_UNREACHABLE;
use super::{Indexer, kind_of};

/// Seconds in one 24-hour day.
pub(crate) const SECS_PER_DAY: u64 = 86_400;
/// Days an unreachable root keeps its hidden entries before expiring.
pub const UNREACHABLE_KEEP_DAYS: u32 = 30;
/// A root unreachable this long in a row loses its kept entries: 30 days of wall-clock time.
pub(crate) const EXPIRE_AFTER_SECS: u64 = UNREACHABLE_KEEP_DAYS as u64 * SECS_PER_DAY;

/// The record of `path`, when there is one.
pub(in crate::plugins::files) fn record_of<'r>(
    records: &'r [RootRecord],
    path: &str,
) -> Option<&'r RootRecord> {
    records.iter().find(|r| r.path == path)
}

/// Bit r set for each root id r of `view` (below `MAX_ROOTS`) whose record is UNREACHABLE or
/// EXPIRED.
pub(super) fn mask_of(view: &IndexView, records: &[RootRecord]) -> u64 {
    let limit = u32::try_from(MAX_ROOTS).unwrap_or(u32::MAX);
    let mut mask = 0;
    for root in 0..view.roots().min(limit) {
        let name = view.name(root);
        if records
            .iter()
            .any(|r| r.path == name && r.state.is_unreachable())
        {
            mask |= 1 << root;
        }
    }
    mask
}

/// True when an unreachable stamp is unset (0) or lies ahead of `now` (a clock set back).
pub(super) fn is_stamp_reset(now: u64, since: u64) -> bool {
    since == 0 || since > now
}

/// Normalises an unreachable stamp against `now`: a reset stamp becomes `now`.
pub(super) fn effective_since(now: u64, since: u64) -> u64 {
    if is_stamp_reset(now, since) {
        now
    } else {
        since
    }
}

/// How long ago `since` was; a stamp of 0, or one later than `now` (a clock set back), is now.
pub(super) fn unreachable_for(now: u64, since: u64) -> u64 {
    now - effective_since(now, since)
}

/// The state and stamp an absent look leaves: an EXPIRED root stays so with its stamp, an
/// UNREACHABLE one keeps its stamp, and anything else starts counting now.
pub(super) fn absent_state(prev: Option<&RootRecord>, now: u64) -> (RootState, u64) {
    match prev {
        Some(p) if p.state == RootState::Expired => (RootState::Expired, p.since),
        Some(p) if p.state == RootState::Unreachable => (RootState::Unreachable, p.since),
        _ => (RootState::Unreachable, now),
    }
}

/// The state, stamp and optional anchor for a non-absent root look. `Absent` returns `None`
/// because scan and batch rescan handle expiry on different paths.
pub(super) fn record_for_look(
    reach: Reach,
    path: &str,
    probe: &dyn VolumeProbe,
) -> Option<(RootState, u64, Option<String>)> {
    match reach {
        Reach::Present => Some((
            RootState::Read,
            0,
            Some(probe.anchor_of(path).unwrap_or_default()),
        )),
        Reach::Missing => Some((RootState::Missing, 0, None)),
        Reach::Absent => None,
    }
}

/// True when a root look failed to read the folder (counted as skipped for absent roots).
pub(super) fn is_failed_look(look: RootLook) -> bool {
    matches!(look, RootLook::Gone | RootLook::Unreadable)
}

/// The state, stamp and optional `(old_root_id, new_root_index)` graft pair for an absent root
/// during a full scan.
pub(super) fn absent_record(
    prev: Option<&RootRecord>,
    now: u64,
    current: &IndexView,
    root: &str,
    new_index: usize,
) -> (RootState, u64, Option<(u32, u32)>) {
    let (state, since) = absent_state(prev, now);
    if state == RootState::Expired || unreachable_for(now, since) >= EXPIRE_AFTER_SECS {
        return (RootState::Expired, since, None);
    }
    let graft = (0..current.roots())
        .find(|&r| current.name(r) == root)
        .map(|at| (at, u32::try_from(new_index).unwrap_or(u32::MAX)));
    (RootState::Unreachable, effective_since(now, since), graft)
}

impl Indexer {
    // Hands the records to the root list and the status flag, and notes which are UNREACHABLE.
    pub(super) fn share_records(&mut self) {
        self.unreachable = self
            .records
            .iter()
            .take(MAX_ROOTS)
            .enumerate()
            .filter(|(_, r)| r.state == RootState::Unreachable)
            .fold(0, |word, (i, _)| word | 1 << i);
        let any = self.records.iter().any(|r| r.state.is_unreachable());
        self.files().set_flag(INDEX_FLAG_UNREACHABLE, any);
        self.files().roots.store(Arc::new(self.records.clone()));
    }

    // Writes the roots file. A root no longer in the settings loses its record here. A failure
    // is logged once: the states stay right in RAM, and a restart reads them from the next look.
    pub(super) fn write_roots(&mut self) {
        let settings = self.files().settings.load_full();
        self.records.retain(|r| settings.roots.contains(&r.path));
        if let Err(err) = root_file::write(&self.config.dir, &self.records)
            && !self.logged_failures.has_roots
        {
            self.logged_failures.has_roots = true;
            warn!(target: "flash::core", core_id = self.config.core_id, kind = kind_of(&err), "the index roots file could not be written");
        }
        self.share_records();
    }
}

#[cfg(test)]
mod tests {
    use flash_index::{Reach, RootLook, RootState, VolumeProbe};

    use super::{effective_since, is_stamp_reset, record_for_look};

    struct FixedProbe(&'static str);

    impl VolumeProbe for FixedProbe {
        fn look(&self, _root: &str) -> RootLook {
            RootLook::Folder
        }

        fn anchor_of(&self, _root: &str) -> Option<String> {
            Some(self.0.to_owned())
        }

        fn lexical_anchor(&self, _root: &str) -> Option<String> {
            Some(self.0.to_owned())
        }

        fn is_volume_top(&self, _anchor: &str) -> bool {
            true
        }

        fn is_empty_folder(&self, _root: &str) -> bool {
            false
        }
    }

    #[test]
    fn stamp_reset_and_effective_since_cover_clock_jumps_and_zero() {
        assert!(is_stamp_reset(100, 0));
        assert_eq!(effective_since(100, 0), 100);

        assert!(is_stamp_reset(100, 150));
        assert_eq!(effective_since(100, 150), 100);

        assert!(!is_stamp_reset(100, 100));
        assert_eq!(effective_since(100, 100), 100);

        assert!(!is_stamp_reset(100, 40));
        assert_eq!(effective_since(100, 40), 40);

        // At now == 0 with stamp 0, reset stays true so expire_roots still records the stamp.
        assert!(is_stamp_reset(0, 0));
        assert_eq!(effective_since(0, 0), 0);
    }

    #[test]
    fn record_for_look_maps_present_missing_and_absent() {
        let probe = FixedProbe("/Volumes/Ext");
        assert_eq!(
            record_for_look(Reach::Present, "/Volumes/Ext/docs", &probe),
            Some((RootState::Read, 0, Some("/Volumes/Ext".to_owned())))
        );
        assert_eq!(
            record_for_look(Reach::Missing, "/Volumes/Ext/docs", &probe),
            Some((RootState::Missing, 0, None))
        );
        assert_eq!(
            record_for_look(Reach::Absent, "/Volumes/Ext/docs", &probe),
            None
        );
    }
}
