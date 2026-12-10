//! The seams the file index plugs into: `KeySource`, `search_source`,
//! `push_alias_hits`, case-kept keys, the plugin cap and sink forks.

use crate::boost::Boosts;
use crate::highlight::{HighlightScratch, Highlighter};
use crate::keys::{KeySet, KeySource, word_starts_of};
use crate::matcher::{DefaultMatcher, Matcher};
use crate::query::FoldedQuery;
use crate::rank::{push_alias_hits, search_keys, search_source};
use crate::sink::{Hit, Sink, SinkStorage};
use crate::test_support::{hit, key_set, slots, with_query};
use crate::tier::Tier;

/// Names that keep their case, one key per item, as the file index serves them.
struct CaseKept<'v> {
    names: &'v [&'v str],
    hidden: Option<u32>,
}

impl<'v> KeySource<'v> for CaseKept<'v> {
    const CASE_KEPT: bool = true;
    fn len_keys(&self) -> usize {
        self.names.len()
    }
    fn key(&self, i: u32) -> &'v str {
        self.names.get(i as usize).copied().unwrap_or("")
    }
    fn slot_of(&self, i: u32) -> u32 {
        i
    }
    fn len_items(&self) -> usize {
        self.names.len()
    }
    fn title_key(&self, slot: u32) -> u32 {
        slot
    }
    fn word_starts(&self, i: u32) -> u64 {
        word_starts_of(self.key(i))
    }
    fn title_len(&self, slot: u32) -> u16 {
        u16::try_from(self.key(slot).len()).unwrap_or(u16::MAX)
    }
    fn admits(&self, slot: u32) -> bool {
        self.hidden != Some(slot)
    }
}

