//! Unit tests for the static Unicode CLDR emoji plugin, Turkish/English search,
//! UTS #51 Fitzpatrick skin-tone modifiers, empty-query frecency ranking, actions, and flag gating.

use std::collections::HashSet;
use std::sync::Arc;

use flash_search::fold;

use super::data::{CATEGORIES, EMOJIS};
use super::view::apply_skin_tone;
use super::{EmojiPlugin, SkinTone};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::Core;
use crate::error::ErrorKind;
use crate::plugin::Plugin;
use crate::row_actions::RowActionKind;
use crate::search::SearchRequest;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::query::req;
use crate::test_support::start::{T0, config, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

struct EmojiHarness {
    core: Core,
    rx: std::sync::mpsc::Receiver<Got>,
}

fn start_with_flag(name: &str, emoji: bool) -> EmojiHarness {
    let dir = temp_dir_in("flash-core-emoji", name);
    let (sink, rx) = channel_sink();
    let mut cfg = config(&dir, Some(sink), &Arc::new(CoreClock::fixed(T0)));
    cfg.emoji = emoji;
    let core = Core::new(cfg).unwrap();
    EmojiHarness { core, rx }
}

fn req_emoji<'a>(query: &'a str, limit: u32, tag: &'a str) -> SearchRequest<'a> {
    SearchRequest {
        scope: Scope::Emoji,
        limit,
        tag,
        ..req(query)
    }
}

impl EmojiHarness {
    fn search_emoji(&self, query: &str) -> (u64, u64, Vec<crate::test_support::block::Row>) {
        self.search_emoji_in(query, "")
    }

    fn search_emoji_in(
        &self,
        query: &str,
        tag: &str,
    ) -> (u64, u64, Vec<crate::test_support::block::Row>) {
        let q = self.core.search(&req_emoji(query, 50, tag)).unwrap();
        let deadline = std::time::Instant::now() + EVENT_WAIT;
        loop {
            match self
                .rx
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
            {
                Ok(Got::Results {
                    query_no,
                    block_no,
                    rows,
                    ..
                }) if query_no == q => return (query_no, block_no, rows),
                Ok(_) => {}
                Err(e) => panic!("no emoji block for {query:?}: {e}"),
            }
        }
    }

    fn search_root(&self, query: &str) -> Vec<crate::test_support::block::Row> {
        let q = self.core.search(&req(query)).unwrap();
        let deadline = std::time::Instant::now() + EVENT_WAIT;
        loop {
            match self
                .rx
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
            {
                Ok(Got::Results { query_no, rows, .. }) if query_no == q => return rows,
                Ok(_) => {}
                Err(e) => panic!("no root block for {query:?}: {e}"),
            }
        }
    }
}

#[test]
fn static_catalog_covers_all_categories_with_valid_folded_keywords() {
    assert!((300..=500).contains(&EMOJIS.len()), "len={}", EMOJIS.len());
    let mut ids = HashSet::new();
    let mut seen_categories = HashSet::new();
    for entry in EMOJIS {
        assert!(!entry.glyph.is_empty(), "empty glyph for {}", entry.id);
        assert!(
            !entry.id.is_empty()
                && entry
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
            "bad id {:?}",
            entry.id
        );
        assert!(ids.insert(entry.id), "duplicate id {:?}", entry.id);
        assert_eq!(entry.name_en, fold(entry.name_en), "id={}", entry.id);
        assert_eq!(
            entry.keywords_en,
            fold(entry.keywords_en),
            "id={}",
            entry.id
        );
        assert_eq!(
            entry.keywords_tr_folded,
            fold(entry.keywords_tr),
            "id={}",
            entry.id
        );
        assert_eq!(
            entry.category_folded,
            fold(entry.category),
            "id={}",
            entry.id
        );
        assert!(
            CATEGORIES.contains(&entry.category),
            "cat={}",
            entry.category
        );
        seen_categories.insert(entry.category);
    }
    assert_eq!(seen_categories.len(), CATEGORIES.len());
}

#[test]
fn skin_tone_modifier_handles_vs16_zwj_and_unsupported_emojis() {
    let mut out = String::new();
    apply_skin_tone("👍", true, SkinTone::Medium, &mut out);
    assert_eq!(out, "👍🏽");

    out.clear();
    apply_skin_tone("✌️", true, SkinTone::Light, &mut out);
    assert_eq!(out, "✌🏻");
    assert!(
        !out.contains('\u{FE0F}'),
        "VS16 on base must be stripped when combining modifier"
    );

    out.clear();
    apply_skin_tone("🕵️‍♂️", true, SkinTone::Dark, &mut out);
    assert_eq!(out, "🕵🏿‍♂️");

    out.clear();
    apply_skin_tone("🔥", false, SkinTone::Dark, &mut out);
    assert_eq!(out, "🔥");

    out.clear();
    apply_skin_tone("👍", true, SkinTone::Default, &mut out);
    assert_eq!(out, "👍");
}

#[test]
fn english_turkish_raw_and_category_search_work() {
    let f = start_with_flag("search", true);

    let (_, _, fire_en) = f.search_emoji("fire");
    assert_eq!(fire_en[0].title, "🔥");
    assert_eq!(fire_en[0].subtitle, "fire");
    assert_eq!(fire_en[0].accessory, "Travel & Places");
    assert_eq!(fire_en[0].kind, RecordKind::Emoji as u16);

    for query in [
        "ateş",
        "ates",
        "kalp",
        "gülümseme",
        "gulumseme",
        "kahve",
        "roket",
        "onay",
        "bayrak",
    ] {
        let (_, _, rows) = f.search_emoji(query);
        assert!(
            !rows.is_empty(),
            "expected hits for Turkish query {query:?}"
        );
    }

    let (_, _, heart) = f.search_emoji("kalp");
    assert!(heart.iter().any(|r| r.title == "❤️"));

    let (_, _, coffee) = f.search_emoji("kahve");
    assert_eq!(coffee[0].title, "☕");

    let (_, _, rocket) = f.search_emoji("roket");
    assert_eq!(rocket[0].title, "🚀");

    let (_, _, raw) = f.search_emoji("🔥");
    assert_eq!(raw[0].title, "🔥");

    let (_, _, toned_raw) = f.search_emoji("✌🏽");
    assert_eq!(toned_raw[0].title, "✌️");

    let (_, _, multi) = f.search_emoji("red heart");
    assert_eq!(multi[0].title, "❤️");
}

#[test]
fn skin_tone_setting_updates_rows_and_activation_actions() {
    let f = start_with_flag("tone-actions", true);
    let plugin = EmojiPlugin::new(true);
    assert_eq!(plugin.id(), PluginId::EMOJI);

    f.core
        .setting_set("emoji.skin_tone", "\"medium_dark\"")
        .unwrap();
    // Wait until the settings event propagates so the next search snapshots the updated tone.
    loop {
        if let Ok(Got::Settings("emoji")) = f.rx.recv_timeout(EVENT_WAIT) {
            break;
        }
    }

    let (q, b, rows) = f.search_emoji("thumbs up");
    assert_eq!(rows[0].title, "👍🏾");
    assert_eq!(f.core.row_item_key(q, b, 0).unwrap(), "emoji:thumbsup");

    let actions = f.core.row_actions(q, b, 0).unwrap();
    let names: Vec<&str> = actions.iter().map(|a| a.title.as_ref()).collect();
    assert_eq!(names, ["Paste Emoji", "Copy Emoji", "Copy Name"]);
    assert_eq!(actions[0].kind, RowActionKind::Activate);
    assert_eq!(actions[0].pick, Pick::Primary);
    assert_eq!(actions[1].pick, Pick::Alternate);
    assert_eq!(actions[2].pick, Pick::Action3);

    assert_eq!(
        f.core.activate(q, b, 0, Pick::Primary).unwrap(),
        Action::PasteText("👍🏾".to_owned())
    );
    assert_eq!(
        f.core.activate(q, b, 0, Pick::Alternate).unwrap(),
        Action::CopyText("👍🏾".to_owned())
    );
    assert_eq!(
        f.core.activate(q, b, 0, Pick::Action3).unwrap(),
        Action::CopyText("thumbs up".to_owned())
    );
}

#[test]
fn empty_browse_places_frequently_picked_emoji_first() {
    let f = start_with_flag("browse-frecency", true);
    let (_, _, initial) = f.search_emoji("");
    assert_eq!(initial.len(), 50);
    assert_eq!(initial[0].title, EMOJIS[0].glyph);

    let (_, _, flags) = f.search_emoji_in("", "flags");
    assert_ne!(flags.len(), 0);
    assert!(flags.iter().all(|r| r.accessory == "Flags"));

    let (q, b, rocket_rows) = f.search_emoji("rocket");
    assert_eq!(rocket_rows[0].title, "🚀");
    assert_eq!(
        f.core.activate(q, b, 0, Pick::Primary).unwrap(),
        Action::PasteText("🚀".to_owned())
    );
    // Re-search empty query: `🚀` must now sort to the very top via learned frecency.
    let (_, _, after) = f.search_emoji("");
    assert_eq!(after[0].title, "🚀");
}

#[test]
fn feature_flag_off_hides_command_and_refuses_scope() {
    let f = start_with_flag("flag-off", false);
    assert_eq!(
        f.core
            .search(&req_emoji("emoji", 20, ""))
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
    let root = f.search_root("Search Emoji");
    assert!(!root.iter().any(|r| r.title == "Search Emoji"));

    let enabled = start_with_flag("flag-on", true);
    let root_on = enabled.search_root("emoji");
    assert!(root_on.iter().any(|r| r.title == "Search Emoji"));
}

#[test]
fn category_views_are_cached_by_arc_identity() {
    let plugin = EmojiPlugin::new(true);
    assert_eq!(plugin.row_cap(Scope::Emoji), None);
    let first = plugin.view_in(Scope::Emoji, "", 0, "flags", 1);
    let second = plugin.view_in(Scope::Emoji, "", 0, "flags", 2);
    assert!(
        Arc::ptr_eq(&first, &second),
        "repeated category queries must reuse the same Arc<EmojiView> for BoostCache"
    );
    let other = plugin.view_in(Scope::Emoji, "", 0, "smileys", 3);
    assert!(!Arc::ptr_eq(&first, &other));
}
