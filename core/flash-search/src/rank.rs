//! The shared ranking loops every key-based plugin calls.

use std::ops::Range;

use crate::boost::Boosts;
use crate::keys::{KeySet, KeySource, SHORT_QUERY_ATOM_CHARS};
use crate::matcher::{Candidate, Pass};
use crate::query::Query;
use crate::sink::{Hit, NO_KEY, Sink};
use crate::tier::{Tier, tier_and_exactness, tier_of, typo_allowed};
use crate::to_u32;
use crate::typo;

/// Typical byte length of a file name key, used to size the reusable lowercase buffer once per chunk.
const TYPICAL_KEY_BYTES: usize = 32;

/// Recency and key-prefix settings for [`search_keys_by_recency`].
#[derive(Debug, Clone, Copy)]
pub struct RecencyKeys<'a> {
    /// Recency stamp per slot (placed in the frecency slot of each hit).
    pub recency: &'a [f64],
    /// Maximum UTF-8 bytes of each key passed to the matcher, cut at a char boundary.
    pub max_key_bytes: usize,
}

/// Where a hit's pick and frecency stamps come from. The loop is monomorphised per source, so
/// choosing one costs no call per hit.
trait Stamps {
    fn stamps(&self, slot: u32) -> (f64, f64);
}

/// Picks and frecency as the core lends them.
struct FromBoosts<'b>(&'b Boosts);

impl Stamps for FromBoosts<'_> {
    fn stamps(&self, slot: u32) -> (f64, f64) {
        self.0.get(slot)
    }
}

/// A plugin's own recency per slot in the frecency place, with no pick.
struct FromRecency<'r>(&'r [f64]);

impl Stamps for FromRecency<'_> {
    fn stamps(&self, slot: u32) -> (f64, f64) {
        let at = self
            .0
            .get(slot as usize)
            .copied()
            .unwrap_or(f64::NEG_INFINITY);
        (f64::NEG_INFINITY, at)
    }
}

/// Matches every key of `keys` against the query in chunks and pushes the best key of each
/// matching item into `out`. Stops at the first chunk boundary where `out.cancelled()` is true.
/// The matcher must already be prepared for `q.folded`.
///
/// Alias hits lent through `q.boosts` lift a found item to their tier when it is higher,
/// and items the matcher never found are pushed after the loop, so each item appears once. A
/// query cut by its deadline still gets them; a superseded one does not.
pub fn search_keys<'v>(keys: &'v KeySet, plugin: u16, q: &mut Query<'_>, out: &mut Sink<'v>) {
    let boosts = q.boosts;
    let total = keys.len_keys();
    let stamps = FromBoosts(boosts);
    let ctx = Ctx::new(&keys, plugin, &stamps, boosts, Mode::Names, q);
    match_keys(&ctx, q, 0..total, out);
}

/// The name loop of [`search_keys`] over any [`KeySource`], restricted to the keys in `range`:
/// the whole-word rule and the typo distance apply, picks and frecency come from
/// `q.boosts`, and `keys.admits` is asked after grading, before the push. There is no alias pass
/// ([`push_alias_hits`] adds it after the last range), so workers can search ranges side by side.
/// Range ends are moved forward until they do not split one item's keys. Returns the number of
/// items pushed.
pub fn search_source<'v, K: KeySource<'v>>(
    keys: &K,
    plugin: u16,
    range: Range<u32>,
    q: &mut Query<'_>,
    out: &mut Sink<'v>,
) -> usize {
    let boosts = q.boosts;
    let total = keys.len_keys();
    let start = snap(keys, (range.start as usize).min(total), total);
    let end = snap(keys, (range.end as usize).min(total), total);
    if start >= end {
        return 0;
    }
    let stamps = FromBoosts(boosts);
    let ctx = Ctx::new(keys, plugin, &stamps, Boosts::EMPTY, Mode::Names, q);
    match_keys(&ctx, q, start..end, out)
}

