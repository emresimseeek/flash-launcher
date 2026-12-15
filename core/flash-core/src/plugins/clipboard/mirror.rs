//! The RAM mirror of the newest clips: one immutable snapshot per change.
//!
//! Slots are positions in the snapshot, not recency ranks: a touch (a repeat copy, a paste) only
//! copies the per-slot metadata and shares the key text, so it costs microseconds. Adding or
//! removing an item rebuilds the key set by copying the already folded keys, never folding again.

use std::cmp::Ordering;
use std::sync::Arc;

use flash_search::{
    Hit, KeySet, Pass, Query, RecencyKeys, Sink, Tier, search_keys_by_recency,
    search_substrings_by_recency, tier_of,
};
use flash_store::ClipRow;

/// Headroom added to the mirror arena capacity on rebuild so one newly added clip fits without
/// reallocating.
const ARENA_SLACK_BYTES: usize = 256;

use super::disk::ClipDisk;
use super::{
    ClipKind, DISK_SLOT, FALLBACK_HEAD_BYTES, KEY_BYTES, KEY_CHARS, MIRROR_KEY_BYTES, hex,
};
use crate::abi::{PluginId, RecordKind};
use crate::plugin::{PluginView, Row, RowInput, RowScratch};
use crate::plugins::PREVIEW_CHARS;

/// A clip about to enter the mirror, with its key already folded.
#[derive(Debug, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent per-clip metadata flags in the RAM mirror"
)]
pub(crate) struct Entry {
    pub(crate) hash: [u8; 32],
    pub(crate) last_used_at: i64,
    pub(crate) key: String,
    pub(crate) word_starts: u64,
    pub(crate) title: String,
    pub(crate) user_title: String,
    pub(crate) icon_key: String,
    pub(crate) kind: ClipKind,
    pub(crate) formats: u8,
    pub(crate) text_bytes: u32,
    pub(crate) can_save_as_snippet: bool,
    pub(crate) pinned: bool,
    pub(crate) head_is_whole: bool,
    pub(crate) has_image_text: bool,
    pub(crate) is_json: bool,
    pub(crate) tags: String,
}

/// Per-slot metadata read by `ClipboardPlugin::row_actions` from RAM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent per-clip metadata flags read by row_actions"
)]
pub(crate) struct SlotMeta {
    pub(crate) kind: ClipKind,
    pub(crate) pinned: bool,
    pub(crate) formats: u8,
    pub(crate) text_bytes: u32,
    pub(crate) can_save_as_snippet: bool,
    pub(crate) has_image_text: bool,
    pub(crate) is_json: bool,
}

impl Entry {
    /// The same entry, last used at `last_used_at`.
    pub(crate) fn at(mut self, last_used_at: i64) -> Entry {
        self.last_used_at = last_used_at;
        self
    }
}

/// The first `KEY_CHARS` chars of `text` (prefixed by `user_title` when non-empty), folded,
/// cut to `KEY_BYTES` at a char boundary, and the word-start bitmap of the fold.
pub(crate) fn fold_key_with_title(user_title: &str, text: &str) -> (String, u64) {
    if user_title.is_empty() {
        return fold_key(text);
    }
    let mut combined = String::with_capacity(user_title.len() + 1 + text.len().min(KEY_BYTES));
    combined.push_str(user_title);
    if !text.is_empty() {
        combined.push(' ');
        let end = text
            .char_indices()
            .nth(KEY_CHARS)
            .map_or(text.len(), |(i, _)| i);
        combined.push_str(text.get(..end).unwrap_or(""));
    }
    fold_key(&combined)
}

/// The first `KEY_CHARS` chars of `text`, folded, cut to `KEY_BYTES` at a char boundary, and the
/// word-start bitmap of the fold.
pub(crate) fn fold_key(text: &str) -> (String, u64) {
    let end = text
        .char_indices()
        .nth(KEY_CHARS)
        .map_or(text.len(), |(i, _)| i);
    let mut one = KeySet::builder();
    one.push_item(text.get(..end).unwrap_or(""), &[]);
    let set = one.build();
    let key = set.key(0);
    let cut = key.floor_char_boundary(KEY_BYTES);
    (key.get(..cut).unwrap_or("").to_owned(), set.word_starts(0))
}

