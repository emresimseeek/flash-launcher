//! Background OCR integration on [`ClipboardPlugin`]: persisting recognized text, refreshing
//! mirror `has_image_text` flags, requeuing state-1 clips on startup, and answering `Pick::ImageText`.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use flash_store::{ClipImageTextSaved, IMAGE_TEXT_NOT_READ, IMAGE_TEXT_READ};

use super::{ClipboardPlugin, image_path, lock, parse_hex};
use crate::abi::ImageTextStatus;
use crate::action::Action;
use crate::error::Error;

impl ClipboardPlugin {
    /// Updates whether background image OCR is enabled (both opt-in bit and switch are on).
    pub(crate) fn set_image_text_enabled(&self, enabled: bool) {
        self.image_text_enabled
            .store(self.features.text_in_images && enabled, Ordering::Release);
    }

    /// Returns `(hash, absolute_image_path)` for every image clip still in state `1` (wanted),
    /// newest first, for requeuing at core startup.
    pub(crate) fn wanted_image_clips(&self) -> Vec<([u8; 32], PathBuf)> {
        let Some(att) = self.attached.get() else {
            return Vec::new();
        };
        let hashes = self
            .with_app_reader(|reader| Ok(reader.wanted_image_clips()?))
            .unwrap_or_default();
        hashes
            .into_iter()
            .map(|hash| (hash, image_path(&att.data_dir, &hash)))
            .collect()
    }

    /// Persists an OCR answer for an image clip on the writer thread, updates its mirror
    /// `has_image_text` bit, and posts `RESULTS_STALE` when non-empty text was stored.
    pub(crate) fn apply_image_text_answer(
        &self,
        hash: [u8; 32],
        status: ImageTextStatus,
        text: String,
    ) {
        let Some(att) = self.attached.get() else {
            return;
        };
        let state = match status {
            ImageTextStatus::Read => IMAGE_TEXT_READ,
            ImageTextStatus::NotRead => IMAGE_TEXT_NOT_READ,
        };
        let encrypt_at_rest = self.history_settings.load().encrypt_at_rest;
        let Ok(cipher) = self.require_write_cipher(encrypt_at_rest) else {
            return;
        };
        let (stored_text, skip_fts) = match cipher.as_deref() {
            Some(c) if state == IMAGE_TEXT_READ => {
                match super::crypto::encrypt_column_fresh(c, &hash, "image_text", &text) {
                    Ok(enc) => (enc, true),
                    Err(_) => return,
                }
            }
            Some(_) => (text, true),
            None => (text, false),
        };
        let Ok(saved) = att
            .writer
            .set_clip_image_text(hash, state, stored_text, skip_fts)
        else {
            return;
        };
        if let ClipImageTextSaved::Saved { has_text } = saved
            && has_text
        {
            let guard = lock(&self.lock);
            let current = self.current.load_full();
            if let Some(next) = current.with_image_text(&hash, true) {
                self.current.store(Arc::new(next));
            }
            drop(guard);
            att.shared.mark_stale();
        }
    }

    /// Clears `has_image_text` across the RAM mirror (called when Text in Images is uninstalled).
    pub(crate) fn clear_mirror_image_text(&self) {
        let _guard = lock(&self.lock);
        let current = self.current.load_full();
        if let Some(next) = current.without_any_image_text() {
            self.current.store(Arc::new(next));
        }
    }

    /// Answers `Pick::ImageText` on an image clip in state 2 with non-empty text without moving
    /// the clip up in recency.
    pub(super) fn activate_image_text(&self, stable_id: &str) -> Result<Action, Error> {
        if !self.features.text_in_images {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let hash = parse_hex(stable_id).ok_or(Error::NotFound { what: "clip" })?;
        let text = self.with_app_reader(|reader| Ok(reader.clip_image_text(&hash)?))?;
        match text {
            Some(raw) => {
                let plain = self.decrypt_stored_text(&hash, "image_text", &raw)?;
                Ok(Action::CopyText(plain))
            }
            None => Err(Error::InvalidArgument { what: "pick" }),
        }
    }
}
