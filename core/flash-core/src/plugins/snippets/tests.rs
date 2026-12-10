//! The snippets plugin alone and through a real core.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Weak};
use std::thread;
use std::time::{Duration, Instant};

use flash_search::Key;

use super::{
    DEFAULT_PASTE_THRESHOLD, MAX_KEYWORD_BYTES, MAX_NAME_BYTES, MAX_PASTE_THRESHOLD, MAX_SNIPPETS,
    MAX_TEXT_BYTES, SnippetsPlugin, check_keyword_field, check_text, preview,
};
use crate::abi::{ExpandMode, Pick};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, HeldLock, KeyDecision, db_dir};
use crate::error::{Error, ErrorKind};
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply};
use crate::plugins::{PREVIEW_CHARS, user_items};
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::query::search;
use crate::test_support::records::{app, db_reader, db_writer, kind, ok, seed_writer};
use crate::test_support::start::{T0, config, temp_dir};
use crate::test_support::wait::{barrier, wait_for, wait_until};

const MAIL: &str = "someone@example.com";

/// Every non-None decision while typing `text` as chars, with the index of its key.
fn typed(core: &Core, text: &str) -> Vec<(usize, KeyDecision)> {
    keys(core, text.chars().map(Key::Char))
}

fn keys(core: &Core, keys: impl IntoIterator<Item = Key>) -> Vec<(usize, KeyDecision)> {
    keys.into_iter()
        .enumerate()
        .filter_map(|(i, k)| match core.key_typed(k).unwrap() {
            KeyDecision::None => None,
            d @ (KeyDecision::Expand(_)
            | KeyDecision::ExpandTemplate { .. }
            | KeyDecision::ExpandThenKey(_)
            | KeyDecision::ExpandTemplateThenKey { .. }
            | KeyDecision::ExpandArguments { .. }
            | KeyDecision::ExpandArgumentsThenKey { .. }) => Some((i, d)),
        })
        .collect()
}

fn expansion(d: &KeyDecision) -> (u32, &str, ExpandMode) {
    match d {
        KeyDecision::Expand(e) | KeyDecision::ExpandThenKey(e) => (e.erase, &e.text, e.mode),
        KeyDecision::ExpandTemplate { .. }
        | KeyDecision::ExpandTemplateThenKey { .. }
        | KeyDecision::ExpandArguments { .. }
        | KeyDecision::ExpandArgumentsThenKey { .. } => panic!("template or argument expansion"),
        KeyDecision::None => panic!("no expansion"),
    }
}

fn plugin_key(p: &SnippetsPlugin, key: Key) -> Reply {
    p.on_event(&PluginEvent::KeyTyped(key)).unwrap()
}

fn core_in(dir: &Path) -> (Core, Receiver<Got>) {
    let (sink, rx) = channel_sink();
    let core = Core::new(config(dir, Some(sink), &Arc::new(CoreClock::fixed(T0)))).unwrap();
    core.apps_sync(&[
        app("com.apple.Safari", "Safari"),
        app("com.apple.Mail", "Mail"),
    ])
    .unwrap();
    (core, rx)
}

/// Writes snippet rows straight into db/flash.db before any core starts: an API add is a synchronous commit plus a full view rebuild each.
fn seed(dir: &Path, rows: impl IntoIterator<Item = (i64, String, String)>) {
    let mut writer = seed_writer(dir);
    let ops: Vec<flash_store::WriteOp> = rows
        .into_iter()
        .map(|(id, keyword, text)| flash_store::WriteOp::SnippetPut {
            id,
            name: format!("Snippet {id}"),
            keyword,
            text,
            tags: String::new(),
            sync_id: None,
        })
        .collect();
    writer.apply(&ops).unwrap();
}

fn reader_count(dir: &Path) -> i64 {
    db_reader(dir)
        .query_row("SELECT count(*) FROM snippet", [], |r| r.get(0))
        .unwrap()
}

fn conflict_lines(capture: &crate::test_log::Capture) -> Vec<String> {
    capture
        .lines_of_this_thread()
        .into_iter()
        .filter(|l| l.contains("conflicting keywords"))
        .collect()
}

// --- the plugin alone ----------------------------------------------------------------------------

#[test]
fn snippet_name_is_validated() {
    assert_eq!(
        user_items::check_name("  Mail  ", "snippet name").unwrap(),
        "Mail"
    );
    for bad in ["", "   ", "a\u{7}b"] {
        assert!(
            matches!(
                user_items::check_name(bad, "snippet name"),
                Err(Error::InvalidArgument {
                    what: "snippet name"
                })
            ),
            "{bad:?}"
        );
    }
    assert_eq!(
        user_items::check_name(&"n".repeat(MAX_NAME_BYTES), "snippet name").unwrap(),
        "n".repeat(MAX_NAME_BYTES)
    );
    assert!(matches!(
        user_items::check_name(&"n".repeat(MAX_NAME_BYTES + 1), "snippet name"),
        Err(Error::InvalidArgument {
            what: "snippet name"
        })
    ));
}

#[test]
fn snippet_keyword_field_is_validated() {
    let max_chars = MAX_KEYWORD_BYTES / 4;
    assert!(check_keyword_field("@@mail").is_ok());
    for bad in [
        "a",
        "a b",
        "e\u{301}x",
        "a\u{7}",
        &"k".repeat(max_chars + 1),
    ] {
        assert!(
            matches!(
                check_keyword_field(bad),
                Err(Error::InvalidArgument {
                    what: "snippet keyword"
                })
            ),
            "{bad:?}"
        );
    }
    assert!(check_keyword_field(&"😀".repeat(max_chars)).is_ok());
    assert_eq!("😀".repeat(max_chars).len(), MAX_KEYWORD_BYTES);
}

