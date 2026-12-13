//! Clipboard tools: Rename, Edit Content, Save as Snippet, Paste Sequentially, Delete Recent
//! Entries, Paste as… picker, and QR code clip entries.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use flash_store::RemovedClip;

use super::files::side_paths;
use super::intelligence::COPY_FORMATTED_JSON;
use super::mirror::{ClipView, SlotMeta};
use super::{ClipboardPlugin, FORMAT_HTML, FORMAT_RTF, hex};
use crate::abi::{Pick, TEXT_INPUT_MAX_BYTES};
use crate::action::Action;
use crate::error::Error;
use crate::plugins::paste_stack::PasteStackState;
use crate::plugins::snippets;
use crate::qr::tables::MAX_QR_BYTES;
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, PRIMARY_ENTER, ROW_ACTION_FLAG_DESTRUCTIVE,
    ROW_ACTION_FLAG_IN_SUBLIST, ROW_ACTION_FLAG_TERTIARY, RowAction, RowActionKind,
    SHORTCUT_MOD_ALT, SHORTCUT_MOD_SHIFT, Shortcut, ShortcutKey,
};

/// What a clip holds. Append-only numbers; 0 is never valid.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClipKind {
    /// Plain text, maybe with rich formats.
    Text = 1,
    /// A PNG image.
    Image = 2,
    /// A list of file paths.
    Files = 3,
}

impl ClipKind {
    /// The kind with this ABI number, if there is one.
    #[must_use]
    pub fn from_u32(value: u32) -> Option<ClipKind> {
        match value {
            1 => Some(ClipKind::Text),
            2 => Some(ClipKind::Image),
            3 => Some(ClipKind::Files),
            _ => None,
        }
    }

    pub(crate) fn from_u8(value: u8) -> Option<ClipKind> {
        Self::from_u32(u32::from(value))
    }
}

/// Maximum UTF-8 bytes in a clip's user-assigned title (matches snippet and quicklink names).
pub const MAX_CLIP_TITLE_BYTES: usize = 256;
/// Maximum UTF-8 bytes of a text clip eligible for Edit Content (1 MiB).
pub const EDIT_TEXT_MAX_BYTES: usize = TEXT_INPUT_MAX_BYTES;
/// Maximum clips captured in one Paste Sequentially snapshot (one 50-row result block).
pub const PASTE_SEQUENCE_MAX: usize = 50;
/// Default `[clipboard] paste_sequence_timeout_s` value.
pub const DEFAULT_PASTE_SEQUENCE_TIMEOUT_S: i64 = 60;
/// Minimum `within_ms` accepted by `flash_clip_delete_recent` (1 ms).
pub const MIN_RECENT_WINDOW_MS: i64 = 1;
/// Maximum `within_ms` accepted by `flash_clip_delete_recent` (7 days).
pub const MAX_RECENT_WINDOW_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// One recent-delete window returned by `flash_clip_recent_windows`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipRecentWindow {
    /// Duration in milliseconds measured back from the core clock's now.
    pub within_ms: i64,
    /// Display title for the Delete Entries sub-list.
    pub title: &'static str,
}

/// The five recent-delete windows offered by Delete Entries….
pub const RECENT_WINDOWS: &[ClipRecentWindow] = &[
    ClipRecentWindow {
        within_ms: 5 * 60 * 1000,
        title: "Last 5 Minutes",
    },
    ClipRecentWindow {
        within_ms: 15 * 60 * 1000,
        title: "Last 15 Minutes",
    },
    ClipRecentWindow {
        within_ms: 30 * 60 * 1000,
        title: "Last 30 Minutes",
    },
    ClipRecentWindow {
        within_ms: 60 * 60 * 1000,
        title: "Last Hour",
    },
    ClipRecentWindow {
        within_ms: 24 * 60 * 60 * 1000,
        title: "Last 24 Hours",
    },
];

