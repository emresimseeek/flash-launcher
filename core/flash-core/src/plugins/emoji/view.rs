//! Zero-alloc static search view and UTS #51 Fitzpatrick skin-tone rendering for `EmojiPlugin`.

use flash_search::{
    Hit, KeySource, NO_KEY, Query, Sink, Tier, push_alias_hits, search_source, word_starts_of,
};

use super::data::{EMOJIS, EmojiEntry};
use super::{EmojiCategory, SkinTone};
use crate::abi::{PluginId, RecordKind};
use crate::plugin::{PluginView, Row, RowInput, RowScratch};

const KEYS_PER_ENTRY: usize = 5;

/// Static zero-allocation `KeySource` adapter directly over [`EMOJIS`].
struct EmojiKeys {
    category: EmojiCategory,
}

impl EmojiKeys {
    fn entry(slot: u32) -> Option<&'static EmojiEntry> {
        EMOJIS.get(slot as usize)
    }
}

impl<'v> KeySource<'v> for EmojiKeys {
    fn len_keys(&self) -> usize {
        EMOJIS.len() * KEYS_PER_ENTRY
    }

    fn key(&self, i: u32) -> &'v str {
        let slot = (i as usize) / KEYS_PER_ENTRY;
        let field = (i as usize) % KEYS_PER_ENTRY;
        let Some(entry) = EMOJIS.get(slot) else {
            return "";
        };
        match field {
            0 => entry.name_en,
            1 => entry.keywords_en,
            2 => entry.keywords_tr_folded,
            3 => entry.category_folded,
            4 => entry.glyph,
            _ => "",
        }
    }

    fn slot_of(&self, i: u32) -> u32 {
        i / u32::try_from(KEYS_PER_ENTRY).unwrap_or(5)
    }

    fn len_items(&self) -> usize {
        EMOJIS.len()
    }

    fn title_key(&self, slot: u32) -> u32 {
        slot.saturating_mul(u32::try_from(KEYS_PER_ENTRY).unwrap_or(5))
    }

    fn word_starts(&self, i: u32) -> u64 {
        word_starts_of(self.key(i))
    }

    fn title_len(&self, slot: u32) -> u16 {
        Self::entry(slot).map_or(0, |e| u16::try_from(e.name_en.len()).unwrap_or(u16::MAX))
    }

    fn admits(&self, slot: u32) -> bool {
        let Some(wanted) = self.category.category_name() else {
            return true;
        };
        Self::entry(slot).is_some_and(|e| e.category == wanted)
    }
}

/// Applies `tone` to `glyph` per Unicode UTS #51, stripping an immediate `\u{FE0F}` variation
/// selector on the modifier base and inserting `\u{1F3FB}..=\u{1F3FF}` before any `\u{200D}`.
pub(crate) fn apply_skin_tone(
    glyph: &str,
    supports_skin_tone: bool,
    tone: SkinTone,
    out: &mut String,
) {
    let Some(modifier) = tone.modifier_char().filter(|_| supports_skin_tone) else {
        out.push_str(glyph);
        return;
    };
    let mut chars = glyph.chars().peekable();
    let Some(first) = chars.next() else {
        return;
    };
    out.push(first);
    if chars.peek() == Some(&'\u{FE0F}') {
        let _ = chars.next();
    }
    out.push(modifier);
    for ch in chars {
        out.push(ch);
    }
}

const fn is_skin_tone_modifier(ch: char) -> bool {
    matches!(ch, '\u{1F3FB}'..='\u{1F3FF}')
}

fn find_toned_raw_glyph(raw: &str) -> Option<(u32, &'static EmojiEntry)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !trimmed.chars().any(is_skin_tone_modifier) {
        return None;
    }
    let mut stripped_buf = [0_u8; 32];
    let mut len = 0usize;
    for ch in trimmed.chars().filter(|&c| !is_skin_tone_modifier(c)) {
        let encoded = ch.len_utf8();
        if len + encoded > stripped_buf.len() {
            return None;
        }
        ch.encode_utf8(&mut stripped_buf[len..]);
        len += encoded;
    }
    let stripped = std::str::from_utf8(&stripped_buf[..len]).ok()?;
    for (idx, entry) in EMOJIS.iter().enumerate() {
        if glyph_matches_ignoring_vs16_base(entry.glyph, stripped) {
            return u32::try_from(idx).ok().map(|slot| (slot, entry));
        }
    }
    None
}

