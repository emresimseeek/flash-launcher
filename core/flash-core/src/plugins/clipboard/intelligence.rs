//! Clipboard intelligence: retention policy, per-app auto-tagging, tag filtering, and JSON
//! detection / formatting (`Copy Formatted JSON`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use flash_search::{Hit, Query, Sink};
use flash_store::ClipRow;

use super::crypto::{
    ClipCipher, decrypt_clip_row, is_encrypted_text, materialize_side_file,
    row_has_encrypted_fields,
};
use super::mirror::ClipView;
use super::{ClipKind, ClipboardPlugin, lock};
use crate::abi::Pick;
use crate::action::Action;
use crate::cloud::HostServices;
use crate::devtools::json::format_json;
use crate::error::Error;
use crate::plugin::{PluginView, Reply, Row, RowInput, RowScratch};
use crate::row_actions::RowAction;
use crate::settings::{DEFAULT_RETENTION_DAYS, Table, Value};

/// Milliseconds in one day (`86_400_000`).
pub(crate) const MS_PER_DAY: i64 = 24 * 60 * 60 * 1000;
/// Minimum interval between automatic capture-triggered retention prunes (1 hour).
pub(crate) const AUTO_PRUNE_INTERVAL_MS: i64 = 60 * 60 * 1000;
/// Maximum byte length inspected for JSON object/array detection on capture and mirror load.
pub(crate) const MAX_JSON_DETECT_BYTES: usize = 256 * 1024;

/// Row action shown on valid JSON object/array text clips to copy pretty-printed JSON.
pub(crate) const COPY_FORMATTED_JSON: RowAction =
    RowAction::activate_unkeyed(Pick::Action5, "Copy Formatted JSON", "Copy Formatted JSON");

/// Effective `[clipboard_history]` settings snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClipHistorySettings {
    /// Retention days (`0` = unlimited).
    pub(crate) retention_days: i64,
    /// Whether clips and side files are encrypted at rest.
    pub(crate) encrypt_at_rest: bool,
    /// Per-app auto-tag rules: `(lowercased_app_id, normalized_tags)`.
    pub(crate) app_tags: Vec<(String, Vec<String>)>,
}

impl Default for ClipHistorySettings {
    fn default() -> Self {
        Self {
            retention_days: DEFAULT_RETENTION_DAYS,
            encrypt_at_rest: false,
            app_tags: Vec::new(),
        }
    }
}

impl ClipHistorySettings {
    /// Parses `[clipboard_history]` values from a settings table.
    #[must_use]
    pub(crate) fn from_table(values: &Table) -> Self {
        let retention_days = values
            .get("retention_days")
            .and_then(Value::as_integer)
            .unwrap_or(DEFAULT_RETENTION_DAYS);
        let encrypt_at_rest = values
            .get("encrypt_at_rest")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut app_tags = Vec::new();
        if let Some(Value::Table(map)) = values.get("app_tags") {
            for (app, raw) in map {
                let Some(val) = raw.as_str() else {
                    continue;
                };
                let parsed: Vec<String> = val
                    .split(',')
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_owned)
                    .collect();
                if !parsed.is_empty() {
                    app_tags.push((app.to_ascii_lowercase(), parsed));
                }
            }
        }
        Self {
            retention_days,
            encrypt_at_rest,
            app_tags,
        }
    }
}

/// Computes the Unix-ms cutoff older than which unpinned clips expire (`None` when unlimited).
#[must_use]
pub(crate) fn retention_cutoff_ms(now_ms: i64, retention_days: i64) -> Option<i64> {
    if retention_days <= 0 {
        return None;
    }
    let span = retention_days.saturating_mul(MS_PER_DAY);
    let cutoff = now_ms.saturating_sub(span);
    (cutoff > 0).then_some(cutoff)
}

/// True when `text` is a valid JSON object (`{...}`) or array (`[...]`) within the size cap.
///
/// Bare primitives (`42`, `"hi"`, `true`) are intentionally excluded so ordinary text clips are
/// not misclassified as JSON documents.
#[must_use]
pub(crate) fn is_formattable_json(text: &str) -> bool {
    if text.is_empty() || text.len() > MAX_JSON_DETECT_BYTES {
        return false;
    }
    let trimmed = text.trim_start_matches('\u{FEFF}').trim_start();
    if !matches!(trimmed.as_bytes().first(), Some(b'{' | b'[')) {
        return false;
    }
    let mut scratch = String::new();
    format_json(text, &mut scratch).is_ok()
}