#[test]
fn snippet_text_is_validated() {
    assert!(check_text("a\nb\r\n\tc").is_ok());
    assert!(check_text(&"t".repeat(MAX_TEXT_BYTES)).is_ok());
    for bad in [
        String::new(),
        "t".repeat(MAX_TEXT_BYTES + 1),
        "a\u{0}b".into(),
    ] {
        assert!(matches!(
            check_text(&bad),
            Err(Error::InvalidArgument {
                what: "snippet text"
            })
        ));
    }
}

#[test]
fn add_reports_which_snippet_field_is_invalid() {
    let what = |r: Result<i64, Error>| match r {
        Err(Error::InvalidArgument { what }) => what,
        other => panic!("{other:?}"),
    };
    let p = SnippetsPlugin::new();
    assert_eq!(what(p.add(" ", ";k", "t", [], ok)), "snippet name");
    assert_eq!(what(p.add("n", "k", "t", [], ok)), "snippet keyword");
    assert_eq!(what(p.add("n", ";k", "", [], ok)), "snippet text");
}

#[test]
fn add_update_remove_publish_only_after_the_commit() {
    let p = SnippetsPlugin::new();
    assert_eq!(p.add("Mail", "@@mail", MAIL, [], ok).unwrap(), 1);
    let failed = p.add("Sig", ";sig", "x", [], |_| Err(Error::DatabaseBusy));
    assert_eq!(kind(failed), Err(ErrorKind::DatabaseBusy));
    assert_eq!(p.list().len(), 1);
    assert_eq!(p.ids.peek(), 2, "a failed add hands out no id");
    p.update(1, "Mail address", "@@mail", MAIL, ok).unwrap();
    assert_eq!(p.list()[0].name, "Mail address");
    assert_eq!(
        kind(p.update(9, "x", ";xx", "x", ok)),
        Err(ErrorKind::NotFound)
    );
    p.remove(1, ok).unwrap();
    assert_eq!(p.list().len(), 0);
    assert_eq!(kind(p.remove(1, ok)), Err(ErrorKind::NotFound));
    assert_eq!(p.add("again", ";a", "t", [], ok).unwrap(), 2);
}

#[test]
fn conflicting_keywords_are_refused_at_save() {
    let p = SnippetsPlugin::new();
    p.add("Mail", "@@mail", MAIL, [], ok).unwrap();
    for bad in ["@@m", "x@@mailx", "@@mail"] {
        match p.add("bad", bad, "t", [], ok) {
            Err(Error::InvalidArgument { what }) => assert_eq!(what, "snippet keyword"),
            other => panic!("{bad}: {other:?}"),
        }
    }
    assert_eq!(p.ids.peek(), 2, "a refused add hands out no id");
    assert_eq!(p.add("Suffix", "x@@mail", "x", [], ok).unwrap(), 2);
}

#[test]
fn an_update_checks_conflicts_only_when_the_keyword_changes() {
    let p = SnippetsPlugin::new();
    p.load(
        vec![
            flash_store::SnippetRow {
                id: 1,
                name: "Date short".into(),
                keyword: ":d".into(),
                text: "d".into(),
                tags: String::new(),
                sync_id: None,
            },
            flash_store::SnippetRow {
                id: 2,
                name: "Date".into(),
                keyword: ":date".into(),
                text: "2026-11-25".into(),
                tags: String::new(),
                sync_id: None,
            },
        ],
        3,
    );
    assert!(p.list()[1].is_disabled);
    // Same keyword: the rename goes through and the row stays disabled.
    p.update(2, "Today", ":date", "25.11.2026", ok).unwrap();
    assert_eq!(p.list()[1].name, "Today");
    assert!(p.list()[1].is_disabled);
    // A changed keyword that still conflicts is refused; a free one re-enables the row.
    assert_eq!(
        kind(p.update(2, "Today", ":dx", "t", ok)),
        Err(ErrorKind::InvalidArgument)
    );
    p.update(2, "Today", ";today", "t", ok).unwrap();
    assert!(!p.list()[1].is_disabled);
    // Changing the older one into a clash is refused too.
    assert_eq!(
        kind(p.update(1, "Date short", ";to", "d", ok)),
        Err(ErrorKind::InvalidArgument)
    );
}

#[test]
fn a_new_id_is_above_every_snippet_id_config_names() {
    let p = SnippetsPlugin::new();
    let named = ["snippets:7", "quicklinks:99", "snippets:07", "snippets:x"];
    assert_eq!(p.add("a", ";a", "a", named, ok).unwrap(), 8);
    assert_eq!(p.add("b", ";b", "b", ["snippets:3"], ok).unwrap(), 9);
    let top = format!("snippets:{}", i64::MAX);
    assert_eq!(
        kind(p.add("c", ";c", "c", [top.as_str()], ok)),
        Err(ErrorKind::InvalidArgument)
    );
}

#[test]
fn previews_are_the_first_non_blank_line_as_a_range() {
    let text = "\n   \n  Dear team,  \nsecond";
    assert_eq!(&text[preview(text)], "Dear team,");
    assert_eq!(&"one"[preview("one")], "one");
    let long = format!("{}tail", "ç".repeat(PREVIEW_CHARS));
    assert_eq!(long[preview(&long)].chars().count(), PREVIEW_CHARS);
    assert_eq!(preview(" \n\t"), 0..0);
    assert_eq!(&"a\r\nb"[preview("a\r\nb")], "a");
}

