//! Matched ranges of a visible title in UTF-16 units, computed for the final rows
//! only, so nothing is stored per item.

use crate::fold::drive;
use crate::keys::mark_word_start;
use crate::matcher::Matcher;
use crate::query::FoldedQuery;
use crate::tier::{Tier, classify_atom, whole_query_tier};
use crate::to_u32;

/// Buffers `highlight` reuses from row to row.
#[derive(Debug, Default)]
pub struct HighlightScratch {
    folded: String,
    // (first folded byte, UTF-16 offset in the title) of every fold step.
    steps: Vec<(u32, u16)>,
    positions: Vec<u32>,
    ranges: Vec<(u16, u16)>,
}

impl HighlightScratch {
    /// Empty buffers.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn reset(&mut self) {
        self.folded.clear();
        self.steps.clear();
        self.positions.clear();
        self.ranges.clear();
    }

    /// Folds `title` into `self.folded`, records UTF-16 step offsets into `self.steps`, and
    /// returns its word-start bitmap.
    fn fold_steps(&mut self, title: &str) -> u64 {
        let mut word_starts = 0_u64;
        drive::<true>(title, &mut self.folded, |step| {
            mark_word_start(&mut word_starts, step.start, step);
            self.steps.push((
                to_u32(step.start),
                u16::try_from(step.utf16_offset).unwrap_or(u16::MAX),
            ));
        });
        word_starts
    }
}

/// Highlights matched title ranges using a prepared [`Matcher`] and reusable [`HighlightScratch`].
pub struct Highlighter<'a> {
    /// Prepared matcher for fuzzy index lookup.
    pub matcher: &'a mut dyn Matcher,
    /// Reusable per-row highlight buffers.
    pub scratch: &'a mut HighlightScratch,
}

impl Highlighter<'_> {
    /// Writes the matched ranges of `title` as `(start, len)` in UTF-16 units, sorted and
    /// non-overlapping. `key` is the folded key that matched with `tier`; when it is not the title's
    /// own key (an alt-name hit), `out` stays empty because the ranges would describe hidden text.
    pub fn highlight(
        &mut self,
        q: &FoldedQuery,
        tier: Tier,
        key: &str,
        title: &str,
        out: &mut Vec<(u16, u16)>,
    ) {
        out.clear();
        if q.is_empty() {
            return;
        }
        self.scratch.reset();
        let word_starts = self.scratch.fold_steps(title);
        // A case-kept key (a file name) equals its folded title only up to ASCII case; the folded
        // title is always lowercase, so every other key compares exactly as before. From here on only
        // the folded title is read, so both kinds of key get the same ranges.
        if !self.scratch.folded.eq_ignore_ascii_case(key) {
            return;
        }
        let key = self.scratch.folded.as_str();

        // Alias and Pinned rows never describe their title; they are not reached in practice
        // because such rows have `title_is_key == false`.
        match tier {
            Tier::Alias | Tier::Pinned => return,
            Tier::Typo
            | Tier::Fuzzy
            | Tier::Substring
            | Tier::WordStart
            | Tier::Prefix
            | Tier::Exact => {}
        }
        if whole_query_tier(q, key).is_some() {
            self.scratch
                .positions
                .extend(q.text().char_indices().map(|(i, _)| to_u32(i)));
        } else if tier > Tier::Fuzzy {
            for atom in q.atoms() {
                classify_atom(
                    atom,
                    key,
                    word_starts,
                    true,
                    Some(&mut self.scratch.positions),
                );
            }
        } else if !self.matcher.indices(key, &mut self.scratch.positions) {
            return;
        }

        write_ranges(
            title,
            &self.scratch.steps,
            &self.scratch.positions,
            &mut self.scratch.ranges,
            out,
        );
    }
}

/// Writes the matched ranges of a title that does not double as the matched key: where each atom first occurs in the folded title, as `(start, len)` in UTF-16
/// units, sorted and merged. An atom absent from the title adds no range, so the ranges always
/// describe visible text.
pub fn highlight_atoms(
    q: &FoldedQuery,
    title: &str,
    scratch: &mut HighlightScratch,
    out: &mut Vec<(u16, u16)>,
) {
    out.clear();
    if q.is_empty() {
        return;
    }
    scratch.reset();
    let _ = scratch.fold_steps(title);
    for atom in q.atoms() {
        if let Some(at) = scratch.folded.find(atom) {
            scratch
                .positions
                .extend(atom.char_indices().map(|(i, _)| to_u32(at + i)));
        }
    }
    write_ranges(
        title,
        &scratch.steps,
        &scratch.positions,
        &mut scratch.ranges,
        out,
    );
}