/// The first line with a non-space char, whitespace runs as one space, trimmed, cut at
/// [`PREVIEW_CHARS`] chars plus "…".
pub(crate) fn preview(text: &str, out: &mut String) {
    out.clear();
    let Some(line) = text.lines().find(|l| l.chars().any(|c| !c.is_whitespace())) else {
        return;
    };
    let mut chars = 0_usize;
    let mut push = |c: char| -> bool {
        if chars == PREVIEW_CHARS {
            out.push('…');
            return false;
        }
        out.push(c);
        chars += 1;
        true
    };
    let mut space = false;
    for c in line.trim().chars() {
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if space {
            if !push(' ') {
                return;
            }
            space = false;
        }
        if !push(c) {
            return;
        }
    }
}

/// "name" or "name and N more" for a files clip whose text starts with the first path.
pub(crate) fn files_title(first_path: &str, more: u64, out: &mut String) {
    out.clear();
    let trimmed = first_path.trim_end_matches(['/', '\\']);
    let name = trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or(first_path);
    out.push_str(name);
    if more > 0 {
        out.push_str(" and ");
        out.push_str(&more.to_string());
        out.push_str(" more");
    }
}

/// The relative icon key of an image clip: the app resolves it against the data folder.
pub(crate) fn image_icon_key(hash: &[u8; 32]) -> String {
    format!("images/{}.png", hex(hash))
}

/// The icon key of a clip: the image's relative path for image clips, or `source_app` otherwise.
pub(crate) fn icon_key_of(kind: ClipKind, hash: &[u8; 32], source_app: &str) -> String {
    if kind == ClipKind::Image {
        image_icon_key(hash)
    } else {
        source_app.to_owned()
    }
}

/// "Image 1280×720", or "Image" when the size is unknown (an older clip, a bad header).
pub(crate) fn image_title(width: u32, height: u32, out: &mut String) {
    use std::fmt::Write as _;
    out.clear();
    out.push_str("Image");
    if width > 0 && height > 0 {
        let _ = write!(out, " {width}\u{d7}{height}");
    }
}

pub(crate) use crate::clock::age_of;

/// The shown title of a clip, from its text head and, for an image, its size.
pub(crate) fn title_of(
    kind: ClipKind,
    text_head: &str,
    line_breaks: u64,
    (width, height): (u32, u32),
    out: &mut String,
) {
    match kind {
        ClipKind::Text => preview(text_head, out),
        ClipKind::Image => image_title(width, height, out),
        ClipKind::Files => {
            files_title(text_head.split('\n').next().unwrap_or(""), line_breaks, out);
        }
    }
}

/// A mirror entry for a stored row (start-up, a disk clip that was picked).
pub(crate) fn entry_from_row(row: &ClipRow) -> Entry {
    let kind = ClipKind::from_u8(row.kind).unwrap_or(ClipKind::Text);
    let (key, word_starts) = fold_key_with_title(&row.title, &row.text_head);
    let mut title = String::new();
    title_of(
        kind,
        &row.text_head,
        u64::from(row.line_breaks),
        (row.width, row.height),
        &mut title,
    );
    let icon_key = icon_key_of(kind, &row.hash, &row.source_app);
    let can_save_as_snippet = kind == ClipKind::Text
        && row.text_bytes > 0
        && (row.text_bytes as usize) <= crate::plugins::snippets::MAX_TEXT_BYTES
        && !row
            .text_head
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'));
    let is_json = kind == ClipKind::Text
        && row.head_is_whole
        && super::intelligence::is_formattable_json(&row.text_head);
    Entry {
        hash: row.hash,
        last_used_at: row.last_used_at,
        key,
        word_starts,
        title,
        user_title: row.title.clone(),
        icon_key,
        kind,
        formats: row.formats,
        text_bytes: row.text_bytes,
        can_save_as_snippet,
        pinned: row.pinned,
        head_is_whole: row.head_is_whole,
        has_image_text: row.has_image_text,
        is_json,
        tags: row.tags.clone(),
    }
}

