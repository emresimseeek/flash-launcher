//! The bounded best-N collector every plugin pushes into.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering as AtomicOrdering};
use std::time::Instant;

use crate::tier::Tier;

#[cfg(test)]
thread_local! {
    // Lets tests count cancel checkpoints, which no result shows while nothing cancels.
    pub(crate) static CANCEL_CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `Hit::key_index` of a hit that no key of the item matched (an alias hit, a keyword hit, a
/// calculator result): its row gets no highlight ranges.
pub const NO_KEY: u32 = u32::MAX;

/// One matched item, as a plugin pushes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit<'v> {
    /// Match-quality tier.
    pub tier: Tier,
    /// The matcher's score within the tier.
    pub score: u16,
    /// Tie-break length, smaller first: the title's UTF-8 length for names, depth then name length
    /// for files.
    pub title_len: u16,
    /// The folded key that matched best.
    pub key: &'v str,
    /// The plugin that pushed it (`PluginId`).
    pub plugin: u16,
    /// The item's slot in that plugin's view.
    pub slot: u32,
    /// Index of `key` in the plugin's key set.
    pub key_index: u32,
    /// Decayed query-pick stamp for this exact query; `f64::NEG_INFINITY` when none.
    pub pick: f64,
    /// Frecency stamp; `f64::NEG_INFINITY` when none.
    pub frecency: f64,
    /// How exactly a name matched: in Exact, Prefix and `WordStart`, 1 when the match is
    /// whole words and 0 when it is the start of a longer word; in Typo, `255 - edit distance`;
    /// 0 everywhere else. One byte inside the padding, so `Hit` does not grow.
    pub exactness: u8,
}

impl Hit<'_> {
    /// True when this hit belongs to `plugin` and `slot`.
    #[must_use]
    pub fn is_item(&self, plugin: u16, slot: u32) -> bool {
        self.plugin == plugin && self.slot == slot
    }

    /// The one total order of results: `Less` means `self` ranks first.
    ///
    /// 1. tier desc
    /// 2. query pick desc
    /// 3. frecency desc
    /// 4. exactness desc (a whole word before the start of a longer word, a nearer
    ///    typo before a farther one)
    /// 5. match score desc
    /// 6. shorter title
    /// 7. folded key bytes asc
    /// 8. plugin id asc
    /// 9. slot asc
    ///
    /// Picks and frecency sit inside a tier, so no learned habit lifts a weaker match above a
    /// stronger one, and history still decides before exactness. Absent values are
    /// `NEG_INFINITY` and compare with `total_cmp`, so with no ranking data this is exactly the
    /// order without ranking and no NaN can make it partial.
    #[must_use]
    pub fn rank_cmp(&self, other: &Hit<'_>) -> Ordering {
        other
            .tier
            .cmp(&self.tier)
            .then_with(|| other.pick.total_cmp(&self.pick))
            .then_with(|| other.frecency.total_cmp(&self.frecency))
            .then_with(|| other.exactness.cmp(&self.exactness))
            .then_with(|| other.score.cmp(&self.score))
            .then_with(|| self.title_len.cmp(&other.title_len))
            .then_with(|| self.key.as_bytes().cmp(other.key.as_bytes()))
            .then_with(|| self.plugin.cmp(&other.plugin))
            .then_with(|| self.slot.cmp(&other.slot))
    }
}

// Max-heap order on "worse", so the top is the hit to evict.
#[derive(Debug, Clone, Copy)]
struct Worst<'v>(Hit<'v>);

// By the rank order rather than field by field: `rank_cmp` is total (floats via `total_cmp`), so
// this is a real equivalence even though `Hit` itself cannot be `Eq`.
impl PartialEq for Worst<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.0.rank_cmp(&other.0) == Ordering::Equal
    }
}

impl Eq for Worst<'_> {}

impl Ord for Worst<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.rank_cmp(&other.0)
    }
}

impl PartialOrd for Worst<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// What makes a running query stale: a newer query number or a closing core.
#[derive(Debug, Clone, Copy)]
pub struct Cancel<'c> {
    /// The newest query number the core has handed out.
    pub latest: &'c AtomicU64,
    /// This query's number.
    pub own: u64,
    /// Set when the core shuts down.
    pub closing: &'c AtomicBool,
}

