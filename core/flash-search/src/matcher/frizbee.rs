//! frizbee (SIMD Smith-Waterman) behind the matcher seam.

use frizbee::{CaseMatching, Config, Pattern, PatternConfig, SortStrategy, UnicodeMatching};

use super::{Candidate, Matcher, Pass};
use crate::query::FoldedQuery;
use crate::tier::typo_allowed;

/// The default matcher. Keys and queries arrive folded, so case handling is switched off, and
/// results stay in index order so one item's keys can be merged in one pass.
pub struct FrizbeeMatcher {
    config: Config,
    exact: Option<frizbee::Matcher>,
    typo: Option<frizbee::Matcher>,
}

impl Default for FrizbeeMatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl FrizbeeMatcher {
    /// A matcher with no query yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            config: Config::default()
                .casing(CaseMatching::Respect)
                .unicode(UnicodeMatching::Smart)
                .sort(SortStrategy::IndexAsc),
            exact: None,
            typo: None,
        }
    }

    fn build(&self, q: &FoldedQuery, with_typos: bool) -> frizbee::Matcher {
        let patterns: Vec<Pattern> = q
            .atoms()
            .map(|atom| {
                let max = u16::from(with_typos && typo_allowed(atom));
                Pattern::new(atom, PatternConfig::default().max_typos(Some(max)))
            })
            .collect();
        frizbee::Matcher::from_patterns(&patterns, &self.config)
    }
}

impl Matcher for FrizbeeMatcher {
    fn name(&self) -> &'static str {
        "frizbee"
    }

    fn supports_typos(&self) -> bool {
        true
    }

    fn prepare(&mut self, q: &FoldedQuery) {
        if q.is_empty() {
            self.exact = None;
            self.typo = None;
            return;
        }
        self.exact = Some(self.build(q, false));
        self.typo = q.atoms().any(typo_allowed).then(|| self.build(q, true));
    }

    fn match_batch(
        &mut self,
        keys: &[&str],
        base_index: u32,
        pass: Pass,
        out: &mut Vec<Candidate>,
    ) {
        let matcher = match pass {
            Pass::Exact => self.exact.as_mut(),
            Pass::Typo => self.typo.as_mut(),
        };
        let Some(matcher) = matcher else {
            return;
        };
        let first = out.len();
        // match_list_into (the offset variant) is private, so the base index is added here.
        out.extend(matcher.match_list(keys).iter().map(|m| Candidate {
            index: m.index.saturating_add(base_index),
            score: m.score,
        }));
        let added = &mut out[first..];
        if !added.is_sorted_by_key(|c| c.index) {
            added.sort_unstable_by_key(|c| c.index);
        }
    }

    fn indices(&mut self, key: &str, out: &mut Vec<u32>) -> bool {
        out.clear();
        for matcher in [self.exact.as_mut(), self.typo.as_mut()]
            .into_iter()
            .flatten()
        {
            if let Some(found) = matcher.match_one_indices(key, 0) {
                // frizbee reports them newest-first.
                out.extend(found.indices.iter().rev().copied());
                out.sort_unstable();
                out.dedup();
                out.retain(|&i| key.is_char_boundary(i as usize) && (i as usize) < key.len());
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::FrizbeeMatcher;
    use crate::matcher::conformance::conformance_tests;
    use crate::matcher::{Matcher, Pass};
    use crate::query::FoldedQuery;

    conformance_tests!(FrizbeeMatcher::new());

    #[test]
    fn typo_pass_finds_one_missing_char() {
        let mut m = FrizbeeMatcher::new();
        let mut q = FoldedQuery::new();
        q.set("chorme");
        m.prepare(&q);
        let keys = ["google chrome", "safari"];
        let mut out = Vec::new();
        m.match_batch(&keys, 0, Pass::Exact, &mut out);
        assert_eq!(out.len(), 0);
        m.match_batch(&keys, 0, Pass::Typo, &mut out);
        assert_eq!(out.iter().map(|c| c.index).collect::<Vec<_>>(), [0]);
        let mut idx = Vec::new();
        assert!(m.indices("google chrome", &mut idx));
    }

    #[test]
    fn short_atoms_get_no_typo_pass() {
        let mut m = FrizbeeMatcher::new();
        let mut q = FoldedQuery::new();
        q.set("slq");
        m.prepare(&q);
        let mut out = Vec::new();
        m.match_batch(&["slack"], 0, Pass::Typo, &mut out);
        assert_eq!(out.len(), 0);
    }

    #[test]
    fn indices_are_ascending_bytes_for_non_ascii() {
        let mut m = FrizbeeMatcher::new();
        let mut q = FoldedQuery::new();
        q.set("微信");
        m.prepare(&q);
        let mut idx = Vec::new();
        assert!(m.indices("wechat 微信", &mut idx));
        assert_eq!(idx, [7, 10]);
    }
}