fn rows(hits: &[Hit<'_>]) -> Vec<(u32, Tier, u16, u8, String)> {
    hits.iter()
        .map(|h| (h.slot, h.tier, h.score, h.exactness, h.key.to_owned()))
        .collect()
}

const NAMES: [&str; 8] = [
    "Budget-2026.xlsx",
    "bridget-letter.md",
    "budget notes.md",
    "README.md",
    "Budgie.png",
    "budget-2025-draft.docx",
    "BUDGET.TXT",
    "notes.txt",
];

#[test]
fn search_source_over_a_key_set_equals_search_keys() {
    let lower: Vec<String> = NAMES.iter().map(|n| n.to_ascii_lowercase()).collect();
    let lower: Vec<&str> = lower.iter().map(String::as_str).collect();
    let set = key_set(&lower);
    for query in ["bdgt", "budget", "notes", "budgte", "md", "readme"] {
        let mut a = Sink::new(50);
        with_query(query, &mut DefaultMatcher::new(), Boosts::EMPTY, |q| {
            search_keys(&set, 2, q, &mut a);
        });
        let mut b = Sink::new(50);
        let pushed = with_query(query, &mut DefaultMatcher::new(), Boosts::EMPTY, |q| {
            search_source(&&set, 2, 0..8, q, &mut b)
        });
        assert_eq!(rows(a.finish()), rows(b.finish()), "{query}");
        assert_eq!(pushed, b.len(), "{query}");
    }
}

#[test]
fn case_kept_keys_are_graded_like_their_lowercase_and_hits_keep_the_case() {
    let lower: Vec<String> = NAMES.iter().map(|n| n.to_ascii_lowercase()).collect();
    let lower: Vec<&str> = lower.iter().map(String::as_str).collect();
    let set = key_set(&lower);
    let kept = CaseKept {
        names: &NAMES,
        hidden: None,
    };
    for query in ["bdgt", "budget", "budget 2026", "budgte", "BUDGET", "txt"] {
        let mut a = Sink::new(50);
        with_query(query, &mut DefaultMatcher::new(), Boosts::EMPTY, |q| {
            search_source(&&set, 2, 0..8, q, &mut a)
        });
        let mut b = Sink::new(50);
        with_query(query, &mut DefaultMatcher::new(), Boosts::EMPTY, |q| {
            search_source(&kept, 2, 0..8, q, &mut b)
        });
        let a: Vec<_> = a
            .finish()
            .iter()
            .map(|h| (h.slot, h.tier, h.score, h.exactness))
            .collect();
        let b_hits = b.finish();
        let b_rows: Vec<_> = b_hits
            .iter()
            .map(|h| (h.slot, h.tier, h.score, h.exactness))
            .collect();
        assert_eq!(a, b_rows, "{query}");
        for h in b_hits {
            assert_eq!(
                h.key, NAMES[h.slot as usize],
                "hits borrow the original key"
            );
        }
    }
    let mut sink = Sink::new(50);
    with_query("bdgt", &mut DefaultMatcher::new(), Boosts::EMPTY, |q| {
        search_source(&kept, 2, 0..8, q, &mut sink)
    });
    assert!(sink.finish().iter().any(|h| h.key == "Budget-2026.xlsx"));
}

#[test]
fn bdgt_highlights_a_case_kept_key_like_its_key_set_twin() {
    let kept = ["Budget-2026.xlsx"];
    let source = CaseKept {
        names: &kept,
        hidden: None,
    };
    let set = key_set(&kept);
    for query in ["budget", "bdgt"] {
        let mut sink = Sink::new(5);
        let hit_kept = with_query(query, &mut DefaultMatcher::new(), Boosts::EMPTY, |q| {
            search_source(&source, 2, 0..1, q, &mut sink);
            sink.finish()[0]
        });
        let mut sink2 = Sink::new(5);
        let hit_set = with_query(query, &mut DefaultMatcher::new(), Boosts::EMPTY, |q| {
            search_keys(&set, 2, q, &mut sink2);
            sink2.finish()[0]
        });
        let mut folded = FoldedQuery::new();
        folded.set(query);
        let mut matcher = DefaultMatcher::new();
        matcher.prepare(&folded);
        let mut scratch = HighlightScratch::new();
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let mut hl = Highlighter {
            matcher: &mut matcher,
            scratch: &mut scratch,
        };
        hl.highlight(
            &folded,
            hit_kept.tier,
            hit_kept.key,
            "Budget-2026.xlsx",
            &mut a,
        );
        hl.highlight(
            &folded,
            hit_set.tier,
            hit_set.key,
            "Budget-2026.xlsx",
            &mut b,
        );
        assert!(!a.is_empty(), "{query}: no ranges for the case-kept key");
        assert_eq!(a, b, "{query}");
        // Ranges are UTF-16 offsets inside the title, so they sit on char boundaries.
        assert!(
            a.iter()
                .all(|&(s, l)| usize::from(s + l) <= "Budget-2026.xlsx".len())
        );
    }
    // An apps case keeps its ranges.
    let set = key_set(&["Google Chrome"]);
    let mut sink = Sink::new(5);
    let hit = with_query("gc", &mut DefaultMatcher::new(), Boosts::EMPTY, |q| {
        search_keys(&set, 1, q, &mut sink);
        sink.finish()[0]
    });
    let mut folded = FoldedQuery::new();
    folded.set("gc");
    let mut matcher = DefaultMatcher::new();
    matcher.prepare(&folded);
    let mut out = Vec::new();
    let mut scratch = HighlightScratch::new();
    Highlighter {
        matcher: &mut matcher,
        scratch: &mut scratch,
    }
    .highlight(&folded, hit.tier, hit.key, "Google Chrome", &mut out);
    assert_eq!(out, [(0, 1), (7, 1)]);
}

#[test]
fn admits_is_asked_after_grading() {
    let kept = CaseKept {
        names: &NAMES,
        hidden: Some(0),
    };
    let mut sink = Sink::new(50);
    with_query("bdgt", &mut DefaultMatcher::new(), Boosts::EMPTY, |q| {
        search_source(&kept, 2, 0..8, q, &mut sink)
    });
    let mut found = slots(sink.finish());
    found.sort_unstable();
    // Every name "bdgt" matches except the hidden slot 0, which would match too.
    assert_eq!(found, [1, 2, 4, 5, 6]);
}

#[test]
fn ranges_never_split_an_item_and_their_union_is_the_whole() {
    // Item i has keys 2i and 2i+1, so an odd range end falls inside an item.
    let mut b = KeySet::builder();
    for i in 0..40 {
        b.push_item(&format!("budget {i}"), &[&format!("alt budget {i}")]);
    }
    let set = b.build();
    let mut whole = Sink::new(50);
    with_query("budget", &mut DefaultMatcher::new(), Boosts::EMPTY, |q| {
        q.chunk = 7;
        search_source(&&set, 2, 0..80, q, &mut whole)
    });
    let mut parts = Sink::new(50);
    for (start, end) in [(0, 13), (13, 41), (41, 80)] {
        with_query("budget", &mut DefaultMatcher::new(), Boosts::EMPTY, |q| {
            q.chunk = 7;
            search_source(&&set, 2, start..end, q, &mut parts)
        });
    }
    assert_eq!(rows(whole.finish()), rows(parts.finish()));
    assert_eq!(parts.len(), 40, "each item once");
    // Each end moves forward to the next item's title key (keys 14, 42), never back.
    for ((start, end), items) in [((0, 13), 0..7), ((13, 41), 7..21), ((41, 80), 21..40)] {
        let mut part = Sink::new(50);
        let pushed = with_query("budget", &mut DefaultMatcher::new(), Boosts::EMPTY, |q| {
            q.chunk = 7;
            search_source(&&set, 2, start..end, q, &mut part)
        });
        let mut slots: Vec<u32> = part.finish().iter().map(|h| h.slot).collect();
        slots.sort_unstable();
        assert_eq!(slots, items.collect::<Vec<u32>>(), "{start}..{end}");
        assert_eq!(pushed, slots.len(), "{start}..{end}");
    }
}

#[test]
fn push_alias_hits_equals_the_alias_pass_of_search_keys() {
    let lower: Vec<String> = NAMES.iter().map(|n| n.to_ascii_lowercase()).collect();
    let lower: Vec<&str> = lower.iter().map(String::as_str).collect();
    let set = key_set(&lower);
    let mut boosts = Boosts::default();
    // Slot 4 matches "bud" and is lifted; slot 7 does not match and is pushed on its own.
    boosts.push_alias(4, Tier::Alias);
    boosts.push_alias(7, Tier::Alias);
    boosts.push_frecency(2, 10.0);
    boosts.finish();
    let mut a = Sink::new(50);
    with_query("bud", &mut DefaultMatcher::new(), &boosts, |q| {
        search_keys(&set, 2, q, &mut a);
    });
    let mut b = Sink::new(50);
    with_query("bud", &mut DefaultMatcher::new(), &boosts, |q| {
        search_source(&&set, 2, 0..8, q, &mut b);
        push_alias_hits(&&set, 2, q, &mut b);
    });
    let pushed_alone = b.finish().iter().find(|h| h.slot == 7).map(|h| h.key);
    assert_eq!(pushed_alone, Some("notes.txt"), "its own title key");
    let a: Vec<_> = a
        .finish()
        .iter()
        .map(|h| (h.slot, h.tier, h.key_index))
        .collect();
    let b: Vec<_> = b
        .finish()
        .iter()
        .map(|h| (h.slot, h.tier, h.key_index))
        .collect();
    assert_eq!(a, b);
    assert_eq!(a[0].1, Tier::Alias);
    assert!(
        a.iter()
            .any(|&(slot, tier, _)| slot == 7 && tier == Tier::Alias)
    );
}

#[test]
fn a_plugin_cap_keeps_the_best_n_of_that_plugin_only() {
    let mut sink = Sink::new(10);
    for slot in 0..3 {
        sink.push(hit(slot, 1, 50));
    }
    sink.set_plugin_cap(Some((2, 5)));
    for slot in 0..20 {
        sink.push(hit(slot, 2, u16::try_from(slot).unwrap()));
    }
    sink.set_plugin_cap(None);
    let held = sink.finish();
    let files: Vec<u32> = held
        .iter()
        .filter(|h| h.plugin == 2)
        .map(|h| h.slot)
        .collect();
    assert_eq!(files, [19, 18, 17, 16, 15]);
    assert_eq!(held.iter().filter(|h| h.plugin == 1).count(), 3);
    // Without the cap the same pushes fill the sink.
    let mut open = Sink::new(10);
    for slot in 0..20 {
        open.push(hit(slot, 2, u16::try_from(slot).unwrap()));
    }
    assert_eq!(open.len(), 10);
}

#[test]
fn a_cap_counts_hits_evicted_by_other_plugins() {
    let mut sink = Sink::new(3);
    sink.set_plugin_cap(Some((2, 2)));
    sink.push(hit(0, 2, 10));
    sink.push(hit(1, 2, 20));
    // Better hits of another plugin evict the capped plugin's worst one.
    sink.push(hit(0, 1, 90));
    sink.push(hit(1, 1, 80));
    assert_eq!(sink.len(), 3);
    // One capped hit is left, so a better one of the plugin enters again.
    sink.push(hit(2, 2, 85));
    let held: Vec<(u16, u32)> = sink.finish().iter().map(|h| (h.plugin, h.slot)).collect();
    assert_eq!(held, [(1, 0), (2, 2), (1, 1)]);
}

#[test]
fn forks_merge_to_the_same_rows_whatever_the_split() {
    fn sink_is_send<T: Send>(_: &T) {}
    let hits: Vec<Hit<'static>> = (0..200)
        .map(|i| {
            hit(
                i,
                if i % 3 == 0 { 2 } else { 1 },
                u16::try_from((i * 37) % 101).unwrap(),
            )
        })
        .collect();
    let mut one = Sink::new(20);
    one.set_plugin_cap(Some((2, 5)));
    for h in &hits {
        one.push(*h);
    }
    for workers in [2_usize, 3, 4] {
        let mut main = Sink::new(20);
        main.set_plugin_cap(Some((2, 5)));
        let mut forks: Vec<Sink<'static>> = (0..workers)
            .map(|_| main.fork(SinkStorage::default()))
            .collect();
        sink_is_send(&forks[0]);
        for (i, h) in hits.iter().enumerate() {
            forks[(i * 7 + i / 5) % workers].push(*h);
        }
        for fork in forks.iter_mut().rev() {
            main.absorb(fork);
            assert!(fork.is_empty());
        }
        assert_eq!(rows(main.finish()), rows(one.finish()), "{workers} workers");
    }
}