/// Opt-in feature flags for [`super::ClipboardPlugin`].
#[derive(Debug, Clone, Copy, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors independent ABI feature flags"
)]
pub struct ClipboardFeatures {
    /// Pin/Unpin and Paste as Plain Text.
    pub clip_actions: bool,
    /// Rename, Edit Content, Save as Snippet, Delete Recent Entries, Paste as…, Paste Sequentially.
    pub clip_tools: bool,
    /// Copy Text from QR Code on image clips.
    pub qr_decode: bool,
    /// Show QR Code on text clips within the QR capacity.
    pub qr_codes: bool,
    /// Copy Text (`Pick::ImageText`) on image clips with recognized text.
    pub text_in_images: bool,
    /// Add to Paste Stack (`Pick::Action4`) on text/file clips (`FLASH_CONFIG_FLAG2_PACK16_C`).
    pub paste_stack: bool,
}

/// Validates and trims a clip title; empty clears the title.
pub fn check_clip_title(raw: &str) -> Result<&str, Error> {
    let trimmed = raw.trim();
    if trimmed.len() > MAX_CLIP_TITLE_BYTES || trimmed.chars().any(char::is_control) {
        return Err(Error::InvalidArgument { what: "clip title" });
    }
    Ok(trimmed)
}

/// Validates `[clipboard] paste_sequence_timeout_s`: must be 30, 60, or 180 seconds.
pub fn check_paste_sequence_timeout(value: &crate::settings::Value) -> Result<(), &'static str> {
    match value.as_integer() {
        Some(30 | 60 | 180) => Ok(()),
        _ => Err("must be 30, 60, or 180"),
    }
}

/// RAM-only state for Paste Sequentially: a snapshot of up to [`PASTE_SEQUENCE_MAX`] clip hashes
/// in recency order and the next index to hand out.
#[derive(Debug, Default)]
pub(crate) struct PasteSequence {
    hashes: Vec<[u8; 32]>,
    pos: usize,
    last_run_ms: i64,
}

impl PasteSequence {
    /// Clears the sequence so the next run starts from the newest clip.
    pub(crate) fn reset(&mut self) {
        self.hashes.clear();
        self.pos = 0;
        self.last_run_ms = 0;
    }

    /// Returns the hex id of the next clip in the sequence, or `None` when history is empty.
    pub(crate) fn next(
        &mut self,
        view: &ClipView,
        now_ms: i64,
        timeout_secs: i64,
    ) -> Option<String> {
        let limit_ms = timeout_secs.saturating_mul(1000);
        let expired = !self.hashes.is_empty() && now_ms.saturating_sub(self.last_run_ms) > limit_ms;
        if self.hashes.is_empty() || self.pos >= self.hashes.len() || expired {
            self.hashes = view.recency_hashes(PASTE_SEQUENCE_MAX);
            self.pos = 0;
        }
        while self.pos < self.hashes.len() {
            let hash = self.hashes[self.pos];
            self.pos += 1;
            if view.slot_of_hash(&hash).is_some() {
                self.last_run_ms = now_ms;
                return Some(hex(&hash));
            }
        }
        // Every remaining entry in the snapshot was deleted; try a fresh snapshot once.
        self.hashes = view.recency_hashes(PASTE_SEQUENCE_MAX);
        self.pos = 0;
        if let Some(&hash) = self.hashes.first() {
            self.pos = 1;
            self.last_run_ms = now_ms;
            return Some(hex(&hash));
        }
        None
    }
}

pub(crate) const RENAME_CLIP: RowAction = RowAction::other(
    RowActionKind::RenameClip,
    Some(Shortcut::primary(ShortcutKey::Letter(b'E'), 0)),
    "Rename\u{2026}",
);
const EDIT_CLIP: RowAction =
    RowAction::other(RowActionKind::EditClip, None, "Edit Content\u{2026}");
const SAVE_AS_SNIPPET: RowAction = RowAction::other(
    RowActionKind::SaveAsSnippet,
    None,
    "Save as Snippet\u{2026}",
);
const PASTE_AS: RowAction = RowAction::other(RowActionKind::PasteAs, None, "Paste as\u{2026}");
const DELETE_RECENT: RowAction = RowAction::other(
    RowActionKind::DeleteRecentClips,
    None,
    "Delete Entries\u{2026}",
)
.with_flags(ROW_ACTION_FLAG_DESTRUCTIVE);
const COPY_QR_TEXT: RowAction =
    RowAction::other(RowActionKind::CopyQrText, None, "Copy Text from QR Code");
