//! Per-plugin ranking inputs for one query: query picks, frecency stamps
//! and alias hits by slot.
//!
//! The search thread fills one `Boosts` per plugin and lends it through [`crate::Query`]; the
//! ranking loop looks a hit's slot up with two binary searches, so no string is hashed and nothing
//! is allocated per candidate.

use crate::tier::Tier;

/// Most alias hits one plugin gets per query; the search loop tracks them in one `u64`.
pub const MAX_ALIAS_HITS: usize = 64;

/// Picks, frecency stamps and alias hits of one plugin's items, each sorted by slot with unique
/// slots.
#[derive(Debug, Default)]
pub struct Boosts {
    frecency: Vec<(u32, f64)>,
    picks: Vec<(u32, f64)>,
    aliases: Vec<(u32, Tier)>,
    // The item whose alias equals the first atom of a 2+ atom query.
    keyword: Option<u32>,
    // Set by a push, cleared by `finish`: an untouched list is already sorted, so a cached
    // frecency list costs nothing on the next query.
    is_frecency_dirty: bool,
    is_picks_dirty: bool,
    is_aliases_dirty: bool,
}

static EMPTY: Boosts = Boosts {
    frecency: Vec::new(),
    picks: Vec::new(),
    aliases: Vec::new(),
    keyword: None,
    is_frecency_dirty: false,
    is_picks_dirty: false,
    is_aliases_dirty: false,
};

impl Boosts {
    /// No ranking data: every lookup is absent, so the order is the plain match order.
    pub const EMPTY: &'static Boosts = &EMPTY;

    /// Drops every frecency stamp and keeps the buffer.
    pub fn clear_frecency(&mut self) {
        self.frecency.clear();
    }

    /// Adds one item's frecency stamp; call [`Boosts::finish`] before the next lookup.
    pub fn push_frecency(&mut self, slot: u32, stamp: f64) {
        debug_assert!(stamp.is_finite(), "non-finite frecency stamp");
        self.frecency.push((slot, stamp));
        self.is_frecency_dirty = true;
    }

    /// Drops every pick stamp and keeps the buffer.
    pub fn clear_picks(&mut self) {
        self.picks.clear();
    }

    /// Adds one item's pick stamp for this query; call [`Boosts::finish`] before the next lookup.
    pub fn push_picks(&mut self, slot: u32, stamp: f64) {
        debug_assert!(stamp.is_finite(), "non-finite pick stamp");
        self.picks.push((slot, stamp));
        self.is_picks_dirty = true;
    }

    /// Drops every alias hit and keeps the buffer.
    pub fn clear_aliases(&mut self) {
        self.aliases.clear();
    }

    /// Adds one alias hit for this query: `Alias` for an exact alias, `Prefix` for an alias the
    /// query starts; call [`Boosts::finish`] before the next lookup.
    pub fn push_alias(&mut self, slot: u32, tier: Tier) {
        self.aliases.push((slot, tier));
        self.is_aliases_dirty = true;
    }

    /// The alias hits, sorted by slot after [`Boosts::finish`].
    #[must_use]
    pub fn aliases(&self) -> &[(u32, Tier)] {
        &self.aliases
    }

    /// The index into [`Boosts::aliases`] and the tier of `slot`'s alias hit, if it has one.
    #[must_use]
    pub fn alias(&self, slot: u32) -> Option<(usize, Tier)> {
        let i = self.aliases.binary_search_by_key(&slot, |e| e.0).ok()?;
        self.aliases.get(i).map(|e| (i, e.1))
    }

    /// Sets the item whose alias equals the first atom of this query; only quicklinks
    /// read it.
    pub fn set_keyword(&mut self, slot: Option<u32>) {
        self.keyword = slot;
    }

    /// The keyword item of this query, if any.
    #[must_use]
    pub fn keyword(&self) -> Option<u32> {
        self.keyword
    }

    /// Sorts every list by slot. Two stamps for one slot keep the larger one and two alias hits
    /// the higher tier, the entry that ranks the item higher; aliases are then cut to
    /// [`MAX_ALIAS_HITS`].
    pub fn finish(&mut self) {
        if std::mem::take(&mut self.is_aliases_dirty) {
            self.aliases
                .sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
            self.aliases.dedup_by_key(|e| e.0);
            self.aliases.truncate(MAX_ALIAS_HITS);
        }
        for (list, dirty) in [
            (&mut self.frecency, &mut self.is_frecency_dirty),
            (&mut self.picks, &mut self.is_picks_dirty),
        ] {
            if !std::mem::take(dirty) {
                continue;
            }
            list.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.total_cmp(&a.1)));
            list.dedup_by_key(|e| e.0);
        }
    }

    /// `(pick, frecency)` stamps of `slot`; `f64::NEG_INFINITY` when absent.
    #[must_use]
    pub fn get(&self, slot: u32) -> (f64, f64) {
        (lookup(&self.picks, slot), lookup(&self.frecency, slot))
    }
}

