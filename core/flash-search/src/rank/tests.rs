use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::search_keys;
use crate::boost::Boosts;
use crate::keys::KeySet;
use crate::matcher::{Candidate, DefaultMatcher, Matcher, Pass};
use crate::query::FoldedQuery;
use crate::sink::{Cancel, Sink, SinkStorage};
use crate::test_support::with_query;
use crate::tier::Tier;

/// Accepts every key whose text contains the first atom; counts calls per pass.
#[derive(Default)]
struct CountingMatcher {
    needle: String,
    exact_batches: usize,
    typo_batches: usize,
    batch_lens: Vec<usize>,
    on_batch: Option<Box<dyn FnMut() + Send>>,
}

impl Matcher for CountingMatcher {
    fn name(&self) -> &'static str {
        "counting"
    }
    fn supports_typos(&self) -> bool {
        true
    }
    fn prepare(&mut self, q: &FoldedQuery) {
        self.needle = q.atoms().next().unwrap_or("").to_owned();
    }
    fn match_batch(&mut self, keys: &[&str], base: u32, pass: Pass, out: &mut Vec<Candidate>) {
        match pass {
            Pass::Exact => {
                self.exact_batches += 1;
                self.batch_lens.push(keys.len());
                if let Some(f) = self.on_batch.as_mut() {
                    f();
                }
                for (i, k) in (base..).zip(keys) {
                    if k.contains(self.needle.as_str()) {
                        out.push(Candidate { index: i, score: 1 });
                    }
                }
            }
            Pass::Typo => self.typo_batches += 1,
        }
    }
    fn indices(&mut self, _key: &str, _out: &mut Vec<u32>) -> bool {
        false
    }
}

fn run<'a>(set: &'a KeySet, query: &str, matcher: &mut dyn Matcher, sink: &mut Sink<'a>) {
    run_boosted(set, query, matcher, Boosts::EMPTY, sink);
}

fn run_boosted<'a>(
    set: &'a KeySet,
    query: &str,
    matcher: &mut dyn Matcher,
    boosts: &Boosts,
    sink: &mut Sink<'a>,
) {
    with_query(query, matcher, boosts, |q| search_keys(set, 1, q, sink));
}

#[test]
fn hits_carry_their_boosts_and_rank_by_them_within_a_tier() {
    let mut b = KeySet::builder();
    b.push_item("Safari", &[]);
    b.push_item("Slack", &[]);
    b.push_item("Spotify", &[]);
    let set = b.build();
    let mut boosts = Boosts::default();
    boosts.push_frecency(0, 100.0);
    boosts.push_picks(2, 1.0);
    boosts.finish();
    let mut m = DefaultMatcher::new();
    let mut sink = Sink::new(50);
    run_boosted(&set, "s", &mut m, &boosts, &mut sink);
    let hits = sink.finish();
    let slots: Vec<u32> = hits.iter().map(|h| h.slot).collect();
    // All three are Prefix: the pick (Spotify) first, then frecency (Safari), then the rest.
    assert_eq!(slots, [2, 0, 1]);
    assert!((hits[0].pick - 1.0).abs() < 1e-12);
    assert!((hits[1].frecency - 100.0).abs() < 1e-12);
    assert!(hits[2].pick.is_infinite() && hits[2].frecency.is_infinite());

    let mut sink = Sink::new(50);
    run(&set, "s", &mut m, &mut sink);
    let plain: Vec<u32> = sink.finish().iter().map(|h| h.slot).collect();
    assert_eq!(plain, [1, 0, 2], "shorter title first without boosts");
}

