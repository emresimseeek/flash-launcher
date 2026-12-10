//! The query text a plugin scope hands its plugin: up to 16 KiB only once the reply the core holds
//! for that scope, and for that command, asked for multiline input; 1024 bytes everywhere else.

use std::sync::Arc;

use flash_plugin_host::PluginRows;
use flash_plugin_protocol::row::{QueryResult, check_rows};
use serde_json::json;

use super::rows::{AskedBy, RowsSlot};
use super::test_support::{Call, Fixture, fixture, visuals_fixture};
use crate::abi::{MAX_MULTILINE_QUERY_BYTES, MAX_QUERY_BYTES, Scope};

const PLUGIN: &str = "me/notes";

fn installed(f: Fixture) -> Fixture {
    f.install("notes", PLUGIN, "notes");
    f
}

/// Multi-line text with multi-byte chars, cut on a char boundary to at most `max` bytes.
fn payload(max: usize) -> String {
    let mut text = "Satır ğüş € 🙂\n".repeat(max / 10 + 1);
    text.truncate(text.floor_char_boundary(max));
    text
}

fn cut(text: &str, max: usize) -> &str {
    &text[..text.floor_char_boundary(max)]
}

/// One row answering `query_no`; `multiline` is what the plugin asked for.
fn rows(query_no: u64, multiline: bool) -> Arc<PluginRows> {
    let result: QueryResult = serde_json::from_value(json!({
        "rows": [{"id": "a", "title": "A"}],
        "multiline": multiline,
    }))
    .unwrap();
    Arc::new(PluginRows {
        query_no,
        text: String::new(),
        rows: check_rows(result),
    })
}

/// The plugin's reply as the host hands it over.
fn reply(f: &Fixture, query_no: u64, multiline: bool) {
    f.host.events().rows(PLUGIN, rows(query_no, multiline));
}

/// Runs a search and returns its number with the text and `multiline` flag the plugin was sent.
fn sent(f: &Fixture, text: &str, scope: Scope) -> (u64, String, bool) {
    sent_to(f, text, scope, PLUGIN)
}

/// [`sent`] into `target`, a plugin id or `id#command`.
fn sent_to(f: &Fixture, text: &str, scope: Scope, target: &str) -> (u64, String, bool) {
    let (query_no, _, _) = f.search(text, scope, target);
    let Call::Want(_, _, sent) = f.host.wait_for(
        "query",
        |c| matches!(c, Call::Want(plugin, n, _) if plugin == PLUGIN && *n == query_no),
    ) else {
        unreachable!()
    };
    (query_no, sent, f.host.multiline_of(query_no).unwrap())
}

#[test]
fn a_plugin_scope_whose_reply_did_not_ask_for_multiline_keeps_1024_bytes() {
    let f = installed(visuals_fixture("cap-single-line"));
    let (q, _, _) = sent(&f, "", Scope::Plugin);
    reply(&f, q, false);
    let long = payload(3000);
    let (_, text, multiline) = sent(&f, &long, Scope::Plugin);
    assert_eq!(text, cut(&long, MAX_QUERY_BYTES));
    assert!(!multiline);
    assert_eq!(
        f.core.query_text_cap(Scope::Plugin, PLUGIN),
        MAX_QUERY_BYTES
    );
}

#[test]
fn root_search_keeps_1024_bytes_while_a_plugin_scope_is_multiline() {
    let f = installed(visuals_fixture("cap-root"));
    let (q, _, _) = sent(&f, "", Scope::Plugin);
    reply(&f, q, true);
    assert_eq!(
        f.core.query_text_cap(Scope::Plugin, PLUGIN),
        MAX_MULTILINE_QUERY_BYTES
    );
    for scope in [Scope::Root, Scope::Clipboard, Scope::Snippets] {
        assert_eq!(
            f.core.query_text_cap(scope, PLUGIN),
            MAX_QUERY_BYTES,
            "{scope:?}"
        );
    }
    assert_eq!(
        f.core.query_text_cap(Scope::Plugin, "me/other"),
        MAX_QUERY_BYTES,
        "naming another plugin borrows nothing"
    );
}

#[test]
fn sixteen_kib_reach_the_plugin_intact_once_its_reply_asked_for_multiline() {
    let f = installed(visuals_fixture("cap-multiline"));
    let (q, _, _) = sent(&f, "", Scope::Plugin);
    reply(&f, q, true);
    let full = payload(MAX_MULTILINE_QUERY_BYTES);
    assert!(full.len() > MAX_MULTILINE_QUERY_BYTES - 4);
    let (_, text, multiline) = sent(&f, &full, Scope::Plugin);
    assert_eq!(text, full);
    assert!(multiline);
}

#[test]
fn the_sixteen_kib_cut_drops_a_char_that_straddles_the_limit() {
    let f = installed(visuals_fixture("cap-straddle"));
    let (q, _, _) = sent(&f, "", Scope::Plugin);
    reply(&f, q, true);
    let head = "a\n".repeat((MAX_MULTILINE_QUERY_BYTES - 2) / 2) + "b";
    let (_, text, _) = sent(&f, &format!("{head}€ and more"), Scope::Plugin);
    assert_eq!(head.len(), MAX_MULTILINE_QUERY_BYTES - 1);
    assert_eq!(text, head);
}