/// A sink's buffers between queries, so the next query reuses them without allocating.
#[derive(Debug, Default)]
pub struct SinkStorage {
    heap: Vec<Worst<'static>>,
    out: Vec<Hit<'static>>,
}

/// Keeps the best `capacity` hits of one query across all plugins.
#[derive(Debug)]
pub struct Sink<'v> {
    heap: BinaryHeap<Worst<'v>>,
    out: Vec<Hit<'v>>,
    capacity: usize,
    cancel: Option<Cancel<'v>>,
    deadline: Option<Instant>,
    cap: Option<PluginCap<'v>>,
    floor: Option<Tier>,
    excluded: Option<&'v [u32]>,
}

// A per-plugin row cap: how many hits of the plugin are held and the worst of them, so a
// push the cap turns away costs one compare.
#[derive(Debug, Clone, Copy)]
struct PluginCap<'v> {
    plugin: u16,
    max: usize,
    held: usize,
    worst: Option<Hit<'v>>,
}

impl<'v> PluginCap<'v> {
    fn offer(&mut self, hit: Hit<'v>) {
        self.held += 1;
        if self
            .worst
            .is_none_or(|w| hit.rank_cmp(&w) == Ordering::Greater)
        {
            self.worst = Some(hit);
        }
    }
}

// Moves an emptied buffer to another lifetime without unsafe: std collects a `vec::IntoIter` back
// into the same allocation when the element layout is unchanged, which it is here (only the
// lifetime differs). The storage-reuse tests fail if a toolchain ever stops doing that.
fn recycle<T, U>(mut v: Vec<T>) -> Vec<U> {
    v.clear();
    v.into_iter().filter_map(|_| None).collect()
}