#[test]
fn chunks_never_split_an_item() {
    let mut b = KeySet::builder();
    for i in 0..2047 {
        b.push_item(&format!("item {i}"), &[]);
    }
    // Keys 2047..2050 belong to one item and straddle the 2048 boundary.
    b.push_item("straddle", &["straddle two", "straddle three"]);
    for i in 0..10 {
        b.push_item(&format!("tail {i}"), &[]);
    }
    let set = b.build();
    let mut m = CountingMatcher::default();
    let mut sink = Sink::new(50);
    run(&set, "straddle", &mut m, &mut sink);
    assert_eq!(m.batch_lens, [2050, 10]);
    let hits = sink.finish();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].slot, 2047);
}

#[test]
fn best_key_per_item() {
    let mut b = KeySet::builder();
    b.push_item("Visual Studio Code", &["Code"]);
    b.push_item("Xcode", &[]);
    let set = b.build();
    let mut m = DefaultMatcher::new();
    let mut sink = Sink::new(50);
    run(&set, "code", &mut m, &mut sink);
    let hits = sink.finish();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].slot, 0);
    assert_eq!(hits[0].tier, Tier::Exact);
    assert_eq!(hits[0].key, "code");
    assert_eq!(hits[0].key_index, 1);
    assert_eq!(hits[1].slot, 1);
    assert_eq!(hits[1].tier, Tier::Substring);
}

#[test]
fn typo_pass_skipped_when_the_sink_is_full_of_better_tiers() {
    let mut b = KeySet::builder();
    for i in 0..100 {
        b.push_item(&format!("abcd {i}"), &[]);
    }
    let set = b.build();
    let mut m = CountingMatcher::default();
    let mut sink = Sink::new(5);
    run(&set, "abcd", &mut m, &mut sink);
    // One chunk: the typo pass ran because the sink was still empty when it was checked.
    assert_eq!(m.typo_batches, 1);

    let mut b = KeySet::builder();
    for i in 0..5000 {
        b.push_item(&format!("abcd {i}"), &[]);
    }
    let set = b.build();
    let mut m = CountingMatcher::default();
    let mut sink = Sink::new(5);
    run(&set, "abcd", &mut m, &mut sink);
    assert_eq!(m.exact_batches, 3);
    // After the first chunk the sink holds five prefix hits, so no typo hit can enter.
    assert_eq!(m.typo_batches, 1);
}

#[test]
fn cancel_between_chunks_stops_early() {
    let mut b = KeySet::builder();
    for i in 0..10_000 {
        b.push_item(&format!("abcd {i}"), &[]);
    }
    let set = b.build();
    let latest = std::sync::Arc::new(AtomicU64::new(1));
    let closing = AtomicBool::new(false);
    let mut m = CountingMatcher::default();
    let bump = std::sync::Arc::clone(&latest);
    m.on_batch = Some(Box::new(move || {
        bump.store(2, Ordering::SeqCst);
    }));
    let mut sink = Sink::from_storage(
        SinkStorage::default(),
        50,
        Some(Cancel {
            latest: &latest,
            own: 1,
            closing: &closing,
        }),
    );
    run(&set, "abcd", &mut m, &mut sink);
    assert_eq!(m.exact_batches, 1);
}

#[test]
fn typo_hits_only_for_items_the_exact_pass_missed() {
    let mut b = KeySet::builder();
    b.push_item("Google Chrome", &[]);
    b.push_item("Chrome Remote", &["chorme alias"]);
    let set = b.build();
    let mut m = DefaultMatcher::new();
    let mut sink = Sink::new(50);
    run(&set, "chorme", &mut m, &mut sink);
    let hits = sink.finish();
    let google = hits.iter().find(|h| h.slot == 0).unwrap();
    assert_eq!(google.tier, Tier::Typo);
    let remote = hits.iter().find(|h| h.slot == 1).unwrap();
    assert_eq!(remote.tier, Tier::Prefix);
    assert_eq!(remote.key, "chorme alias");
}

#[test]
fn no_typo_pass_for_a_query_too_short_for_typos() {
    // Atoms under four chars get no typo budget, so the pass would find nothing.
    let mut b = KeySet::builder();
    b.push_item("abcd one", &[]);
    let set = b.build();
    let mut m = CountingMatcher::default();
    let mut sink = Sink::new(50);
    run(&set, "abc", &mut m, &mut sink);
    assert_eq!((m.exact_batches, m.typo_batches), (1, 0));
}