/// Pretty-prints a JSON text clip using Flash's built-in JSON formatter.
pub(crate) fn format_clip_json(text: &str) -> Result<String, Error> {
    let mut out = String::new();
    format_json(text, &mut out).map_err(|_| Error::InvalidArgument { what: "json" })?;
    Ok(out)
}

/// Computes the LF-joined automatic tags for a newly captured clip from `[clipboard_history].app_tags`
/// plus `"json"` when the clip is a valid JSON object/array.
#[must_use]
pub(crate) fn compute_auto_tags(
    kind: ClipKind,
    source_app: &str,
    is_json: bool,
    settings: &ClipHistorySettings,
) -> String {
    let mut tags: Vec<String> = Vec::new();
    let app_lower = source_app.to_ascii_lowercase();
    if !app_lower.is_empty() {
        for (rule, rule_tags) in &settings.app_tags {
            let matches = app_lower == *rule
                || app_lower
                    .strip_suffix(rule.as_str())
                    .is_some_and(|prefix| prefix.ends_with('.'));
            if matches {
                for t in rule_tags {
                    push_unique_tag(&mut tags, t);
                }
            }
        }
    }
    if kind == ClipKind::Text && is_json {
        push_unique_tag(&mut tags, "json");
    }
    tags.join("\n")
}

fn push_unique_tag(out: &mut Vec<String>, tag: &str) {
    let trimmed = tag.trim();
    if trimmed.is_empty() {
        return;
    }
    if !out
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(trimmed))
    {
        out.push(trimmed.to_owned());
    }
}

/// True when `tags_lf` (LF-joined clip tags) contains `query_tag` (case-insensitive).
/// An empty `query_tag` matches every clip.
#[must_use]
pub(crate) fn clip_matches_tag(tags_lf: &str, query_tag: &str) -> bool {
    let needle = query_tag.trim();
    if needle.is_empty() {
        return true;
    }
    tags_lf
        .split('\n')
        .any(|t| !t.is_empty() && t.eq_ignore_ascii_case(needle))
}

/// A `ClipView` narrowed to a `clip_kinds` bitmask and/or non-empty tag filter.
pub(crate) struct FilteredClipView {
    pub(crate) inner: Arc<ClipView>,
    pub(crate) clip_kinds: u32,
    pub(crate) tag: String,
}

impl PluginView for FilteredClipView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        self.inner
            .search_with_filter(q, out, self.clip_kinds, &self.tag);
    }

    fn search_slow<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        // Contentless FTS has no tag column; tag-filtered queries answer from the RAM mirror.
        if self.tag.is_empty() {
            super::fts::search(&self.inner, q, out, self.clip_kinds);
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        self.inner.row(hit, input, scratch)
    }

    fn marks_atoms_in_title(&self) -> bool {
        true
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.inner.slot_of(stable_id)
    }
}

impl ClipboardPlugin {
    /// Returns the active clipboard cipher when at-rest encryption is enabled.
    pub(crate) fn active_cipher(&self) -> Option<Arc<ClipCipher>> {
        self.cipher.load().as_ref().clone()
    }

    /// Returns the cipher required for writing a clipboard record.
    /// When `encrypt_at_rest` is enabled and no cipher is loaded yet, retries loading the key
    /// from the OS secret store and fails closed (refusing plaintext writes) if still unavailable.
    pub(crate) fn require_write_cipher(
        &self,
        encrypt_at_rest: bool,
    ) -> Result<Option<Arc<ClipCipher>>, Error> {
        if let Some(c) = self.active_cipher() {
            return Ok(Some(c));
        }
        if !encrypt_at_rest {
            return Ok(None);
        }
        let att = self.attached()?;
        if let Some(host) = att.host_services.as_ref()
            && let Ok(c) = ClipCipher::load_or_create(host)
        {
            let arc = Arc::new(c);
            self.cipher.store(Arc::new(Some(Arc::clone(&arc))));
            return Ok(Some(arc));
        }
        let err = Error::Io {
            context: "clipboard encryption key unavailable",
            source: std::io::Error::other(
                "clipboard encryption is enabled but the OS keychain key could not be loaded",
            ),
        };
        att.shared.post(crate::notice::Notice::Error(Error::Io {
            context: "clipboard encryption key unavailable",
            source: std::io::Error::other(
                "clipboard encryption is enabled but the OS keychain key could not be loaded",
            ),
        }));
        Err(err)
    }