#[test]
fn a_preview_never_holds_a_control_char() {
    // A one-line subtitle must not carry a CR or a tab: a lone '\r' ends a line like '\n', and
    // the range ends at the first tab inside the line.
    assert_eq!(&"first\rsecond"[preview("first\rsecond")], "first");
    assert_eq!(&"\r\rx\ry"[preview("\r\rx\ry")], "x");
    assert_eq!(&"a\tb"[preview("a\tb")], "a");
    assert_eq!(&"\tName:\tAlex"[preview("\tName:\tAlex")], "Name:");
    assert_eq!(&"a \t b"[preview("a \t b")], "a");
    let long = format!("{}\tz", "ç".repeat(PREVIEW_CHARS + 5));
    assert_eq!(long[preview(&long)].chars().count(), PREVIEW_CHARS);
    for text in [
        "first\rsecond",
        "a\r\nb\rc",
        " \t\r\n\tx\ty\r",
        "Dear team,\rthanks\tall",
        "\t\t\r\n",
    ] {
        let shown = &text[preview(text)];
        assert!(!shown.contains(char::is_control), "{text:?} -> {shown:?}");
    }
}

#[test]
fn activate_pastes_on_primary_and_copies_on_alternate() {
    let p = SnippetsPlugin::new();
    p.add("Mail", "@@mail", MAIL, [], ok).unwrap();
    assert_eq!(
        p.activate("1", "", Pick::Primary).unwrap(),
        Action::PasteText(MAIL.into())
    );
    assert_eq!(
        p.activate("1", "", Pick::Alternate).unwrap(),
        Action::CopyText(MAIL.into())
    );
    assert_eq!(
        kind(p.activate("2", "", Pick::Primary)),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(
        kind(p.activate("01", "", Pick::Primary)),
        Err(ErrorKind::NotFound)
    );
}

#[test]
fn slot_of_maps_snippet_ids() {
    let p = SnippetsPlugin::new();
    p.add("Mail", "@@mail", MAIL, [], ok).unwrap();
    let view = p.view();
    assert_eq!(view.slot_of("1"), Some(0));
    assert_eq!(view.slot_of("2"), None);
}

#[test]
fn a_poisoned_key_state_is_reset_and_never_fires_a_stale_window() {
    let p = Arc::new(SnippetsPlugin::new());
    p.add("Mail", "@@mail", MAIL, [], ok).unwrap();
    for c in "@@mai".chars() {
        assert_eq!(plugin_key(&p, Key::Char(c)), Reply::None);
    }
    let poisoner = Arc::clone(&p);
    let _ = thread::spawn(move || {
        let _held = poisoner.keys.lock().unwrap();
        panic!("poison the key state on purpose");
    })
    .join();
    assert!(p.keys.is_poisoned());
    // The window was reset, so "l" alone completes nothing; typing it whole still works.
    assert_eq!(plugin_key(&p, Key::Char('l')), Reply::None);
    assert!(!p.keys.is_poisoned());
    let fired: Vec<Reply> = "@@mail"
        .chars()
        .map(|c| plugin_key(&p, Key::Char(c)))
        .collect();
    assert!(matches!(fired[5], Reply::Expand(_)));
}

#[test]
fn another_sections_settings_never_reset_the_threshold() {
    // The core routes a section only to its owner, so this guards the plugin on its own.
    let p = SnippetsPlugin::new();
    p.add("Ten", ";ten", "0123456789", [], ok).unwrap();
    let own = crate::settings::Table::from([(
        "paste_threshold".to_owned(),
        crate::settings::Value::Integer(5),
    )]);
    p.on_event(&PluginEvent::SettingsChanged {
        section: "snippets",
        values: &own,
    })
    .unwrap();
    let foreign = crate::settings::Table::from([(
        "decimal_separator".to_owned(),
        crate::settings::Value::String(",".to_owned()),
    )]);
    p.on_event(&PluginEvent::SettingsChanged {
        section: "calculator",
        values: &foreign,
    })
    .unwrap();
    let last = ";ten".chars().map(|c| plugin_key(&p, Key::Char(c))).last();
    match last {
        Some(Reply::Expand(e)) => assert_eq!(e.mode, ExpandMode::Paste, "threshold 5 still holds"),
        other => panic!("no expansion: {other:?}"),
    }
}

// --- through a core ------------------------------------------------------------------------------

#[test]
fn writes_are_on_disk_when_the_call_returns() {
    let dir = temp_dir("sn-sync");
    let (core, _rx) = core_in(&dir);
    let id = core.snippet_add("Mail", "@@mail", MAIL).unwrap();
    assert_eq!(reader_count(&dir), 1);
    core.snippet_update(id, "Mail address", "@@mail", MAIL)
        .unwrap();
    let name: String = flash_store::open_reader(&db_dir(&dir))
        .unwrap()
        .load_snippets()
        .unwrap()
        .0[0]
        .name
        .clone();
    assert_eq!(name, "Mail address");
    core.snippet_remove(id).unwrap();
    assert_eq!(reader_count(&dir), 0);
}

#[test]
fn the_ten_thousand_and_first_snippet_is_refused() {
    let dir = temp_dir("sn-cap");
    seed(
        &dir,
        (1..=i64::try_from(MAX_SNIPPETS).unwrap()).map(|id| (id, format!(";s{id}x"), "t".into())),
    );
    let (core, _rx) = core_in(&dir);
    assert_eq!(core.snippets().unwrap().len(), MAX_SNIPPETS);
    match core.snippet_add("one more", ";new", "t") {
        Err(Error::InvalidArgument { what }) => assert_eq!(what, "too many snippets"),
        other => panic!("{other:?}"),
    }
    assert_eq!(reader_count(&dir), i64::try_from(MAX_SNIPPETS).unwrap());
}

#[test]
fn a_busy_database_fails_the_add_and_hands_out_no_id() {
    let dir = temp_dir("sn-busy");
    let (core, _rx) = core_in(&dir);
    core.writer_stats()
        .unwrap()
        .busy_timeout_ms
        .store(50, Ordering::SeqCst);
    let other = db_writer(&dir);
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(
        kind(core.snippet_add("Mail", "@@mail", MAIL)),
        Err(ErrorKind::DatabaseBusy)
    );
    assert_eq!(core.snippets().unwrap().len(), 0);
    assert_eq!(typed(&core, "@@mail").len(), 0, "nothing was published");
    other.execute_batch("ROLLBACK").unwrap();
    assert_eq!(core.snippet_add("Mail", "@@mail", MAIL).unwrap(), 1);
}

#[test]
fn mail_expands_on_its_sixth_key_through_the_core() {
    let dir = temp_dir("sn-mail");
    let (core, _rx) = core_in(&dir);
    core.snippet_add("Mail address", "@@mail", MAIL).unwrap();
    let got = typed(&core, "@@mail");
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].0, 5);
    assert_eq!(expansion(&got[0].1), (6, MAIL, ExpandMode::Type));
}