#[test]
fn an_equal_grade_and_score_keeps_the_lower_key() {
    // The title comes first, so a tie keeps the key whose ranges are visible.
    let mut b = KeySet::builder();
    b.push_item("abcd one", &["abcd two"]);
    let set = b.build();
    let mut m = CountingMatcher::default();
    let mut sink = Sink::new(50);
    run(&set, "abcd", &mut m, &mut sink);
    let hits = sink.finish();
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].key_index, hits[0].key), (0, "abcd one"));
    assert_eq!((hits[0].tier, hits[0].exactness), (Tier::Prefix, 1));
}

#[test]
fn empty_query_pushes_nothing() {
    let mut b = KeySet::builder();
    b.push_item("Safari", &[]);
    let set = b.build();
    let mut m = DefaultMatcher::new();
    let mut sink = Sink::new(50);
    run(&set, "   ", &mut m, &mut sink);
    assert!(sink.is_empty());
}

mod alias_tests {
    use std::sync::atomic::{AtomicBool, AtomicU64};
    use std::time::{Duration, Instant};

    use crate::boost::Boosts;
    use crate::keys::KeySet;
    use crate::matcher::DefaultMatcher;
    use crate::rank::search_keys;
    use crate::sink::{Cancel, Hit, NO_KEY, Sink, SinkStorage};
    use crate::test_support::{key_set, with_query};
    use crate::tier::Tier;

    fn set() -> KeySet {
        key_set(&["Slack", "Safari", "Work Chat", "Photoshop"])
    }