// Moves `at` forward to the first key of an item, so a range or chunk never splits one.
fn snap<'v, K: KeySource<'v>>(keys: &K, mut at: usize, total: usize) -> usize {
    while at > 0 && at < total && keys.slot_of(to_u32(at)) == keys.slot_of(to_u32(at - 1)) {
        at += 1;
    }
    at
}

fn alias_hit<'v, K: KeySource<'v>, S: Stamps>(
    keys: &K,
    key: &'v str,
    plugin: u16,
    slot: u32,
    tier: Tier,
    stamps: &S,
) -> Option<Hit<'v>> {
    if !keys.admits(slot) {
        return None;
    }
    let (pick, frecency) = stamps.stamps(slot);
    Some(Hit {
        tier,
        score: 0,
        title_len: keys.title_len(slot),
        key,
        plugin,
        slot,
        key_index: NO_KEY,
        pick,
        frecency,
        exactness: 0,
    })
}

/// The alias pass of [`search_keys`] for a source searched by [`search_source`]: an alias
/// entry lent through `q.boosts` lifts the held hit of its item to the alias tier, and an entry
/// whose item the sink does not hold is pushed as its own hit, when `keys.admits` it. A query
/// that was superseded gets none, as in [`search_keys`].
pub fn push_alias_hits<'v, K: KeySource<'v>>(
    keys: &K,
    plugin: u16,
    q: &Query<'_>,
    out: &mut Sink<'v>,
) {
    if out.superseded() {
        return;
    }
    let stamps = FromBoosts(q.boosts);
    for &(slot, tier) in q.boosts.aliases() {
        if slot as usize >= keys.len_items() || out.lift(plugin, slot, tier) {
            continue;
        }
        let key = keys.key(keys.title_key(slot));
        if let Some(hit) = alias_hit(keys, key, plugin, slot, tier, &stamps) {
            out.push(hit);
        }
    }
}

/// [`search_keys`] for plugins that order their items by their own recency:
/// every hit gets `pick = NEG_INFINITY` and `frecency = recency[slot]` (`NEG_INFINITY` past its
/// end), and there is no alias pass. Texts are not names, so neither the whole-word promotion nor
/// the typo distance applies: exactness is always 0. The matcher sees at most the first `max_key_bytes` of each
/// key, cut at a char boundary, so long texts stay on the matcher's fast path. Returns the number
/// of items pushed.
pub fn search_keys_by_recency<'v>(
    keys: &'v KeySet,
    plugin: u16,
    recency: RecencyKeys<'_>,
    q: &mut Query<'_>,
    out: &mut Sink<'v>,
) -> usize {
    let total = keys.len_keys();
    let stamps = FromRecency(recency.recency);
    let ctx = Ctx::new(
        &keys,
        plugin,
        &stamps,
        Boosts::EMPTY,
        Mode::Recency {
            max_key_bytes: recency.max_key_bytes,
        },
        q,
    );
    match_keys(&ctx, q, 0..total, out)
}

/// The first `max` bytes of `key`, cut back to a char boundary.
fn head(key: &str, max: usize) -> &str {
    if key.len() <= max {
        return key;
    }
    key.get(..key.floor_char_boundary(max)).unwrap_or("")
}

/// Which loop runs: names get the whole-word rule and the typo distance; recency
/// plugins see only each key's head and grade plainly.
#[derive(Clone, Copy)]
enum Mode {
    Names,
    Recency { max_key_bytes: usize },
}

