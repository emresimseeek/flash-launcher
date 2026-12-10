//! Pure matching and ranking math: no disk, no threads, no dependency on the other flash crates.
//!
//! Keys are folded once ([`fold`]), queries are folded the same way and split into atoms
//! ([`FoldedQuery`]), a [`Matcher`] finds candidates chunk by chunk, [`tier_of`] grades them, and a
//! bounded [`Sink`] keeps the best. [`highlight`] maps the visible rows' matches back to UTF-16.
//!
//! Tiers run Typo < Fuzzy < Substring < `WordStart` < Prefix < Exact < Alias < Pinned: an exact
//! alias beats any name match, and a pinned result such as a calculation leads.
//!
//! The order of results ([`Hit::rank_cmp`]) is tier, then the query pick, then frecency
//! ([`frecency`], stamps lent per plugin as [`Boosts`]), then the match score, then the
//! deterministic tie-breaks (shorter title, folded key, plugin id, slot).
//!
//! Plugins that order by their own recency instead of learned ranking, such as clipboard history,
//! put that recency where frecency goes: [`search_substrings_by_recency`] (every word must
//! occur, for long texts searched by a remembered word) and [`search_keys_by_recency`] (the fuzzy
//! fallback over each key's head) keep [`Hit::rank_cmp`] the one order of every result.
//!
//! Every loop runs over a [`KeySource`]: a [`KeySet`] for the plugins that hold their keys in RAM,
//! or a source over another store, such as the file index's memory-mapped names, which keep their
//! case and are matched through an ASCII-lowercased copy per chunk. [`search_source`] runs the name
//! loop over one range of such a source, so workers can share a large one, and
//! [`push_alias_hits`] adds the alias pass once after the last range. A [`Sink`] can cap one
//! plugin's rows ([`Sink::set_plugin_cap`]) and fork per worker ([`Sink::fork`], [`Sink::absorb`]).
#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod boost;
pub mod fold;
pub mod frecency;
pub mod highlight;
pub mod keys;
pub mod keyword;
pub mod matcher;
pub mod query;
pub mod rank;
pub mod sink;
#[cfg(test)]
mod source_tests;
#[cfg(test)]
mod test_support;
pub mod tier;
mod typo;

pub use crate::boost::{Boosts, MAX_ALIAS_HITS};
pub use crate::fold::{fold, fold_into, fold_into_buf, fold_with_map};
pub use crate::frecency::{HALF_LIFE_DAYS, LAMBDA, PRUNE_AFTER_DAYS, bump, is_expired};
pub use crate::highlight::{HighlightScratch, Highlighter, highlight_atoms};
pub use crate::keys::{KeySet, KeySetBuilder, KeySource, word_starts_of};
pub use crate::keyword::{
    DEFAULT_PASTE_THRESHOLD, ExpansionMode, Fired, Key, KeyWindow, KeywordError, KeywordSet,
    MAX_KEYWORD_CHARS, MIN_KEYWORD_CHARS, PasteFacts, check_keyword, is_delimiter, paste_facts,
    pastes,
};
#[cfg(feature = "nucleo")]
pub use crate::matcher::NucleoMatcher;
pub use crate::matcher::{Candidate, DefaultMatcher, FrizbeeMatcher, Matcher, Pass};
pub use crate::query::{CHUNK, FoldedQuery, Query};
pub use crate::rank::{
    RecencyKeys, push_alias_hits, search_keys, search_keys_by_recency, search_source,
    search_substrings_by_recency,
};
pub use crate::sink::{Cancel, Hit, NO_KEY, Sink, SinkStorage};
pub use crate::tier::{Tier, tier_and_exactness, tier_of, typo_allowed};

/// Converts a length or index to `u32`, saturating at `u32::MAX`.
pub(crate) fn to_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod to_u32_tests {
    use super::to_u32;

    #[test]
    fn to_u32_saturates_above_u32_max() {
        assert_eq!(to_u32(0), 0);
        assert_eq!(to_u32(7), 7);
        assert_eq!(to_u32(usize::MAX), u32::MAX);
    }
}