/// The per-slot fields of a mirror item; strings live in the shared arena.
#[derive(Debug, Clone, Copy)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent per-slot metadata flags packed beside arena offsets"
)]
pub(super) struct SlotFields {
    pub(super) hash: [u8; 32],
    pub(super) last_used_at: i64,
    pub(super) kind: u8,
    formats: u8,
    pub(super) pinned: bool,
    head_is_whole: bool,
    can_save_as_snippet: bool,
    has_image_text: bool,
    is_json: bool,
    text_bytes: u32,
    // Arena ranges (start, end).
    pub(super) title: (u32, u32),
    user_title: (u32, u32),
    pub(super) icon_key: (u32, u32),
    pub(super) hex: (u32, u32),
    pub(super) tags: (u32, u32),
}

impl SlotFields {
    fn is_image(self) -> bool {
        self.kind == ClipKind::Image as u8
    }

    pub(super) fn kind_matches(self, clip_kinds: u32) -> bool {
        clip_kinds == 0 || ((1_u32 << u32::from(self.kind.saturating_sub(1))) & clip_kinds) != 0
    }
}

/// One immutable snapshot of the mirror.
pub struct ClipView {
    pub(super) keys: Arc<KeySet>,
    arena: Arc<str>,
    pub(super) slots: Vec<SlotFields>,
    // `last_used_at` as f64 by slot: the recency `search_*_by_recency` order by.
    recency: Vec<f64>,
    // Slots newest first, by (last_used_at desc, hash asc).
    pub(super) order: Vec<u32>,
    // Pinned slots newest first, at most `MAX_PINNED_CLIPS`.
    pinned_slots: Vec<u32>,
    // Sorted by hash, for lookups with no hashing.
    by_hash: Arc<Vec<([u8; 32], u32)>>,
    disk: Arc<ClipDisk>,
}

/// Where an item of a rebuilt view comes from.
enum Source<'e> {
    Old(u32),
    New(&'e Entry),
}

fn range(arena: &mut String, text: &str) -> (u32, u32) {
    let start = u32::try_from(arena.len()).unwrap_or(u32::MAX);
    arena.push_str(text);
    (start, u32::try_from(arena.len()).unwrap_or(u32::MAX))
}

impl ClipView {
    pub(crate) fn empty(disk: Arc<ClipDisk>) -> ClipView {
        ClipView {
            keys: Arc::new(KeySet::default()),
            arena: Arc::from(""),
            slots: Vec::new(),
            recency: Vec::new(),
            order: Vec::new(),
            pinned_slots: Vec::new(),
            by_hash: Arc::new(Vec::new()),
            disk,
        }
    }

    /// The mirror of the newest `cap` rows (start-up).
    pub(crate) fn from_rows(rows: &[ClipRow], cap: usize, disk: Arc<ClipDisk>) -> ClipView {
        let mut entries: Vec<Entry> = rows.iter().map(entry_from_row).collect();
        entries.sort_by(|a, b| newest_first((a.last_used_at, &a.hash), (b.last_used_at, &b.hash)));
        entries.dedup_by(|a, b| a.hash == b.hash);
        let empty = ClipView::empty(disk);
        empty.rebuild(entries.iter().map(Source::New), cap)
    }

    /// The start-up build on its own, for the `mirror_build_2000` bench: the mirror of the newest
    /// `cap` of `rows`, with no disk attached.
    #[must_use]
    pub fn from_loaded_rows(rows: &[ClipRow], cap: usize) -> ClipView {
        ClipView::from_rows(rows, cap, Arc::new(ClipDisk::default()))
    }

    pub(super) fn text(&self, (start, end): (u32, u32)) -> &str {
        self.arena.get(start as usize..end as usize).unwrap_or("")
    }

    /// Items held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// True when the mirror holds nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// The slot holding this hash.
    pub(crate) fn slot_of_hash(&self, hash: &[u8; 32]) -> Option<u32> {
        self.by_hash
            .binary_search_by(|(h, _)| h.cmp(hash))
            .ok()
            .and_then(|i| self.by_hash.get(i))
            .map(|(_, slot)| *slot)
    }

    pub(crate) fn last_used_at(&self, slot: u32) -> i64 {
        self.slots.get(slot as usize).map_or(0, |m| m.last_used_at)
    }

