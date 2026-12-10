//! Binary list-block serializers for `ListKind::Sync` (`FlashSyncRecord`) and
//! `ListKind::SyncConflicts` (`FlashSyncConflictRecord`).

use flash_types::sync::ItemKind;

use super::{SyncConflictEntry, SyncSnapshot};
use crate::error::Error;
use crate::lists::{ListBuilder, ListKind};
use crate::results::AlignedBytes;

/// Bytes in a sync status record (`FlashSyncRecord`, 72 bytes, align 8).
pub const SYNC_RECORD_LEN: usize = 72;

/// Bytes in a sync conflict record (`FlashSyncConflictRecord`, 64 bytes, align 8).
pub const SYNC_CONFLICT_RECORD_LEN: usize = 64;

/// Conflict record flag bit: the current head on the server is a deletion.
pub const SYNC_CONFLICT_FLAG_CURRENT_DELETED: u32 = 1;

/// Maps [`ItemKind`] to its append-only `FlashSyncItemKind` u32 wire code.
#[must_use]
pub const fn item_kind_code(kind: ItemKind) -> u32 {
    match kind {
        ItemKind::Setting => 1,
        ItemKind::PluginSettings => 2,
        ItemKind::Snippet => 3,
        ItemKind::Quicklink => 4,
        ItemKind::Plugin => 5,
        ItemKind::Note => 6,
        ItemKind::Task => 7,
        _ => 0,
    }
}

/// Serializes one [`SyncSnapshot`] into a `ListKind::Sync` block.
pub fn sync_block(snap: &SyncSnapshot) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::Sync, SYNC_RECORD_LEN);
    b.push_bytes(&(snap.state as u32).to_le_bytes());
    b.push_bytes(&(snap.reason as u32).to_le_bytes());
    b.push_bytes(&snap.flags.to_le_bytes());
    b.push_bytes(&snap.host_status.to_le_bytes());
    b.push_bytes(&snap.last_synced_at.to_le_bytes());
    b.push_bytes(&snap.items_used.to_le_bytes());
    b.push_bytes(&snap.items_limit.to_le_bytes());
    b.push_bytes(&snap.bytes_used.to_le_bytes());
    b.push_bytes(&snap.bytes_limit.to_le_bytes());
    b.push_bytes(&snap.conflicts_count.to_le_bytes());
    b.push_bytes(&snap.too_large_count.to_le_bytes());
    b.push_bytes(&snap.held_count.to_le_bytes());
    b.push_bytes(&snap.offered_count.to_le_bytes());
    b.push_bytes(&snap.pending_count.to_le_bytes());
    b.push_bytes(&0_u32.to_le_bytes());
    b.end_record()?;
    b.finish()
}

/// Serializes `entries` into a `ListKind::SyncConflicts` block.
pub fn sync_conflicts_block(entries: &[SyncConflictEntry]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::SyncConflicts, SYNC_CONFLICT_RECORD_LEN);
    for e in entries {
        b.push_bytes(&e.id.to_le_bytes());
        b.push_bytes(&e.changed_at.to_le_bytes());
        b.push_bytes(&e.lost_at.to_le_bytes());
        b.push_bytes(&e.kept_until.to_le_bytes());
        b.push_bytes(&item_kind_code(e.kind).to_le_bytes());
        let flags = if e.current_deleted {
            SYNC_CONFLICT_FLAG_CURRENT_DELETED
        } else {
            0
        };
        b.push_bytes(&flags.to_le_bytes());
        b.text(&e.item_key)?;
        b.text(&e.title)?;
        b.text(&e.preview)?;
        b.end_record()?;
    }
    b.finish()
}