    /// Decrypts a stored column when it carries an encrypted prefix; passes plaintext through.
    pub(crate) fn decrypt_stored_text(
        &self,
        hash: &[u8; 32],
        column: &str,
        stored: &str,
    ) -> Result<String, Error> {
        if !is_encrypted_text(stored) {
            return Ok(stored.to_owned());
        }
        let Some(cipher) = self.active_cipher() else {
            return Err(Error::Io {
                context: "decrypting clipboard entry",
                source: std::io::Error::other("clipboard encryption key is unavailable"),
            });
        };
        super::crypto::decrypt_column(&cipher, hash, column, stored)
    }

    /// Decrypts a loaded [`ClipRow`] using the active cipher, returning `None` if unreadable.
    pub(crate) fn decrypt_row(&self, mut row: ClipRow) -> Option<ClipRow> {
        let cipher = self.active_cipher();
        decrypt_clip_row(&mut row, cipher.as_deref()).then_some(row)
    }

    /// Loads or creates the startup cipher only when encryption is enabled or rows are encrypted.
    pub(crate) fn init_startup_cipher(
        &self,
        rows: &mut Vec<ClipRow>,
        encrypt_at_rest: bool,
        host: Option<&Arc<dyn HostServices>>,
    ) {
        let any_encrypted = rows.iter().any(row_has_encrypted_fields);
        if !encrypt_at_rest && !any_encrypted {
            return;
        }
        let loaded = host.and_then(|h| {
            if encrypt_at_rest {
                ClipCipher::load_or_create(h).ok()
            } else {
                ClipCipher::load_existing(h).ok().flatten()
            }
        });
        let cipher = loaded.map(Arc::new);
        if let Some(ref c) = cipher {
            self.cipher.store(Arc::new(Some(Arc::clone(c))));
        }
        rows.retain_mut(|row| decrypt_clip_row(row, cipher.as_deref()));
    }

    /// Resolves a side-file path for `clip_get`, decrypting into the ephemeral directory if needed.
    pub(crate) fn resolve_side_file(&self, path: &Path, ephemeral_dir: &Path) -> Option<PathBuf> {
        let cipher = self.active_cipher();
        materialize_side_file(path, cipher.as_deref(), ephemeral_dir)
    }

    /// Handles `[clipboard_history]` live settings updates: retention pruning and encryption toggle.
    pub(crate) fn on_history_settings_changed(&self, values: &Table) -> Result<Reply, Error> {
        let prev = self.history_settings.load_full();
        let next = ClipHistorySettings::from_table(values);
        let encrypt_changed = prev.encrypt_at_rest != next.encrypt_at_rest;
        let retention_changed = prev.retention_days != next.retention_days;
        let mut changed_mirror = false;

        if encrypt_changed {
            if let Err(err) = self.migrate_encryption(next.encrypt_at_rest) {
                if let Some(att) = self.attached.get() {
                    att.shared.post(crate::notice::Notice::Error(Error::Io {
                        context: "migrating clipboard encryption",
                        source: std::io::Error::other(err.to_string()),
                    }));
                }
                return Err(err);
            }
            changed_mirror = true;
        }
        self.history_settings.store(Arc::new(next.clone()));

        if retention_changed
            && let Some(att) = self.attached.get()
            && let Some(cutoff) = retention_cutoff_ms(att.clock.now_ms(), next.retention_days)
        {
            let _ = self.clear(flash_store::ClipClear::UnpinnedLastUsedBefore(cutoff));
            self.last_auto_prune_ms
                .store(att.clock.now_ms(), Ordering::Release);
            changed_mirror = true;
        }
        Ok(if changed_mirror {
            Reply::Changed
        } else {
            Reply::None
        })
    }