const SHOW_QR_CODE: RowAction = RowAction::other(RowActionKind::ShowQrCode, None, "Show QR Code");
const ADD_TO_PASTE_STACK: RowAction =
    RowAction::activate_unkeyed(Pick::Action4, "Add to Paste Stack", "Add to Paste Stack");
pub(crate) const COPY_IMAGE_TEXT: RowAction = RowAction::activate(
    Pick::ImageText,
    Shortcut::primary(ShortcutKey::Letter(b'T'), SHORTCUT_MOD_SHIFT),
    "Copy Text",
    "",
);

fn sublist_activate(pick: Pick, title: &'static str) -> RowAction {
    RowAction {
        kind: RowActionKind::Activate,
        pick,
        shortcut: None,
        flags: ROW_ACTION_FLAG_IN_SUBLIST,
        title: std::borrow::Cow::Borrowed(title),
        footer: std::borrow::Cow::Borrowed(""),
        title_with_app: "",
        footer_with_app: "",
        extra: None,
    }
}

/// Appends the clip-tools, QR-decode, and QR-encode row actions for a mirror clip.
pub(crate) fn push_clip_tool_actions(
    meta: SlotMeta,
    features: ClipboardFeatures,
    out: &mut ActionsOut,
) {
    if features.clip_tools {
        out.push(RENAME_CLIP);
        if meta.kind == ClipKind::Text {
            if meta.is_json {
                out.push(COPY_FORMATTED_JSON);
            }
            if (meta.text_bytes as usize) <= EDIT_TEXT_MAX_BYTES {
                out.push(EDIT_CLIP);
            }
            if meta.can_save_as_snippet && (meta.text_bytes as usize) <= snippets::MAX_TEXT_BYTES {
                out.push(SAVE_AS_SNIPPET);
            }
            let has_rtf = meta.formats & FORMAT_RTF != 0;
            let has_html = meta.formats & FORMAT_HTML != 0;
            if has_rtf || has_html {
                out.push(PASTE_AS);
                out.push(sublist_activate(Pick::PlainText, "Plain Text"));
                if has_rtf {
                    out.push(sublist_activate(Pick::PasteRtf, "Rich Text"));
                }
                if has_html {
                    out.push(sublist_activate(Pick::PasteHtml, "HTML"));
                    out.push(sublist_activate(Pick::PasteHtmlSource, "HTML Source"));
                }
            }
        } else if meta.kind == ClipKind::Files {
            out.push(PASTE_AS);
            out.push(sublist_activate(Pick::PastePaths, "Paths as Text"));
        }
        out.push(DELETE_RECENT);
    }
    if features.text_in_images && meta.kind == ClipKind::Image && meta.has_image_text {
        out.push(COPY_IMAGE_TEXT);
    }
    if features.qr_decode && meta.kind == ClipKind::Image {
        out.push(COPY_QR_TEXT);
    }
    if features.qr_codes
        && meta.kind == ClipKind::Text
        && meta.text_bytes > 0
        && (meta.text_bytes as usize) <= MAX_QR_BYTES
    {
        out.push(SHOW_QR_CODE);
    }
    if features.paste_stack && matches!(meta.kind, ClipKind::Text | ClipKind::Files) {
        out.push(ADD_TO_PASTE_STACK);
    }
}

// The paste goes into the app in front, whose name only the app knows: the templates say where
// it goes, and the app fills it in. A deleted clip is gone for good.
pub(crate) const ACTIONS: &[ActionSpec] = &[
    ActionSpec::Fixed(
        RowAction::activate(Pick::Primary, ENTER, "Paste", "Paste")
            .names_front_app("Paste to {app}", "Paste to {app}"),
    ),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy",
        "Copy",
    )),
    ActionSpec::Fixed(
        RowAction::other(
            RowActionKind::DeleteClip,
            Some(Shortcut::primary(ShortcutKey::Backspace, 0)),
            "Delete",
        )
        .with_flags(ROW_ACTION_FLAG_DESTRUCTIVE),
    ),
];