    pub(crate) fn slot_meta(&self, slot: u32) -> Option<SlotMeta> {
        let m = self.slots.get(slot as usize)?;
        Some(SlotMeta {
            kind: ClipKind::from_u8(m.kind)?,
            pinned: m.pinned,
            formats: m.formats,
            text_bytes: m.text_bytes,
            can_save_as_snippet: m.can_save_as_snippet,
            has_image_text: m.has_image_text,
            is_json: m.is_json,
        })
    }

    pub(super) fn slot_matches(&self, slot: u32, clip_kinds: u32, tag: &str) -> bool {
        let Some(m) = self.slots.get(slot as usize) else {
            return false;
        };
        m.kind_matches(clip_kinds) && super::intelligence::clip_matches_tag(self.text(m.tags), tag)
    }

    /// Up to `max` clip hashes in recency order (newest first, ignoring pins) for Paste Sequentially.
    pub(crate) fn recency_hashes(&self, max: usize) -> Vec<[u8; 32]> {
        self.order
            .iter()
            .take(max)
            .filter_map(|&slot| self.slots.get(slot as usize).map(|m| m.hash))
            .collect()
    }

    /// Hex id of the newest text clip by `last_used_at`, skipping image and file-list clips.
    pub(crate) fn latest_text_hex(&self) -> Option<&str> {
        self.order
            .iter()
            .filter_map(|&slot| self.slots.get(slot as usize))
            .find(|m| m.kind == ClipKind::Text as u8)
            .map(|m| self.text(m.hex))
    }

    /// Hex id of the `offset`-th newest textual clip (text or file-list) by `last_used_at`,
    /// skipping image clips.
    pub(crate) fn nth_textual_hex(&self, offset: usize) -> Option<&str> {
        self.order
            .iter()
            .filter_map(|&slot| self.slots.get(slot as usize))
            .filter(|m| m.kind == ClipKind::Text as u8 || m.kind == ClipKind::Files as u8)
            .nth(offset)
            .map(|m| self.text(m.hex))
    }

    pub(crate) fn has_fts_only_pin(&self, clip_kinds: u32) -> bool {
        self.pinned_slots.iter().any(|&slot| {
            let m = &self.slots[slot as usize];
            !m.head_is_whole && m.kind_matches(clip_kinds)
        })
    }

    /// Hex ids newest first, for tests.
    #[cfg(test)]
    pub(crate) fn hex_newest_first(&self) -> Vec<String> {
        self.order
            .iter()
            .filter_map(|&s| self.slots.get(s as usize))
            .map(|m| self.text(m.hex).to_owned())
            .collect()
    }

    /// The folded key of the item with this hash, for tests.
    #[cfg(test)]
    pub(crate) fn key_of(&self, hash: &[u8; 32]) -> Option<&str> {
        let slot = self.slot_of_hash(hash)?;
        Some(self.keys.key(self.keys.title_key(slot)))
    }

    /// The same items with `slot` used at `now`: the key text, arena and hash index are shared.
    pub(crate) fn touched(&self, slot: u32, now: i64) -> ClipView {
        let mut slots = self.slots.clone();
        if let Some(m) = slots.get_mut(slot as usize) {
            m.last_used_at = m.last_used_at.max(now);
        }
        let (recency, order, pinned_slots) = orders(&slots);
        ClipView {
            keys: Arc::clone(&self.keys),
            arena: Arc::clone(&self.arena),
            slots,
            recency,
            order,
            pinned_slots,
            by_hash: Arc::clone(&self.by_hash),
            disk: Arc::clone(&self.disk),
        }
    }

    /// The same items with `slot`'s pin state changed: key text, arena and hash index are shared.
    pub(crate) fn with_pinned(&self, slot: u32, pinned: bool) -> ClipView {
        let mut slots = self.slots.clone();
        if let Some(m) = slots.get_mut(slot as usize) {
            m.pinned = pinned;
        }
        let (recency, order, pinned_slots) = orders(&slots);
        ClipView {
            keys: Arc::clone(&self.keys),
            arena: Arc::clone(&self.arena),
            slots,
            recency,
            order,
            pinned_slots,
            by_hash: Arc::clone(&self.by_hash),
            disk: Arc::clone(&self.disk),
        }
    }