    /// Migrates all stored clipboard rows and side files to encrypted (`true`) or plaintext (`false`).
    fn migrate_encryption(&self, encrypt: bool) -> Result<(), Error> {
        let att = self.attached()?;
        let cipher = if encrypt {
            if let Some(existing) = self.active_cipher() {
                existing
            } else {
                let host = att.host_services.as_ref().ok_or_else(|| Error::Io {
                    context: "enabling clipboard encryption",
                    source: std::io::Error::other("OS keychain host services are unavailable"),
                })?;
                Arc::new(ClipCipher::load_or_create(host)?)
            }
        } else if let Some(existing) = self.active_cipher() {
            existing
        } else if let Some(host) = att.host_services.as_ref() {
            match ClipCipher::load_existing(host)? {
                Some(c) => Arc::new(c),
                None => return Ok(()),
            }
        } else {
            return Ok(());
        };
        let _guard = lock(&self.lock);
        att.writer
            .migrate_clip_encryption(Arc::clone(&cipher), encrypt)?;
        if encrypt {
            self.cipher.store(Arc::new(Some(cipher)));
        } else {
            self.cipher.store(Arc::new(None));
        }
        att.shared.mark_stale();
        Ok(())
    }

    /// Runs an hourly-throttled unpinned retention prune during capture (under `self.lock`).
    pub(crate) fn maybe_auto_prune_locked(&self, now_ms: i64) {
        let retention_days = self.history_settings.load().retention_days;
        let Some(cutoff) = retention_cutoff_ms(now_ms, retention_days) else {
            return;
        };
        let last = self.last_auto_prune_ms.load(Ordering::Acquire);
        if last > 0 && now_ms.saturating_sub(last) < AUTO_PRUNE_INTERVAL_MS {
            return;
        }
        self.last_auto_prune_ms.store(now_ms, Ordering::Release);
        let Some(att) = self.attached.get() else {
            return;
        };
        let current = self.current.load_full();
        let next = current.retain(|_, used, pinned| pinned || used >= cutoff, self.cap());
        self.current.store(Arc::new(next));
        att.writer.prune_expired_clips(cutoff);
    }

    /// Formats a valid JSON text clip and returns `Action::CopyText(formatted)`.
    pub(crate) fn activate_copy_formatted_json(&self, stable_id: &str) -> Result<Action, Error> {
        let clip = self.get(stable_id)?;
        if clip.kind != ClipKind::Text {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let formatted = format_clip_json(&clip.text)?;
        Ok(Action::CopyText(formatted))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_detection_accepts_objects_and_arrays_only() {
        assert!(is_formattable_json(r#"{"a":1,"b":[2,3]}"#));
        assert!(is_formattable_json("  [1, 2, 3] "));
        assert!(!is_formattable_json("42"));
        assert!(!is_formattable_json("\"hello\""));
        assert!(!is_formattable_json("{broken"));
        assert!(!is_formattable_json("plain text"));
    }

    #[test]
    fn auto_tags_match_exact_and_bundle_suffix_and_add_json() {
        let settings = ClipHistorySettings {
            retention_days: 90,
            encrypt_at_rest: false,
            app_tags: vec![
                (
                    "com.microsoft.vscode".into(),
                    vec!["code".into(), "dev".into()],
                ),
                ("terminal".into(), vec!["shell".into()]),
            ],
        };
        assert_eq!(
            compute_auto_tags(ClipKind::Text, "com.microsoft.VSCode", true, &settings),
            "code\ndev\njson"
        );
        assert_eq!(
            compute_auto_tags(ClipKind::Text, "com.apple.Terminal", false, &settings),
            "shell"
        );
        assert!(clip_matches_tag("code\ndev\njson", "DEV"));
        assert!(clip_matches_tag("code\ndev\njson", "json"));
        assert!(!clip_matches_tag("code\ndev", "json"));
        assert!(clip_matches_tag("", ""));
    }

    #[test]
    fn retention_cutoff_handles_unlimited_and_days() {
        assert_eq!(retention_cutoff_ms(10_000_000_000, 0), None);
        assert_eq!(
            retention_cutoff_ms(10 * MS_PER_DAY, 7),
            Some(3 * MS_PER_DAY)
        );
    }
}