#[cfg_attr(
    all(target_os = "windows", not(test)),
    expect(
        dead_code,
        reason = "the macOS plain-paste key is only read on macOS and by the table tests"
    )
)]
pub(crate) const MAC_PASTE_PLAIN: RowAction = RowAction::activate(
    Pick::PlainText,
    Shortcut::primary(
        ShortcutKey::Letter(b'V'),
        SHORTCUT_MOD_SHIFT | SHORTCUT_MOD_ALT,
    ),
    "Paste as Plain Text",
    "",
)
.names_front_app("Paste to {app} as Plain Text", "")
.with_flag(ROW_ACTION_FLAG_TERTIARY);

#[cfg_attr(
    all(not(target_os = "windows"), not(test)),
    expect(
        dead_code,
        reason = "the Windows plain-paste key is only read on Windows and by the table tests"
    )
)]
pub(crate) const WINDOWS_PASTE_PLAIN: RowAction = RowAction::activate(
    Pick::PlainText,
    Shortcut::primary(ShortcutKey::Letter(b'V'), SHORTCUT_MOD_SHIFT),
    "Paste as Plain Text",
    "",
)
.names_front_app("Paste to {app} as Plain Text", "")
.with_flag(ROW_ACTION_FLAG_TERTIARY);

#[cfg(not(target_os = "windows"))]
pub(crate) const PASTE_PLAIN: RowAction = MAC_PASTE_PLAIN;
#[cfg(target_os = "windows")]
pub(crate) const PASTE_PLAIN: RowAction = WINDOWS_PASTE_PLAIN;

pub(crate) const PIN_CLIP: RowAction = RowAction::other(
    RowActionKind::PinClip,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'P'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Pin",
);
pub(crate) const UNPIN_CLIP: RowAction = RowAction::other(
    RowActionKind::UnpinClip,
    Some(Shortcut::primary(
        ShortcutKey::Letter(b'P'),
        SHORTCUT_MOD_SHIFT,
    )),
    "Unpin",
);

pub(crate) fn clip_actions(
    paste_plain: RowAction,
    is_text: bool,
    is_pinned: bool,
    extended: bool,
    out: &mut ActionsOut,
) {
    if !extended {
        out.extend(ACTIONS);
        return;
    }
    out.extend(&ACTIONS[..2]);
    if is_text {
        out.push(paste_plain);
    }
    out.push(if is_pinned { UNPIN_CLIP } else { PIN_CLIP });
    out.extend(&ACTIONS[2..]);
}

/// The paths a removal leaves behind, deleted by the writer after the commit.
pub(crate) fn side_files_of(data_dir: &Path, removed: &RemovedClip) -> Vec<PathBuf> {
    let Some(kind) = ClipKind::from_u8(removed.kind) else {
        return Vec::new();
    };
    side_paths(data_dir, &removed.hash, kind, removed.formats)
        .into_iter()
        .map(|(_, path)| path)
        .collect()
}

/// The effective `[clipboard]` values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClipSettings {
    // Sorted, for a binary search per copy.
    ignored_apps: Vec<String>,
    pub(crate) paste_sequence_timeout_s: i64,
}

impl Default for ClipSettings {
    fn default() -> Self {
        Self {
            ignored_apps: Vec::new(),
            paste_sequence_timeout_s: DEFAULT_PASTE_SEQUENCE_TIMEOUT_S,
        }
    }
}