fn match_keys<'v, K: KeySource<'v>, S: Stamps>(
    ctx: &Ctx<'_, 'v, K, S>,
    q: &mut Query<'_>,
    range: Range<usize>,
    out: &mut Sink<'v>,
) -> usize {
    if q.folded.is_empty() {
        return 0;
    }
    let keys = ctx.keys;
    let total = range.end;
    let chunk = q.chunk.max(1);
    let typo_possible = q.matcher.supports_typos() && q.folded.atoms().any(typo_allowed);
    // Case-kept keys are matched and graded on one lowercased copy per chunk; the one buffer is reused by every chunk of the call. A worker
    // calls this once per chunk, so the buffer starts at a typical chunk's size instead of growing
    // by doubling a dozen times per call.
    let mut lower = if K::CASE_KEPT {
        String::with_capacity(chunk.saturating_mul(TYPICAL_KEY_BYTES))
    } else {
        String::new()
    };
    // Bit i is set once alias entry i was applied to a found item (at most 64 entries).
    let mut found = 0_u64;
    let mut pushed = 0_usize;
    let mut start = range.start;
    while start < total {
        if out.cancelled() {
            break;
        }
        // One item's keys never split across chunks, so its best key is chosen in one place.
        let end = snap(keys, (start + chunk).min(total), total);
        let batch: Vec<&str> = if K::CASE_KEPT {
            lower.clear();
            for i in start..end {
                lower.push_str(keys.key(to_u32(i)));
            }
            lower.make_ascii_lowercase();
            let mut at = 0_usize;
            // The one Vec per chunk a plugin may allocate; ASCII lowercasing keeps every byte length.
            (start..end)
                .map(|i| {
                    let len = keys.key(to_u32(i)).len();
                    let key = lower.get(at..at + len).unwrap_or("");
                    at += len;
                    key
                })
                .collect()
        } else {
            // The one Vec per chunk a plugin may allocate.
            (start..end)
                .map(|i| head(keys.key(to_u32(i)), ctx.max_key_bytes))
                .collect()
        };
        let base = to_u32(start);
        q.candidates.clear();
        q.matcher
            .match_batch(&batch, base, Pass::Exact, q.candidates);
        let exact_len = q.candidates.len();
        if typo_possible && out.accepts(Tier::Typo) {
            q.matcher
                .match_batch(&batch, base, Pass::Typo, q.candidates);
        }
        let (exact, typo) = q.candidates.split_at(exact_len);
        let graded = Graded { keys: &batch, base };
        let mut best = BestPerItem::new(ctx, &mut found, out);
        pushed += push_best(&mut best, q, &graded, exact);
        pushed += push_typo_only(&mut best, q, &graded, exact, typo);
        start = end;
    }
    if !ctx.aliases.aliases().is_empty() && !out.superseded() {
        push_unfound_aliases(ctx, found, out);
    }
    pushed
}

/// The keys the matcher saw for one chunk: what grading reads, so case-kept keys are graded on
/// their lowercased copy while hits borrow the original.
struct Graded<'b, 'k> {
    keys: &'b [&'k str],
    base: u32,
}

impl Graded<'_, '_> {
    fn get(&self, index: u32) -> &str {
        self.keys
            .get(index.wrapping_sub(self.base) as usize)
            .copied()
            .unwrap_or("")
    }
}

/// What one loop's helpers share.
struct Ctx<'k, 'v, K, S> {
    keys: &'k K,
    plugin: u16,
    stamps: &'k S,
    aliases: &'k Boosts,
    max_key_bytes: usize,
    is_names_mode: bool,
    // The source asks that a short query never match it with gaps.
    drops_gapped: bool,
    _view: std::marker::PhantomData<&'v ()>,
}

impl<'k, 'v, K: KeySource<'v>, S: Stamps> Ctx<'k, 'v, K, S> {
    fn new(
        keys: &'k K,
        plugin: u16,
        stamps: &'k S,
        aliases: &'k Boosts,
        mode: Mode,
        q: &Query<'_>,
    ) -> Self {
        let max_key_bytes = match mode {
            Mode::Names => usize::MAX,
            Mode::Recency { max_key_bytes } => max_key_bytes,
        };
        Self {
            keys,
            plugin,
            stamps,
            aliases,
            max_key_bytes,
            is_names_mode: matches!(mode, Mode::Names),
            drops_gapped: keys.short_queries_contiguous()
                && !q
                    .folded
                    .atoms()
                    .any(|a| a.chars().count() >= SHORT_QUERY_ATOM_CHARS),
            _view: std::marker::PhantomData,
        }
    }

    fn key(&self, index: u32) -> &'v str {
        head(self.keys.key(index), self.max_key_bytes)
    }
}

