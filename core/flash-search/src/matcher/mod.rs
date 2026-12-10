//! The matcher seam: frizbee by default, nucleo-matcher behind the `nucleo`
//! feature for comparison. Matchers only find candidates; tiers are ours (`tier.rs`).

mod frizbee;
#[cfg(feature = "nucleo")]
mod nucleo;

pub use self::frizbee::FrizbeeMatcher;
#[cfg(feature = "nucleo")]
pub use self::nucleo::NucleoMatcher;

use crate::query::FoldedQuery;

/// The one-line swap: changing the default matcher is an owner decision.
pub type DefaultMatcher = FrizbeeMatcher;

/// Which pass a batch runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    /// Every atom matches in order, no typos.
    Exact,
    /// Atoms of 4+ chars may miss one char.
    Typo,
}

/// One key the matcher accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    /// Key index in the plugin's key set.
    pub index: u32,
    /// The matcher's own score; higher is better.
    pub score: u16,
}

/// A fuzzy matcher over pre-folded keys and queries.
pub trait Matcher: Send {
    /// A short name for logs and comparison tables.
    fn name(&self) -> &'static str;
    /// Whether [`Pass::Typo`] can find anything.
    fn supports_typos(&self) -> bool;
    /// Compiles the query; called once per query, before any batch.
    fn prepare(&mut self, q: &FoldedQuery);
    /// Appends the keys of `keys` that match, in ascending index order, as `base_index + i`.
    fn match_batch(&mut self, keys: &[&str], base_index: u32, pass: Pass, out: &mut Vec<Candidate>);
    /// Writes the matched byte offsets in `key` (ascending, each a char boundary), trying the
    /// exact pass first and the typo pass second. Returns false when neither matches.
    fn indices(&mut self, key: &str, out: &mut Vec<u32>) -> bool;
}

/// Shared checks every compiled matcher must pass.
#[cfg(test)]
pub(crate) mod conformance {
    use super::{Candidate, Matcher, Pass};
    use crate::query::FoldedQuery;

    fn run(
        m: &mut dyn Matcher,
        query: &str,
        keys: &[&str],
        base: u32,
        pass: Pass,
    ) -> Vec<Candidate> {
        let mut q = FoldedQuery::new();
        q.set(query);
        m.prepare(&q);
        let mut out = vec![Candidate {
            index: 999_999,
            score: 0,
        }];
        m.match_batch(keys, base, pass, &mut out);
        assert_eq!(
            out.remove(0).index,
            999_999,
            "match_batch must append, not clear"
        );
        out
    }

    const KEYS: [&str; 5] = ["google chrome", "safari", "slack", "chrome remote", "notes"];

    fn indexes(hits: &[Candidate]) -> Vec<u32> {
        hits.iter().map(|c| c.index).collect()
    }

    pub(crate) fn the_base_index_is_applied_in_ascending_order(m: &mut dyn Matcher) {
        let hits = run(m, "chr", &KEYS, 100, Pass::Exact);
        assert_eq!(indexes(&hits), [100, 103], "{}", m.name());
    }

    pub(crate) fn an_empty_key_list_matches_nothing(m: &mut dyn Matcher) {
        assert_eq!(indexes(&run(m, "chr", &[], 0, Pass::Exact)), []);
    }

    pub(crate) fn a_chunk_that_ends_mid_word_matches_what_it_holds(m: &mut dyn Matcher) {
        assert_eq!(indexes(&run(m, "goo", &["google ch"], 7, Pass::Exact)), [7]);
    }

    pub(crate) fn non_ascii_keys_and_queries_match(m: &mut dyn Matcher) {
        let hits = run(m, "微信", &["wechat", "微信", "telegram"], 0, Pass::Exact);
        assert_eq!(indexes(&hits), [1]);
        let hits = run(m, "tel", &["телеграм", "telegram"], 0, Pass::Exact);
        assert_eq!(indexes(&hits), [1]);
    }

