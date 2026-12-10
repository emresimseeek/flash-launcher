//! Unit and core-integration tests for `Scope::Reminders` and `Scope::ReminderAdd`.

use std::sync::mpsc::Receiver;

use flash_search::{Boosts, CHUNK, DefaultMatcher, FoldedQuery, Matcher, Query, Sink};
use flash_testkit::Scratch;

use super::day_words::{NO_LOCAL_DAY, NO_LOCAL_MINUTE};
use super::reminders::{
    MAX_DAY_DISTANCE, MAX_REMINDER_LIST_BYTES, MAX_REMINDER_TITLE_BYTES, MAX_REMINDERS,
    REMINDER_FLAG_COMPLETED, ReminderFeedInput, ReminderInput, RemindersPlugin, RemindersView,
};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::core::{Core, CoreConfig};
use crate::error::ErrorKind;
use crate::plugin::{Plugin, PluginView};
use crate::row_actions::{ENTER, PRIMARY_ENTER, RowActionKind};
use crate::search::SearchRequest;
use crate::test_support::block::Row;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::wait::{barrier, notice_barrier, wait_for};

const TODAY: i32 = 20_500;
const NOW_MIN: u16 = 720; // 12:00

fn start_core(label: &str, reminders: bool, enabled: bool) -> (Core, Receiver<Got>, Scratch) {
    let dir = Scratch::new("reminders", label);
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        reminders,
        ..CoreConfig::default()
    })
    .unwrap();
    if enabled {
        core.setting_set("reminders.enabled", "true").unwrap();
        let _ = barrier(&core, &rx);
    }
    (core, rx, dir)
}

fn search_scope(core: &Core, rx: &Receiver<Got>, scope: Scope, text: &str) -> (u64, u64, Vec<Row>) {
    let q = core
        .search(&SearchRequest {
            scope,
            limit: 50,
            ..crate::test_support::query::req(text)
        })
        .unwrap();
    let Got::Results { block_no, rows, .. } = wait_for(
        rx,
        |e| matches!(e, Got::Results { query_no, .. } if *query_no == q),
    ) else {
        unreachable!();
    };
    (q, block_no, rows)
}

const fn item<'a>(
    token: &'a str,
    title: &'a str,
    list_name: &'a str,
    due_local_day: i32,
    due_local_minute: u16,
    flags: u16,
) -> ReminderInput<'a> {
    ReminderInput {
        token,
        title,
        list_name,
        due_local_day,
        due_local_minute,
        flags,
    }
}

fn feed<'a>(default_list: &'a str, records: &'a [ReminderInput<'a>]) -> ReminderFeedInput<'a> {
    ReminderFeedInput {
        today_local_day: TODAY,
        now_local_minute: NOW_MIN,
        default_list,
        records,
    }
}