// The plugin says "multiline" only in a reply, and the first query into a scope goes out before
// any reply: until the core holds one that asked, that query keeps the single-line cap. A reply
// stays the scope's newest after the panel leaves it, so coming back keeps the larger cap.
#[test]
fn the_first_query_before_any_reply_keeps_1024_bytes() {
    let f = installed(visuals_fixture("cap-first"));
    let long = payload(MAX_MULTILINE_QUERY_BYTES);
    let (q, text, multiline) = sent(&f, &long, Scope::Plugin);
    assert_eq!(text, cut(&long, MAX_QUERY_BYTES));
    assert!(!multiline);
    reply(&f, q, true);
    f.core.scope_left(Scope::Plugin).unwrap();
    let (_, text, multiline) = sent(&f, &long, Scope::Plugin);
    assert_eq!(
        text, long,
        "the scope's reply from earlier in the session counts"
    );
    assert!(multiline);
}

#[test]
fn a_later_reply_without_multiline_brings_back_1024_bytes() {
    let f = installed(visuals_fixture("cap-back"));
    let (q, _, _) = sent(&f, "", Scope::Plugin);
    reply(&f, q, true);
    let long = payload(4000);
    let (q, text, _) = sent(&f, &long, Scope::Plugin);
    assert_eq!(text, long);
    reply(&f, q, false);
    let (_, text, multiline) = sent(&f, &long, Scope::Plugin);
    assert_eq!(text, cut(&long, MAX_QUERY_BYTES));
    assert!(!multiline);
}

#[test]
fn without_plugin_visuals_a_multiline_reply_keeps_1024_bytes() {
    let f = installed(fixture("cap-no-visuals"));
    let (q, _, _) = sent(&f, "", Scope::Plugin);
    reply(&f, q, true);
    let long = payload(4000);
    let (_, text, multiline) = sent(&f, &long, Scope::Plugin);
    assert_eq!(text, cut(&long, MAX_QUERY_BYTES));
    assert!(!multiline);
}

fn push_page(f: &Fixture, dynamic: bool, multiline: bool) {
    let action = json!({"then": {"kind": "push", "view": {
        "kind": "list", "id": "compose", "title": "Compose", "rows": [],
        "dynamic": dynamic, "multiline": multiline,
    }}});
    f.core
        .test_plugin_feed(PLUGIN, "action", &action.to_string())
        .unwrap();
}

#[test]
fn a_dynamic_page_takes_sixteen_kib_once_its_reply_asks_for_multiline() {
    let f = installed(visuals_fixture("cap-page"));
    push_page(&f, true, false);
    let long = payload(MAX_MULTILINE_QUERY_BYTES);
    let (q, text, multiline) = sent(&f, &long, Scope::PluginPage);
    assert_eq!(text, cut(&long, MAX_QUERY_BYTES));
    assert!(!multiline);
    reply(&f, q, true);
    let (_, text, multiline) = sent(&f, &long, Scope::PluginPage);
    assert_eq!(text, long);
    assert!(multiline);
}

#[test]
fn a_static_page_that_asks_for_multiline_keeps_1024_bytes() {
    let f = installed(visuals_fixture("cap-static-page"));
    push_page(&f, false, true);
    assert_eq!(
        f.core.query_text_cap(Scope::PluginPage, PLUGIN),
        MAX_QUERY_BYTES
    );
    push_page(&f, true, true);
    assert_eq!(
        f.core.query_text_cap(Scope::PluginPage, PLUGIN),
        MAX_MULTILINE_QUERY_BYTES
    );
}

#[test]
fn another_command_of_the_same_plugin_keeps_1024_bytes() {
    let f = installed(visuals_fixture("cap-command"));
    let compose = format!("{PLUGIN}#compose");
    let find = format!("{PLUGIN}#find");
    let (q, _, _) = sent_to(&f, "", Scope::Plugin, &compose);
    reply(&f, q, true);
    assert_eq!(
        f.core.query_text_cap(Scope::Plugin, &compose),
        MAX_MULTILINE_QUERY_BYTES
    );
    for target in [find.as_str(), PLUGIN] {
        assert_eq!(
            f.core.query_text_cap(Scope::Plugin, target),
            MAX_QUERY_BYTES,
            "{target}"
        );
    }
    let long = payload(4000);
    let (_, text, multiline) = sent_to(&f, &long, Scope::Plugin, &find);
    assert_eq!(text, cut(&long, MAX_QUERY_BYTES));
    assert!(!multiline);
    let (_, text, multiline) = sent_to(&f, &long, Scope::Plugin, &compose);
    assert_eq!(text, long, "the command's own reply still counts");
    assert!(multiline);
}

