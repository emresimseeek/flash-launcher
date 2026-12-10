//! Match-quality tiers: a weaker tier never outranks a stronger one.

use crate::keys::is_separator;
use crate::query::FoldedQuery;
use crate::to_u32;

/// Minimum atom length in Unicode scalars before one typo is tolerated; shorter atoms would match
/// too many unrelated names.
const MIN_TYPO_ATOM_CHARS: usize = 4;

/// How well an item matched, weakest first. Numbers are append-only.
///
/// `Alias` is an exact alias match and `Pinned` is only for results that must lead,
/// such as the calculator; Pinned beats Alias, and Alias beats Exact. [`tier_of`] never returns
/// either: they come from the core's alias data and from the calculator plugin.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tier {
    /// Found only with one typo.
    Typo = 0,
    /// The atom's chars appear in order, with gaps.
    Fuzzy = 1,
    /// The atom appears contiguously somewhere.
    Substring = 2,
    /// The atom appears at a word start, or is an acronym of word starts.
    WordStart = 3,
    /// The key starts with the atom (or the whole query).
    Prefix = 4,
    /// The key equals the whole query.
    Exact = 5,
    /// The whole query is one of the item's aliases.
    Alias = 6,
    /// A result that must lead, such as a calculation.
    Pinned = 7,
}

/// Typos are allowed only for atoms of 4+ chars.
#[must_use]
pub fn typo_allowed(atom: &str) -> bool {
    atom.chars().count() >= MIN_TYPO_ATOM_CHARS
}

/// The tier of `key` for query `q`; `is_typo_hit` (found only by the typo pass) forces [`Tier::Typo`].
///
/// This is the plain grading, without the whole-word promotion of names
/// ([`tier_and_exactness`]): plugins that order by their own recency use it.
#[must_use]
pub fn tier_of(q: &FoldedQuery, key: &str, word_starts: u64, is_typo_hit: bool) -> Tier {
    if is_typo_hit {
        return Tier::Typo;
    }
    if let Some(tier) = whole_query_tier(q, key) {
        return tier;
    }
    q.atoms()
        .map(|atom| classify_atom(atom, key, word_starts, false, None).0)
        .min()
        .unwrap_or(Tier::Fuzzy)
}

/// The tier of a name `key` for `q` with the whole-word rule, and its exactness byte:
/// 1 when the match is whole words, else 0. A whole word met at a word start counts as
/// [`Tier::Prefix`], so "word" puts "Microsoft Word" level with `WordPad` and exactness then puts
/// it first; learned picks and frecency still rank before exactness.
#[must_use]
pub fn tier_and_exactness(q: &FoldedQuery, key: &str, word_starts: u64) -> (Tier, u8) {
    let text = q.text();
    match whole_query_tier(q, key) {
        Some(Tier::Exact) => return (Tier::Exact, 1),
        Some(tier) => return (tier, u8::from(ends_word(key, text.len()))),
        None => {}
    }
    let mut tier = Tier::Exact;
    let mut whole = true;
    let mut any = false;
    for atom in q.atoms() {
        let (t, w) = classify_atom(atom, key, word_starts, true, None);
        tier = tier.min(t);
        whole &= w;
        any = true;
    }
    if !any {
        return (Tier::Fuzzy, 0);
    }
    let exact = matches!(tier, Tier::Prefix | Tier::WordStart) && whole;
    (tier, u8::from(exact))
}

/// The bytes that end a word for the whole-word rule: the folded space and the word
/// separators. Camel and letter/digit steps are not among them, so "word" is not a whole word of
/// "wordpad" although word starts see one at "pad".
fn is_boundary(b: u8) -> bool {
    b == b' ' || is_separator(char::from(b))
}

fn starts_word_at(key: &str, at: usize) -> bool {
    at == 0
        || at
            .checked_sub(1)
            .and_then(|i| key.as_bytes().get(i))
            .is_some_and(|&b| is_boundary(b))
}

fn ends_word(key: &str, end: usize) -> bool {
    key.as_bytes().get(end).is_none_or(|&b| is_boundary(b))
}

pub(crate) fn whole_query_tier(q: &FoldedQuery, key: &str) -> Option<Tier> {
    let text = q.text();
    if text.is_empty() {
        return None;
    }
    if key == text {
        Some(Tier::Exact)
    } else if key.starts_with(text) {
        Some(Tier::Prefix)
    } else {
        None
    }
}

/// The tier of one atom and whether its match is a whole word; when `positions` is given,
/// the folded byte offsets the rule matched are appended to it (each char's first byte), for
/// highlighting. With `promote`, a whole word met at a word start counts as [`Tier::Prefix`]; the
/// positions stay those of the real match either way.
pub(crate) fn classify_atom(
    atom: &str,
    key: &str,
    word_starts: u64,
    should_promote: bool,
    positions: Option<&mut Vec<u32>>,
) -> (Tier, bool) {
    let push_run = |positions: Option<&mut Vec<u32>>, at: usize| {
        if let Some(p) = positions {
            p.extend(atom.char_indices().map(|(i, _)| to_u32(at + i)));
        }
    };
    if key.starts_with(atom) {
        push_run(positions, 0);
        return (Tier::Prefix, ends_word(key, atom.len()));
    }
    let mut bits = word_starts;
    while bits != 0 {
        let at = bits.trailing_zeros() as usize;
        bits &= bits - 1;
        if key.get(at..).is_some_and(|rest| rest.starts_with(atom)) {
            push_run(positions, at);
            let whole = starts_word_at(key, at) && ends_word(key, at + atom.len());
            let tier = if should_promote && whole {
                Tier::Prefix
            } else {
                Tier::WordStart
            };
            return (tier, whole);
        }
    }
    if let Some(found) = acronym(atom, key, word_starts) {
        if let Some(p) = positions {
            let mut found = found;
            while found != 0 {
                p.push(found.trailing_zeros());
                found &= found - 1;
            }
        }
        return (Tier::WordStart, false);
    }
    if let Some(at) = key.find(atom) {
        push_run(positions, at);
        return (Tier::Substring, false);
    }
    (Tier::Fuzzy, false)
}

