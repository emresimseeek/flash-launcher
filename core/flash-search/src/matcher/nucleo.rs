//! nucleo-matcher behind the matcher seam, for comparison only and as the named fallback.

use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Utf32Str};

use super::{Candidate, Matcher, Pass};
use crate::query::FoldedQuery;

/// The named fallback matcher. It has no typo mode.
pub struct NucleoMatcher {
    matcher: nucleo_matcher::Matcher,
    atoms: Vec<Pattern>,
    chars: Vec<char>,
    char_indices: Vec<u32>,
}

impl Default for NucleoMatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl NucleoMatcher {
    /// A matcher with no query yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            matcher: nucleo_matcher::Matcher::new(Config::DEFAULT),
            atoms: Vec::new(),
            chars: Vec::new(),
            char_indices: Vec::new(),
        }
    }
}

impl Matcher for NucleoMatcher {
    fn name(&self) -> &'static str {
        "nucleo"
    }

    fn supports_typos(&self) -> bool {
        false
    }

    fn prepare(&mut self, q: &FoldedQuery) {
        self.atoms = q
            .atoms()
            .map(|atom| {
                Pattern::new(
                    atom,
                    CaseMatching::Respect,
                    Normalization::Never,
                    AtomKind::Fuzzy,
                )
            })
            .collect();
    }

    fn match_batch(
        &mut self,
        keys: &[&str],
        base_index: u32,
        pass: Pass,
        out: &mut Vec<Candidate>,
    ) {
        if pass == Pass::Typo || self.atoms.is_empty() {
            return;
        }
        for (index, key) in (base_index..).zip(keys) {
            let haystack = Utf32Str::new(key, &mut self.chars);
            let mut total = Some(0_u32);
            for atom in &self.atoms {
                let score = atom.score(haystack, &mut self.matcher);
                total = total.zip(score).map(|(t, s)| t.saturating_add(s));
                if total.is_none() {
                    break;
                }
            }
            if let Some(total) = total {
                out.push(Candidate {
                    index,
                    score: u16::try_from(total).unwrap_or(u16::MAX),
                });
            }
        }
    }

    fn indices(&mut self, key: &str, out: &mut Vec<u32>) -> bool {
        out.clear();
        if self.atoms.is_empty() {
            return false;
        }
        self.char_indices.clear();
        let haystack = Utf32Str::new(key, &mut self.chars);
        for atom in &self.atoms {
            if atom
                .indices(haystack, &mut self.matcher, &mut self.char_indices)
                .is_none()
            {
                return false;
            }
        }
        // nucleo reports char positions; the seam promises byte offsets.
        self.char_indices.sort_unstable();
        self.char_indices.dedup();
        let mut wanted = self.char_indices.iter().peekable();
        for (char_no, (byte, _)) in (0_u32..).zip(key.char_indices()) {
            if wanted.peek() == Some(&&char_no) {
                out.push(crate::to_u32(byte));
                wanted.next();
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::NucleoMatcher;
    use crate::matcher::conformance::conformance_tests;
    use crate::matcher::{Matcher, Pass};
    use crate::query::FoldedQuery;

    conformance_tests!(NucleoMatcher::new());

    #[test]
    fn typo_pass_finds_nothing() {
        let mut m = NucleoMatcher::new();
        let mut q = FoldedQuery::new();
        q.set("chorme");
        m.prepare(&q);
        let mut out = Vec::new();
        m.match_batch(&["google chrome"], 0, Pass::Typo, &mut out);
        assert_eq!(out.len(), 0);
        assert!(!m.supports_typos());
    }
}