impl<'v> Sink<'v> {
    /// A sink with fresh buffers and no cancellation (tests, benches, the quality runner).
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self::from_storage(SinkStorage::default(), capacity, None)
    }

    /// A sink over buffers kept from an earlier query.
    #[must_use]
    pub fn from_storage(storage: SinkStorage, capacity: usize, cancel: Option<Cancel<'v>>) -> Self {
        let mut heap: Vec<Worst<'v>> = recycle(storage.heap);
        heap.reserve(capacity);
        Self {
            heap: BinaryHeap::from(heap),
            out: recycle(storage.out),
            capacity,
            cancel,
            deadline: None,
            cap: None,
            floor: None,
            excluded: None,
        }
    }

    /// Gives the buffers back for the next query.
    #[must_use]
    pub fn into_storage(self) -> SinkStorage {
        SinkStorage {
            heap: recycle(self.heap.into_vec()),
            out: recycle(self.out),
        }
    }

    /// Drops every hit but keeps the buffers, capacity and cancellation.
    pub fn clear(&mut self) {
        self.heap.clear();
        self.out.clear();
        self.recount_cap();
    }

    /// Sets the current plugin's time budget; `None` removes it.
    pub fn set_deadline(&mut self, deadline: Option<Instant>) {
        self.deadline = deadline;
    }

    /// Most hits it keeps: the request's `offset + limit`.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Number of hits held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.heap.len()
    }

    /// True when no hit is held.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.heap.is_empty()
    }

    /// Offers one hit; it is kept if it is among the best `capacity`, and, while a plugin cap is
    /// set for its plugin, among that plugin's best `cap`.
    pub fn push(&mut self, hit: Hit<'v>) {
        if self.capacity == 0
            || self.floor.is_some_and(|floor| hit.tier < floor)
            || self.is_excluded(hit.slot, hit.tier)
        {
            return;
        }
        if let Some(cap) = self.cap
            && cap.plugin == hit.plugin
            && cap.max < self.capacity
            && cap.held >= cap.max
        {
            let Some(worst) = cap.worst else {
                return;
            };
            if hit.rank_cmp(&worst) != Ordering::Less {
                return;
            }
            self.remove_held(worst.plugin, worst.slot);
            self.heap.push(Worst(hit));
            self.recount_cap();
            return;
        }
        let mut evicted = None;
        if self.heap.len() < self.capacity {
            self.heap.push(Worst(hit));
        } else if let Some(mut worst) = self.heap.peek_mut()
            && hit.rank_cmp(&worst.0) == Ordering::Less
        {
            evicted = Some(worst.0);
            *worst = Worst(hit);
        } else {
            return;
        }
        if let Some(cap) = &mut self.cap
            && cap.max < self.capacity
        {
            if evicted.is_some_and(|e| e.plugin == cap.plugin) {
                self.recount_cap();
            } else if hit.plugin == cap.plugin {
                cap.offer(hit);
            }
        }
    }

    /// The cap on the plugin that searches now, if the core set one: the scopes that cap a plugin
    /// are the ones that show only a few of its rows.
    #[must_use]
    pub fn plugin_cap(&self) -> Option<usize> {
        self.cap.as_ref().map(|c| c.max)
    }

    /// Caps the hits one plugin may hold; `None` removes the cap. The core sets it
    /// around that plugin's search, like [`Sink::set_deadline`]. Hits already held count.
    pub fn set_plugin_cap(&mut self, cap: Option<(u16, usize)>) {
        self.cap = cap.map(|(plugin, max)| PluginCap {
            plugin,
            max,
            held: 0,
            worst: None,
        });
        if self.cap.is_some_and(|cap| cap.max < self.capacity) {
            self.recount_cap();
        }
    }

    /// The weakest tier a push may have; weaker hits are dropped and [`Sink::accepts`] says no
    /// to them, so a matcher skips the passes that could only find them. `None` removes it. The
    /// core sets it around one plugin's search, like [`Sink::set_plugin_cap`].
    pub fn set_floor(&mut self, floor: Option<Tier>) {
        self.floor = floor;
    }

    /// Sorted slots of the searching plugin that are hidden from root search; hits for them below
    /// [`Tier::Alias`] are dropped while exact aliases and pinned hits still pass. `None` or an
    /// empty slice removes the filter.
    pub fn set_excluded(&mut self, excluded: Option<&'v [u32]>) {
        self.excluded = excluded.filter(|s| !s.is_empty());
    }

    fn is_excluded(&self, slot: u32, tier: Tier) -> bool {
        tier < Tier::Alias
            && self
                .excluded
                .is_some_and(|ex| ex.binary_search(&slot).is_ok())
    }

    /// A worker sink over `storage` with the same capacity, cancellation, deadline, plugin cap,
    /// floor and excluded slots, for one thread of a parallel search; [`Sink::absorb`] merges it back.
    #[must_use]
    pub fn fork(&self, storage: SinkStorage) -> Sink<'v> {
        let mut fork = Sink::from_storage(storage, self.capacity, self.cancel);
        fork.deadline = self.deadline;
        fork.floor = self.floor;
        fork.excluded = self.excluded;
        fork.set_plugin_cap(self.cap.map(|c| (c.plugin, c.max)));
        fork
    }

    /// Pushes every hit of `other` in rank order and empties it. The held set is the best of the
    /// union in the total order, so it does not depend on which worker found what.
    pub fn absorb(&mut self, other: &mut Sink<'v>) {
        for hit in other.finish() {
            self.push(*hit);
        }
        other.clear();
    }

    /// Lifts the held hit of `plugin` and `slot` to `tier` when that is higher, as an alias does:
    /// the row then gets no highlight. False when the sink does not hold the item. Linear
    /// like [`Sink::contains`], once per alias entry.
    pub fn lift(&mut self, plugin: u16, slot: u32, tier: Tier) -> bool {
        if self.is_excluded(slot, tier) {
            return false;
        }
        let Some(held) = self
            .heap
            .iter()
            .find(|w| w.0.is_item(plugin, slot))
            .map(|w| w.0)
        else {
            return false;
        };
        if tier > held.tier {
            self.remove_held(plugin, slot);
            self.heap.push(Worst(Hit {
                tier,
                key_index: NO_KEY,
                exactness: 0,
                ..held
            }));
            self.recount_cap();
        }
        true
    }

    fn remove_held(&mut self, plugin: u16, slot: u32) {
        self.heap.retain(|w| !w.0.is_item(plugin, slot));
    }

    // Recomputes the capped plugin's count and worst hit with one scan of at most `capacity`
    // hits; only after a push the cap accepted or a removal.
    fn recount_cap(&mut self) {
        let Some(cap) = &mut self.cap else {
            return;
        };
        let plugin = cap.plugin;
        cap.held = 0;
        cap.worst = None;
        for w in self.heap.iter().filter(|w| w.0.plugin == plugin) {
            cap.offer(w.0);
        }
    }

    /// Whether a hit of `tier` could still enter (the typo pass is skipped when it cannot).
    #[must_use]
    pub fn accepts(&self, tier: Tier) -> bool {
        if self.capacity == 0 || self.floor.is_some_and(|floor| tier < floor) {
            return false;
        }
        self.heap.len() < self.capacity || self.heap.peek().is_some_and(|w| tier >= w.0.tier)
    }

    /// True when the plugin should stop: a newer query exists, the core is closing, or the
    /// plugin's deadline has passed. Checked at every chunk boundary.
    #[must_use]
    pub fn cancelled(&self) -> bool {
        #[cfg(test)]
        CANCEL_CHECKS.with(|c| c.set(c.get() + 1));
        self.superseded() || self.timed_out()
    }

    /// True when a newer query exists or the core is closing; such a query delivers nothing.
    #[must_use]
    pub fn superseded(&self) -> bool {
        self.cancel.is_some_and(|c| {
            c.latest.load(AtomicOrdering::Acquire) != c.own
                || c.closing.load(AtomicOrdering::Acquire)
        })
    }

    /// True when the current plugin's deadline has passed.
    #[must_use]
    pub fn timed_out(&self) -> bool {
        self.deadline.is_some_and(|d| Instant::now() >= d)
    }

    /// Whether a hit of `plugin` for `slot` is held. A linear scan over at most `capacity` hits
    /// (at most 500), meant for rare second-phase dedup only, never per matched key.
    #[must_use]
    pub fn contains(&self, plugin: u16, slot: u32) -> bool {
        self.heap.iter().any(|w| w.0.is_item(plugin, slot))
    }

    /// Offers `hit`, replacing a held hit of the same plugin and slot when `hit` has a higher
    /// tier. A second phase can find a stronger match for an item its first phase held weakly (a
    /// clipboard FTS word past the RAM key of an item the fuzzy fallback held), and the item must
    /// keep one row at its best tier. Linear like [`Sink::contains`], for the same rare use.
    pub fn raise(&mut self, hit: Hit<'v>) {
        match self.heap.iter().find(|w| w.0.is_item(hit.plugin, hit.slot)) {
            None => self.push(hit),
            Some(held) if hit.tier > held.0.tier => {
                self.remove_held(hit.plugin, hit.slot);
                self.push(hit);
            }
            Some(_) => {}
        }
        self.recount_cap();
    }

    /// Removes every hit of `plugin` (a plugin that panicked).
    pub fn remove_plugin(&mut self, plugin: u16) {
        self.heap.retain(|w| w.0.plugin != plugin);
        self.recount_cap();
    }

    /// The held hits, best first, in the total order of [`Hit::rank_cmp`]. The sink keeps them,
    /// so slower plugins can still add hits and `finish` can run again.
    pub fn finish(&mut self) -> &[Hit<'v>] {
        self.out.clear();
        self.out.extend(self.heap.iter().map(|w| w.0));
        self.out.sort_unstable_by(Hit::rank_cmp);
        &self.out
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use super::{Cancel, Hit, NO_KEY, Sink, SinkStorage, Worst};
    use crate::test_support::hit;
    use crate::tier::Tier;

    /// `hit` graded `tier` on `key`, for a title of `title_len` bytes.
    fn graded(hit: Hit<'static>, tier: Tier, title_len: u16, key: &'static str) -> Hit<'static> {
        Hit {
            tier,
            title_len,
            key,
            ..hit
        }
    }

    fn order(hits: &[Hit<'static>]) -> Vec<u32> {
        let mut sink = Sink::new(10);
        for h in hits {
            sink.push(*h);
        }
        sink.finish().iter().map(|h| h.slot).collect()
    }

    #[test]
    fn keeps_only_the_best_capacity() {
        let mut sink = Sink::new(3);
        for slot in 0..10 {
            sink.push(graded(
                hit(slot, 1, u16::try_from(slot).unwrap()),
                Tier::Fuzzy,
                5,
                "k",
            ));
        }
        assert_eq!(sink.len(), 3);
        assert_eq!(sink.capacity(), 3);
        let slots: Vec<u32> = sink.finish().iter().map(|h| h.slot).collect();
        assert_eq!(slots, [9, 8, 7]);
    }

    #[test]
    fn a_zero_capacity_sink_takes_nothing() {
        let mut empty = Sink::new(0);
        empty.push(graded(hit(0, 1, 1), Tier::Exact, 1, "k"));
        assert!(empty.is_empty());
        assert!(!empty.accepts(Tier::Exact));
    }

    #[test]
    fn tie_break_tier_first() {
        assert_eq!(
            order(&[
                graded(hit(0, 1, 900), Tier::Fuzzy, 1, "a"),
                graded(hit(1, 9, 1), Tier::Prefix, 99, "z")
            ]),
            [1, 0]
        );
    }

    #[test]
    fn tie_break_score() {
        assert_eq!(
            order(&[
                graded(hit(0, 1, 1), Tier::Prefix, 1, "a"),
                graded(hit(1, 9, 2), Tier::Prefix, 9, "z")
            ]),
            [1, 0]
        );
    }

    #[test]
    fn tie_break_shorter_title() {
        assert_eq!(
            order(&[
                graded(hit(0, 1, 5), Tier::Prefix, 9, "a"),
                graded(hit(1, 9, 5), Tier::Prefix, 3, "z")
            ]),
            [1, 0]
        );
    }

    #[test]
    fn tie_break_key_bytes() {
        assert_eq!(
            order(&[
                graded(hit(0, 1, 5), Tier::Prefix, 3, "b"),
                graded(hit(1, 9, 5), Tier::Prefix, 3, "a")
            ]),
            [1, 0]
        );
    }

    #[test]
    fn tie_break_plugin() {
        assert_eq!(
            order(&[
                graded(hit(0, 2, 5), Tier::Prefix, 3, "a"),
                graded(hit(1, 1, 5), Tier::Prefix, 3, "a")
            ]),
            [1, 0]
        );
    }

    #[test]
    fn tie_break_slot() {
        assert_eq!(
            order(&[
                graded(hit(7, 1, 5), Tier::Prefix, 3, "a"),
                graded(hit(2, 1, 5), Tier::Prefix, 3, "a")
            ]),
            [2, 7]
        );
    }

    fn boosted(tier: Tier, score: u16, slot: u32, pick: f64, frecency: f64) -> Hit<'static> {
        Hit {
            pick,
            frecency,
            ..graded(hit(slot, 1, score), tier, 5, "k")
        }
    }

    const NONE: f64 = f64::NEG_INFINITY;

    #[test]
    fn pick_beats_frecency_and_frecency_beats_score() {
        assert_eq!(
            order(&[
                boosted(Tier::Prefix, 900, 0, NONE, 50.0),
                boosted(Tier::Prefix, 1, 1, 10.0, NONE)
            ]),
            [1, 0]
        );
        assert_eq!(
            order(&[
                boosted(Tier::Prefix, 900, 0, NONE, NONE),
                boosted(Tier::Prefix, 1, 1, NONE, 3.0)
            ]),
            [1, 0]
        );
        assert_eq!(
            order(&[
                boosted(Tier::Prefix, 9, 0, 1.0, 5.0),
                boosted(Tier::Prefix, 9, 1, 2.0, 1.0)
            ]),
            [1, 0]
        );
    }

    #[test]
    fn a_higher_tier_beats_any_pick() {
        assert_eq!(
            order(&[
                boosted(Tier::Substring, 900, 0, 1e9, 1e9),
                boosted(Tier::Exact, 1, 1, NONE, NONE)
            ]),
            [1, 0]
        );
    }

    #[test]
    fn all_absent_is_the_plain_match_order() {
        let plain = [
            graded(hit(7, 1, 5), Tier::Prefix, 3, "a"),
            graded(hit(1, 1, 9), Tier::Fuzzy, 3, "a"),
            graded(hit(2, 1, 5), Tier::Prefix, 2, "z"),
            graded(hit(3, 2, 6), Tier::Prefix, 9, "b"),
            graded(hit(4, 2, 0), Tier::Exact, 3, "b"),
        ];
        assert_eq!(order(&plain), [4, 3, 2, 7, 1]);
    }

    #[test]
    fn negative_infinity_needs_no_nan_path() {
        let a = boosted(Tier::Prefix, 5, 0, NONE, NONE);
        let b = boosted(Tier::Prefix, 5, 0, NONE, NONE);
        assert_eq!(a.rank_cmp(&b), std::cmp::Ordering::Equal);
        let c = boosted(Tier::Prefix, 5, 1, f64::MIN, NONE);
        assert_eq!(c.rank_cmp(&a), std::cmp::Ordering::Less);
        assert_eq!(a.rank_cmp(&c), std::cmp::Ordering::Greater);
    }

    #[test]
    fn same_input_same_output_in_any_push_order() {
        let hits = [
            graded(hit(7, 1, 5), Tier::Prefix, 3, "a"),
            graded(hit(1, 1, 5), Tier::Fuzzy, 3, "a"),
            graded(hit(2, 1, 5), Tier::Prefix, 3, "a"),
            graded(hit(3, 2, 0), Tier::Exact, 3, "b"),
        ];
        let mut reversed = hits;
        reversed.reverse();
        assert_eq!(order(&hits), order(&reversed));
    }

    #[test]
    fn accepts_follows_the_worst_kept_tier() {
        let mut sink = Sink::new(2);
        assert!(sink.accepts(Tier::Typo));
        sink.push(graded(hit(0, 1, 1), Tier::Prefix, 1, "a"));
        assert!(sink.accepts(Tier::Typo));
        sink.push(graded(hit(1, 1, 1), Tier::Substring, 1, "b"));
        assert!(!sink.accepts(Tier::Typo));
        assert!(!sink.accepts(Tier::Fuzzy));
        assert!(sink.accepts(Tier::Substring));
        assert!(sink.accepts(Tier::Exact));
    }

    #[test]
    fn a_floor_drops_weaker_hits_and_forks_keep_it() {
        let mut sink = Sink::new(4);
        sink.set_floor(Some(Tier::Substring));
        assert!(!sink.accepts(Tier::Fuzzy));
        assert!(sink.accepts(Tier::Substring));
        sink.push(graded(hit(0, 1, 9), Tier::Fuzzy, 1, "a"));
        sink.push(graded(hit(1, 1, 9), Tier::Typo, 1, "b"));
        sink.push(graded(hit(2, 1, 1), Tier::Substring, 1, "c"));
        let mut fork = sink.fork(SinkStorage::default());
        fork.push(graded(hit(3, 1, 9), Tier::Fuzzy, 1, "d"));
        sink.absorb(&mut fork);
        assert_eq!(sink.len(), 1);
        sink.set_floor(None);
        sink.push(graded(hit(4, 1, 9), Tier::Fuzzy, 1, "e"));
        assert_eq!(sink.len(), 2);
    }

    #[test]
    fn cancelled_by_newer_number() {
        let latest = AtomicU64::new(5);
        let closing = AtomicBool::new(false);
        let sink = Sink::from_storage(
            SinkStorage::default(),
            5,
            Some(Cancel {
                latest: &latest,
                own: 5,
                closing: &closing,
            }),
        );
        assert!(!sink.cancelled());
        latest.store(6, Ordering::SeqCst);
        assert!(sink.cancelled());
        assert!(sink.superseded());
        assert!(!sink.timed_out());
    }

    #[test]
    fn cancelled_by_closing() {
        let latest = AtomicU64::new(5);
        let closing = AtomicBool::new(false);
        let sink = Sink::from_storage(
            SinkStorage::default(),
            5,
            Some(Cancel {
                latest: &latest,
                own: 5,
                closing: &closing,
            }),
        );
        closing.store(true, Ordering::SeqCst);
        assert!(sink.cancelled());
        assert!(sink.superseded());
    }

    #[test]
    fn cancelled_by_deadline() {
        let mut sink = Sink::new(5);
        sink.set_deadline(Some(Instant::now() + Duration::from_secs(60)));
        assert!(!sink.cancelled());
        sink.set_deadline(Some(
            Instant::now()
                .checked_sub(Duration::from_millis(1))
                .unwrap(),
        ));
        assert!(sink.cancelled());
        assert!(sink.timed_out());
        assert!(!sink.superseded());
        sink.set_deadline(None);
        assert!(!sink.cancelled());
    }

    #[test]
    fn remove_plugin_drops_only_its_hits() {
        let mut sink = Sink::new(10);
        sink.push(graded(hit(0, 1, 1), Tier::Prefix, 1, "a"));
        sink.push(graded(hit(1, 2, 1), Tier::Prefix, 1, "b"));
        sink.push(graded(hit(2, 2, 1), Tier::Exact, 1, "c"));
        sink.remove_plugin(2);
        let slots: Vec<u32> = sink.finish().iter().map(|h| h.slot).collect();
        assert_eq!(slots, [0]);
    }

    #[test]
    fn raise_replaces_only_a_weaker_hit_of_the_same_item() {
        let mut sink = Sink::new(3);
        sink.push(graded(hit(0, 1, 9), Tier::Fuzzy, 1, "a"));
        sink.push(graded(hit(1, 1, 1), Tier::WordStart, 1, "b"));
        sink.push(graded(hit(0, 2, 1), Tier::Fuzzy, 1, "c"));
        // Held as Fuzzy: the Substring hit takes its place, and nothing else moves.
        sink.raise(graded(hit(0, 1, 0), Tier::Substring, 1, "a"));
        // Held as WordStart, which ranks first: the weaker hit is ignored.
        sink.raise(graded(hit(1, 1, 0), Tier::Substring, 1, "b"));
        let held: Vec<(u16, u32, Tier)> = sink
            .finish()
            .iter()
            .map(|h| (h.plugin, h.slot, h.tier))
            .collect();
        assert_eq!(
            held,
            [
                (1, 1, Tier::WordStart),
                (1, 0, Tier::Substring),
                (2, 0, Tier::Fuzzy)
            ]
        );
        // Not held: a plain push, which evicts the worst once full.
        sink.raise(graded(hit(7, 1, 0), Tier::Exact, 1, "d"));
        assert_eq!(sink.len(), 3);
        assert!(sink.contains(1, 7));
        assert!(!sink.contains(2, 0));
    }

    #[test]
    fn raise_keeps_the_held_hit_on_an_equal_tier() {
        // A hold at the raised tier or above is kept.
        let mut sink = Sink::new(3);
        let held = graded(hit(0, 1, 9), Tier::Substring, 1, "a");
        sink.push(held);
        sink.raise(graded(hit(0, 1, 1), Tier::Substring, 1, "b"));
        assert_eq!(sink.finish(), [held]);
    }

    #[test]
    fn lift_takes_only_a_higher_tier_and_then_drops_the_match() {
        let mut sink = Sink::new(3);
        let held = Hit {
            exactness: 1,
            ..graded(hit(4, 1, 3), Tier::Prefix, 1, "a")
        };
        sink.push(held);
        // An equal tier is not an alias win: the row keeps its key and exactness.
        assert!(sink.lift(1, 4, Tier::Prefix));
        assert_eq!(sink.finish(), [held]);
        // A win describes no key, and exactness is 0 outside the name tiers.
        assert!(sink.lift(1, 4, Tier::Alias));
        let lifted = sink.finish()[0];
        assert_eq!(
            (
                lifted.tier,
                lifted.key_index,
                lifted.exactness,
                lifted.score
            ),
            (Tier::Alias, NO_KEY, 0, 3)
        );
        assert!(!sink.lift(1, 9, Tier::Alias), "not held");
    }

    #[test]
    fn worst_equality_is_the_rank_order_equality() {
        let a = graded(hit(0, 1, 5), Tier::Prefix, 3, "a");
        // key_index is no rank key, so this hit ranks equal to `a`.
        let same_rank = Hit { key_index: 99, ..a };
        let other_slot = graded(hit(1, 1, 5), Tier::Prefix, 3, "a");
        assert_eq!(Worst(a), Worst(same_rank));
        assert_ne!(Worst(a), Worst(other_slot));
    }

    #[test]
    fn contains_follows_eviction() {
        let mut sink = Sink::new(2);
        sink.push(graded(hit(7, 3, 1), Tier::Fuzzy, 1, "a"));
        assert!(sink.contains(3, 7));
        assert!(!sink.contains(4, 7), "another plugin's slot 7");
        assert!(!sink.contains(3, 8));
        sink.push(graded(hit(8, 3, 1), Tier::Exact, 1, "b"));
        sink.push(graded(hit(9, 3, 1), Tier::Exact, 1, "c"));
        assert!(!sink.contains(3, 7), "the worst hit was evicted");
        assert!(sink.contains(3, 8) && sink.contains(3, 9));
    }

    #[test]
    fn finish_can_run_twice() {
        let mut sink = Sink::new(10);
        sink.push(graded(hit(0, 1, 1), Tier::Prefix, 1, "a"));
        assert_eq!(sink.finish().len(), 1);
        sink.push(graded(hit(1, 2, 1), Tier::Exact, 1, "b"));
        let slots: Vec<u32> = sink.finish().iter().map(|h| h.slot).collect();
        assert_eq!(slots, [1, 0]);
    }

    #[test]
    fn storage_is_reused_across_queries() {
        let mut storage = SinkStorage::default();
        let keys: Vec<String> = (0..200).map(|i| format!("key{i}")).collect();
        let mut first = None;
        for _ in 0..100 {
            let mut sink = Sink::from_storage(storage, 50, None);
            for (slot, key) in (0_u32..).zip(&keys) {
                sink.push(Hit {
                    tier: Tier::Fuzzy,
                    score: u16::try_from(slot % 7).unwrap(),
                    title_len: 3,
                    key,
                    plugin: 1,
                    slot,
                    key_index: slot,
                    pick: f64::NEG_INFINITY,
                    frecency: f64::NEG_INFINITY,
                    exactness: 0,
                });
            }
            assert_eq!(sink.finish().len(), 50);
            storage = sink.into_storage();
            let caps = (storage.heap.capacity(), storage.out.capacity());
            assert!(caps.0 >= 50 && caps.1 >= 50);
            match first {
                None => first = Some(caps),
                Some(before) => assert_eq!(caps, before, "a query reallocated the sink"),
            }
        }
    }

    #[test]
    fn non_binding_plugin_cap_bypasses_recount_and_keeps_top_hits() {
        let mut sink = Sink::new(4);
        sink.set_plugin_cap(Some((1, 4)));
        assert_eq!(sink.plugin_cap(), Some(4));
        for slot in 0..20_u16 {
            sink.push(graded(hit(u32::from(slot), 1, slot), Tier::Fuzzy, 1, "a"));
        }
        // Cap >= capacity never tracks held count or triggers recount_cap on eviction.
        assert_eq!(sink.cap.unwrap().held, 0);
        let slots: Vec<u32> = sink.finish().iter().map(|h| h.slot).collect();
        assert_eq!(slots, [19, 18, 17, 16]);
    }
}

#[cfg(test)]
mod size_tests {
    use super::Hit;

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn the_exactness_byte_fits_in_the_padding() {
        // 48 bytes: the heap of every keystroke must not grow.
        assert_eq!(size_of::<Hit<'_>>(), 48);
    }
}