impl ClipSettings {
    pub(crate) fn from_table(values: &crate::settings::Table) -> ClipSettings {
        let mut ignored_apps: Vec<String> = values
            .get(super::IGNORED_APPS_KEY)
            .and_then(crate::settings::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        ignored_apps.sort_unstable();
        ignored_apps.dedup();
        let paste_sequence_timeout_s = values
            .get(super::PASTE_SEQUENCE_TIMEOUT_KEY)
            .and_then(crate::settings::Value::as_integer)
            .unwrap_or(DEFAULT_PASTE_SEQUENCE_TIMEOUT_S);
        ClipSettings {
            ignored_apps,
            paste_sequence_timeout_s,
        }
    }

    pub(crate) fn ignores(&self, source_app: &str) -> bool {
        !source_app.is_empty()
            && self
                .ignored_apps
                .binary_search_by(|a| a.as_str().cmp(source_app))
                .is_ok()
    }
}

impl ClipboardPlugin {
    /// Sets or clears a clip's user-assigned title on disk and updates the mirror; not a use.
    pub(crate) fn set_title(&self, hex_id: &str, raw_title: &str) -> Result<(), Error> {
        let hash = super::parse_hex(hex_id).ok_or_else(super::invalid_id)?;
        let title = check_clip_title(raw_title)?;
        let att = self.attached()?;
        let _guard = super::lock(&self.lock);
        let encrypt_at_rest = self.history_settings.load().encrypt_at_rest;
        let (stored_title, skip_fts) = match self.require_write_cipher(encrypt_at_rest)? {
            Some(cipher) => (
                super::crypto::encrypt_column_fresh(&cipher, &hash, "title", title)?,
                true,
            ),
            None => (title.to_owned(), false),
        };
        if !att.writer.set_clip_title(hash, stored_title, skip_fts)? {
            return Err(Error::NotFound { what: "clip" });
        }
        let current = self.current.load_full();
        if current.slot_of_hash(&hash).is_some()
            && let Some(row) = self
                .with_app_reader(|r| Ok(r.clip_head_by_hash(&hash)?))?
                .and_then(|r| self.decrypt_row(r))
        {
            let next = current.with_replaced(&super::mirror::entry_from_row(&row), self.cap());
            self.current.store(Arc::new(next));
        }
        self.apply_unstored(att);
        att.shared.mark_stale();
        Ok(())
    }

    /// Deletes every unpinned clip last used within `within_ms` of the core clock's now.
    pub(crate) fn delete_recent(&self, within_ms: i64) -> Result<u64, Error> {
        if !(MIN_RECENT_WINDOW_MS..=MAX_RECENT_WINDOW_MS).contains(&within_ms) {
            return Err(Error::InvalidArgument { what: "within_ms" });
        }
        let att = self.attached()?;
        let since_ms = att.clock.now_ms().saturating_sub(within_ms);
        let _guard = super::lock(&self.lock);
        let removed = att
            .writer
            .remove_clips(crate::writer::ClipRemoveJob::DeleteRecent(since_ms))?;
        self.removals
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        let current = self.current.load_full();
        let next = current.retain(|_, last, pinned| pinned || last < since_ms, self.cap());
        self.current.store(Arc::new(next));
        self.apply_unstored(att);
        att.shared.mark_stale();
        Ok(u64::try_from(removed.len()).unwrap_or(u64::MAX))
    }

    /// Returns the next clip in the Paste Sequentially snapshot, or `Action::None` if empty.
    pub(crate) fn paste_sequence_next(&self) -> Action {
        let Ok(att) = self.attached() else {
            return Action::None;
        };
        let now_ms = att.clock.now_ms();
        let timeout_s = self.settings.load().paste_sequence_timeout_s;
        let view = self.current.load();
        match super::lock(&self.sequence).next(&view, now_ms, timeout_s) {
            Some(hex_id) => Action::PasteClipUnrecorded(hex_id),
            None => Action::None,
        }
    }

    /// Resets the Paste Sequentially snapshot so the next run starts from the newest clip.
    pub(crate) fn paste_sequence_reset(&self) -> Action {
        super::lock(&self.sequence).reset();
        Action::None
    }

    /// Wires the shared RAM-only paste stack so `Add to Paste Stack` can enqueue clips.
    pub(crate) fn attach_paste_stack(&self, stack: Arc<PasteStackState>) {
        let _ = self.paste_stack.set(stack);
    }

    /// Reads the text content of clip `stable_id` and pushes it onto the paste stack.
    pub(crate) fn paste_stack_add_clip(&self, stable_id: &str) -> Result<Action, Error> {
        if !self.features.paste_stack {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let Some(stack) = self.paste_stack.get() else {
            return Err(Error::NotFound {
                what: "paste_stack",
            });
        };
        let clip = self.get(stable_id)?;
        if !matches!(clip.kind, ClipKind::Text | ClipKind::Files) || clip.text.is_empty() {
            return Err(Error::InvalidArgument {
                what: "paste_stack_clip",
            });
        }
        let len = stack.push(clip.text)?;
        Ok(Action::ShowMessage(format!(
            "Added to paste stack ({len} queued)"
        )))
    }
}