fn glyph_matches_ignoring_vs16_base(base: &str, stripped_query: &str) -> bool {
    if base == stripped_query {
        return true;
    }
    let mut a = base.chars();
    let mut b = stripped_query.chars();
    let (Some(a0), Some(b0)) = (a.next(), b.next()) else {
        return false;
    };
    if a0 != b0 {
        return false;
    }
    let mut a_rest = a.peekable();
    if a_rest.peek() == Some(&'\u{FE0F}') {
        let _ = a_rest.next();
    }
    a_rest.eq(b)
}

/// Snapshot view of the emoji catalog for a query, carrying only the active skin tone
/// and optional category filter.
#[derive(Debug, Clone, Copy)]
pub struct EmojiView {
    pub(super) tone: SkinTone,
    pub(super) category: EmojiCategory,
}

impl EmojiView {
    /// Creates a lightweight view snapshot carrying only the active `tone` (zero allocation).
    #[must_use]
    pub const fn new(tone: SkinTone) -> Self {
        Self {
            tone,
            category: EmojiCategory::All,
        }
    }

    /// Creates a view snapshot filtered to one category.
    #[must_use]
    pub const fn with_category(tone: SkinTone, category: EmojiCategory) -> Self {
        Self { tone, category }
    }

    fn build_row(self, slot: u32, scratch: &mut RowScratch) -> Option<Row<'_>> {
        let entry = EMOJIS.get(slot as usize)?;
        apply_skin_tone(
            entry.glyph,
            entry.supports_skin_tone,
            self.tone,
            &mut scratch.title,
        );
        Some(Row {
            kind: RecordKind::Emoji,
            title: &scratch.title,
            subtitle: entry.name_en,
            icon_key: "",
            accessory: entry.category,
            stable_id: entry.id,
            title_is_key: false,
            arg: "",
        })
    }
}

impl PluginView for EmojiView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let wanted = self.category.category_name();
        if q.folded.is_empty() {
            for (idx, entry) in EMOJIS.iter().enumerate() {
                if idx.is_multiple_of(256) && out.cancelled() {
                    return;
                }
                if wanted.is_some_and(|cat| entry.category != cat) {
                    continue;
                }
                let Ok(slot) = u32::try_from(idx) else {
                    break;
                };
                let (pick, frecency) = q.boosts.get(slot);
                out.push(Hit {
                    tier: Tier::Exact,
                    score: 0,
                    title_len: 0,
                    key: "",
                    plugin: PluginId::EMOJI,
                    slot,
                    key_index: NO_KEY,
                    pick,
                    frecency,
                    exactness: 0,
                });
            }
            return;
        }
        if let Some((slot, entry)) = find_toned_raw_glyph(q.raw) {
            if wanted.is_some_and(|cat| entry.category != cat) {
                return;
            }
            let (pick, frecency) = q.boosts.get(slot);
            out.push(Hit {
                tier: Tier::Exact,
                score: u16::MAX,
                title_len: u16::try_from(entry.name_en.len()).unwrap_or(u16::MAX),
                key: entry.glyph,
                plugin: PluginId::EMOJI,
                slot,
                key_index: NO_KEY,
                pick,
                frecency,
                exactness: 1,
            });
            return;
        }
        let keys = EmojiKeys {
            category: self.category,
        };
        let total = keys.len_keys();
        let step = (q.chunk / KEYS_PER_ENTRY).max(1) * KEYS_PER_ENTRY;
        let mut start = 0usize;
        while start < total {
            if out.cancelled() {
                return;
            }
            let end = (start + step).min(total);
            let range =
                u32::try_from(start).unwrap_or(u32::MAX)..u32::try_from(end).unwrap_or(u32::MAX);
            search_source(&keys, PluginId::EMOJI, range, q, out);
            start = end;
        }
        push_alias_hits(&keys, PluginId::EMOJI, q, out);
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        self.build_row(hit.slot, scratch)
    }

    fn slot_of(&self, stable_id: &str) -> Option<u32> {
        EMOJIS
            .iter()
            .position(|e| e.id == stable_id)
            .and_then(|idx| u32::try_from(idx).ok())
    }

    fn item_row<'a>(&'a self, slot: u32, scratch: &'a mut RowScratch) -> Option<Row<'a>> {
        self.build_row(slot, scratch)
    }
}
