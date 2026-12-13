//! Zero-cloud Bring-Your-Own-Folder sync (iCloud Drive, Dropbox, Syncthing, Nextcloud, Git).
//!
//! Pure Rust (`#![forbid(unsafe_code)]`), writing atomic per-item JSON envelopes under a user-chosen
//! folder with deterministic Last-Write-Wins merging, conflict copy preservation, and optional
//! `notify-debouncer-full` watching with echo suppression.

pub mod envelope;
pub mod merge;
#[cfg(test)]
mod tests;
pub mod watcher;

pub use envelope::{
    BYO_SYNC_FORMAT, BYO_SYNC_VERSION, ByoConflictRecord, ByoDataset, ByoItemEnvelope,
    ByoLocalState, ByoManifest, ByoQuicklinkItem, ByoSnippetItem, validate_sync_folder,
};
pub use merge::{ByoSyncOutcome, list_conflicts, resolve_conflict, sync_folder_once};
pub use watcher::ByoFolderWatcher;
