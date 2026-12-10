//! Builders the crate's tests share.

use crate::boost::Boosts;
use crate::keys::KeySet;
use crate::matcher::Matcher;
use crate::query::{CHUNK, FoldedQuery, Query};
use crate::sink::Hit;
use crate::tier::Tier;

/// A key set with one item per title and no alternate names.
pub(crate) fn key_set(titles: &[&str]) -> KeySet {
    let mut b = KeySet::builder();
    for title in titles {
        b.push_item(title, &[]);
    }
    b.build()
}

/// Runs `f` with the query `raw`, folded and prepared on `matcher`, over chunks of [`CHUNK`]
/// keys with `boosts`.
pub(crate) fn with_query<R>(
    raw: &str,
    matcher: &mut dyn Matcher,
    boosts: &Boosts,
    f: impl FnOnce(&mut Query<'_>) -> R,
) -> R {
    let mut folded = FoldedQuery::new();
    folded.set(raw);
    matcher.prepare(&folded);
    let mut candidates = Vec::new();
    let mut q = Query {
        raw,
        folded: &folded,
        matcher,
        candidates: &mut candidates,
        chunk: CHUNK,
        boosts,
    };
    f(&mut q)
}

/// The slots of `hits`, in order.
pub(crate) fn slots(hits: &[Hit<'_>]) -> Vec<u32> {
    hits.iter().map(|h| h.slot).collect()
}

/// A Prefix hit on key `"k"` of title length 5, with no pick or frecency.
pub(crate) fn hit(slot: u32, plugin: u16, score: u16) -> Hit<'static> {
    Hit {
        tier: Tier::Prefix,
        score,
        title_len: 5,
        key: "k",
        plugin,
        slot,
        key_index: slot,
        pick: f64::NEG_INFINITY,
        frecency: f64::NEG_INFINITY,
        exactness: 0,
    }
}