#[test]
fn a_late_reply_to_an_earlier_command_does_not_widen_the_current_one() {
    let f = installed(visuals_fixture("cap-late"));
    let compose = format!("{PLUGIN}#compose");
    let find = format!("{PLUGIN}#find");
    let (old, _, _) = sent_to(&f, "", Scope::Plugin, &compose);
    let (_, _, _) = sent_to(&f, "", Scope::Plugin, &find);
    reply(&f, old, true);
    assert_eq!(f.core.query_text_cap(Scope::Plugin, &find), MAX_QUERY_BYTES);
    assert_eq!(
        f.core.query_text_cap(Scope::Plugin, &compose),
        MAX_MULTILINE_QUERY_BYTES
    );
}

#[test]
fn a_plugin_removed_and_installed_again_starts_at_1024_bytes() {
    let f = installed(visuals_fixture("cap-reinstall"));
    let (q, _, _) = sent(&f, "", Scope::Plugin);
    reply(&f, q, true);
    push_page(&f, true, true);
    assert_eq!(
        f.core.query_text_cap(Scope::Plugin, PLUGIN),
        MAX_MULTILINE_QUERY_BYTES
    );
    f.core.plugin_remove(PLUGIN).unwrap();
    for scope in [Scope::Plugin, Scope::PluginPage] {
        assert_eq!(
            f.core.query_text_cap(scope, PLUGIN),
            MAX_QUERY_BYTES,
            "removed, {scope:?}"
        );
    }
    let f = installed(f);
    for scope in [Scope::Plugin, Scope::PluginPage] {
        assert_eq!(
            f.core.query_text_cap(scope, PLUGIN),
            MAX_QUERY_BYTES,
            "installed again, {scope:?}"
        );
    }
    let long = payload(4000);
    let (_, text, multiline) = sent(&f, &long, Scope::Plugin);
    assert_eq!(text, cut(&long, MAX_QUERY_BYTES));
    assert!(!multiline);
}

#[test]
fn a_plugin_turned_off_and_on_again_starts_at_1024_bytes() {
    let f = installed(visuals_fixture("cap-disable"));
    let (q, _, _) = sent(&f, "", Scope::Plugin);
    reply(&f, q, true);
    push_page(&f, true, true);
    f.core.plugin_set_enabled(PLUGIN, false).unwrap();
    for scope in [Scope::Plugin, Scope::PluginPage] {
        assert_eq!(
            f.core.query_text_cap(scope, PLUGIN),
            MAX_QUERY_BYTES,
            "off, {scope:?}"
        );
    }
    f.core.plugin_set_enabled(PLUGIN, true).unwrap();
    for scope in [Scope::Plugin, Scope::PluginPage] {
        assert_eq!(
            f.core.query_text_cap(scope, PLUGIN),
            MAX_QUERY_BYTES,
            "on again, {scope:?}"
        );
    }
}

// The worker folds only the first 1024 bytes for the matcher, whose cost grows with the needle;
// the plugin and the row's action still see the whole text.
#[test]
fn the_matcher_folds_1024_bytes_of_a_sixteen_kib_query() {
    let f = installed(visuals_fixture("cap-fold"));
    let (q, _, _) = sent(&f, "", Scope::Plugin);
    reply(&f, q, true);
    let long = "plain words\n".repeat(MAX_MULTILINE_QUERY_BYTES / 12);
    assert!(long.len() > MAX_QUERY_BYTES && long.len() <= MAX_MULTILINE_QUERY_BYTES);
    let (q, block_no, titles) = f.search(&long, Scope::Plugin, PLUGIN);
    assert_eq!(titles, ["A"]);
    let kept = f.core.search.resolve(q, block_no, 0).unwrap();
    assert_eq!(kept.raw_query, long);
    let head = cut(&long, MAX_QUERY_BYTES);
    let (q, block_no, _) = f.search(head, Scope::Plugin, PLUGIN);
    let head_kept = f.core.search.resolve(q, block_no, 0).unwrap();
    assert!(kept.folded.contains("plain words"), "{:?}", kept.folded);
    assert_eq!(
        kept.folded, head_kept.folded,
        "only the first 1024 bytes fold"
    );
    assert!(kept.folded.len() <= MAX_QUERY_BYTES);
}

// The core notes a query when it is queued and again when the search thread sends it, and a
// refresh reply carries a number the core reserved without a query.
#[test]
fn a_reply_answers_the_view_whose_switch_its_number_falls_under() {
    let slot = RowsSlot::new(PLUGIN);
    let scope = |command: &str| AskedBy::Scope(Some(command.into()));
    slot.note_query(5, scope("compose"));
    slot.note_query(9, scope("find"));
    slot.note_query(7, scope("compose"));
    let answer = |query_no| {
        let _ = slot.publish(rows(query_no, true), || 0);
        slot.snapshot_for_query(0)
    };
    assert!(answer(7).multiline_for(Some("compose")));
    let refresh = answer(12);
    assert!(refresh.multiline_for(Some("find")));
    assert!(!refresh.multiline_for(Some("compose")));
    assert!(
        !answer(3).multiline_for(Some("compose")),
        "older than every switch"
    );
    slot.note_query(14, AskedBy::Page);
    assert!(
        !answer(14).multiline_for(Some("find")),
        "a page's reply that lands after the page closed widens no command"
    );
    slot.clear();
    assert!(
        !answer(12).multiline_for(Some("find")),
        "forgotten with the rows"
    );
}