#[test]
fn conflicting_rows_loaded_from_disk_are_disabled_and_counted() {
    let dir = temp_dir("sn-disabled");
    seed(
        &dir,
        [
            (1, ":d".to_owned(), "short".to_owned()),
            (2, ":date".to_owned(), "2026-11-25".to_owned()),
        ],
    );
    let capture = crate::test_log::capture();
    let (core, rx) = core_in(&dir);
    let lines = conflict_lines(capture);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("disabled=1"), "{}", lines[0]);
    assert!(
        !lines[0].contains(":d"),
        "no keyword in the log: {}",
        lines[0]
    );
    let got = typed(&core, ":d");
    assert_eq!(expansion(&got[0].1).1, "short");
    assert!(
        typed(&core, ":date")
            .iter()
            .all(|(_, d)| expansion(d).1 == "short")
    );
    let list = core.snippets().unwrap();
    assert_eq!(
        list.iter().map(|s| s.is_disabled).collect::<Vec<_>>(),
        [false, true]
    );
    assert!(
        search(&core, &rx, "snippet 2")
            .1
            .contains(&"Snippet 2".to_owned())
    );
}

#[test]
fn a_start_without_conflicts_logs_no_conflict_line() {
    let quiet = temp_dir("sn-no-conflict");
    seed(&quiet, [(1, ";sig".to_owned(), "regards".to_owned())]);
    let capture = crate::test_log::capture();
    let (core, _rx) = core_in(&quiet);
    assert_eq!(expansion(&typed(&core, ";sig")[0].1).1, "regards");
    assert_eq!(conflict_lines(capture), Vec::<String>::new());
}

#[test]
fn start_up_logs_each_disabled_conflict_row_in_the_count() {
    let two = temp_dir("sn-two-conflicts");
    seed(
        &two,
        [
            (1, ":d".to_owned(), "short".to_owned()),
            (2, ":date".to_owned(), "2026-11-25".to_owned()),
            (3, ":dx".to_owned(), "other".to_owned()),
        ],
    );
    let capture = crate::test_log::capture();
    let (_core, _rx) = core_in(&two);
    let lines = conflict_lines(capture);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("disabled=2"), "{}", lines[0]);
}

/// A plugin that keeps the default `hears_keys` and counts every key it is handed.
struct Deaf(Arc<std::sync::atomic::AtomicUsize>);

impl Plugin for Deaf {
    fn id(&self) -> u16 {
        0x8002
    }
    fn name(&self) -> &'static str {
        "deaf"
    }
    fn view(&self) -> Arc<dyn PluginView> {
        SnippetsPlugin::new().view()
    }
    fn activate(&self, _: &str, _: &str, _: Pick) -> Result<Action, Error> {
        Err(Error::NotFound { what: "item" })
    }
    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        if matches!(event, PluginEvent::KeyTyped(_)) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
        Ok(Reply::None)
    }
}

#[test]
fn a_plugin_that_does_not_hear_keys_never_gets_one() {
    let dir = temp_dir("sn-deaf");
    let heard = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let snippets = Arc::new(SnippetsPlugin::new());
    snippets.add("X", ";x", "expanded", [], ok).unwrap();
    let core = Core::with_plugins(
        config(&dir, None, &Arc::new(CoreClock::fixed(T0))),
        vec![
            Arc::new(Deaf(Arc::clone(&heard))),
            Arc::clone(&snippets) as Arc<dyn Plugin>,
        ],
    )
    .unwrap();
    let got = keys(
        &core,
        [Key::Char('a'), Key::Backspace, Key::Other, Key::Enter]
            .into_iter()
            .chain(";x".chars().map(Key::Char)),
    );
    assert_eq!(expansion(&got[0].1).1, "expanded");
    assert_eq!(heard.load(Ordering::Relaxed), 0);
}

