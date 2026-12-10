//! The folded query and what the search thread lends a plugin for one query.

use crate::boost::Boosts;
use crate::fold::fold_into;
use crate::matcher::{Candidate, Matcher};
use crate::to_u32;

/// Keys per matcher call; every chunk boundary is a cancel checkpoint.
pub const CHUNK: usize = 2048;

/// A folded query split into whitespace atoms, all of which must match. Reused across
/// queries so typing allocates nothing here once warm.
#[derive(Debug, Default, Clone)]
pub struct FoldedQuery {
    text: String,
    atoms: Vec<(u32, u32)>,
}

impl FoldedQuery {
    /// An empty query.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Folds `raw` and splits it into atoms. There is no operator syntax: `! ^ $ '` are literal.
    pub fn set(&mut self, raw: &str) {
        self.text.clear();
        self.atoms.clear();
        fold_into(raw, &mut self.text);
        // The fold leaves exactly one space between words and none at the ends.
        let mut start = 0_usize;
        for (at, _) in self.text.match_indices(' ').chain([(self.text.len(), "")]) {
            if at > start {
                self.atoms.push((to_u32(start), to_u32(at)));
            }
            start = at + 1;
        }
    }

    /// True when the query has no atoms (empty or whitespace only).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.atoms.is_empty()
    }

    /// The whole folded query, atoms joined by single spaces.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The atoms in typed order.
    pub fn atoms(&self) -> impl Iterator<Item = &str> + '_ {
        self.atoms
            .iter()
            .map(|&(s, e)| self.text.get(s as usize..e as usize).unwrap_or(""))
    }

    /// Number of atoms.
    #[must_use]
    pub fn atom_count(&self) -> usize {
        self.atoms.len()
    }
}

/// What the search thread lends a plugin for one query. The matcher is already prepared
/// for `folded`; the candidate buffer is reused across chunks and queries.
pub struct Query<'q> {
    /// The text exactly as typed, for plugins whose answer depends on more than the fold.
    pub raw: &'q str,
    /// The folded query.
    pub folded: &'q FoldedQuery,
    /// The search thread's matcher, prepared for `folded`.
    pub matcher: &'q mut dyn Matcher,
    /// Scratch for matcher output.
    pub candidates: &'q mut Vec<Candidate>,
    /// Keys per matcher call.
    pub chunk: usize,
    /// This plugin's picks for this query and its frecency stamps, by slot.
    pub boosts: &'q Boosts,
}

#[cfg(test)]
mod tests {
    use super::FoldedQuery;

    fn atoms(raw: &str) -> Vec<String> {
        let mut q = FoldedQuery::new();
        q.set(raw);
        q.atoms().map(str::to_owned).collect()
    }

    #[test]
    fn atoms_split_on_whitespace() {
        assert_eq!(atoms("  google   chr "), ["google", "chr"]);
        let mut q = FoldedQuery::new();
        q.set("  google   chr ");
        assert_eq!(q.text(), "google chr");
        assert_eq!(q.atom_count(), 2);
    }

    #[test]
    fn operators_are_literal() {
        assert_eq!(atoms("foo !^bar $x 'y"), ["foo", "!^bar", "$x", "'y"]);
    }

    #[test]
    fn empty_query() {
        let mut q = FoldedQuery::new();
        q.set("   ");
        assert!(q.is_empty());
        assert_eq!(q.text(), "");
        q.set("");
        assert!(q.is_empty());
    }

    #[test]
    fn turkish_capitals_fold_into_atoms() {
        let mut q = FoldedQuery::new();
        q.set("İ");
        assert!(!q.is_empty());
        assert_eq!(atoms("MÜZİK"), ["muzik"]);
    }
}