    /// The same items with `hash`'s `has_image_text` flag updated; shares keys, arena, order and
    /// hash index. Returns `None` if `hash` is not in the mirror or already has that flag.
    pub(crate) fn with_image_text(
        &self,
        hash: &[u8; 32],
        has_image_text: bool,
    ) -> Option<ClipView> {
        let slot = self.slot_of_hash(hash)?;
        if self.slots.get(slot as usize)?.has_image_text == has_image_text {
            return None;
        }
        let mut slots = self.slots.clone();
        slots[slot as usize].has_image_text = has_image_text;
        Some(ClipView {
            keys: Arc::clone(&self.keys),
            arena: Arc::clone(&self.arena),
            slots,
            recency: self.recency.clone(),
            order: self.order.clone(),
            pinned_slots: self.pinned_slots.clone(),
            by_hash: Arc::clone(&self.by_hash),
            disk: Arc::clone(&self.disk),
        })
    }

    /// Clears `has_image_text` on every slot that has it; returns `None` when none was set.
    pub(crate) fn without_any_image_text(&self) -> Option<ClipView> {
        if !self.slots.iter().any(|s| s.has_image_text) {
            return None;
        }
        let mut slots = self.slots.clone();
        for s in &mut slots {
            s.has_image_text = false;
        }
        Some(ClipView {
            keys: Arc::clone(&self.keys),
            arena: Arc::clone(&self.arena),
            slots,
            recency: self.recency.clone(),
            order: self.order.clone(),
            pinned_slots: self.pinned_slots.clone(),
            by_hash: Arc::clone(&self.by_hash),
            disk: Arc::clone(&self.disk),
        })
    }