    pub(crate) fn every_atom_must_match(m: &mut dyn Matcher) {
        assert_eq!(indexes(&run(m, "chr goo", &KEYS, 0, Pass::Exact)), [0]);
    }

    pub(crate) fn indices_are_ascending_char_boundaries_inside_the_key(m: &mut dyn Matcher) {
        for (query, key) in [
            ("gc", "google chrome"),
            ("лег", "телеграм"),
            ("rocket", "🚀 rocket"),
            ("chr goo", "google chrome"),
        ] {
            let mut q = FoldedQuery::new();
            q.set(query);
            m.prepare(&q);
            let mut idx = vec![77];
            assert!(m.indices(key, &mut idx), "{}: {query} in {key}", m.name());
            assert_ne!(idx.len(), 0);
            assert!(
                idx.windows(2).all(|w| w[0] < w[1]),
                "{}: ascending {idx:?}",
                m.name()
            );
            assert!(
                idx.iter()
                    .all(|&i| key.is_char_boundary(i as usize) && (i as usize) < key.len())
            );
        }
    }

    pub(crate) fn a_key_without_the_query_has_no_indices(m: &mut dyn Matcher) {
        for query in ["gc", "лег", "rocket", "chr goo"] {
            let mut q = FoldedQuery::new();
            q.set(query);
            m.prepare(&q);
            let mut none = Vec::new();
            assert!(!m.indices("zzz", &mut none), "{}: {query}", m.name());
        }
    }

    /// A key longer than the SIMD window of a matcher.
    fn long_key() -> String {
        format!("{} needle", "x".repeat(1100))
    }

    pub(crate) fn a_long_key_keeps_its_literal_hit(m: &mut dyn Matcher) {
        let long = long_key();
        let hits = run(m, "needle", &[long.as_str(), "nope"], 0, Pass::Exact);
        assert_eq!(indexes(&hits), [0], "{}: long key", m.name());
    }

    pub(crate) fn a_long_key_gives_indices_and_survives_the_typo_pass(m: &mut dyn Matcher) {
        let long = long_key();
        let mut q = FoldedQuery::new();
        q.set("needle");
        m.prepare(&q);
        let mut idx = Vec::new();
        assert!(m.indices(&long, &mut idx));
        let _ = run(m, "needel", &[long.as_str()], 0, Pass::Typo);
    }

    /// One test per conformance check for the matcher `$make` builds; every `run` also checks
    /// that `match_batch` appends.
    macro_rules! conformance_tests {
        ($make:expr) => {
            mod conformance {
                use super::*;
                use crate::matcher::conformance as check;

                #[test]
                fn the_base_index_is_applied_in_ascending_order() {
                    check::the_base_index_is_applied_in_ascending_order(&mut $make);
                }

                #[test]
                fn an_empty_key_list_matches_nothing() {
                    check::an_empty_key_list_matches_nothing(&mut $make);
                }

                #[test]
                fn a_chunk_that_ends_mid_word_matches_what_it_holds() {
                    check::a_chunk_that_ends_mid_word_matches_what_it_holds(&mut $make);
                }

                #[test]
                fn non_ascii_keys_and_queries_match() {
                    check::non_ascii_keys_and_queries_match(&mut $make);
                }

                #[test]
                fn every_atom_must_match() {
                    check::every_atom_must_match(&mut $make);
                }

                #[test]
                fn indices_are_ascending_char_boundaries_inside_the_key() {
                    check::indices_are_ascending_char_boundaries_inside_the_key(&mut $make);
                }

                #[test]
                fn a_key_without_the_query_has_no_indices() {
                    check::a_key_without_the_query_has_no_indices(&mut $make);
                }

                #[test]
                fn a_long_key_keeps_its_literal_hit() {
                    check::a_long_key_keeps_its_literal_hit(&mut $make);
                }

                #[test]
                fn a_long_key_gives_indices_and_survives_the_typo_pass() {
                    check::a_long_key_gives_indices_and_survives_the_typo_pass(&mut $make);
                }
            }
        };
    }
    pub(crate) use conformance_tests;
}