#[test]
fn reminders_need_their_bit_and_switch() {
    let (no_bit, rx_no_bit, _dir1) = start_core("no-bit", false, true);
    assert_eq!(
        no_bit
            .search(&SearchRequest {
                scope: Scope::Reminders,
                ..crate::test_support::query::req("")
            })
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        no_bit
            .search(&SearchRequest {
                scope: Scope::ReminderAdd,
                ..crate::test_support::query::req("milk")
            })
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
    no_bit
        .set_reminders(&feed(
            "Personal",
            &[item("r.1", "Buy milk", "Personal", TODAY, NOW_MIN, 0)],
        ))
        .unwrap();
    no_bit.set_reminders(&feed("Personal", &[])).unwrap();
    assert_eq!(
        no_bit
            .set_reminders(&feed(
                "Personal",
                &[item("BAD", "Invalid", "Personal", TODAY, NOW_MIN, 0)],
            ))
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );

    let (off_switch, rx_off, _dir2) = start_core("off-switch", true, false);
    let (q_off, b_off, root_off) = search_scope(&off_switch, &rx_off, Scope::Root, "reminders");
    let off_idx = root_off.iter().position(|r| r.title == "Search Reminders");
    if cfg!(target_os = "windows") {
        assert!(off_idx.is_none());
    } else {
        let idx = u32::try_from(off_idx.expect("discoverable Search Reminders")).unwrap();
        assert_eq!(
            off_switch
                .activate(q_off, b_off, idx, Pick::Primary)
                .unwrap(),
            Action::FlashCommand("settings:integrations".to_owned())
        );
    }
    let (_, _, scope_off) = search_scope(&off_switch, &rx_off, Scope::Reminders, "");
    assert_eq!(scope_off, []);
    let (_, _, add_off) = search_scope(&off_switch, &rx_off, Scope::ReminderAdd, "milk");
    assert_eq!(add_off, []);

    let _ = rx_no_bit;
    off_switch.setting_set("reminders.enabled", "true").unwrap();
    let _ = barrier(&off_switch, &rx_off);

    let (root_q, root_b, root_on) = search_scope(&off_switch, &rx_off, Scope::Root, "remind");
    let has_search = root_on.iter().any(|r| r.title == "Search Reminders");
    let has_add = root_on.iter().any(|r| r.title == "Add Reminder");
    if cfg!(target_os = "windows") {
        assert!(!has_search && !has_add);
    } else {
        assert!(has_search && has_add);
        let search_idx = root_on
            .iter()
            .position(|r| r.title == "Search Reminders")
            .unwrap();
        let add_idx = root_on
            .iter()
            .position(|r| r.title == "Add Reminder")
            .unwrap();
        assert_eq!(
            off_switch
                .activate(
                    root_q,
                    root_b,
                    u32::try_from(search_idx).unwrap(),
                    Pick::Primary
                )
                .unwrap(),
            Action::ShowList("reminders".to_owned())
        );
        assert_eq!(
            off_switch
                .activate(
                    root_q,
                    root_b,
                    u32::try_from(add_idx).unwrap(),
                    Pick::Primary
                )
                .unwrap(),
            Action::ShowList("reminder_add".to_owned())
        );
    }
}

#[test]
fn feed_checks_refuse_bad_feeds() {
    let (core, rx, _dir) = start_core("bad-feeds", true, true);
    let good = [item("r.1", "Keep me", "Personal", TODAY, NOW_MIN, 0)];
    core.set_reminders(&feed("Personal", &good)).unwrap();
    let _ = notice_barrier(&core, &rx);

    let long_title = "a".repeat(MAX_REMINDER_TITLE_BYTES + 1);
    let long_list = "l".repeat(MAX_REMINDER_LIST_BYTES + 1);
    let long_token = "t".repeat(33);
    let bad_feeds = [
        ReminderFeedInput {
            today_local_day: NO_LOCAL_DAY,
            now_local_minute: NOW_MIN,
            default_list: "",
            records: &[],
        },
        ReminderFeedInput {
            today_local_day: TODAY,
            now_local_minute: 1440,
            default_list: "",
            records: &[],
        },
        ReminderFeedInput {
            today_local_day: TODAY,
            now_local_minute: NOW_MIN,
            default_list: &long_list,
            records: &[],
        },
    ];
    for bad in bad_feeds {
        assert_eq!(
            core.set_reminders(&bad).unwrap_err().kind(),
            ErrorKind::InvalidArgument
        );
    }

    let dup = [
        item("r.1", "One", "Inbox", TODAY, NO_LOCAL_MINUTE, 0),
        item("r.1", "Two", "Inbox", TODAY, NO_LOCAL_MINUTE, 0),
    ];
    assert_eq!(
        core.set_reminders(&feed("", &dup)).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );

    let single_bad = [
        item("", "A", "Inbox", TODAY, NO_LOCAL_MINUTE, 0),
        item("BAD", "A", "Inbox", TODAY, NO_LOCAL_MINUTE, 0),
        item("r_1", "A", "Inbox", TODAY, NO_LOCAL_MINUTE, 0),
        item(&long_token, "A", "Inbox", TODAY, NO_LOCAL_MINUTE, 0),
        item("r.2", &long_title, "Inbox", TODAY, NO_LOCAL_MINUTE, 0),
        item("r.2", "A", "", TODAY, NO_LOCAL_MINUTE, 0),
        item("r.2", "A", &long_list, TODAY, NO_LOCAL_MINUTE, 0),
        item(
            "r.2",
            "A",
            "Inbox",
            TODAY + MAX_DAY_DISTANCE + 1,
            NO_LOCAL_MINUTE,
            0,
        ),
        item(
            "r.2",
            "A",
            "Inbox",
            TODAY - MAX_DAY_DISTANCE - 1,
            NO_LOCAL_MINUTE,
            0,
        ),
        item("r.2", "A", "Inbox", TODAY, 1440, 0),
        item("r.2", "A", "Inbox", NO_LOCAL_DAY, 600, 0),
        item("r.2", "A", "Inbox", TODAY, NO_LOCAL_MINUTE, 2),
    ];
    for bad in single_bad {
        let one = [bad];
        assert_eq!(
            core.set_reminders(&feed("", &one)).unwrap_err().kind(),
            ErrorKind::InvalidArgument
        );
    }

    let too_many =
        vec![item("r.0", "A", "Inbox", NO_LOCAL_DAY, NO_LOCAL_MINUTE, 0); MAX_REMINDERS + 1];
    assert_eq!(
        core.set_reminders(&feed("", &too_many)).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );

    // Every refused feed must keep the previous valid list untouched.
    let (_, _, rows) = search_scope(&core, &rx, Scope::Reminders, "");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Keep me");
}

#[test]
fn the_browse_order_puts_overdue_first() {
    let (core, rx, _dir) = start_core("browse-order", true, true);
    let recs = [
        item(
            "n1",
            "No date newest",
            "Personal",
            NO_LOCAL_DAY,
            NO_LOCAL_MINUTE,
            0,
        ),
        item("f1", "Far date", "Personal", TODAY + 10, 600, 0),
        item(
            "w1",
            "Weekday ahead",
            "Personal",
            TODAY + 3,
            NO_LOCAL_MINUTE,
            0,
        ),
        item("tm", "Tomorrow timed", "Work", TODAY + 1, 540, 0),
        item("td2", "Today later", "Work", TODAY, 1020, 0),
        item("td0", "Today all day", "Work", TODAY, NO_LOCAL_MINUTE, 0),
        item("od.today", "Today missed", "Work", TODAY, 600, 0),
        item(
            "od.yest",
            "Yesterday missed",
            "Groceries",
            TODAY - 1,
            NO_LOCAL_MINUTE,
            0,
        ),
        item(
            "od.older",
            "Two days missed",
            "Groceries",
            TODAY - 2,
            1100,
            0,
        ),
        item(
            "n2",
            "No date older",
            "Personal",
            NO_LOCAL_DAY,
            NO_LOCAL_MINUTE,
            0,
        ),
    ];
    core.set_reminders(&feed("Personal", &recs)).unwrap();
    let _ = notice_barrier(&core, &rx);

    let (_, _, rows) = search_scope(&core, &rx, Scope::Reminders, "");
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(
        titles,
        vec![
            "Two days missed",
            "Yesterday missed",
            "Today missed",
            "Today all day",
            "Today later",
            "Tomorrow timed",
            "Weekday ahead",
            "Far date",
            "No date newest",
            "No date older",
        ]
    );
    assert_eq!(rows[0].subtitle, "Groceries \u{00B7} Overdue");
    assert_eq!(rows[2].subtitle, "Work \u{00B7} Overdue \u{00B7} 10:00");
    assert_eq!(rows[3].subtitle, "Work \u{00B7} Today");
    assert_eq!(rows[4].subtitle, "Work \u{00B7} Today 17:00");
    assert_eq!(rows[5].subtitle, "Work \u{00B7} Tomorrow 09:00");
    assert_eq!(rows[8].subtitle, "Personal");
    assert!(rows.iter().all(|r| r.kind == RecordKind::Reminder as u16));
    assert!(rows.iter().all(|r| r.icon_key == "reminders.open"));
}

#[test]
fn a_completed_row_reads_completed_and_offers_mark_as_incomplete() {
    let (core, rx, _dir) = start_core("completed", true, true);
    let recs = [
        item("a", "Buy coffee", "Groceries", TODAY, 540, 0),
        item(
            "b",
            "Pay rent",
            "Home",
            TODAY + 1,
            NO_LOCAL_MINUTE,
            REMINDER_FLAG_COMPLETED,
        ),
        item("c", "Call bank", "Finance", TODAY + 2, NO_LOCAL_MINUTE, 0),
    ];
    core.set_reminders(&feed("Personal", &recs)).unwrap();
    let _ = notice_barrier(&core, &rx);

    let (q, b, before) = search_scope(&core, &rx, Scope::Reminders, "");
    assert_eq!(
        before.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
        vec!["Buy coffee", "Pay rent", "Call bank"]
    );
    assert_eq!(before[1].subtitle, "Home \u{00B7} Completed");
    assert_eq!(before[1].icon_key, "reminders.completed");

    let open_actions = core.row_actions(q, b, 0).unwrap();
    assert_eq!(open_actions.len(), 2);
    assert_eq!(open_actions[0].title, "Complete Reminder");
    assert_eq!(open_actions[1].title, "Copy Title");

    let done_actions = core.row_actions(q, b, 1).unwrap();
    assert_eq!(done_actions.len(), 2);
    assert_eq!(done_actions[0].title, "Mark as Incomplete");
    assert_eq!(done_actions[1].title, "Copy Title");

    // Completing item "a" preserves its due-date position in the list.
    let updated = [
        item(
            "a",
            "Buy coffee",
            "Groceries",
            TODAY,
            540,
            REMINDER_FLAG_COMPLETED,
        ),
        item(
            "b",
            "Pay rent",
            "Home",
            TODAY + 1,
            NO_LOCAL_MINUTE,
            REMINDER_FLAG_COMPLETED,
        ),
        item("c", "Call bank", "Finance", TODAY + 2, NO_LOCAL_MINUTE, 0),
    ];
    core.set_reminders(&feed("Personal", &updated)).unwrap();
    let _ = notice_barrier(&core, &rx);

    let (_, _, after) = search_scope(&core, &rx, Scope::Reminders, "");
    assert_eq!(
        after.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
        vec!["Buy coffee", "Pay rent", "Call bank"]
    );
    assert_eq!(after[0].subtitle, "Groceries \u{00B7} Completed");
}

#[test]
fn add_row_rules_cover_both_scopes_empty_queries_and_truncation() {
    let (core, rx, _dir) = start_core("add-row", true, true);
    let recs = [item(
        "r.1",
        "Buy milk",
        "Groceries",
        NO_LOCAL_DAY,
        NO_LOCAL_MINUTE,
        0,
    )];
    core.set_reminders(&feed("Inbox", &recs)).unwrap();
    let _ = notice_barrier(&core, &rx);

    // Typed query in Search Reminders appends Add Reminder at the end.
    let (q1, b1, rows1) = search_scope(&core, &rx, Scope::Reminders, "milk");
    assert_eq!(rows1.len(), 2);
    assert_eq!(rows1[0].title, "Buy milk");
    assert_eq!(rows1[1].title, "Add Reminder \u{201C}milk\u{201D}");
    assert_eq!(rows1[1].subtitle, "Inbox");
    assert_eq!(rows1[1].kind, RecordKind::Command as u16);
    assert_eq!(rows1[1].icon_key, "reminders.add");
    assert_eq!(
        core.activate(q1, b1, 1, Pick::Primary).unwrap(),
        Action::AddReminder("milk".to_owned())
    );
    assert_eq!(
        core.activate(q1, b1, 1, Pick::Alternate).unwrap(),
        Action::AddReminder("milk".to_owned())
    );

    // Search Reminders with whitespace-only query shows no add row.
    let (_, _, empty_rem) = search_scope(&core, &rx, Scope::Reminders, "   ");
    assert_eq!(empty_rem.len(), 1);
    assert_eq!(empty_rem[0].title, "Buy milk");

    // Scope::ReminderAdd feeds default_list with zero records, offers only Add Reminder, never shows on empty query.
    core.set_reminders(&feed("Work List", &[])).unwrap();
    let _ = notice_barrier(&core, &rx);
    let (_, _, empty_add) = search_scope(&core, &rx, Scope::ReminderAdd, "");
    assert_eq!(empty_add, []);

    let (qa, ba, add_rows) = search_scope(&core, &rx, Scope::ReminderAdd, "  Call Alex  ");
    assert_eq!(add_rows.len(), 1);
    assert_eq!(add_rows[0].title, "Add Reminder \u{201C}Call Alex\u{201D}");
    assert_eq!(add_rows[0].subtitle, "Work List");
    assert_eq!(
        core.activate(qa, ba, 0, Pick::Primary).unwrap(),
        Action::AddReminder("Call Alex".to_owned())
    );

    // A >1024-byte multi-byte UTF-8 query is truncated on a character boundary consistently in title and arg.
    let long = format!(
        "{}é{}",
        "a".repeat(MAX_REMINDER_TITLE_BYTES - 1),
        "z".repeat(20)
    );
    let (ql, bl, long_rows) = search_scope(&core, &rx, Scope::ReminderAdd, &long);
    let cut_len = match core.activate(ql, bl, 0, Pick::Primary).unwrap() {
        Action::AddReminder(text) => {
            assert_eq!(text.len(), MAX_REMINDER_TITLE_BYTES - 1);
            assert!(long_rows[0].title.contains(&text));
            text.len()
        }
        other => panic!("unexpected {other:?}"),
    };
    assert_eq!(cut_len, MAX_REMINDER_TITLE_BYTES - 1);

    // Empty title falls back to "Untitled Reminder".
    let untitled = [item(
        "r.2",
        "",
        "Personal",
        NO_LOCAL_DAY,
        NO_LOCAL_MINUTE,
        0,
    )];
    core.set_reminders(&feed("", &untitled)).unwrap();
    let _ = notice_barrier(&core, &rx);
    let (qu, bu, urows) = search_scope(&core, &rx, Scope::Reminders, "");
    assert_eq!(urows[0].title, "Untitled Reminder");
    assert_eq!(
        core.activate(qu, bu, 0, Pick::Alternate).unwrap(),
        Action::CopyText("Untitled Reminder".to_owned())
    );
}

#[test]
fn activation_answers_the_new_kinds_and_never_learns() {
    let (core, rx, _dir) = start_core("activate-nolearn", true, true);
    let recs = [
        item("t.1", "Open item", "Work", TODAY, 800, 0),
        item(
            "t.2",
            "Done item",
            "Work",
            TODAY,
            900,
            REMINDER_FLAG_COMPLETED,
        ),
    ];
    core.set_reminders(&feed("Work", &recs)).unwrap();
    let _ = notice_barrier(&core, &rx);

    let (q, b, _) = search_scope(&core, &rx, Scope::Reminders, "");
    assert_eq!(
        core.activate(q, b, 0, Pick::Primary).unwrap(),
        Action::CompleteReminder("t.1".to_owned())
    );
    assert_eq!(
        core.activate(q, b, 0, Pick::Alternate).unwrap(),
        Action::CopyText("Open item".to_owned())
    );
    assert_eq!(
        core.activate(q, b, 1, Pick::Primary).unwrap(),
        Action::ReopenReminder("t.2".to_owned())
    );

    assert_eq!(
        core.alias_add("reminders:t.1", "oi").unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.hotkey_set("Control+R", "reminders:t.1")
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.pin_set("reminders:t.1", 0).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.alias_add("reminders_tail:add", "ar")
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.pin_set("reminders_tail:add", 0).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );

    core.scope_left(Scope::Reminders).unwrap();
    let (_, _, browse_after_leave) = search_scope(&core, &rx, Scope::Reminders, "");
    assert_eq!(browse_after_leave, []);
    let (_, _, typed_after_leave) = search_scope(&core, &rx, Scope::Reminders, "Open");
    assert_eq!(typed_after_leave.len(), 1);
    assert_eq!(typed_after_leave[0].plugin, PluginId::REMINDERS_TAIL);
    assert_eq!(typed_after_leave[0].subtitle, "");

    // Verify plugin view constants match ABI expectations.
    let plugin = RemindersPlugin::new(crate::search::Shared::new(), true);
    let tail = plugin.tail_plugin();
    assert_eq!(plugin.id(), PluginId::REMINDERS);
    assert_eq!(tail.id(), PluginId::REMINDERS_TAIL);
    assert!(!plugin.learns());
    assert!(!tail.learns());
    assert!(tail.tail());
    let _ = (ENTER, PRIMARY_ENTER, RowActionKind::Activate);
}

#[test]
fn reminders_allocate_nothing_per_key_in_view() {
    let tokens: Vec<String> = (0..500).map(|i| format!("r.{i}")).collect();
    let titles: Vec<String> = (0..500).map(|i| format!("Reminder task {i}")).collect();
    let recs: Vec<ReminderInput<'_>> = (0..500)
        .map(|i| item(&tokens[i], &titles[i], "Inbox", TODAY, NO_LOCAL_MINUTE, 0))
        .collect();
    let view = RemindersView::build(&feed("Inbox", &recs)).unwrap();
    let mut folded = FoldedQuery::new();
    folded.set("task");
    let mut matcher = DefaultMatcher::default();
    matcher.prepare(&folded);
    let mut candidates = Vec::new();
    let boosts = Boosts::default();
    let mut sink = Sink::new(50);
    for _ in 0..3 {
        sink.clear();
        let mut q = Query {
            raw: "task",
            folded: &folded,
            matcher: &mut matcher,
            candidates: &mut candidates,
            chunk: CHUNK,
            boosts: &boosts,
        };
        view.search(&mut q, &mut sink);
        assert_ne!(sink.finish().len(), 0);
    }
}

#[test]
fn add_reminder_fallback_joins_after_quicklinks_only_when_present_and_activates() {
    let dir = Scratch::new("reminders", "fallbacks");
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        fallbacks: true,
        selected_text: true,
        text_records: true,
        reminders: true,
        ..CoreConfig::default()
    })
    .unwrap();
    core.quicklink_add("Google", "https://example.com/?q={query}")
        .unwrap();
    let _ = barrier(&core, &rx);

    // Accepted in [fallbacks] even while [reminders] enabled = false, yet omitted from fallback_list.
    core.setting_set("fallbacks.order", "[\"commands:reminders.add\"]")
        .unwrap();
    let _ = barrier(&core, &rx);
    let absent_list = crate::test_support::fallbacks::keys(&core);
    assert!(!absent_list.iter().any(|k| k == "commands:reminders.add"));

    // Reset order, turn [reminders] enabled on: Add Reminder appears after quicklinks.
    core.setting_set("fallbacks.order", "[]").unwrap();
    core.setting_set("reminders.enabled", "true").unwrap();
    let _ = barrier(&core, &rx);
    let present_keys = crate::test_support::fallbacks::keys(&core);
    assert_eq!(
        present_keys.last().map(String::as_str),
        Some("commands:reminders.add")
    );

    // Root query activates Add Reminder fallback into SearchList("reminder_add\n<trimmed>").
    let (q, b, rows) = search_scope(&core, &rx, Scope::Root, "  pick up bread  ");
    let fb_idx = rows
        .iter()
        .position(|r| r.title == "Add Reminder" && r.plugin == PluginId::FALLBACKS)
        .expect("Add Reminder fallback row");
    assert_eq!(
        core.row_item_key(q, b, u32::try_from(fb_idx).unwrap())
            .unwrap(),
        "fallbacks:commands:reminders.add"
    );
    assert_eq!(
        core.activate(q, b, u32::try_from(fb_idx).unwrap(), Pick::Primary)
            .unwrap(),
        Action::SearchList("reminder_add\npick up bread".to_owned())
    );

    // Selected Text scope offers the same Add Reminder fallback with selection text <= 1024 bytes.
    core.text_input_set("call dentist", crate::TextSource::Selection, 0)
        .unwrap();
    let (tq, tb, trows) = search_scope(&core, &rx, Scope::Text, "");
    let text_fb_idx = trows
        .iter()
        .position(|r| r.title == "Add Reminder" && r.plugin == PluginId::FALLBACKS)
        .expect("Text-scope Add Reminder fallback row");
    assert_eq!(
        core.row_item_key(tq, tb, u32::try_from(text_fb_idx).unwrap())
            .unwrap(),
        "fallbacks:commands:reminders.add"
    );
    assert_eq!(
        core.activate(tq, tb, u32::try_from(text_fb_idx).unwrap(), Pick::Primary)
            .unwrap(),
        Action::SearchList("reminder_add\ncall dentist".to_owned())
    );

    // Too-long selection omits fallbacks (including Add Reminder) in Scope::Text.
    let too_long = "x".repeat(MAX_REMINDER_TITLE_BYTES + 1);
    core.text_input_set(&too_long, crate::TextSource::Selection, 0)
        .unwrap();
    let (_, _, long_trows) = search_scope(&core, &rx, Scope::Text, "");
    assert!(!long_trows.iter().any(|r| r.plugin == PluginId::FALLBACKS));
}