fn lookup(list: &[(u32, f64)], slot: u32) -> f64 {
    list.binary_search_by_key(&slot, |e| e.0)
        .ok()
        .and_then(|i| list.get(i))
        .map_or(f64::NEG_INFINITY, |e| e.1)
}

#[cfg(test)]
mod tests {
    use super::Boosts;

    #[test]
    fn absent_slots_are_negative_infinity() {
        assert_eq!(Boosts::EMPTY.get(0), (f64::NEG_INFINITY, f64::NEG_INFINITY));
        let mut b = Boosts::default();
        b.push_frecency(4, 10.0);
        b.push_picks(9, 3.0);
        b.finish();
        let (pick, frecency) = b.get(4);
        assert!(pick == f64::NEG_INFINITY && (frecency - 10.0).abs() < 1e-12);
        let (pick, frecency) = b.get(9);
        assert!((pick - 3.0).abs() < 1e-12 && frecency == f64::NEG_INFINITY);
        assert_eq!(b.get(5), (f64::NEG_INFINITY, f64::NEG_INFINITY));
    }

    #[test]
    fn duplicate_slots_keep_the_larger_stamp() {
        let mut b = Boosts::default();
        for (slot, stamp) in [(3, 1.0), (1, 5.0), (3, 7.0), (3, 2.0), (2, 0.5)] {
            b.push_frecency(slot, stamp);
            b.push_picks(slot, -stamp);
        }
        b.finish();
        assert_eq!((b.frecency.len(), b.picks.len()), (3, 3));
        assert!((b.get(3).1 - 7.0).abs() < 1e-12);
        assert!((b.get(3).0 - -1.0).abs() < 1e-12);
        assert!((b.get(1).1 - 5.0).abs() < 1e-12);
    }

    #[test]
    fn clear_keeps_the_buffers() {
        let mut b = Boosts::default();
        for slot in 0..100 {
            b.push_frecency(slot, 1.0);
            b.push_picks(slot, 1.0);
        }
        b.finish();
        let caps = (b.frecency.capacity(), b.picks.capacity());
        b.clear_frecency();
        b.clear_picks();
        assert_eq!((b.frecency.len(), b.picks.len()), (0, 0));
        assert_eq!((b.frecency.capacity(), b.picks.capacity()), caps);
    }
}

#[cfg(test)]
mod alias_tests {
    use super::{Boosts, MAX_ALIAS_HITS};
    use crate::tier::Tier;

    #[test]
    fn empty_has_no_aliases_and_no_keyword() {
        assert_eq!(Boosts::EMPTY.aliases().len(), 0);
        assert_eq!(Boosts::EMPTY.alias(0), None);
        assert_eq!(Boosts::EMPTY.keyword(), None);
    }

    #[test]
    fn alias_finds_present_slots_only() {
        let mut b = Boosts::default();
        b.push_alias(9, Tier::Prefix);
        b.push_alias(2, Tier::Alias);
        b.finish();
        assert_eq!(b.aliases(), [(2, Tier::Alias), (9, Tier::Prefix)]);
        assert_eq!(b.alias(2), Some((0, Tier::Alias)));
        assert_eq!(b.alias(9), Some((1, Tier::Prefix)));
        assert_eq!(b.alias(3), None);
    }

    #[test]
    fn duplicate_slots_keep_the_higher_tier() {
        let mut b = Boosts::default();
        b.push_alias(4, Tier::Prefix);
        b.push_alias(4, Tier::Alias);
        b.push_alias(1, Tier::Prefix);
        b.push_alias(4, Tier::Prefix);
        b.finish();
        assert_eq!(b.aliases(), [(1, Tier::Prefix), (4, Tier::Alias)]);
    }

    #[test]
    fn finish_truncates_to_the_cap() {
        let mut b = Boosts::default();
        for slot in (0..100).rev() {
            b.push_alias(slot, Tier::Prefix);
        }
        b.finish();
        assert_eq!(b.aliases().len(), MAX_ALIAS_HITS);
        assert_eq!(b.aliases().first(), Some(&(0, Tier::Prefix)));
    }

    #[test]
    fn clear_keeps_the_capacity() {
        let mut b = Boosts::default();
        for slot in 0..10 {
            b.push_alias(slot, Tier::Alias);
        }
        b.finish();
        let cap = b.aliases.capacity();
        b.clear_aliases();
        assert_eq!(b.aliases().len(), 0);
        assert_eq!(b.aliases.capacity(), cap);
    }

    #[test]
    fn the_keyword_is_set_and_cleared() {
        let mut b = Boosts::default();
        b.set_keyword(Some(3));
        b.finish();
        assert_eq!(b.keyword(), Some(3));
        b.set_keyword(None);
        assert_eq!(b.keyword(), None);
    }
}
