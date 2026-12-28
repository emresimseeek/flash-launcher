//! Clipboard history.
//!
//! A copy enters through [`ClipboardPlugin::capture`]: it is validated, hashed (blake3 over a
//! kind tag and the primary content), folded and put into the RAM mirror at once, and the
//! row is queued for the writer thread, so the call never waits for the disk. The mirror holds
//! the newest 2000 clips with a 4 KB folded key each; typing searches it by plain substring
//! (every word must occur), with a fuzzy fallback over each key's first 256 bytes when nothing
//! matches. The slow phase then asks the contentless FTS5 index for older clips and words past
//! 4 KB. Clips answer only in their own scope and are ordered by tier, then last use.
//!
//! Nothing here logs clip text, previews, hashes, source apps, paths or queries.

mod capture;
mod crypto;
mod disk;
mod files;
mod fts;
mod image_text;
mod intelligence;
mod mirror;
mod plugin_snapshot;
pub mod tools;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::Duration;

use arc_swap::ArcSwap;
use flash_store::{ClipRow, ReaderConn, RemovedClip, SetClipPinned, WriteOp};
use tracing::info;

pub use flash_store::ClipClear;
pub(crate) use mirror::age_of;

use crate::abi::{Pick, PluginId, Scope, SettingKind};
use crate::action::Action;
use crate::clock::{CoreClock, UseClock};
use crate::cloud::HostServices;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Speed};
use crate::row_actions::{ActionsOut, RowPlace, Shortcut, shortcuts_of, shortcuts_of_actions};
use crate::search::Shared;
use crate::settings::{
    CLIPBOARD_HISTORY_SCHEMA, Schema, SettingDescriptor, SyncRule, Table, Value,
};
use crate::writer::{self, ClipRemoveJob, Queued, WriterHandle};

use self::capture::Checked;
pub(crate) use self::crypto::{ClipCipher, migrate_rows, migrate_side_files};
use self::disk::ClipDisk;
pub(crate) use self::files::{
    SideFile, delete as delete_side_file, image_path, rich_path, side_paths,
    sweep as sweep_side_files, write as write_side_file,
};
use self::intelligence::{ClipHistorySettings, FilteredClipView, retention_cutoff_ms};
pub use self::mirror::ClipView;
pub(crate) use self::tools::{
    ACTIONS, COPY_IMAGE_TEXT, ClipSettings, PASTE_PLAIN, PIN_CLIP, PasteSequence, RENAME_CLIP,
    UNPIN_CLIP, check_paste_sequence_timeout, push_clip_tool_actions, side_files_of,
};
pub use self::tools::{
    ClipKind, ClipRecentWindow, ClipboardFeatures, DEFAULT_PASTE_SEQUENCE_TIMEOUT_S,
    EDIT_TEXT_MAX_BYTES, MAX_CLIP_TITLE_BYTES, MAX_RECENT_WINDOW_MS, MIN_RECENT_WINDOW_MS,
    PASTE_SEQUENCE_MAX, RECENT_WINDOWS,
};
#[cfg(test)]
pub(crate) use self::tools::{MAC_PASTE_PLAIN, WINDOWS_PASTE_PLAIN, clip_actions};

/// Most clips the RAM mirror holds, and the default of the test cap: covers recent history in RAM
/// while bounding start-up and search cost.
pub const MIRROR_CAP: usize = 2000;
/// Most pinned clips allowed at once: matches one full 50-row result block so every pin fits in
/// the first block of a clipboard query.
pub const MAX_PINNED_CLIPS: usize = 50;
/// Most folded key bytes the mirror holds over all items: caps RAM used by long text clips.
pub const MIRROR_KEY_BYTES: usize = 8 * 1024 * 1024;
/// Characters of a clip's text its RAM key is folded from: keeps key building bounded per copy.
pub const KEY_CHARS: usize = 4096;
/// Most bytes of one RAM key: prevents a single multi-byte clip from hogging the mirror budget.
pub const KEY_BYTES: usize = 4096;
/// Bytes of each key the fuzzy fallback sees: a long clip's head is enough to find it by fuzzy
/// text without triggering greedy per-item allocations.
pub const FALLBACK_HEAD_BYTES: usize = 256;
/// Marks a slot that names a disk row id instead of a mirror item.
pub const DISK_SLOT: u32 = 0x8000_0000;
/// Longest text that is kept, in bytes: avoids storing giant pasted dumps in SQLite.
pub const MAX_TEXT_BYTES: usize = 10 * 1024 * 1024;
/// Longest PNG that is kept, in bytes: caps disk space for single screenshots or images.
pub const MAX_PNG_BYTES: usize = 50 * 1024 * 1024;
/// Longest rich format (HTML, RTF) that is kept, in bytes; a longer one is dropped alone.
pub const MAX_RICH_BYTES: usize = 10 * 1024 * 1024;
/// Most paths in one files clip: prevents oversized directory copies from stalling capture.
pub const MAX_PATHS: usize = 4096;
/// Longest path, source app id or ignored-app entry, in bytes: matches standard path limits.
pub const MAX_ID_BYTES: usize = 4096;
/// The side-file code of the image file; not a bit of `formats`, which every image clip has
/// implicitly.
pub const FORMAT_PNG: u8 = 0;
/// Format bit of an HTML side file.
pub const FORMAT_HTML: u8 = 1;
/// Format bit of an RTF side file.
pub const FORMAT_RTF: u8 = 2;