#[test]
fn snippets_ids_and_the_threshold_survive_a_restart() {
    let dir = temp_dir("sn-restart");
    {
        let (core, _rx) = core_in(&dir);
        core.snippet_add("A", ";a", "a").unwrap();
        let b = core.snippet_add("B", ";b", "b").unwrap();
        core.snippet_remove(b).unwrap();
        core.setting_set("snippets.paste_threshold", "3").unwrap();
    }
    let (core, _rx) = core_in(&dir);
    assert_eq!(core.snippets().unwrap().len(), 1);
    assert_eq!(core.setting_get("snippets.paste_threshold").unwrap(), "3");
    assert_eq!(core.snippet_add("C", ";c", "ccc").unwrap(), 3);
    assert_eq!(expansion(&typed(&core, ";c")[0].1).2, ExpandMode::Paste);
}

#[test]
fn root_search_finds_a_snippet_by_name_and_primary_pick_teaches_ranking() {
    let dir = temp_dir("sn-root-name");
    let (core, rx) = core_in(&dir);
    core.snippet_add("Mail address", "@@mail", MAIL).unwrap();
    let (n, titles) = search(&core, &rx, "mail address");
    assert_eq!(titles[0], "Mail address");
    let before = core.ranking_snapshot().generation();
    assert_eq!(
        core.activate(n.query_no, n.block_no, 0, Pick::Primary)
            .unwrap(),
        Action::PasteText(MAIL.into())
    );
    assert!(
        core.ranking_snapshot().generation() > before,
        "a pick teaches"
    );
}

#[test]
fn root_search_alternate_pick_copies_a_snippet() {
    let dir = temp_dir("sn-root-alt");
    let (core, rx) = core_in(&dir);
    core.snippet_add("Mail address", "@@mail", MAIL).unwrap();
    let (n, titles) = search(&core, &rx, "mail address");
    assert_eq!(titles[0], "Mail address");
    assert_eq!(
        core.activate(n.query_no, n.block_no, 0, Pick::Alternate)
            .unwrap(),
        Action::CopyText(MAIL.into())
    );
}

#[test]
fn root_search_finds_a_snippet_by_its_keyword() {
    let dir = temp_dir("sn-root-kw");
    let (core, rx) = core_in(&dir);
    core.snippet_add("Mail address", "@@mail", MAIL).unwrap();
    let (_, titles) = search(&core, &rx, "@@mail");
    assert_eq!(titles[0], "Mail address", "found by its keyword");
}

#[test]
fn snippet_hotkey_pastes_its_text() {
    let dir = temp_dir("sn-root-hotkey");
    let (core, _rx) = core_in(&dir);
    let id = core.snippet_add("Mail address", "@@mail", MAIL).unwrap();
    core.hotkey_set(&format!("snippets:{id}"), "cmd+shift+KeyM")
        .unwrap();
    assert_eq!(
        core.hotkey_fired("cmd+shift+KeyM").unwrap(),
        Action::PasteText(MAIL.into())
    );
}

#[test]
fn snippet_pick_teaches_nothing_when_learning_is_off() {
    let dir = temp_dir("sn-root-learning-off");
    let (core, rx) = core_in(&dir);
    core.snippet_add("Mail address", "@@mail", MAIL).unwrap();
    core.setting_set("core.learning", "false").unwrap();
    wait_for(&rx, |g| matches!(g, Got::Settings("core")));
    let before = core.ranking_snapshot().generation();
    let (n, _) = search(&core, &rx, "mail address");
    core.activate(n.query_no, n.block_no, 0, Pick::Primary)
        .unwrap();
    assert_eq!(core.ranking_snapshot().generation(), before);
}

#[test]
fn typing_a_keyword_records_no_ranking() {
    let dir = temp_dir("sn-no-rank");
    let (core, _rx) = core_in(&dir);
    core.snippet_add("Mail", "@@mail", MAIL).unwrap();
    let before = core.ranking_snapshot().generation();
    assert_eq!(typed(&core, "@@mail").len(), 1);
    assert_eq!(
        core.ranking_snapshot().generation(),
        before,
        "a snippet paste teaches ranking nothing"
    );
}

#[test]
fn removing_a_snippet_removes_its_alias_and_hotkey() {
    let dir = temp_dir("sn-remove");
    let (core, rx) = core_in(&dir);
    assert_eq!(core.snippet_add("Mail", "@@mail", MAIL).unwrap(), 1);
    core.alias_add("snippets:1", "addr").unwrap();
    wait_for(&rx, |g| matches!(g, Got::Settings("commands")));
    core.hotkey_set("snippets:1", "cmd+shift+KeyM").unwrap();
    wait_for(&rx, |g| matches!(g, Got::Settings("commands")));
    core.alias_add("apps:com.apple.Safari", "web").unwrap();
    wait_for(&rx, |g| matches!(g, Got::Settings("commands")));
    core.snippet_remove(1).unwrap();
    let settings = barrier(&core, &rx)
        .iter()
        .filter(|g| matches!(g, Got::Settings("commands")))
        .count();
    assert_eq!(settings, 1);
    let text = std::fs::read_to_string(dir.join("config.toml")).unwrap();
    assert!(!text.contains("snippets:1"), "{text}");
    assert!(text.contains("apps:com.apple.Safari"), "{text}");
    assert_eq!(core.snippet_add("Again", ";ag", "x").unwrap(), 2);
}