/// Maps folded byte positions back to UTF-16 ranges of `title` through the fold steps, then sorts
/// and merges them into `out`.
fn write_ranges(
    title: &str,
    steps: &[(u32, u16)],
    positions: &[u32],
    ranges: &mut Vec<(u16, u16)>,
    out: &mut Vec<(u16, u16)>,
) {
    let title_end = visible_end(title);
    for &p in positions {
        let i = steps.partition_point(|s| s.0 <= p);
        let Some(step) = i.checked_sub(1) else {
            continue;
        };
        let start = steps[step].1;
        let end = steps.get(step + 1).map_or(title_end, |s| s.1);
        if end > start {
            ranges.push((start, end));
        }
    }
    ranges.sort_unstable();
    for &(start, end) in ranges.iter() {
        match out.last_mut() {
            Some((s, len)) if u32::from(*s) + u32::from(*len) >= u32::from(start) => {
                let merged_end = (u32::from(*s) + u32::from(*len)).max(u32::from(end));
                *len = u16::try_from(merged_end - u32::from(*s)).unwrap_or(u16::MAX);
            }
            _ => out.push((start, end - start)),
        }
    }
}

/// UTF-16 length of `title` without trailing whitespace (the fold trims it).
fn visible_end(title: &str) -> u16 {
    let trimmed = title.trim_end();
    u16::try_from(trimmed.encode_utf16().count()).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod tests {
    use super::{HighlightScratch, Highlighter};
    use crate::matcher::{DefaultMatcher, Matcher};
    use crate::query::FoldedQuery;
    use crate::test_support::key_set;
    use crate::tier::{Tier, tier_and_exactness, tier_of};

    fn ranges(query: &str, title: &str) -> Vec<(u16, u16)> {
        let set = key_set(&[title]);
        let mut q = FoldedQuery::new();
        q.set(query);
        let mut m = DefaultMatcher::new();
        m.prepare(&q);
        let tier = tier_of(&q, set.key(0), set.word_starts(0), false);
        let mut out = vec![(9, 9)];
        let mut scratch = HighlightScratch::new();
        Highlighter {
            matcher: &mut m,
            scratch: &mut scratch,
        }
        .highlight(&q, tier, set.key(0), title, &mut out);
        out
    }

    #[test]
    fn contiguous() {
        assert_eq!(ranges("saf", "Safari"), [(0, 3)]);
        assert_eq!(ranges("chrome", "Google Chrome"), [(7, 6)]);
        assert_eq!(ranges("rom", "Google Chrome"), [(9, 3)]);
        assert_eq!(ranges("google chr", "Google Chrome"), [(0, 10)]);
    }

    #[test]
    fn whole_word_promotion_keeps_the_real_word() {
        // The promoted tier changes the rank only; the range is the word that matched.
        assert_eq!(ranges("word", "Microsoft Word"), [(10, 4)]);
        assert_eq!(promoted("word", "Microsoft Word"), [(10, 4)]);
        assert_eq!(
            promoted("studio code", "Visual Studio Code"),
            [(7, 6), (14, 4)]
        );
    }

    fn promoted(query: &str, title: &str) -> Vec<(u16, u16)> {
        let set = key_set(&[title]);
        let mut q = FoldedQuery::new();
        q.set(query);
        let mut m = DefaultMatcher::new();
        m.prepare(&q);
        let (tier, _) = tier_and_exactness(&q, set.key(0), set.word_starts(0));
        assert_eq!(tier, Tier::Prefix);
        let mut out = Vec::new();
        let mut scratch = HighlightScratch::new();
        Highlighter {
            matcher: &mut m,
            scratch: &mut scratch,
        }
        .highlight(&q, tier, set.key(0), title, &mut out);
        out
    }

    #[test]
    fn acronym() {
        assert_eq!(ranges("gc", "Google Chrome"), [(0, 1), (7, 1)]);
        assert_eq!(ranges("ij", "IntelliJ IDEA"), [(0, 1), (7, 1)]);
    }

    #[test]
    fn multi_atom() {
        assert_eq!(ranges("chr goo", "Google Chrome"), [(0, 3), (7, 3)]);
    }

    #[test]
    fn fuzzy_uses_matcher_indices() {
        assert_eq!(
            ranges("ptshp", "Adobe Photoshop"),
            [(6, 1), (9, 1), (11, 2), (14, 1)]
        );
    }

    #[test]
    fn turkish_title_in_utf16() {
        assert_eq!(ranges("cagri", "Çağrı Merkezi"), [(0, 5)]);
        assert_eq!(ranges("ÇAĞRI", "Çağrı Merkezi"), [(0, 5)]);
        assert_eq!(ranges("mer", "Çağrı Merkezi"), [(6, 3)]);
    }

    #[test]
    fn nfd_title_covers_its_marks() {
        assert_eq!(ranges("creme", "Cre\u{300}me Cafe\u{301}"), [(0, 6)]);
        assert_eq!(ranges("creme", "Crème Café"), [(0, 5)]);
        assert_eq!(ranges("cafe", "Cre\u{300}me Cafe\u{301}"), [(7, 5)]);
    }

    #[test]
    fn emoji_title() {
        assert_eq!(ranges("rocket", "🚀 Rocket"), [(3, 6)]);
        assert_eq!(ranges("🚀", "🚀 Rocket"), [(0, 2)]);
    }

    #[test]
    fn a_word_at_byte_64_is_highlighted_as_a_substring() {
        // Word starts end at byte 64, so this one is a plain substring match.
        let title = format!("{}word", "x ".repeat(32));
        assert_eq!(ranges("word", &title), [(64, 4)]);
    }

    #[test]
    fn alt_name_winner_gives_no_ranges() {
        let mut q = FoldedQuery::new();
        q.set("code");
        let mut m = DefaultMatcher::new();
        m.prepare(&q);
        let mut out = vec![(1, 1)];
        let mut scratch = HighlightScratch::new();
        Highlighter {
            matcher: &mut m,
            scratch: &mut scratch,
        }
        .highlight(&q, Tier::Exact, "code", "Visual Studio Code", &mut out);
        assert_eq!(out.len(), 0);
    }
}

#[cfg(test)]
mod atom_tests {
    use super::{HighlightScratch, highlight_atoms};
    use crate::query::FoldedQuery;

    fn ranges(query: &str, title: &str) -> Vec<(u16, u16)> {
        let mut q = FoldedQuery::new();
        q.set(query);
        let mut out = vec![(9, 9)];
        highlight_atoms(&q, title, &mut HighlightScratch::new(), &mut out);
        out
    }

    #[test]
    fn marks_the_first_occurrence_of_each_atom() {
        assert_eq!(
            ranges("march invoice", "Invoice for March"),
            [(0, 7), (12, 5)]
        );
        assert_eq!(ranges("seker", "Şeker listesi"), [(0, 5)]);
        assert_eq!(ranges("ilik", "a ılık su"), [(2, 4)]);
    }

    #[test]
    fn an_atom_beyond_the_title_adds_nothing() {
        assert_eq!(ranges("zebra", "Invoice for March"), []);
        assert_eq!(ranges("march zebra", "Invoice for March"), [(12, 5)]);
        assert_eq!(ranges("", "Invoice"), []);
    }

    #[test]
    fn a_match_past_the_utf16_offsets_adds_no_empty_range() {
        // Offsets saturate at u16::MAX, so such a match has no visible extent to mark.
        let title = format!("{} zebra", "a".repeat(70_000));
        assert_eq!(ranges("zebra", &title), []);
        assert_eq!(ranges("aaa", &title), [(0, 3)]);
    }
}

#[cfg(test)]
mod lead_tier_tests {
    use super::{HighlightScratch, Highlighter};
    use crate::matcher::{DefaultMatcher, Matcher};
    use crate::query::FoldedQuery;
    use crate::tier::Tier;

    #[test]
    fn alias_and_pinned_give_no_ranges() {
        let mut q = FoldedQuery::new();
        q.set("slack");
        let mut m = DefaultMatcher::new();
        m.prepare(&q);
        let mut scratch = HighlightScratch::new();
        for tier in [Tier::Alias, Tier::Pinned] {
            let mut out = vec![(1, 1)];
            Highlighter {
                matcher: &mut m,
                scratch: &mut scratch,
            }
            .highlight(&q, tier, "slack", "Slack", &mut out);
            assert!(out.is_empty(), "{tier:?}");
        }
    }
}