/// How long `clip_get` waits for a queued clip to reach the disk: long enough for a slow commit,
/// short enough not to hang the UI.
const GET_FLUSH: Duration = Duration::from_secs(5);
const IGNORED_APPS_KEY: &str = "ignored_apps";
const PASTE_SEQUENCE_TIMEOUT_KEY: &str = "paste_sequence_timeout_s";

/// One copy as the app saw it. Every byte is lent for the call only.
#[derive(Debug, Clone, Copy)]
pub struct ClipItem<'a> {
    /// What it is.
    pub kind: ClipKind,
    /// Plain text, for the text kind only.
    pub text: &'a str,
    /// HTML, text kind only; empty when absent.
    pub html: &'a [u8],
    /// RTF, text kind only; empty when absent.
    pub rtf: &'a [u8],
    /// PNG bytes, image kind only.
    pub png: &'a [u8],
    /// File paths, files kind only.
    pub paths: &'a [&'a str],
    /// Stable id of the app it came from; empty when unknown.
    pub source_app: &'a str,
}

/// One clip as `clip_get` returns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clip {
    /// The 64-char lowercase hex id.
    pub hex: String,
    /// What it holds.
    pub kind: ClipKind,
    /// Bit 0 HTML, bit 1 RTF.
    pub formats: u8,
    /// First copied, Unix ms.
    pub copied_at: i64,
    /// Last copied or pasted, Unix ms.
    pub last_used_at: i64,
    /// Plain text; for files the paths joined by `\n`; empty for images.
    pub text: String,
    /// Stable id of the app it came from; empty when unknown.
    pub source_app: String,
    /// Absolute path of the PNG, for an image whose file exists.
    pub image_path: Option<PathBuf>,
    /// Absolute path of the HTML side file, when the clip has one and it exists.
    pub html_path: Option<PathBuf>,
    /// Absolute path of the RTF side file, when the clip has one and it exists.
    pub rtf_path: Option<PathBuf>,
}