#[test]
fn a_broken_file_keeps_the_snippet_removal_and_reports_the_config_error() {
    let dir = temp_dir("sn-remove-broken");
    let (core, rx) = core_in(&dir);
    core.snippet_add("Mail", "@@mail", MAIL).unwrap();
    core.alias_add("snippets:1", "addr").unwrap();
    let broken = "[commands\naliases = \n";
    std::fs::write(dir.join("config.toml"), broken).unwrap();
    wait_for(&rx, |g| matches!(g, Got::Error { .. }));
    core.snippet_remove(1).unwrap();
    assert_eq!(core.snippets().unwrap().len(), 0);
    assert_eq!(
        std::fs::read_to_string(dir.join("config.toml")).unwrap(),
        broken
    );
    let errors: Vec<Got> = barrier(&core, &rx)
        .into_iter()
        .filter(|g| matches!(g, Got::Error { .. }))
        .collect();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(matches!(
        errors[0],
        Got::Error {
            kind: ErrorKind::ConfigInvalid,
            ..
        }
    ));
}

#[test]
fn an_alias_naming_a_future_snippet_floors_the_first_id() {
    let dir = temp_dir("sn-floor");
    let (core, _rx) = core_in(&dir);
    core.alias_add("snippets:7", "seven").unwrap();
    assert_eq!(core.snippet_add("A", ";a", "a").unwrap(), 8);
}

#[test]
fn shortcuts_of_missing_snippets_are_dangling() {
    let dir = temp_dir("sn-dangling");
    let (core, _rx) = core_in(&dir);
    core.snippet_add("A", ";a", "a").unwrap();
    core.alias_add("snippets:99", "gone").unwrap();
    core.alias_add("snippets:1", "here").unwrap();
    let counts = core.dangling_shortcuts().unwrap();
    assert_eq!((counts.aliases, counts.hotkeys), (1, 0));
}

#[test]
fn the_mode_follows_length_and_line_breaks() {
    let dir = temp_dir("sn-modes-length");
    let (core, _rx) = core_in(&dir);
    let threshold = DEFAULT_PASTE_THRESHOLD as usize;
    let short = "x".repeat(threshold - 1);
    let long = "x".repeat(threshold);
    core.snippet_add("Short", ";s9", &short).unwrap();
    core.snippet_add("Long", ";l0", &long).unwrap();
    core.snippet_add("Line", ";nl", "a\nb").unwrap();
    core.snippet_add("Return", ";cr", "a\rb").unwrap();
    core.snippet_add("Tab", ";tb", "a\tb").unwrap();
    let mode = |kw: &str| expansion(&typed(&core, kw)[0].1).2;
    assert_eq!(mode(";s9"), ExpandMode::Type);
    assert_eq!(mode(";l0"), ExpandMode::Paste);
    for kw in [";nl", ";cr", ";tb"] {
        assert_eq!(mode(kw), ExpandMode::Paste, "{kw}");
    }
}

#[test]
fn paste_threshold_applies_live_and_rejects_out_of_range_values() {
    let dir = temp_dir("sn-modes-live");
    let (core, rx) = core_in(&dir);
    let threshold = DEFAULT_PASTE_THRESHOLD as usize;
    core.snippet_add("Long", ";l0", &"x".repeat(threshold))
        .unwrap();
    let mode = |kw: &str| expansion(&typed(&core, kw)[0].1).2;
    // A hand edit applies live; an invalid one keeps the last good value.
    std::fs::write(
        dir.join("config.toml"),
        format!("[snippets]\npaste_threshold = {}\n", threshold * 2),
    )
    .unwrap();
    wait_for(&rx, |g| matches!(g, Got::Settings("snippets")));
    core.key_typed(Key::Other).unwrap();
    assert_eq!(mode(";l0"), ExpandMode::Type);
    std::fs::write(dir.join("config.toml"), "[snippets]\npaste_threshold = 0\n").unwrap();
    match wait_for(&rx, |g| matches!(g, Got::Error { .. })) {
        Got::Error { kind, .. } => assert_eq!(kind, ErrorKind::ConfigInvalid),
        _ => unreachable!(),
    }
    core.key_typed(Key::Other).unwrap();
    assert_eq!(mode(";l0"), ExpandMode::Type);
    assert_eq!(
        kind(core.setting_set(
            "snippets.paste_threshold",
            &(MAX_PASTE_THRESHOLD + 1).to_string()
        )),
        Err(ErrorKind::InvalidArgument)
    );
}

#[test]
fn expand_defaults_to_true() {
    let dir = temp_dir("sn-expand-default");
    let (core, _rx) = core_in(&dir);
    assert_eq!(core.setting_get("snippets.expand").unwrap(), "true");
    let written = std::fs::read_to_string(dir.join("config.toml")).unwrap_or_default();
    assert!(
        written.is_empty() || written.contains("# expand = true"),
        "the written default line keeps the commented style"
    );
    core.snippet_add("Mail address", "@@mail", MAIL).unwrap();
    assert_eq!(typed(&core, "@@mail").len(), 1);
}

#[test]
fn expand_setting_applies_live_and_rejects_non_booleans() {
    let dir = temp_dir("sn-expand-live");
    let (core, rx) = core_in(&dir);
    core.snippet_add("Mail address", "@@mail", MAIL).unwrap();
    core.setting_set("snippets.expand", "false").unwrap();
    wait_for(&rx, |g| matches!(g, Got::Settings("snippets")));
    assert_eq!(core.setting_get("snippets.expand").unwrap(), "false");
    assert_eq!(typed(&core, "@@mail").len(), 0);
    // A hand edit turns it back on, live.
    std::fs::write(dir.join("config.toml"), "[snippets]\nexpand = true\n").unwrap();
    wait_for(&rx, |g| matches!(g, Got::Settings("snippets")));
    assert_eq!(core.setting_get("snippets.expand").unwrap(), "true");
    core.key_typed(Key::Other).unwrap();
    assert_eq!(typed(&core, "@@mail").len(), 1);
}