    fn run<'a>(set: &'a KeySet, query: &str, boosts: &Boosts, sink: &mut Sink<'a>) {
        with_query(query, &mut DefaultMatcher::new(), boosts, |q| {
            search_keys(set, 1, q, sink);
        });
    }

    fn by_slot<'a>(hits: &'a [Hit<'a>], slot: u32) -> Vec<&'a Hit<'a>> {
        hits.iter().filter(|h| h.slot == slot).collect()
    }

    #[test]
    fn an_alias_on_an_item_the_matcher_never_finds_is_pushed_once() {
        let set = set();
        let mut boosts = Boosts::default();
        boosts.push_alias(0, Tier::Alias);
        boosts.finish();
        let mut sink = Sink::new(50);
        run(&set, "work", &boosts, &mut sink);
        let hits = sink.finish();
        let slack = by_slot(hits, 0);
        assert_eq!(slack.len(), 1);
        assert_eq!(slack[0].tier, Tier::Alias);
        assert_eq!(slack[0].key_index, NO_KEY);
        assert_eq!(slack[0].key, "slack");
        assert_eq!(slack[0].score, 0);
        assert_eq!(hits[0].slot, 0, "the alias wins over the word-start hit");
    }

    #[test]
    fn an_alias_prefix_on_an_exact_match_stays_exact_with_its_key() {
        let set = set();
        let mut boosts = Boosts::default();
        boosts.push_alias(1, Tier::Prefix);
        boosts.finish();
        let mut sink = Sink::new(50);
        run(&set, "safari", &boosts, &mut sink);
        let hits = sink.finish();
        let safari = by_slot(hits, 1);
        assert_eq!(safari.len(), 1);
        assert_eq!(safari[0].tier, Tier::Exact);
        assert_eq!(safari[0].key_index, set.title_key(1));
    }

    #[test]
    fn an_alias_on_a_fuzzy_match_lifts_it_and_drops_its_key() {
        let set = set();
        let mut boosts = Boosts::default();
        boosts.push_alias(3, Tier::Alias);
        boosts.finish();
        let mut sink = Sink::new(50);
        run(&set, "ptshp", &boosts, &mut sink);
        let hits = sink.finish();
        let ps = by_slot(hits, 3);
        assert_eq!(ps.len(), 1);
        assert_eq!(ps[0].tier, Tier::Alias);
        assert_eq!(ps[0].key_index, NO_KEY);
        assert!(ps[0].score > 0, "the matcher's score stays");
    }

    #[test]
    fn no_item_appears_twice() {
        let set = set();
        let mut boosts = Boosts::default();
        for slot in 0..4 {
            boosts.push_alias(slot, Tier::Prefix);
        }
        boosts.finish();
        let mut sink = Sink::new(50);
        run(&set, "s", &boosts, &mut sink);
        let hits = sink.finish();
        for slot in 0..4 {
            assert_eq!(by_slot(hits, slot).len(), 1, "slot {slot}");
        }
    }

    #[test]
    fn a_superseded_query_pushes_no_alias_hits() {
        let set = set();
        let mut boosts = Boosts::default();
        boosts.push_alias(0, Tier::Alias);
        boosts.finish();
        let latest = AtomicU64::new(2);
        let closing = AtomicBool::new(false);
        let mut sink = Sink::from_storage(
            SinkStorage::default(),
            50,
            Some(Cancel {
                latest: &latest,
                own: 1,
                closing: &closing,
            }),
        );
        run(&set, "work", &boosts, &mut sink);
        assert!(sink.is_empty());
    }

    #[test]
    fn a_deadline_cut_query_still_pushes_them() {
        let set = set();
        let mut boosts = Boosts::default();
        boosts.push_alias(0, Tier::Alias);
        boosts.finish();
        let mut sink = Sink::new(50);
        sink.set_deadline(Instant::now().checked_sub(Duration::from_millis(1)));
        run(&set, "work", &boosts, &mut sink);
        let hits = sink.finish();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].slot, 0);
        assert_eq!(hits[0].tier, Tier::Alias);
    }

    #[test]
    fn an_unfound_alias_hit_carries_its_own_title_key() {
        let set = set();
        let mut boosts = Boosts::default();
        boosts.push_alias(2, Tier::Alias);
        boosts.finish();
        let mut sink = Sink::new(50);
        run(&set, "slack", &boosts, &mut sink);
        let hits = sink.finish();
        let chat = by_slot(hits, 2);
        assert_eq!(chat.len(), 1);
        assert_eq!((chat[0].key, chat[0].key_index), ("work chat", NO_KEY));
    }

    #[test]
    fn an_alias_of_the_same_tier_keeps_the_match() {
        // The alias gets the row only when its tier wins; an equal tier is no win.
        let set = set();
        let mut boosts = Boosts::default();
        boosts.push_alias(2, Tier::Prefix);
        boosts.finish();
        let mut sink = Sink::new(50);
        run(&set, "work", &boosts, &mut sink);
        let hits = sink.finish();
        let chat = by_slot(hits, 2);
        assert_eq!(chat.len(), 1);
        assert_eq!(
            (chat[0].tier, chat[0].key_index, chat[0].exactness),
            (Tier::Prefix, set.title_key(2), 1)
        );
    }

    #[test]
    fn alias_slots_past_the_items_are_skipped() {
        let set = set();
        let mut boosts = Boosts::default();
        boosts.push_alias(99, Tier::Alias);
        boosts.finish();
        let mut sink = Sink::new(50);
        run(&set, "zzzz", &boosts, &mut sink);
        assert!(sink.is_empty());
    }
}

mod recency_tests {
    use std::sync::atomic::{AtomicBool, AtomicU64};

    use crate::boost::Boosts;
    use crate::keys::KeySet;
    use crate::matcher::DefaultMatcher;
    use crate::query::Query;
    use crate::rank::{RecencyKeys, search_keys_by_recency, search_substrings_by_recency};
    use crate::sink::{CANCEL_CHECKS, Cancel, Sink, SinkStorage};
    use crate::test_support::{key_set, slots, with_query};
    use crate::tier::Tier;