    fn old_where<'a>(
        &'a self,
        keep: impl Fn(&SlotFields) -> bool + 'a,
    ) -> impl Iterator<Item = Source<'a>> + 'a {
        self.order
            .iter()
            .copied()
            .filter(move |&s| self.slots.get(s as usize).is_some_and(&keep))
            .map(Source::Old)
    }

    /// `entry` as the newest item, the oldest unpinned evicted past the caps.
    pub(crate) fn with_added(&self, entry: &Entry, cap: usize) -> ClipView {
        let mut entry = entry.clone();
        if let Some(slot) = self.slot_of_hash(&entry.hash) {
            let existing = self.slots[slot as usize];
            if !entry.pinned && existing.pinned {
                entry.pinned = true;
            }
            if entry.user_title.is_empty() && existing.user_title.0 != existing.user_title.1 {
                entry.user_title.clear();
                entry.user_title.push_str(self.text(existing.user_title));
                let (key, ws) = fold_key_with_title(&entry.user_title, &entry.key);
                entry.key = key;
                entry.word_starts = ws;
            }
        }
        let old = self.old_where(|m| m.hash != entry.hash);
        self.rebuild(std::iter::once(Source::New(&entry)).chain(old), cap)
    }

    /// Replaces the mirror slot matching `entry.hash` in place (keeping `last_used_at` and order)
    /// after a rename.
    pub(crate) fn with_replaced(&self, entry: &Entry, cap: usize) -> ClipView {
        let old = self.old_where(|m| m.hash != entry.hash);
        self.rebuild(std::iter::once(Source::New(entry)).chain(old), cap)
    }

    /// The items for which `keep(hash, last_used_at, pinned)` holds, newest `cap` unpinned plus
    /// every kept pinned item.
    pub(crate) fn retain(
        &self,
        keep: impl Fn(&[u8; 32], i64, bool) -> bool,
        cap: usize,
    ) -> ClipView {
        let kept = self.old_where(|m| keep(&m.hash, m.last_used_at, m.pinned));
        self.rebuild(kept, cap)
    }

    /// A new view of `sources` in newest-first order: pinned items are never evicted by `cap`,
    /// while `MIRROR_KEY_BYTES` still caps total key RAM.
    #[expect(
        clippy::too_many_lines,
        reason = "rebuilds mirror arena with pinned-first key-byte reservation"
    )]
    fn rebuild<'e>(&self, sources: impl Iterator<Item = Source<'e>>, cap: usize) -> ClipView {
        let collected: Vec<Source<'e>> = sources.collect();
        let source_key = |source: &Source<'e>| -> (&str, u64, u16, bool) {
            match source {
                Source::Old(slot) => {
                    let k = self.keys.title_key(*slot);
                    let pinned = self.slots.get(*slot as usize).is_some_and(|m| m.pinned);
                    (
                        self.keys.key(k),
                        self.keys.word_starts(k),
                        self.keys.title_len(*slot),
                        pinned,
                    )
                }
                Source::New(e) => (
                    e.key.as_str(),
                    e.word_starts,
                    u16::try_from(e.title.len()).unwrap_or(u16::MAX),
                    e.pinned,
                ),
            }
        };
        // Reserve key bytes for pinned clips first so eviction never drops a pinned clip.
        let mut pinned_bytes = 0_usize;
        let mut keep = vec![false; collected.len()];
        for (idx, source) in collected.iter().enumerate() {
            let (key, _, _, pinned) = source_key(source);
            if pinned && pinned_bytes + key.len() <= MIRROR_KEY_BYTES {
                pinned_bytes += key.len();
                keep[idx] = true;
            }
        }
        let mut key_bytes = pinned_bytes;
        let mut unpinned_kept = 0_usize;
        for (idx, source) in collected.iter().enumerate() {
            if keep[idx] {
                continue;
            }
            if unpinned_kept >= cap {
                break;
            }
            let (key, _, _, _) = source_key(source);
            if key_bytes + key.len() > MIRROR_KEY_BYTES {
                break;
            }
            key_bytes += key.len();
            unpinned_kept += 1;
            keep[idx] = true;
        }
        let total = keep.iter().filter(|&&k| k).count();
        let mut builder = KeySet::builder();
        builder.reserve(total, self.arena.len().min(MIRROR_KEY_BYTES));
        let mut arena = String::with_capacity(self.arena.len() + ARENA_SLACK_BYTES);
        let mut slots = Vec::with_capacity(total);
        for (source, kept) in collected.into_iter().zip(keep) {
            if !kept {
                continue;
            }
            let (key, word_starts, title_len, _) = source_key(&source);
            builder.push_folded_item(key, word_starts, title_len);
            let m = match source {
                Source::Old(slot) => {
                    let Some(old) = self.slots.get(slot as usize) else {
                        continue;
                    };
                    SlotFields {
                        title: range(&mut arena, self.text(old.title)),
                        user_title: range(&mut arena, self.text(old.user_title)),
                        icon_key: range(&mut arena, self.text(old.icon_key)),
                        hex: range(&mut arena, self.text(old.hex)),
                        tags: range(&mut arena, self.text(old.tags)),
                        ..*old
                    }
                }
                Source::New(e) => SlotFields {
                    hash: e.hash,
                    last_used_at: e.last_used_at,
                    kind: e.kind as u8,
                    formats: e.formats,
                    pinned: e.pinned,
                    head_is_whole: e.head_is_whole,
                    can_save_as_snippet: e.can_save_as_snippet,
                    has_image_text: e.has_image_text,
                    is_json: e.is_json,
                    text_bytes: e.text_bytes,
                    title: range(&mut arena, &e.title),
                    user_title: range(&mut arena, &e.user_title),
                    icon_key: range(&mut arena, &e.icon_key),
                    hex: range(&mut arena, &hex(&e.hash)),
                    tags: range(&mut arena, &e.tags),
                },
            };
            slots.push(m);
        }
        let mut by_hash: Vec<([u8; 32], u32)> =
            (0_u32..).zip(&slots).map(|(s, m)| (m.hash, s)).collect();
        by_hash.sort_unstable();
        let (recency, order, pinned_slots) = orders(&slots);
        ClipView {
            keys: Arc::new(builder.build()),
            arena: Arc::from(arena),
            slots,
            recency,
            order,
            pinned_slots,
            by_hash: Arc::new(by_hash),
            disk: Arc::clone(&self.disk),
        }
    }

    fn mirror_hit(&self, slot: u32, tier: Tier) -> Hit<'_> {
        let key_index = self.keys.title_key(slot);
        Hit {
            tier,
            score: 0,
            title_len: self.keys.title_len(slot),
            key: self.keys.key(key_index),
            plugin: PluginId::CLIPBOARD,
            slot,
            key_index,
            pick: f64::NEG_INFINITY,
            frecency: self
                .recency
                .get(slot as usize)
                .copied()
                .unwrap_or(f64::NEG_INFINITY),
            exactness: 0,
        }
    }

    /// Pushes the mirror slot of `hash` as an FTS hit. A slot the fast phase already holds
    /// keeps its tier when that is at least Substring, and is raised to Substring when only the
    /// fuzzy fallback held it, so tier, then last use still orders it against disk
    /// hits. Returns false when the hash is not in the mirror.
    pub(crate) fn push_fts_hit<'v>(&'v self, hash: &[u8; 32], out: &mut Sink<'v>) -> bool {
        let Some(slot) = self.slot_of_hash(hash) else {
            return false;
        };
        let tier = if self.slots[slot as usize].pinned {
            Tier::Pinned
        } else {
            Tier::Substring
        };
        out.raise(self.mirror_hit(slot, tier));
        true
    }

    pub(crate) fn disk(&self) -> &ClipDisk {
        &self.disk
    }

    pub(crate) fn search_with_filter<'v>(
        &'v self,
        q: &mut Query<'_>,
        out: &mut Sink<'v>,
        clip_kinds: u32,
        tag: &str,
    ) {
        if q.folded.is_empty() {
            for &slot in &self.pinned_slots {
                if !self.slot_matches(slot, clip_kinds, tag) {
                    continue;
                }
                let mut hit = self.mirror_hit(slot, Tier::Pinned);
                hit.key = "";
                out.push(hit);
            }
            let mut pushed = 0_usize;
            for &slot in &self.order {
                let m = &self.slots[slot as usize];
                if m.pinned || !self.slot_matches(slot, clip_kinds, tag) {
                    continue;
                }
                let mut hit = self.mirror_hit(slot, Tier::Exact);
                hit.key = "";
                out.push(hit);
                pushed += 1;
                if pushed >= out.capacity() {
                    break;
                }
            }
            return;
        }
        let used_fuzzy = if clip_kinds == 0 && tag.is_empty() {
            let matched = search_substrings_by_recency(
                &self.keys,
                PluginId::CLIPBOARD,
                &self.recency,
                q,
                out,
            );
            if matched == 0 && !out.cancelled() {
                search_keys_by_recency(
                    &self.keys,
                    PluginId::CLIPBOARD,
                    RecencyKeys {
                        recency: &self.recency,
                        max_key_bytes: FALLBACK_HEAD_BYTES,
                    },
                    q,
                    out,
                );
                true
            } else {
                false
            }
        } else {
            self.search_filtered(q, out, clip_kinds, tag)
        };
        if !self.pinned_slots.is_empty() && !out.cancelled() {
            self.raise_matching_pins(q, out, clip_kinds, tag, used_fuzzy);
        }
    }

    fn search_filtered<'v>(
        &'v self,
        q: &mut Query<'_>,
        out: &mut Sink<'v>,
        clip_kinds: u32,
        tag: &str,
    ) -> bool {
        let mut matched = 0_usize;
        let chunk = q.chunk.max(1);
        for (index, _) in self.slots.iter().enumerate() {
            if index % chunk == 0 && out.cancelled() {
                return false;
            }
            let slot = u32::try_from(index).unwrap_or(u32::MAX);
            if !self.slot_matches(slot, clip_kinds, tag) {
                continue;
            }
            let key_index = self.keys.title_key(slot);
            let key = self.keys.key(key_index);
            if !q.folded.atoms().all(|atom| key.contains(atom)) {
                continue;
            }
            matched += 1;
            let tier = tier_of(q.folded, key, self.keys.word_starts(key_index), false);
            if out.accepts(tier) {
                out.push(self.mirror_hit(slot, tier));
            }
        }
        if matched > 0 || out.cancelled() {
            return false;
        }
        let mut heads: Vec<(u32, &str)> = Vec::new();
        for (index, _) in self.slots.iter().enumerate() {
            if index % chunk == 0 && out.cancelled() {
                return true;
            }
            let slot = u32::try_from(index).unwrap_or(u32::MAX);
            if !self.slot_matches(slot, clip_kinds, tag) {
                continue;
            }
            let key = self.keys.key(self.keys.title_key(slot));
            let cut = key.floor_char_boundary(FALLBACK_HEAD_BYTES);
            heads.push((slot, key.get(..cut).unwrap_or("")));
        }
        for batch in heads.chunks(chunk) {
            if out.cancelled() {
                break;
            }
            let slices: Vec<&str> = batch.iter().map(|(_, s)| *s).collect();
            q.candidates.clear();
            q.matcher.match_batch(&slices, 0, Pass::Exact, q.candidates);
            for cand in q.candidates.iter() {
                if let Some(&(slot, _)) = batch.get(cand.index as usize) {
                    let mut hit = self.mirror_hit(slot, Tier::Fuzzy);
                    hit.score = cand.score;
                    out.push(hit);
                }
            }
        }
        true
    }

    fn raise_matching_pins<'v>(
        &'v self,
        q: &mut Query<'_>,
        out: &mut Sink<'v>,
        clip_kinds: u32,
        tag: &str,
        used_fuzzy: bool,
    ) {
        let mut fuzzy_pins: Vec<(u32, &str)> = Vec::new();
        for &slot in &self.pinned_slots {
            if !self.slot_matches(slot, clip_kinds, tag) {
                continue;
            }
            let key = self.keys.key(self.keys.title_key(slot));
            if q.folded.atoms().all(|atom| key.contains(atom)) {
                out.raise(self.mirror_hit(slot, Tier::Pinned));
            } else if used_fuzzy {
                let cut = key.floor_char_boundary(FALLBACK_HEAD_BYTES);
                fuzzy_pins.push((slot, key.get(..cut).unwrap_or("")));
            }
        }
        if !fuzzy_pins.is_empty() {
            let slices: Vec<&str> = fuzzy_pins.iter().map(|(_, s)| *s).collect();
            q.candidates.clear();
            q.matcher.match_batch(&slices, 0, Pass::Exact, q.candidates);
            for cand in q.candidates.iter() {
                if let Some(&(slot, _)) = fuzzy_pins.get(cand.index as usize) {
                    let mut hit = self.mirror_hit(slot, Tier::Pinned);
                    hit.score = cand.score;
                    out.raise(hit);
                }
            }
        }
    }
}