#[test]
fn expand_setting_refuses_non_boolean_values() {
    let dir = temp_dir("sn-expand-bad");
    let (core, _rx) = core_in(&dir);
    assert_eq!(
        kind(core.setting_set("snippets.expand", "1")),
        Err(ErrorKind::InvalidArgument)
    );
}

#[test]
fn expand_off_answers_none_and_wipes_the_window() {
    let dir = temp_dir("sn-expand-off");
    let (core, rx) = core_in(&dir);
    core.snippet_add("Mail address", "@@mail", MAIL).unwrap();
    // Half a keyword while on, then off: the earlier chars are wiped, so turning it on again
    // mid-word cannot complete the keyword with them.
    assert_eq!(typed(&core, "@@ma").len(), 0);
    core.setting_set("snippets.expand", "false").unwrap();
    wait_for(&rx, |g| matches!(g, Got::Settings("snippets")));
    assert_eq!(typed(&core, "il").len(), 0);
    assert_eq!(typed(&core, "@@mail").len(), 0, "nothing fires while off");
    assert_eq!(typed(&core, "@@ma").len(), 0);
    core.setting_set("snippets.expand", "true").unwrap();
    wait_for(&rx, |g| matches!(g, Got::Settings("snippets")));
    assert_eq!(
        typed(&core, "il").len(),
        0,
        "keys typed while off never count once it is on again"
    );
    assert_eq!(typed(&core, "@@mail").len(), 1);
}

#[test]
fn the_highest_threshold_types_even_the_longest_text() {
    // A text may hold MAX_TEXT_BYTES scalars, so only a bound one above it lets a
    // setting force Type for every text without a line break.
    assert_eq!(
        usize::try_from(MAX_PASTE_THRESHOLD).unwrap(),
        MAX_TEXT_BYTES + 1
    );
    let dir = temp_dir("sn-max-threshold");
    let (core, _rx) = core_in(&dir);
    core.snippet_add("Big", ";big", &"x".repeat(MAX_TEXT_BYTES))
        .unwrap();
    core.setting_set(
        "snippets.paste_threshold",
        &(MAX_TEXT_BYTES + 1).to_string(),
    )
    .unwrap();
    assert_eq!(expansion(&typed(&core, ";big")[0].1).2, ExpandMode::Type);
    core.setting_set("snippets.paste_threshold", &MAX_TEXT_BYTES.to_string())
        .unwrap();
    assert_eq!(expansion(&typed(&core, ";big")[0].1).2, ExpandMode::Paste);
}

#[test]
fn the_pinned_text_lives_exactly_until_the_next_key() {
    let dir = temp_dir("sn-weak");
    let (core, _rx) = core_in(&dir);
    let id = core.snippet_add("Two lines", ";two", "one\ntwo").unwrap();
    let got = typed(&core, ";two");
    let weak: Weak<str> = match &got[0].1 {
        KeyDecision::Expand(e) => {
            assert_eq!(e.mode, ExpandMode::Paste, "no echo holds the text");
            Arc::downgrade(&e.text)
        }
        KeyDecision::None
        | KeyDecision::ExpandTemplate { .. }
        | KeyDecision::ExpandThenKey(_)
        | KeyDecision::ExpandTemplateThenKey { .. }
        | KeyDecision::ExpandArguments { .. }
        | KeyDecision::ExpandArgumentsThenKey { .. } => unreachable!(),
    };
    drop(got);
    core.snippet_remove(id).unwrap();
    assert!(weak.upgrade().is_some(), "the pin alone keeps it alive");
    assert_eq!(core.key_typed(Key::Backspace).unwrap(), KeyDecision::None);
    assert!(weak.upgrade().is_none(), "released at the next key");
}

#[test]
fn the_key_path_takes_none_of_the_other_locks() {
    let dir = temp_dir("sn-independent");
    let (core, _rx) = core_in(&dir);
    core.snippet_add("Mail", "@@mail", MAIL).unwrap();
    let core = Arc::new(core);
    for which in [
        HeldLock::SettingsFile,
        HeldLock::QuicklinksWrite,
        HeldLock::SnippetsWrite,
        HeldLock::Clipboard,
        HeldLock::Ranking,
        HeldLock::WriterHandle,
        HeldLock::SearchSlot,
        HeldLock::Workers,
    ] {
        let done = Arc::new(AtomicBool::new(false));
        core.test_while_locked(which, || {
            let (typist, flag) = (Arc::clone(&core), Arc::clone(&done));
            thread::spawn(move || {
                for i in 0..1000 {
                    let c = ['@', '@', 'm', 'a', 'i', 'l'][i % 6];
                    typist.key_typed(Key::Char(c)).unwrap();
                }
                flag.store(true, Ordering::SeqCst);
            });
            let deadline = Instant::now() + Duration::from_secs(1);
            while !done.load(Ordering::SeqCst) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(1));
            }
        });
        assert!(
            done.load(Ordering::SeqCst),
            "the key path waited on {which:?}"
        );
    }
}