/// `[clipboard]`.
pub static CLIPBOARD_SCHEMA: Schema = Schema {
    section: "clipboard",
    settings: &[
        SettingDescriptor {
            key: IGNORED_APPS_KEY,
            kind: SettingKind::StringList,
            #[cfg(target_os = "linux")]
            default: "[\"org.keepassxc.KeePassXC\", \"Bitwarden\", \"com.bitwarden.desktop\", \"1Password\"]",
            #[cfg(not(target_os = "linux"))]
            // Passwords and Keychain Access show secrets; their bundle ids were read from the apps'
            // own Info.plist. On Windows they match nothing.
            default: "[\"com.apple.Passwords\", \"com.apple.keychainaccess\"]",
            doc: "Apps whose copies never enter clipboard history, by bundle id, AUMID, or window class.",
            check: Some(check_ignored_apps),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: PASTE_SEQUENCE_TIMEOUT_KEY,
            kind: SettingKind::Integer,
            default: "60",
            doc: "Seconds after the last Paste Sequentially run before the sequence resets to the newest clip (30, 60, or 180).",
            check: Some(check_paste_sequence_timeout),
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

fn check_ignored_apps(value: &Value) -> Result<(), &'static str> {
    let ok = value.as_array().into_iter().flatten().all(|v| {
        v.as_str()
            .is_some_and(|s| !s.is_empty() && s.len() <= MAX_ID_BYTES)
    });
    if ok {
        Ok(())
    } else {
        Err("an app id is empty or longer than 4096 bytes")
    }
}

/// What the core hands the plugin once the store and the writer exist.
pub(crate) struct ClipAttach {
    /// The newest clips, loaded with the other start-up rows.
    pub(crate) rows: Vec<ClipRow>,
    /// The largest `last_used_at` on disk, unreadable rows included.
    pub(crate) newest_use: Option<i64>,
    /// The search thread's own reader.
    pub(crate) search_reader: ReaderConn,
    /// The reader for app-thread calls.
    pub(crate) app_reader: ReaderConn,
    pub(crate) writer: WriterHandle,
    pub(crate) clock: Arc<CoreClock>,
    pub(crate) shared: Arc<Shared>,
    pub(crate) data_dir: PathBuf,
    /// The effective `[clipboard]` section at start-up.
    pub(crate) settings: Option<Table>,
    /// The effective `[clipboard_history]` section at start-up.
    pub(crate) history_settings: Option<Table>,
    /// Optional OS keychain host callbacks for at-rest clipboard encryption.
    pub(crate) host_services: Option<Arc<dyn HostServices>>,
}

static EPHEMERAL_SEQ: AtomicU64 = AtomicU64::new(0);

pub(super) struct Attached {
    pub(super) writer: WriterHandle,
    // The only source of `last_used_at`, so RAM and disk always get the same stamp.
    stamps: UseClock,
    pub(super) clock: Arc<CoreClock>,
    pub(super) shared: Arc<Shared>,
    pub(super) data_dir: PathBuf,
    pub(super) host_services: Option<Arc<dyn HostServices>>,
    pub(super) ephemeral_dir: PathBuf,
}

/// The clipboard history plugin.
pub struct ClipboardPlugin {
    // Readers load lock-free; every change builds a new view and swaps it in.
    pub(super) current: ArcSwap<ClipView>,
    // Guards mirror changes only; never held across disk waits, except by delete and clear
    // across their commit.
    pub(super) lock: Mutex<()>,
    disk: Arc<ClipDisk>,
    app_reader: Mutex<Option<ReaderConn>>,
    settings: ArcSwap<ClipSettings>,
    pub(super) history_settings: ArcSwap<ClipHistorySettings>,
    pub(super) cipher: ArcSwap<Option<Arc<ClipCipher>>>,
    pub(super) last_auto_prune_ms: AtomicI64,
    pub(super) attached: OnceLock<Attached>,
    cap: AtomicUsize,
    // Bumped under the lock by every committed delete or clear, so an activation can tell that
    // its unlocked read went stale.
    removals: AtomicU64,
    features: ClipboardFeatures,
    image_text_enabled: AtomicBool,
    sequence: Mutex<PasteSequence>,
    paste_stack: OnceLock<Arc<crate::plugins::paste_stack::PasteStackState>>,
    // Runs once between an activation's unlocked read and its lock, so a test can land a removal
    // or an eviction in that window.
    #[cfg(test)]
    pub(crate) activation_hook: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Drop for ClipboardPlugin {
    fn drop(&mut self) {
        if let Some(att) = self.attached.get() {
            let _ = std::fs::remove_dir_all(&att.ephemeral_dir);
        }
    }
}

impl Default for ClipboardPlugin {
    fn default() -> Self {
        Self::new()
    }
}

pub use capture::hash_of as content_hash;

/// Hex length of a 32-byte blake3 clip id (two lowercase hex digits per byte).
const HEX_ID_LEN: usize = 64;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    crate::sync::lock(m)
}

fn not_attached() -> Error {
    Error::Internal {
        message: "the clipboard plugin was used before it was attached".to_owned(),
    }
}

/// The 64-char lowercase hex of a hash.
#[must_use]
pub fn hex(hash: &[u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(HEX_ID_LEN);
    for byte in hash {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

/// The hash behind a 64-char lowercase hex id; anything else is `None`.
pub(crate) fn parse_hex(text: &str) -> Option<[u8; 32]> {
    let digit = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    };
    let bytes = text.as_bytes();
    if bytes.len() != HEX_ID_LEN {
        return None;
    }
    let mut out = [0_u8; 32];
    for (slot, [high, low]) in out.iter_mut().zip(bytes.as_chunks::<2>().0) {
        *slot = digit(*high)? << 4 | digit(*low)?;
    }
    Some(out)
}

fn invalid_id() -> Error {
    Error::InvalidArgument { what: "clip id" }
}

impl ClipboardPlugin {
    /// Runs `f` while this lock is held, for the key-path independence test.
    #[cfg(test)]
    pub(crate) fn test_while_locked(&self, f: impl FnOnce()) {
        let _held = lock(&self.lock);
        f();
    }

    /// An empty, unattached plugin with only the base clip actions.
    #[must_use]
    pub fn new() -> Self {
        Self::with_actions(false)
    }

    /// An empty, unattached plugin; `clip_actions` turns on Pin/Unpin and Paste as Plain Text.
    #[must_use]
    pub fn with_actions(clip_actions: bool) -> Self {
        Self::with_features(ClipboardFeatures {
            clip_actions,
            ..ClipboardFeatures::default()
        })
    }

    /// An empty, unattached plugin with explicit feature flags.
    #[must_use]
    pub fn with_features(features: ClipboardFeatures) -> Self {
        let disk = Arc::new(ClipDisk::default());
        Self {
            current: ArcSwap::from_pointee(ClipView::empty(Arc::clone(&disk))),
            lock: Mutex::new(()),
            disk,
            app_reader: Mutex::new(None),
            settings: ArcSwap::from_pointee(ClipSettings::default()),
            history_settings: ArcSwap::from_pointee(ClipHistorySettings::default()),
            cipher: ArcSwap::from_pointee(None),
            last_auto_prune_ms: AtomicI64::new(0),
            attached: OnceLock::new(),
            cap: AtomicUsize::new(MIRROR_CAP),
            removals: AtomicU64::new(0),
            features,
            image_text_enabled: AtomicBool::new(false),
            sequence: Mutex::new(PasteSequence::default()),
            paste_stack: OnceLock::new(),
            #[cfg(test)]
            activation_hook: Mutex::new(None),
        }
    }

    fn load_view(&self) -> Arc<ClipView> {
        // The search thread never waits for the lock: when a mirror change holds it, the
        // next lock holder applies the refused clips instead.
        if let Some(att) = self.attached.get()
            && att.writer.unstored().is_pending()
        {
            let guard = match self.lock.try_lock() {
                Ok(guard) => Some(guard),
                Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
                Err(TryLockError::WouldBlock) => None,
            };
            if guard.is_some() {
                self.apply_unstored(att);
            }
        }
        self.current.load_full()
    }

    /// Builds the mirror from the start-up rows and takes the writer, the readers and the clock.
    /// Called once by `Core::new` before it returns, so no call can race it.
    pub(crate) fn attach(&self, attach: ClipAttach) {
        let ClipAttach {
            mut rows,
            newest_use,
            search_reader,
            app_reader,
            writer,
            clock,
            shared,
            data_dir,
            settings,
            history_settings,
            host_services,
        } = attach;
        if let Some(values) = &settings {
            self.settings
                .store(Arc::new(ClipSettings::from_table(values)));
        }
        let history = history_settings
            .as_ref()
            .map_or_default(ClipHistorySettings::from_table);
        self.history_settings.store(Arc::new(history.clone()));
        self.init_startup_cipher(&mut rows, history.encrypt_at_rest, host_services.as_ref());
        if let Some(cutoff) = retention_cutoff_ms(clock.now_ms(), history.retention_days) {
            rows.retain(|r| r.pinned || r.last_used_at >= cutoff);
            writer.prune_expired_clips(cutoff);
            self.last_auto_prune_ms
                .store(clock.now_ms(), Ordering::Release);
        }
        let view = ClipView::from_rows(&rows, MIRROR_CAP, Arc::clone(&self.disk));
        self.current.store(Arc::new(view));
        self.disk
            .attach(search_reader, Arc::clone(&shared), Arc::clone(&clock));
        *lock(&self.app_reader) = Some(app_reader);
        // The writer's first op: orphan side files never slow `Core::new` down.
        writer.sweep();
        let ephemeral_dir = std::env::temp_dir().join(format!(
            "flash-clip-dec-{}-{}",
            std::process::id(),
            EPHEMERAL_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = self.attached.set(Attached {
            writer,
            // Seeded from the whole table, not the loaded rows: a skipped unreadable row can hold
            // the newest stamp, and a repeat copy that heals it keeps that stamp on disk by `max`.
            stamps: UseClock::new(Arc::clone(&clock), newest_use.unwrap_or(i64::MIN)),
            clock,
            shared,
            data_dir,
            host_services,
            ephemeral_dir,
        });
    }

    pub(super) fn attached(&self) -> Result<&Attached, Error> {
        self.attached.get().ok_or_else(not_attached)
    }

    /// Closes both readers. `Core::shutdown` calls it after the search thread is joined and
    /// before the writer stops, so the writer is the last connection: a read-only connection
    /// closing last cannot checkpoint, and the WAL would stay next to flash.db after a clean quit.
    /// An app call still reading finishes first, since the app reader is taken under its lock.
    pub(crate) fn detach_readers(&self) {
        self.disk.detach();
        *lock(&self.app_reader) = None;
        if let Some(att) = self.attached.get() {
            let _ = std::fs::remove_dir_all(&att.ephemeral_dir);
        }
    }

    /// Runs `read` on the app reader. Callers are attached, so a missing reader means shutdown
    /// closed it.
    pub(super) fn with_app_reader<T>(
        &self,
        read: impl FnOnce(&ReaderConn) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let reader = lock(&self.app_reader);
        read(reader.as_ref().ok_or(Error::ShuttingDown)?)
    }

    /// The current mirror snapshot.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn view_snapshot(&self) -> Arc<ClipView> {
        self.current.load_full()
    }

    pub(super) fn cap(&self) -> usize {
        self.cap.load(Ordering::Acquire)
    }

    /// Takes the clips the writer could not store out of the mirror, so none stays as a row
    /// that can never paste, and a later copy misses the mirror and is queued in full. Called
    /// under the lock.
    pub(super) fn apply_unstored(&self, att: &Attached) {
        let gone = att.writer.unstored().take();
        if gone.is_empty() {
            return;
        }
        let current = self.current.load_full();
        if gone.iter().any(|h| current.slot_of_hash(h).is_some()) {
            self.current.store(Arc::new(
                current.retain(|h, _, _| !gone.contains(h), self.cap()),
            ));
        }
    }

    /// One copy: validate, hash, fold and copy on the caller's thread, then update the
    /// mirror under the lock and queue the write. Returns whether the mirror changed.
    fn capture(&self, item: &ClipItem<'_>) -> Result<Reply, Error> {
        let att = self.attached()?;
        let settings = self.settings.load();
        let history_settings = self.history_settings.load();
        let want_image_text = self.image_text_enabled.load(Ordering::Acquire);
        let mut prepared = match capture::prepare(
            item,
            &settings,
            &history_settings,
            &att.data_dir,
            want_image_text,
        )? {
            Checked::Skip { kind, bytes } => {
                info!(target: "flash::core", kind = kind as u8, bytes, "a copy was not kept");
                return Ok(Reply::None);
            }
            Checked::Keep(prepared) => *prepared,
        };
        if let Some(cipher) = self.require_write_cipher(history_settings.encrypt_at_rest)? {
            crypto::encrypt_capture(&mut prepared.put, &mut prepared.files, &cipher)?;
        }
        let _guard = lock(&self.lock);
        // Under the lock, so stamps rise in the order the mirror and the writer see the uses.
        let now = att.stamps.next();
        // First, so a copy of a clip the disk refused misses the mirror and is queued in full.
        self.apply_unstored(att);
        self.maybe_auto_prune_locked(now);
        let current = self.current.load_full();
        if let Some(slot) = current.slot_of_hash(&prepared.hash) {
            self.current.store(Arc::new(current.touched(slot, now)));
            if prepared.put.image_text_wanted {
                let mut put = prepared.put;
                put.at_ms = now;
                att.writer.send_clip(Queued {
                    op: WriteOp::ClipPut(put),
                    files: prepared.files,
                });
            } else {
                att.writer.send(WriteOp::ClipTouch {
                    hash: prepared.hash,
                    at_ms: now,
                });
            }
        } else {
            let capture::Prepared {
                put, files, entry, ..
            } = prepared;
            let mut put = put;
            put.at_ms = now;
            let entry = entry.at(now);
            self.current
                .store(Arc::new(current.with_added(&entry, self.cap())));
            att.writer.send_clip(Queued {
                op: WriteOp::ClipPut(put),
                files,
            });
        }
        lock(&self.sequence).reset();
        Ok(Reply::Changed)
    }

    /// Picks a clip: last use moves to now in RAM at once and on disk through the writer.
    /// Validates kind/format requirements of `pick` before counting a use.
    fn touch_or_load(&self, stable_id: &str, pick: Pick) -> Result<(), Error> {
        let hash = parse_hex(stable_id).ok_or_else(invalid_id)?;
        let att = self.attached()?;
        let check_pick = |kind: ClipKind, formats: u8| -> Result<(), Error> {
            let ok = match pick {
                Pick::Primary | Pick::Alternate => true,
                Pick::PlainText => kind == ClipKind::Text,
                Pick::PasteRtf => kind == ClipKind::Text && (formats & FORMAT_RTF != 0),
                Pick::PasteHtml | Pick::PasteHtmlSource => {
                    kind == ClipKind::Text && (formats & FORMAT_HTML != 0)
                }
                Pick::PastePaths => kind == ClipKind::Files,
                _ => false,
            };
            if ok {
                Ok(())
            } else {
                Err(Error::InvalidArgument { what: "pick" })
            }
        };
        // Each pass reads before the lock, so the app reader never holds the clipboard lock across
        // disk work. A pass whose read went stale before the lock goes round again:
        // every extra pass needs another removal or eviction to land in that window.
        loop {
            let removals = self.removals.load(Ordering::Acquire);
            let current_snap = self.current.load();
            let mirror_slot = current_snap.slot_of_hash(&hash);
            if let Some(slot) = mirror_slot
                && let Some(meta) = current_snap.slot_meta(slot)
            {
                check_pick(meta.kind, meta.formats)?;
            }
            let row = if mirror_slot.is_some() {
                None
            } else {
                let row = self
                    .with_app_reader(|reader| Ok(reader.clip_head_by_hash(&hash)?))?
                    .and_then(|r| self.decrypt_row(r))
                    .ok_or(Error::NotFound { what: "clip" })?;
                let kind = ClipKind::from_u8(row.kind).unwrap_or(ClipKind::Text);
                check_pick(kind, row.formats)?;
                Some(row)
            };
            #[cfg(test)]
            self.run_activation_hook();
            let _guard = lock(&self.lock);
            self.apply_unstored(att);
            // A delete or clear committed after the read: the row may be gone, so adding it would
            // bring a deleted clip back.
            if self.removals.load(Ordering::Acquire) != removals {
                continue;
            }
            let now = att.stamps.next();
            let current = self.current.load_full();
            let next = match (current.slot_of_hash(&hash), row) {
                (Some(slot), _) => current.touched(slot, now),
                (None, Some(row)) => {
                    current.with_added(&mirror::entry_from_row(&row).at(now), self.cap())
                }
                // It left the mirror after the check with no removal: newer copies, the cap hook
                // or a capture the disk never stored took it, so the disk decides.
                (None, None) => continue,
            };
            self.current.store(Arc::new(next));
            att.writer.send(WriteOp::ClipTouch { hash, at_ms: now });
            break;
        }
        att.shared.mark_stale();
        Ok(())
    }

    /// The clip with this hex id. A clip still queued for the disk is flushed first,
    /// for at most 5 s.
    pub(crate) fn get(&self, stable_id: &str) -> Result<Clip, Error> {
        let hash = parse_hex(stable_id).ok_or_else(invalid_id)?;
        let att = self.attached()?;
        let read = || self.with_app_reader(|reader| Ok(reader.clip_by_hash(&hash)?));
        let mut full = read()?;
        let mirror_slot = self.current.load().slot_of_hash(&hash);
        if full.is_none() && mirror_slot.is_some() {
            let (ack, done) = mpsc::channel();
            att.writer.flush_request(ack)?;
            writer::wait_flush(&done, GET_FLUSH)?;
            full = read()?;
        }
        let full = full.ok_or(Error::NotFound { what: "clip" })?;
        let kind = ClipKind::from_u8(full.kind).ok_or(Error::Internal {
            message: "a stored clip has an unknown kind".to_owned(),
        })?;
        let view = self.current.load();
        let last_used_at = view.slot_of_hash(&hash).map_or(full.last_used_at, |slot| {
            view.last_used_at(slot).max(full.last_used_at)
        });
        let mut image_path = None;
        let mut html_path = None;
        let mut rtf_path = None;
        for (format, path) in side_paths(&att.data_dir, &hash, kind, full.formats) {
            if !path.is_file() {
                continue;
            }
            let Some(resolved) = self.resolve_side_file(&path, &att.ephemeral_dir) else {
                continue;
            };
            match format {
                FORMAT_PNG => image_path = Some(resolved),
                FORMAT_HTML => html_path = Some(resolved),
                FORMAT_RTF => rtf_path = Some(resolved),
                _ => {}
            }
        }
        let text = self.decrypt_stored_text(&hash, "text", &full.text)?;
        let source_app = self.decrypt_stored_text(&hash, "source_app", &full.source_app)?;
        Ok(Clip {
            hex: stable_id.to_owned(),
            kind,
            formats: full.formats,
            copied_at: full.copied_at,
            last_used_at,
            text,
            source_app,
            image_path,
            html_path,
            rtf_path,
        })
    }

    /// Full text of the newest text clip by `last_used_at`, reading through [`Self::get`] so a
    /// clip still queued for the disk is flushed first (up to 5 s, then [`Error::Timeout`]).
    pub(crate) fn latest_text(&self) -> Result<String, Error> {
        let hex = {
            let view = self.current.load();
            view.latest_text_hex().map(str::to_owned)
        };
        let Some(hex) = hex else {
            return Err(Error::NotFound { what: "text clip" });
        };
        let clip = self.get(&hex)?;
        Ok(clip.text)
    }

    /// Full text of the `offset`-th newest textual clip (text or file-list) by `last_used_at`,
    /// skipping image clips. Returns `Ok(None)` when no such entry exists or if it was deleted
    /// between the lookup and the read; propagates flush timeouts and I/O errors.
    pub(crate) fn text_at_offset(&self, offset: usize) -> Result<Option<String>, Error> {
        let hex = {
            let view = self.current.load();
            view.nth_textual_hex(offset).map(str::to_owned)
        };
        let Some(hex) = hex else {
            return Ok(None);
        };
        match self.get(&hex) {
            Ok(clip) => Ok(Some(clip.text)),
            Err(Error::NotFound { .. }) => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Removes one clip: its row and FTS row are committed first, its files deleted after,
    /// and the mirror changes only once that said Ok.
    pub(crate) fn delete(&self, stable_id: &str) -> Result<(), Error> {
        let hash = parse_hex(stable_id).ok_or_else(invalid_id)?;
        let att = self.attached()?;
        let _guard = lock(&self.lock);
        let removed = att.writer.remove_clips(ClipRemoveJob::One(hash))?;
        self.removals.fetch_add(1, Ordering::AcqRel);
        let current = self.current.load_full();
        let in_mirror = current.slot_of_hash(&hash).is_some();
        if removed.is_empty() && !in_mirror {
            return Err(Error::NotFound { what: "clip" });
        }
        if in_mirror {
            self.current
                .store(Arc::new(current.retain(|h, _, _| *h != hash, self.cap())));
        }
        // After the check: a clip the disk refused was still a row the user saw, so deleting it
        // is Ok.
        self.apply_unstored(att);
        Ok(())
    }

    /// Sets or clears a clip's pinned state on disk and in RAM, then marks results stale.
    pub(crate) fn set_pinned(&self, stable_id: &str, pinned: bool) -> Result<(), Error> {
        let hash = parse_hex(stable_id).ok_or_else(invalid_id)?;
        let att = self.attached()?;
        let _guard = lock(&self.lock);
        match att.writer.set_clip_pinned(hash, pinned, MAX_PINNED_CLIPS)? {
            SetClipPinned::NotFound => return Err(Error::NotFound { what: "clip" }),
            SetClipPinned::CapReached => {
                return Err(Error::InvalidArgument {
                    what: "pinned clip limit (50)",
                });
            }
            SetClipPinned::Unchanged => return Ok(()),
            SetClipPinned::Updated => {}
        }
        let current = self.current.load_full();
        let next = if let Some(slot) = current.slot_of_hash(&hash) {
            Some(current.with_pinned(slot, pinned))
        } else if pinned {
            self.with_app_reader(|reader| Ok(reader.clip_head_by_hash(&hash)?))?
                .and_then(|r| self.decrypt_row(r))
                .map(|row| current.with_added(&mirror::entry_from_row(&row), self.cap()))
        } else {
            None
        };
        if let Some(next) = next {
            self.current.store(Arc::new(next));
        }
        self.apply_unstored(att);
        att.shared.mark_stale();
        Ok(())
    }

    /// Removes every clip `mode` names and returns how many rows went.
    pub(crate) fn clear(&self, mode: ClipClear) -> Result<u64, Error> {
        if let ClipClear::LastUsedBefore(ms) | ClipClear::UnpinnedLastUsedBefore(ms) = mode
            && ms <= 0
        {
            return Err(Error::InvalidArgument { what: "before_ms" });
        }
        let att = self.attached()?;
        let _guard = lock(&self.lock);
        let removed: Vec<RemovedClip> = att.writer.remove_clips(ClipRemoveJob::Clear(mode))?;
        self.removals.fetch_add(1, Ordering::AcqRel);
        let current = self.current.load_full();
        let next = match mode {
            ClipClear::All => current.retain(|_, _, _| false, self.cap()),
            ClipClear::LastUsedBefore(ms) => current.retain(|_, last, _| last >= ms, self.cap()),
            ClipClear::Unpinned => current.retain(|_, _, pinned| pinned, self.cap()),
            ClipClear::UnpinnedLastUsedBefore(ms) => {
                current.retain(|_, last, pinned| pinned || last >= ms, self.cap())
            }
        };
        self.current.store(Arc::new(next));
        self.apply_unstored(att);
        Ok(u64::try_from(removed.len()).unwrap_or(u64::MAX))
    }

    /// Test hook: 1-2000 items, 0 for the default; evicts at once.
    pub(crate) fn set_mirror_cap(&self, items: usize) -> Result<(), Error> {
        if items > MIRROR_CAP {
            return Err(Error::InvalidArgument { what: "items" });
        }
        let cap = if items == 0 { MIRROR_CAP } else { items };
        let _guard = lock(&self.lock);
        if let Some(att) = self.attached.get() {
            self.apply_unstored(att);
        }
        self.cap.store(cap, Ordering::Release);
        let current = self.current.load_full();
        self.current
            .store(Arc::new(current.retain(|_, _, _| true, cap)));
        Ok(())
    }

    #[cfg(test)]
    fn run_activation_hook(&self) {
        let hook = lock(&self.activation_hook).take();
        if let Some(hook) = hook {
            hook();
        }
    }

    /// The search-thread side, for the FTS test counters and hooks.
    #[cfg(test)]
    pub(crate) fn test_disk(&self) -> &ClipDisk {
        &self.disk
    }
}

impl Plugin for ClipboardPlugin {
    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let any_extended = self.features.clip_actions
            || self.features.clip_tools
            || self.features.qr_decode
            || self.features.qr_codes
            || self.features.text_in_images
            || self.features.paste_stack;
        if !any_extended {
            out.extend(ACTIONS);
            return;
        }
        let view = self.current.load();
        let Some(meta) = parse_hex(stable_id)
            .and_then(|hash| view.slot_of_hash(&hash))
            .and_then(|slot| view.slot_meta(slot))
        else {
            out.extend(ACTIONS);
            return;
        };
        tools::clip_actions(
            PASTE_PLAIN,
            meta.kind == ClipKind::Text,
            meta.pinned,
            self.features.clip_actions,
            out,
        );
        push_clip_tool_actions(meta, self.features, out);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(ACTIONS, out);
        if self.features.clip_actions {
            shortcuts_of_actions(&[PASTE_PLAIN, PIN_CLIP, UNPIN_CLIP], out);
        }
        if self.features.clip_tools {
            shortcuts_of_actions(&[RENAME_CLIP], out);
        }
        if self.features.text_in_images {
            shortcuts_of_actions(&[COPY_IMAGE_TEXT], out);
        }
    }

    fn id(&self) -> u16 {
        PluginId::CLIPBOARD
    }

    fn name(&self) -> &'static str {
        "clipboard"
    }

    fn speed(&self) -> Speed {
        Speed::FastThenSlow
    }

    fn scope(&self) -> Scope {
        Scope::Clipboard
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.load_view() as Arc<dyn PluginView>
    }

    fn view_in(
        &self,
        _scope: Scope,
        _plugin: &str,
        clip_kinds: u32,
        tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        let view = self.load_view();
        let tag = tag.trim();
        if clip_kinds == 0 && tag.is_empty() {
            view as Arc<dyn PluginView>
        } else {
            Arc::new(FilteredClipView {
                inner: view,
                clip_kinds,
                tag: tag.to_owned(),
            }) as Arc<dyn PluginView>
        }
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        let _ = arg;
        if pick == Pick::ImageText {
            return self.activate_image_text(stable_id);
        }
        if pick == Pick::Action4 && self.features.paste_stack {
            return self.paste_stack_add_clip(stable_id);
        }
        if pick == Pick::Action5 {
            return self.activate_copy_formatted_json(stable_id);
        }
        if !matches!(
            pick,
            Pick::Primary
                | Pick::Alternate
                | Pick::PlainText
                | Pick::PasteRtf
                | Pick::PasteHtml
                | Pick::PasteHtmlSource
                | Pick::PastePaths
        ) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        self.touch_or_load(stable_id, pick)?;
        let hex = stable_id.to_owned();
        Ok(match pick {
            Pick::Alternate => Action::CopyClip(hex),
            Pick::PlainText => Action::PasteClipPlain(hex),
            Pick::PasteRtf => Action::PasteClipAs(format!("{hex}\nrtf")),
            Pick::PasteHtml => Action::PasteClipAs(format!("{hex}\nhtml")),
            Pick::PasteHtmlSource => Action::PasteClipAs(format!("{hex}\nhtml_source")),
            Pick::PastePaths => Action::PasteClipAs(format!("{hex}\npaths")),
            _ => Action::PasteClip(hex),
        })
    }

    // No frecency for clips: last use orders them.
    fn learns(&self) -> bool {
        false
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&CLIPBOARD_SCHEMA)
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        match event {
            PluginEvent::ClipboardChanged(item) => self.capture(item),
            PluginEvent::SettingsChanged { section, values }
                if *section == CLIPBOARD_SCHEMA.section =>
            {
                self.settings
                    .store(Arc::new(ClipSettings::from_table(values)));
                Ok(Reply::None)
            }
            PluginEvent::SettingsChanged { section, values }
                if *section == CLIPBOARD_HISTORY_SCHEMA.section =>
            {
                self.on_history_settings_changed(values)
            }
            PluginEvent::AppsSync(_)
            | PluginEvent::AppsChanged { .. }
            | PluginEvent::SettingsChanged { .. }
            | PluginEvent::KeyTyped(_) => Ok(Reply::None),
        }
    }
}