/// Recency by slot, slots newest first, and pinned slots newest first.
fn orders(slots: &[SlotFields]) -> (Vec<f64>, Vec<u32>, Vec<u32>) {
    #[expect(
        clippy::cast_precision_loss,
        reason = "Unix ms stay below 2^53 until the year 287 396, so the f64 is exact"
    )]
    let recency: Vec<f64> = slots.iter().map(|m| m.last_used_at as f64).collect();
    let mut order: Vec<u32> = (0..u32::try_from(slots.len()).unwrap_or(u32::MAX)).collect();
    order.sort_unstable_by(|&a, &b| {
        let (ma, mb) = (&slots[a as usize], &slots[b as usize]);
        newest_first((ma.last_used_at, &ma.hash), (mb.last_used_at, &mb.hash))
    });
    let pinned_slots: Vec<u32> = order
        .iter()
        .copied()
        .filter(|&s| slots[s as usize].pinned)
        .collect();
    (recency, order, pinned_slots)
}

/// Newest-first clip order: larger `last_used_at` first, then smaller hash.
fn newest_first(a: (i64, &[u8; 32]), b: (i64, &[u8; 32])) -> Ordering {
    b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1))
}

impl PluginView for ClipView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        self.search_with_filter(q, out, 0, "");
    }

    fn search_slow<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        super::fts::search(self, q, out, 0);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        if hit.slot & DISK_SLOT != 0 {
            return self.disk.row(i64::from(hit.slot & !DISK_SLOT), scratch);
        }
        let m = self.slots.get(hit.slot as usize)?;
        let user_title = self.text(m.user_title);
        let default_title = self.text(m.title);
        let (title, subtitle) = if user_title.is_empty() {
            if m.is_image()
                && let Some(now) = self.disk.now_ms()
            {
                age_of(now, m.last_used_at, &mut scratch.subtitle);
            }
            let scratch: &'a RowScratch = scratch;
            (default_title, scratch.subtitle.as_str())
        } else {
            (user_title, default_title)
        };
        Some(Row {
            kind: RecordKind::Clip,
            title,
            subtitle,
            icon_key: self.text(m.icon_key),
            accessory: "",
            stable_id: self.text(m.hex),
            title_is_key: false,
            arg: "",
        })
    }

    fn marks_atoms_in_title(&self) -> bool {
        true
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        self.slot_of_hash(&super::parse_hex(stable_id)?)
    }
}