#[test]
fn a_busy_writer_never_delays_a_key() {
    let dir = temp_dir("sn-busy-writer");
    let (core, _rx) = core_in(&dir);
    core.snippet_add("Mail", "@@mail", MAIL).unwrap();
    let core = Arc::new(core);
    let stats = core.writer_stats().unwrap();
    stats.delay_ms.store(3000, Ordering::SeqCst);
    let sends_before = stats.commit_sends.load(Ordering::SeqCst);
    let adder = Arc::clone(&core);
    let slow = thread::spawn(move || adder.snippet_add("Sig", ";sig", "x"));
    // Wait until the add has taken the snippets write lock and sent its commit to the writer.
    wait_until("snippet add to enter writer commit", || {
        stats.commit_sends.load(Ordering::SeqCst) > sends_before
    });
    let started = Instant::now();
    let got = typed(&core, "@@mail");
    // The writer is held for 3 s, so anything near it means the key waited.
    assert!(
        started.elapsed() < Duration::from_millis(1500),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(expansion(&got[0].1).1, MAIL);
    assert!(
        !slow.is_finished(),
        "the add was still waiting for the writer"
    );
    core.writer_stats()
        .unwrap()
        .delay_ms
        .store(0, Ordering::SeqCst);
    assert_eq!(slow.join().unwrap().unwrap(), 2);
}

#[test]
fn keys_after_shutdown_are_cancelled_at_once() {
    let dir = temp_dir("sn-shutdown");
    let (core, _rx) = core_in(&dir);
    core.shutdown();
    let started = Instant::now();
    assert_eq!(
        kind(core.key_typed(Key::Char('a'))),
        Err(ErrorKind::Cancelled)
    );
    // Generous for a loaded machine; a key that waited on shutdown would wait for its joins.
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(
        kind(core.snippet_add("Mail", "@@mail", MAIL)),
        Err(ErrorKind::Cancelled)
    );
    assert_eq!(kind(core.snippets()), Err(ErrorKind::Cancelled));
}

/// A key listener that panics on 'p'.
struct Panicky;

impl Plugin for Panicky {
    fn id(&self) -> u16 {
        0x8001
    }
    fn name(&self) -> &'static str {
        "panicky"
    }
    fn view(&self) -> Arc<dyn PluginView> {
        SnippetsPlugin::new().view()
    }
    fn activate(&self, _: &str, _: &str, _: Pick) -> Result<Action, Error> {
        Err(Error::NotFound { what: "item" })
    }
    fn hears_keys(&self) -> bool {
        true
    }
    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        match event {
            PluginEvent::KeyTyped(Key::Char('p')) => panic!("a key listener panicked on purpose"),
            PluginEvent::KeyTyped(_)
            | PluginEvent::AppsSync(_)
            | PluginEvent::AppsChanged { .. }
            | PluginEvent::ClipboardChanged(_)
            | PluginEvent::SettingsChanged { .. } => Ok(Reply::None),
        }
    }
}

#[test]
fn a_panicking_listener_yields_none_and_the_next_key_works() {
    let dir = temp_dir("sn-panic");
    let snippets = Arc::new(SnippetsPlugin::new());
    snippets.add("X", ";x", "expanded", [], ok).unwrap();
    let capture = crate::test_log::capture();
    let core = Core::with_plugins(
        config(&dir, None, &Arc::new(CoreClock::fixed(T0))),
        vec![Arc::new(Panicky), Arc::clone(&snippets) as Arc<dyn Plugin>],
    )
    .unwrap();
    assert_eq!(core.key_typed(Key::Char('p')).unwrap(), KeyDecision::None);
    let errors: Vec<String> = capture
        .lines_of_this_thread()
        .into_iter()
        .filter(|l| l.contains("a key listener panicked"))
        .collect();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("plugin=\"panicky\"") || errors[0].contains("plugin=panicky"));
    let got = typed(&core, ";x");
    assert_eq!(expansion(&got[0].1).1, "expanded");
}

#[test]
fn nothing_typed_or_stored_reaches_the_log() {
    let dir = temp_dir("sn-privacy");
    let capture = crate::test_log::capture();
    let (core, rx) = core_in(&dir);
    core.setting_set("core.developer_mode", "true").unwrap();
    let markers = ["Qzname7", ";qzk7", "Qztext7", "qzt"];
    let id = core
        .snippet_add("Qzname7 snippet", ";qzk7", "Qztext7 body\nline")
        .unwrap();
    core.snippet_add("Other qzt", ";qzt9", "Qztext7 typed")
        .unwrap();
    assert_eq!(typed(&core, "qzt ;qzk7").len(), 1);
    assert_eq!(typed(&core, ";qzt9").len(), 1);
    let (n, titles) = search(&core, &rx, "Qzname7");
    assert_eq!(titles[0], "Qzname7 snippet");
    core.activate(n.query_no, n.block_no, 0, Pick::Primary)
        .unwrap();
    core.snippet_update(id, "Qzname7 renamed", ";qzk7", "Qztext7")
        .unwrap();
    core.snippet_remove(id).unwrap();
    assert_eq!(
        kind(core.snippet_add("Qzname7", ";qzk7z", "")),
        Err(ErrorKind::InvalidArgument)
    );
    core.flush(Duration::from_secs(5)).unwrap();
    drop(core);
    let lines = capture.all_lines();
    assert!(!lines.is_empty(), "the capture saw the core's lines");
    for line in &lines {
        for marker in markers {
            assert!(!line.contains(marker), "{marker:?} in {line:?}");
        }
    }
}