/// Pushes the alias entries no matched item claimed, as hits of their own.
fn push_unfound_aliases<'v, K: KeySource<'v>, S: Stamps>(
    ctx: &Ctx<'_, 'v, K, S>,
    found: u64,
    out: &mut Sink<'v>,
) {
    let keys = ctx.keys;
    for (i, &(slot, tier)) in ctx.aliases.aliases().iter().enumerate() {
        if found & bit(i) != 0 || slot as usize >= keys.len_items() {
            continue;
        }
        let key = ctx.key(keys.title_key(slot));
        if let Some(hit) = alias_hit(keys, key, ctx.plugin, slot, tier, ctx.stamps) {
            out.push(hit);
        }
    }
}

fn bit(i: usize) -> u64 {
    1_u64.checked_shl(to_u32(i)).unwrap_or(0)
}

/// Folds candidates sorted by slot into one best hit per item and emits each to `out`.
struct BestPerItem<'a, 'k, 'v, K, S> {
    ctx: &'a Ctx<'k, 'v, K, S>,
    found: &'a mut u64,
    out: &'a mut Sink<'v>,
    best: Option<(u32, Grade, Candidate)>,
    pushed: usize,
}

impl<'a, 'k, 'v, K: KeySource<'v>, S: Stamps> BestPerItem<'a, 'k, 'v, K, S> {
    fn new(ctx: &'a Ctx<'k, 'v, K, S>, found: &'a mut u64, out: &'a mut Sink<'v>) -> Self {
        Self {
            ctx,
            found,
            out,
            best: None,
            pushed: 0,
        }
    }

    fn offer(&mut self, slot: u32, grade: Grade, cand: Candidate) {
        match self.best {
            Some((best_slot, best_grade, best_c)) if best_slot == slot => {
                if (grade, cand.score) > (best_grade, best_c.score) {
                    self.best = Some((slot, grade, cand));
                }
            }
            Some(done) => {
                self.pushed += emit(self.ctx, done, self.found, self.out);
                self.best = Some((slot, grade, cand));
            }
            None => self.best = Some((slot, grade, cand)),
        }
    }

    fn flush(&mut self) -> usize {
        if let Some(done) = self.best.take() {
            self.pushed += emit(self.ctx, done, self.found, self.out);
        }
        std::mem::take(&mut self.pushed)
    }
}

/// Pushes one hit per item: its best key by tier, then score, then lower key index. Returns the
/// number of items pushed.
fn push_best<'v, K: KeySource<'v>, S: Stamps>(
    best: &mut BestPerItem<'_, '_, 'v, K, S>,
    q: &Query<'_>,
    graded: &Graded<'_, '_>,
    candidates: &[Candidate],
) -> usize {
    let keys = best.ctx.keys;
    let is_names_mode = best.ctx.is_names_mode;
    for c in candidates {
        let slot = keys.slot_of(c.index);
        let (key, word_starts) = (graded.get(c.index), keys.word_starts(c.index));
        let grade = if is_names_mode {
            tier_and_exactness(q.folded, key, word_starts)
        } else {
            (tier_of(q.folded, key, word_starts, false), 0)
        };
        best.offer(slot, grade, *c);
    }
    best.flush()
}

/// Pushes the best key of one item when the source admits the item; 1 when it was pushed.
fn emit<'v, K: KeySource<'v>, S: Stamps>(
    ctx: &Ctx<'_, 'v, K, S>,
    done: (u32, Grade, Candidate),
    found: &mut u64,
    out: &mut Sink<'v>,
) -> usize {
    if !ctx.keys.admits(done.0) || (ctx.drops_gapped && done.1.0 == Tier::Fuzzy) {
        return 0;
    }
    out.push(hit(ctx, done, found));
    1
}

/// A tier and its exactness byte.
type Grade = (Tier, u8);