    /// Runs `f` with the query `raw` on the default matcher and no boosts.
    fn plain_query<R>(raw: &str, f: impl FnOnce(&mut Query<'_>) -> R) -> R {
        with_query(raw, &mut DefaultMatcher::new(), Boosts::EMPTY, f)
    }

    #[test]
    fn substring_needs_every_atom_and_orders_by_tier_then_recency() {
        let keys = key_set(&[
            "invoice march 2026",
            "march invoice copy",
            "the invoice for march",
            "invoice only",
            "a hint of marching invoices",
        ]);
        let recency = [10.0, 50.0, 40.0, 99.0, 30.0];
        let mut sink = Sink::new(50);
        let matched = plain_query("invoice march", |q| {
            search_substrings_by_recency(&keys, 3, &recency, q, &mut sink)
        });
        assert_eq!(matched, 4, "'invoice only' lacks march");
        let hits = sink.finish();
        // Prefix (whole query) leads; the other three are WordStart, newest first.
        assert_eq!(slots(hits), [0, 1, 2, 4]);
        assert_eq!(hits[0].tier, Tier::Prefix);
        assert!(hits[1..].iter().all(|h| h.tier == Tier::WordStart));
        assert!((hits[1].frecency - 50.0).abs() < 1e-12);
        assert!(
            hits.iter()
                .all(|h| h.pick == f64::NEG_INFINITY && h.plugin == 3)
        );
    }

    #[test]
    fn substring_finds_words_far_into_a_key_and_never_fuzzy() {
        let far = format!("{} needle", "x ".repeat(2000));
        let keys = key_set(&[&far, "n e e d l e"]);
        let mut sink = Sink::new(50);
        let matched = plain_query("needle", |q| {
            search_substrings_by_recency(&keys, 3, &[1.0, 2.0], q, &mut sink)
        });
        assert_eq!(matched, 1);
        let hits = sink.finish();
        assert_eq!(slots(hits), [0]);
        assert_eq!(hits[0].tier, Tier::Substring, "word starts end at byte 64");
    }

    #[test]
    fn substring_takes_the_best_key_of_an_item_once() {
        let mut b = KeySet::builder();
        b.push_item("old notes", &["notes"]);
        b.push_item("other", &[]);
        let keys = b.build();
        let mut sink = Sink::new(50);
        let matched = plain_query("notes", |q| {
            search_substrings_by_recency(&keys, 3, &[], q, &mut sink)
        });
        assert_eq!(matched, 1);
        let hits = sink.finish();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].tier, Tier::Exact);
        assert_eq!(hits[0].frecency, f64::NEG_INFINITY, "no recency given");
    }

    #[test]
    fn substring_keeps_the_lower_key_on_an_equal_tier() {
        // As in the name loops, a tie keeps the title.
        let mut b = KeySet::builder();
        b.push_item("notes old", &["notes new"]);
        let keys = b.build();
        let mut sink = Sink::new(50);
        plain_query("notes", |q| {
            search_substrings_by_recency(&keys, 3, &[], q, &mut sink)
        });
        let hits = sink.finish();
        assert_eq!(hits.len(), 1);
        assert_eq!(
            (hits[0].tier, hits[0].key_index, hits[0].key),
            (Tier::Prefix, 0, "notes old")
        );
    }

    #[test]
    fn substring_checks_for_a_cancel_once_per_chunk() {
        // Every chunk boundary is a cancel checkpoint, and nothing between them is.
        let texts: Vec<String> = (0..5000).map(|i| format!("alpha {i}")).collect();
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        let keys = key_set(&refs);
        CANCEL_CHECKS.with(|c| c.set(0));
        let mut sink = Sink::new(50);
        let matched = plain_query("alpha", |q| {
            search_substrings_by_recency(&keys, 3, &[], q, &mut sink)
        });
        assert_eq!(matched, 5000);
        // Keys 0, 2048 and 4096.
        assert_eq!(CANCEL_CHECKS.with(std::cell::Cell::get), 3);
    }

    #[test]
    fn substring_counts_items_a_full_sink_turned_away() {
        let keys = key_set(&["alpha one", "alpha two", "alpha three"]);
        let mut sink = Sink::new(1);
        let matched = plain_query("alpha", |q| {
            search_substrings_by_recency(&keys, 3, &[3.0, 2.0, 1.0], q, &mut sink)
        });
        assert_eq!(matched, 3);
        assert_eq!(slots(sink.finish()), [0]);
    }

    #[test]
    fn substring_stops_when_superseded() {
        let texts: Vec<String> = (0..5000).map(|i| format!("alpha {i}")).collect();
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        let keys = key_set(&refs);
        let latest = AtomicU64::new(2);
        let closing = AtomicBool::new(false);
        let mut sink = Sink::from_storage(
            SinkStorage::default(),
            50,
            Some(Cancel {
                latest: &latest,
                own: 1,
                closing: &closing,
            }),
        );
        let matched = plain_query("alpha", |q| {
            search_substrings_by_recency(&keys, 3, &[], q, &mut sink)
        });
        assert_eq!(matched, 0);
        assert!(sink.is_empty());
    }

    #[test]
    fn recency_orders_equal_tiers_and_an_empty_slice_gives_negative_infinity() {
        let keys = key_set(&["alpha old", "alpha new", "alpha mid"]);
        let mut sink = Sink::new(50);
        let pushed = plain_query("alpha", |q| {
            search_keys_by_recency(
                &keys,
                3,
                RecencyKeys {
                    recency: &[1.0, 3.0, 2.0],
                    max_key_bytes: usize::MAX,
                },
                q,
                &mut sink,
            )
        });
        assert_eq!(pushed, 3);
        assert_eq!(slots(sink.finish()), [1, 2, 0]);
        let mut sink = Sink::new(50);
        plain_query("alpha", |q| {
            search_keys_by_recency(
                &keys,
                3,
                RecencyKeys {
                    recency: &[],
                    max_key_bytes: usize::MAX,
                },
                q,
                &mut sink,
            )
        });
        assert!(
            sink.finish()
                .iter()
                .all(|h| h.frecency == f64::NEG_INFINITY)
        );
    }

    #[test]
    fn recency_matches_only_the_head_of_each_key() {
        let long = format!("{}zebra", "a".repeat(300));
        let keys = key_set(&[&long, "zebra"]);
        let mut sink = Sink::new(50);
        plain_query("zebra", |q| {
            search_keys_by_recency(
                &keys,
                3,
                RecencyKeys {
                    recency: &[1.0, 2.0],
                    max_key_bytes: 256,
                },
                q,
                &mut sink,
            )
        });
        let hits = sink.finish();
        assert_eq!(slots(hits), [1]);
        // A head is cut back to a char boundary.
        let multi = "中".repeat(100);
        let keys = key_set(&[&multi]);
        let mut sink = Sink::new(50);
        plain_query("中中", |q| {
            search_keys_by_recency(
                &keys,
                3,
                RecencyKeys {
                    recency: &[1.0],
                    max_key_bytes: 256,
                },
                q,
                &mut sink,
            )
        });
        let hits = sink.finish();
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].key.len(),
            255,
            "85 three-byte chars fit in 256 bytes"
        );
    }
}