/// The word starts the atom's chars land on, in order and greedily, as a bitmap; `None` when the
/// atom is not an acronym of the key.
fn acronym(atom: &str, key: &str, word_starts: u64) -> Option<u64> {
    let mut remaining = word_starts;
    let mut used = 0_u64;
    for c in atom.chars() {
        loop {
            if remaining == 0 {
                return None;
            }
            let at = remaining.trailing_zeros() as usize;
            remaining &= remaining - 1;
            if key.get(at..).and_then(|rest| rest.chars().next()) == Some(c) {
                used |= 1 << at;
                break;
            }
        }
    }
    Some(used)
}

#[cfg(test)]
mod tests {
    use super::{Tier, tier_and_exactness, tier_of, typo_allowed};
    use crate::query::FoldedQuery;
    use crate::test_support::key_set;

    fn tier(query: &str, title: &str) -> Tier {
        let set = key_set(&[title]);
        let mut q = FoldedQuery::new();
        q.set(query);
        tier_of(&q, set.key(0), set.word_starts(0), false)
    }

    fn named(query: &str, title: &str) -> (Tier, u8) {
        let set = key_set(&[title]);
        let mut q = FoldedQuery::new();
        q.set(query);
        tier_and_exactness(&q, set.key(0), set.word_starts(0))
    }

    #[test]
    fn exact() {
        assert_eq!(tier("safari", "Safari"), Tier::Exact);
    }

    #[test]
    fn prefix() {
        assert_eq!(tier("saf", "Safari"), Tier::Prefix);
        assert_eq!(tier("google chr", "Google Chrome"), Tier::Prefix);
    }

    #[test]
    fn word_start() {
        // A whole word at a word start is promoted to Prefix for names; the plain grading the clipboard uses keeps WordStart.
        assert_eq!(named("chrome", "Google Chrome"), (Tier::Prefix, 1));
        assert_eq!(tier("chrome", "Google Chrome"), Tier::WordStart);
        assert_eq!(named("chr", "Google Chrome"), (Tier::WordStart, 0));
    }

    #[test]
    fn whole_word_promotion() {
        assert_eq!(named("word", "Microsoft Word"), (Tier::Prefix, 1));
        assert_eq!(named("word", "WordPad"), (Tier::Prefix, 0));
        assert_eq!(named("chr google", "Google Chrome"), (Tier::WordStart, 0));
        assert_eq!(named("gc", "Google Chrome"), (Tier::WordStart, 0));
        // A digit step starts a word but is no boundary of a whole word.
        assert_eq!(named("pass", "1Password"), (Tier::WordStart, 0));
        assert_eq!(named("zip", "7-Zip"), (Tier::Prefix, 1));
        assert_eq!(
            named("studio code", "Visual Studio Code"),
            (Tier::Prefix, 1)
        );
        assert_eq!(named("safari", "Safari"), (Tier::Exact, 1));
        assert_eq!(named("saf", "Safari"), (Tier::Prefix, 0));
        assert_eq!(named("google", "Google Chrome"), (Tier::Prefix, 1));
        assert_eq!(named("rom", "Google Chrome"), (Tier::Substring, 0));
        assert_eq!(named("ptshp", "Adobe Photoshop"), (Tier::Fuzzy, 0));
    }

    #[test]
    fn acronym() {
        assert_eq!(tier("gc", "Google Chrome"), Tier::WordStart);
        assert_eq!(tier("ij", "IntelliJ IDEA"), Tier::WordStart);
        assert_eq!(tier("vsc", "Visual Studio Code"), Tier::WordStart);
    }

    #[test]
    fn substring() {
        assert_eq!(tier("rom", "Google Chrome"), Tier::Substring);
        assert_eq!(tier("-b", "foo -bar"), Tier::Substring);
    }

    #[test]
    fn fuzzy() {
        assert_eq!(tier("ptshp", "Adobe Photoshop"), Tier::Fuzzy);
    }

    #[test]
    fn typo_hit_forces_typo() {
        let mut q = FoldedQuery::new();
        q.set("safari");
        assert_eq!(tier_of(&q, "safari", 1, true), Tier::Typo);
    }

    #[test]
    fn multi_atom_takes_the_weakest() {
        assert_eq!(tier("chr google", "Google Chrome"), Tier::WordStart);
        assert_eq!(tier("goo rom", "Google Chrome"), Tier::Substring);
        assert_eq!(tier("goo rme", "Google Chrome"), Tier::Fuzzy);
    }

    #[test]
    fn typo_needs_four_chars() {
        assert!(!typo_allowed("slq"));
        assert!(typo_allowed("slak"));
        assert!(!typo_allowed("çağ"));
    }

    #[test]
    fn tiers_are_ordered() {
        assert!(Tier::Exact > Tier::Prefix);
        assert!(Tier::Prefix > Tier::WordStart);
        assert!(Tier::WordStart > Tier::Substring);
        assert!(Tier::Substring > Tier::Fuzzy);
        assert!(Tier::Fuzzy > Tier::Typo);
        assert!(Tier::Pinned > Tier::Alias);
        assert!(Tier::Alias > Tier::Exact);
        assert_eq!(Tier::Exact as u8, 5);
        assert_eq!(Tier::Alias as u8, 6);
        assert_eq!(Tier::Pinned as u8, 7);
        assert_eq!(Tier::Typo as u8, 0);
    }
}