/// Pushes typo-pass items that the exact pass did not find at all. Returns the number pushed.
///
/// For names an item's best key is its nearest by edit distance, then the higher score, then the
/// lower key index, and the hit's exactness is `255 - distance`.
fn push_typo_only<'v, K: KeySource<'v>, S: Stamps>(
    best: &mut BestPerItem<'_, '_, 'v, K, S>,
    q: &Query<'_>,
    graded: &Graded<'_, '_>,
    exact: &[Candidate],
    typo: &[Candidate],
) -> usize {
    if typo.is_empty() {
        return 0;
    }
    let keys = best.ctx.keys;
    let is_names_mode = best.ctx.is_names_mode;
    // Both lists ascend by key index, and slots ascend with it, so one walk filters them.
    let mut exact_slots = exact.iter().map(|c| keys.slot_of(c.index)).peekable();
    for c in typo {
        let slot = keys.slot_of(c.index);
        while exact_slots.next_if(|&s| s < slot).is_some() {}
        if exact_slots.peek() == Some(&slot) {
            continue;
        }
        let exactness = if is_names_mode {
            typo::UNMEASURED
                - typo::query_distance(q.folded, graded.get(c.index), keys.word_starts(c.index))
        } else {
            0
        };
        best.offer(slot, (Tier::Typo, exactness), *c);
    }
    best.flush()
}

fn hit<'v, K: KeySource<'v>, S: Stamps>(
    ctx: &Ctx<'_, 'v, K, S>,
    (slot, (tier, exactness), c): (u32, Grade, Candidate),
    found: &mut u64,
) -> Hit<'v> {
    let (pick, frecency) = ctx.stamps.stamps(slot);
    let (mut tier, mut key_index, mut exactness) = (tier, c.index, exactness);
    if !ctx.aliases.aliases().is_empty()
        && let Some((i, alias_tier)) = ctx.aliases.alias(slot)
    {
        *found |= bit(i);
        // The highlight would describe the title, not the alias that won.
        if alias_tier > tier {
            tier = alias_tier;
            key_index = NO_KEY;
            exactness = 0;
        }
    }
    Hit {
        tier,
        score: c.score,
        title_len: ctx.keys.title_len(slot),
        key: ctx.key(c.index),
        plugin: ctx.plugin,
        slot,
        key_index,
        pick,
        frecency,
        exactness,
    }
}

/// Pushes every item with a key that contains each atom of the query (AND, plain substring
/// search, no allocation), ordered by its own recency. An item's best key
/// by tier counts; the tier is the usual one ([`tier_of`]): Exact, Prefix, `WordStart` or
/// Substring, never Fuzzy. Checks `out.cancelled()` every `q.chunk` keys. Returns the number of
/// items that matched, also those the full sink turned away.
pub fn search_substrings_by_recency<'v>(
    keys: &'v KeySet,
    plugin: u16,
    recency: &[f64],
    q: &Query<'_>,
    out: &mut Sink<'v>,
) -> usize {
    if q.folded.is_empty() {
        return 0;
    }
    let stamps = FromRecency(recency);
    let chunk = q.chunk.max(1);
    let mut matched = 0_usize;
    // (slot, tier, key index) of the best key so far of the item being walked.
    let mut best: Option<(u32, Tier, u32)> = None;
    let mut emit = |best: Option<(u32, Tier, u32)>, out: &mut Sink<'v>| {
        let Some((slot, tier, i)) = best else {
            return;
        };
        matched += 1;
        if !out.accepts(tier) {
            return;
        }
        let (pick, frecency) = stamps.stamps(slot);
        out.push(Hit {
            tier,
            score: 0,
            title_len: keys.title_len(slot),
            key: keys.key(i),
            plugin,
            slot,
            key_index: i,
            pick,
            frecency,
            exactness: 0,
        });
    };
    for index in 0..keys.len_keys() {
        if index % chunk == 0 && out.cancelled() {
            best = None;
            break;
        }
        let i = to_u32(index);
        let slot = keys.slot_of(i);
        if best.is_some_and(|(s, _, _)| s != slot) {
            emit(best.take(), out);
        }
        let key = keys.key(i);
        if !q.folded.atoms().all(|atom| key.contains(atom)) {
            continue;
        }
        let tier = tier_of(q.folded, key, keys.word_starts(i), false);
        if best.is_none_or(|(_, t, _)| tier > t) {
            best = Some((slot, tier, i));
        }
    }
    emit(best, out);
    matched
}

#[cfg(test)]
mod tests;