mod exactness_tests {
    use crate::boost::Boosts;
    use crate::keys::KeySet;
    use crate::matcher::{Candidate, DefaultMatcher, Matcher, Pass};
    use crate::query::{CHUNK, FoldedQuery, Query};
    use crate::rank::{
        RecencyKeys, search_keys, search_keys_by_recency, search_substrings_by_recency,
    };
    use crate::sink::{Hit, Sink};
    use crate::test_support::{key_set, slots, with_query};
    use crate::tier::Tier;
    use crate::typo;

    fn names<'a>(
        set: &'a KeySet,
        query: &str,
        matcher: &mut dyn Matcher,
        boosts: &Boosts,
    ) -> Vec<Hit<'a>> {
        let mut sink = Sink::new(50);
        with_query(query, matcher, boosts, |q| {
            search_keys(set, 1, q, &mut sink);
        });
        sink.finish().to_vec()
    }

    #[test]
    fn a_whole_word_ranks_above_the_start_of_a_longer_word() {
        let keys = key_set(&["WordPad", "Microsoft Word"]);
        let hits = names(&keys, "word", &mut DefaultMatcher::new(), Boosts::EMPTY);
        assert_eq!(slots(&hits), [1, 0], "Microsoft Word first with no history");
        assert_eq!((hits[0].tier, hits[0].exactness), (Tier::Prefix, 1));
        assert_eq!((hits[1].tier, hits[1].exactness), (Tier::Prefix, 0));
    }

    #[test]
    fn history_still_decides_inside_the_tier() {
        let keys = key_set(&["WordPad", "Microsoft Word"]);
        let mut boosts = Boosts::default();
        boosts.push_picks(0, 1.0);
        boosts.finish();
        let hits = names(&keys, "word", &mut DefaultMatcher::new(), &boosts);
        assert_eq!(slots(&hits), [0, 1], "a pick on WordPad wins");
    }

    #[test]
    fn the_typo_tier_orders_by_edit_distance_before_score() {
        // Ordered by frizbee's score alone, Digital Color Meter came first (measured).
        let keys = key_set(&["Digital Color Meter", "Google Chrome", "Notes"]);
        let hits = names(&keys, "chorme", &mut DefaultMatcher::new(), Boosts::EMPTY);
        let typo: Vec<&Hit<'_>> = hits.iter().filter(|h| h.tier == Tier::Typo).collect();
        assert_eq!(typo.first().map(|h| h.slot), Some(1), "{hits:?}");
        assert_eq!(typo[0].exactness, 255 - 1);
        if let Some(meter) = typo.iter().find(|h| h.slot == 0) {
            assert!(meter.exactness <= 255 - 3, "{meter:?}");
        }
    }

    /// Accepts every key in the typo pass with the score its index gives, so the test controls
    /// which key frizbee would prefer.
    struct TypoAll;

    impl Matcher for TypoAll {
        fn name(&self) -> &'static str {
            "typo-all"
        }
        fn supports_typos(&self) -> bool {
            true
        }
        fn prepare(&mut self, _q: &FoldedQuery) {}
        fn match_batch(&mut self, keys: &[&str], base: u32, pass: Pass, out: &mut Vec<Candidate>) {
            if pass == Pass::Typo {
                for (index, _) in (base..).zip(keys) {
                    let score = u16::try_from(index).unwrap_or(u16::MAX) * 10;
                    out.push(Candidate { index, score });
                }
            }
        }
        fn indices(&mut self, _key: &str, _out: &mut Vec<u32>) -> bool {
            false
        }
    }

    #[test]
    fn the_best_typo_key_of_an_item_is_the_nearest() {
        let mut b = KeySet::builder();
        // The alt name scores higher with TypoAll, but the title is nearer to the query.
        b.push_item("Telegram", &["Tlgrm Desktop"]);
        let keys = b.build();
        let hits = names(&keys, "telegarm", &mut TypoAll, Boosts::EMPTY);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].key, "telegram");
        assert_eq!(hits[0].exactness, 255 - 1);
    }

    /// Accepts every key in the typo pass with one score, so only the distance and the key index
    /// can choose an item's key.
    struct TypoFlat;

    impl Matcher for TypoFlat {
        fn name(&self) -> &'static str {
            "typo-flat"
        }
        fn supports_typos(&self) -> bool {
            true
        }
        fn prepare(&mut self, _q: &FoldedQuery) {}
        fn match_batch(&mut self, keys: &[&str], base: u32, pass: Pass, out: &mut Vec<Candidate>) {
            if pass == Pass::Typo {
                for (index, _) in (base..).zip(keys) {
                    out.push(Candidate { index, score: 7 });
                }
            }
        }
        fn indices(&mut self, _key: &str, _out: &mut Vec<u32>) -> bool {
            false
        }
    }

    #[test]
    fn every_typo_only_item_gets_its_own_hit() {
        let keys = key_set(&["Telegram", "Telegraph", "Teams"]);
        let hits = names(&keys, "telegarm", &mut TypoAll, Boosts::EMPTY);
        let mut got = slots(&hits);
        got.sort_unstable();
        assert_eq!(got, [0, 1, 2]);
        assert!(hits.iter().all(|h| h.tier == Tier::Typo));
    }

    #[test]
    fn a_nearer_later_typo_key_wins_and_a_tie_keeps_the_lower_key() {
        // Nearest, then score, then the lower key index.
        let mut b = KeySet::builder();
        b.push_item("Tlgrm Desktop", &["Telegram"]);
        b.push_item("abcdx", &["abcdy"]);
        let keys = b.build();
        let hits = names(&keys, "telegarm", &mut TypoFlat, Boosts::EMPTY);
        let telegram = hits.iter().find(|h| h.slot == 0).unwrap();
        assert_eq!((telegram.key, telegram.exactness), ("telegram", 255 - 1));
        let hits = names(&keys, "abcdz", &mut TypoFlat, Boosts::EMPTY);
        let tie = hits.iter().find(|h| h.slot == 1).unwrap();
        assert_eq!((tie.key, tie.exactness), ("abcdx", 255 - 1));
    }

    #[test]
    fn no_distance_without_a_typo_pass() {
        let keys = key_set(&["Google Chrome", "Safari"]);
        typo::CALLS.with(|c| c.set(0));
        // Three chars: the typo pass never runs, so no distance is computed.
        let _ = names(&keys, "chr", &mut DefaultMatcher::new(), Boosts::EMPTY);
        let _ = names(&keys, "google", &mut DefaultMatcher::new(), Boosts::EMPTY);
        assert_eq!(typo::CALLS.with(std::cell::Cell::get), 0);
        let _ = names(&keys, "chorme", &mut DefaultMatcher::new(), Boosts::EMPTY);
        assert!(typo::CALLS.with(std::cell::Cell::get) > 0);
    }

    #[test]
    fn recency_hits_never_carry_exactness() {
        let keys = key_set(&["Microsoft Word", "word", "chrome notes"]);
        let mut folded = FoldedQuery::new();
        for query in ["word", "chorme"] {
            folded.set(query);
            let mut m = DefaultMatcher::new();
            m.prepare(&folded);
            let mut candidates = Vec::new();
            let mut q = Query {
                raw: query,
                folded: &folded,
                matcher: &mut m,
                candidates: &mut candidates,
                chunk: CHUNK,
                boosts: Boosts::EMPTY,
            };
            let mut sink = Sink::new(50);
            search_keys_by_recency(
                &keys,
                3,
                RecencyKeys {
                    recency: &[1.0, 2.0, 3.0],
                    max_key_bytes: 256,
                },
                &mut q,
                &mut sink,
            );
            search_substrings_by_recency(&keys, 4, &[1.0, 2.0, 3.0], &q, &mut sink);
            let hits = sink.finish();
            assert!(!hits.is_empty(), "{query}");
            assert!(hits.iter().all(|h| h.exactness == 0), "{query}: {hits:?}");
            // No promotion either: "word" in "microsoft word" stays a word-start match.
            if query == "word" {
                assert!(
                    hits.iter()
                        .filter(|h| h.slot == 0)
                        .all(|h| h.tier == Tier::WordStart)
                );
            }
        }
    }
}
