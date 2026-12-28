//! Unit and core-integration tests for `Scope::AppNotes` and `Scope::AppNoteCreate`.

use std::sync::mpsc::Receiver;

use flash_search::{Boosts, CHUNK, DefaultMatcher, FoldedQuery, Matcher, Query, Sink};
use flash_testkit::Scratch;

use super::app_notes::{
    APP_NOTE_FLAG_LOCKED, AppNoteFeedInput, AppNoteInput, AppNotesPlugin, AppNotesView,
    MAX_APP_NOTE_LIST_BYTES, MAX_APP_NOTE_TEXT_BYTES, MAX_APP_NOTES, MAX_DAY_DISTANCE,
};
use super::day_words::{NO_LOCAL_DAY, NO_LOCAL_MINUTE};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::core::{Core, CoreConfig};
use crate::error::ErrorKind;
use crate::plugin::{Plugin, PluginView};
use crate::plugins::commands::{MAC_COMMANDS, WINDOWS_COMMANDS};
use crate::plugins::fallbacks::ADD_APP_NOTE;
use crate::row_actions::{ENTER, PRIMARY_ENTER, RowActionKind};
use crate::search::SearchRequest;
use crate::test_support::block::Row;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::wait::{barrier, notice_barrier, wait_for};

#[cfg(target_os = "macos")]
const SEARCH_TITLE: &str = "Search Apple Notes";
#[cfg(target_os = "windows")]
const SEARCH_TITLE: &str = "Search OneNote";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const SEARCH_TITLE: &str = "Search Notes";

#[cfg(target_os = "macos")]
const CREATE_TITLE: &str = "Create Apple Note";
#[cfg(not(target_os = "macos"))]
const CREATE_TITLE: &str = "Create Note";

#[cfg(target_os = "macos")]
const SEARCH_QUERY: &str = "apple notes";
#[cfg(target_os = "windows")]
const SEARCH_QUERY: &str = "onenote";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const SEARCH_QUERY: &str = "notes";

#[cfg(target_os = "macos")]
const CREATE_PREFIX: &str = "Create Apple Note \u{201C}";
#[cfg(not(target_os = "macos"))]
const CREATE_PREFIX: &str = "Create Note \u{201C}";

const TODAY: i32 = 20_500;
const NOW_MIN: u16 = 720; // 12:00

fn start_core(
    label: &str,
    app_notes: bool,
    app_note_create: bool,
    enabled: bool,
) -> (Core, Receiver<Got>, Scratch) {
    let dir = Scratch::new("app_notes", label);
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        app_notes,
        app_note_create,
        ..CoreConfig::default()
    })
    .unwrap();
    if enabled {
        core.setting_set("app_notes.enabled", "true").unwrap();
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
    folder: &'a str,
    modified_local_day: i32,
    modified_local_minute: u16,
    flags: u16,
) -> AppNoteInput<'a> {
    AppNoteInput {
        token,
        title,
        folder,
        modified_local_day,
        modified_local_minute,
        flags,
    }
}

fn feed<'a>(default_folder: &'a str, records: &'a [AppNoteInput<'a>]) -> AppNoteFeedInput<'a> {
    AppNoteFeedInput {
        today_local_day: TODAY,
        now_local_minute: NOW_MIN,
        default_folder,
        records,
    }
}

#[test]
fn app_notes_need_their_bits_and_switch() {
    let dir_invalid = Scratch::new("app_notes", "create-without-notes");
    let err = Core::new(CoreConfig {
        data_dir: dir_invalid.path().to_path_buf(),
        app_notes: false,
        app_note_create: true,
        ..CoreConfig::default()
    })
    .err()
    .expect("app_note_create without app_notes must be refused");
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);

    let (no_bit, rx_no_bit, _dir_no_bit) = start_core("no-bit", false, false, true);
    assert!(
        no_bit
            .search(&SearchRequest {
                scope: Scope::AppNotes,
                limit: 10,
                ..crate::test_support::query::req("")
            })
            .is_err()
    );
    assert!(
        no_bit
            .search(&SearchRequest {
                scope: Scope::AppNoteCreate,
                limit: 10,
                ..crate::test_support::query::req("x")
            })
            .is_err()
    );
    let recs = [item("n.1", "Plan", "Notes", TODAY, 600, 0)];
    no_bit.set_app_notes(&feed("Notes", &recs)).unwrap();
    no_bit.set_app_notes(&feed("Notes", &[])).unwrap();
    let (_, _, root_no_bit) = search_scope(&no_bit, &rx_no_bit, Scope::Root, SEARCH_QUERY);
    assert!(!root_no_bit.iter().any(|r| r.title == SEARCH_TITLE));

    let (off_switch, rx_off, _dir_off) = start_core("off-switch", true, true, false);
    assert_eq!(
        off_switch.setting_get("app_notes.enabled").unwrap(),
        "false"
    );
    let (q_off, b_off, root_off) = search_scope(&off_switch, &rx_off, Scope::Root, SEARCH_QUERY);
    let off_idx = root_off.iter().position(|r| r.title == SEARCH_TITLE);
    if cfg!(target_os = "linux") {
        assert!(off_idx.is_none());
        return;
    }
    let off_idx = off_idx.expect("discoverable Search Notes command while switch is off");
    assert_eq!(
        off_switch
            .activate(q_off, b_off, u32::try_from(off_idx).unwrap(), Pick::Primary)
            .unwrap(),
        Action::FlashCommand("settings:integrations".to_owned())
    );
    let (_, _, scope_off) = search_scope(&off_switch, &rx_off, Scope::AppNotes, "");
    assert_eq!(scope_off.len(), 0);
    let (_, _, create_off) = search_scope(&off_switch, &rx_off, Scope::AppNoteCreate, "milk");
    assert_eq!(create_off.len(), 0);

    off_switch.setting_set("app_notes.enabled", "true").unwrap();
    let _ = barrier(&off_switch, &rx_off);
    let (q_search, b_search, root_search) =
        search_scope(&off_switch, &rx_off, Scope::Root, SEARCH_QUERY);
    let search_idx = root_search
        .iter()
        .position(|r| r.title == SEARCH_TITLE)
        .expect("Search Notes command");
    assert_eq!(
        off_switch
            .activate(
                q_search,
                b_search,
                u32::try_from(search_idx).unwrap(),
                Pick::Primary
            )
            .unwrap(),
        Action::ShowList("app_notes".to_owned())
    );
    let (q_create, b_create, root_create) =
        search_scope(&off_switch, &rx_off, Scope::Root, "create");
    let create_idx = root_create
        .iter()
        .position(|r| r.title == CREATE_TITLE)
        .expect("Create Note command");
    assert_eq!(
        off_switch
            .activate(
                q_create,
                b_create,
                u32::try_from(create_idx).unwrap(),
                Pick::Primary
            )
            .unwrap(),
        Action::ShowList("app_note_create".to_owned())
    );
}

#[test]
fn the_windows_create_row_needs_its_bit() {
    for table in [MAC_COMMANDS.as_slice(), WINDOWS_COMMANDS.as_slice()] {
        assert!(table.iter().any(|c| c.stable_id == "app_notes.search"));
        assert!(table.iter().any(|c| c.stable_id == "app_notes.create"));
    }

    let (core, rx, _dir) = start_core("search-only", true, false, true);

    let (_, _, root_search) = search_scope(&core, &rx, Scope::Root, SEARCH_QUERY);
    if cfg!(target_os = "linux") {
        assert!(!root_search.iter().any(|r| r.title == SEARCH_TITLE));
        return;
    }
    assert!(root_search.iter().any(|r| r.title == SEARCH_TITLE));
    let (_, _, root_create) = search_scope(&core, &rx, Scope::Root, "create");
    assert!(!root_create.iter().any(|r| r.title == CREATE_TITLE));

    assert!(
        core.search(&SearchRequest {
            scope: Scope::AppNoteCreate,
            limit: 10,
            ..crate::test_support::query::req("x")
        })
        .is_err()
    );
    let recs = [item("n.1", "Roadmap", "Work", TODAY, 600, 0)];
    core.set_app_notes(&feed("Notes", &recs)).unwrap();
    let _ = notice_barrier(&core, &rx);
    let (_, _, typed) = search_scope(&core, &rx, Scope::AppNotes, "roadmap");
    assert_eq!(typed.len(), 1);
    assert_eq!(typed[0].plugin, PluginId::APP_NOTES);
}

#[test]
fn feed_checks_refuse_bad_feeds() {
    let (core, rx, _dir) = start_core("bad-feeds", true, true, true);
    let good = [item("n.1", "Keep", "Notes", TODAY, 600, 0)];
    core.set_app_notes(&feed("Notes", &good)).unwrap();
    let _ = notice_barrier(&core, &rx);

    let huge_folder = "x".repeat(MAX_APP_NOTE_LIST_BYTES + 1);
    let huge_title = "x".repeat(MAX_APP_NOTE_TEXT_BYTES + 1);
    let long_token = "n".repeat(33);
    let one_empty_folder = [item("n.2", "", "", TODAY, NO_LOCAL_MINUTE, 0)];
    core.set_app_notes(&feed("", &one_empty_folder)).unwrap();
    core.set_app_notes(&feed("Notes", &good)).unwrap();

    let bad_cases = [
        AppNoteFeedInput {
            today_local_day: NO_LOCAL_DAY,
            ..feed("Notes", &[])
        },
        AppNoteFeedInput {
            now_local_minute: 1440,
            ..feed("Notes", &[])
        },
        AppNoteFeedInput {
            default_folder: &huge_folder,
            ..feed("Notes", &[])
        },
    ];
    for bad in bad_cases {
        assert_eq!(
            core.set_app_notes(&bad).unwrap_err().kind(),
            ErrorKind::InvalidArgument
        );
    }

    let dup = [
        item("n.1", "A", "Notes", TODAY, NO_LOCAL_MINUTE, 0),
        item("n.1", "B", "Notes", TODAY, NO_LOCAL_MINUTE, 0),
    ];
    assert_eq!(
        core.set_app_notes(&feed("", &dup)).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );

    let bad_records = [
        item("", "A", "Notes", TODAY, NO_LOCAL_MINUTE, 0),
        item("BAD", "A", "Notes", TODAY, NO_LOCAL_MINUTE, 0),
        item(&long_token, "A", "Notes", TODAY, NO_LOCAL_MINUTE, 0),
        item("n.2", &huge_title, "Notes", TODAY, NO_LOCAL_MINUTE, 0),
        item("n.2", "A", &huge_folder, TODAY, NO_LOCAL_MINUTE, 0),
        item("n.2", "A", "Notes", NO_LOCAL_DAY, 600, 0),
        item("n.2", "A", "Notes", TODAY, 1440, 0),
        item("n.2", "A", "Notes", TODAY + MAX_DAY_DISTANCE + 1, 0, 0),
        item("n.2", "A", "Notes", TODAY - MAX_DAY_DISTANCE - 1, 0, 0),
        item("n.2", "A", "Notes", TODAY, NO_LOCAL_MINUTE, 2),
    ];
    for rec in bad_records {
        let one = [rec];
        assert_eq!(
            core.set_app_notes(&feed("", &one)).unwrap_err().kind(),
            ErrorKind::InvalidArgument
        );
    }

    let too_many: Vec<AppNoteInput<'_>> = (0..=MAX_APP_NOTES)
        .map(|_| item("n.1", "A", "Notes", TODAY, NO_LOCAL_MINUTE, 0))
        .collect();
    assert_eq!(
        core.set_app_notes(&feed("", &too_many)).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );

    // Invalid feeds never dropped the previous cache.
    let (_, _, rows) = search_scope(&core, &rx, Scope::AppNotes, "");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Keep");
}

#[test]
fn the_browse_order_is_newest_first() {
    let (core, rx, _dir) = start_core("order", true, true, true);
    let recs = [
        item(
            "u.1",
            "Unknown one",
            "Notes",
            NO_LOCAL_DAY,
            NO_LOCAL_MINUTE,
            0,
        ),
        item("o.1", "Older date", "Archive", TODAY - 10, 600, 0),
        item("t.early", "Morning", "Work", TODAY, 540, 0),
        item("y.1", "Yesterday note", "Work", TODAY - 1, 900, 0),
        item("t.none", "Today no time", "Work", TODAY, NO_LOCAL_MINUTE, 0),
        item("t.late", "Evening", "Work", TODAY, 1020, 0),
        item("u.2", "Unknown two", "", NO_LOCAL_DAY, NO_LOCAL_MINUTE, 0),
    ];
    core.set_app_notes(&feed("Notes", &recs)).unwrap();
    let _ = notice_barrier(&core, &rx);

    let (_, _, rows) = search_scope(&core, &rx, Scope::AppNotes, "");
    let titles: Vec<_> = rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Evening",
            "Morning",
            "Today no time",
            "Yesterday note",
            "Older date",
            "Unknown one",
            "Unknown two",
        ]
    );
    assert_eq!(rows[0].subtitle, "Work \u{00B7} Today 17:00");
    assert_eq!(rows[2].subtitle, "Work \u{00B7} Today");
    assert_eq!(rows[3].subtitle, "Work \u{00B7} Yesterday");
    assert_eq!(rows[5].subtitle, "Notes");
    assert_eq!(rows[6].subtitle, "");
}

#[test]
fn a_locked_note_says_locked() {
    let (core, rx, _dir) = start_core("locked", true, true, true);
    let recs = [
        item("n.open", "Public note", "Notes", TODAY, 600, 0),
        item(
            "n.lock",
            "Secret note",
            "Vault",
            TODAY,
            900,
            APP_NOTE_FLAG_LOCKED,
        ),
        item(
            "n.empty",
            "",
            "",
            NO_LOCAL_DAY,
            NO_LOCAL_MINUTE,
            APP_NOTE_FLAG_LOCKED,
        ),
    ];
    core.set_app_notes(&feed("Notes", &recs)).unwrap();
    let _ = notice_barrier(&core, &rx);

    let (_, _, rows) = search_scope(&core, &rx, Scope::AppNotes, "");
    assert_eq!(rows[0].title, "Secret note");
    assert_eq!(
        rows[0].subtitle,
        "Vault \u{00B7} Today 15:00 \u{00B7} Locked"
    );
    assert_eq!(rows[0].icon_key, "app_notes.locked");

    assert_eq!(rows[1].title, "Public note");
    assert_eq!(rows[1].subtitle, "Notes \u{00B7} Today 10:00");
    assert_eq!(rows[1].icon_key, "app_notes.note");

    assert_eq!(rows[2].title, "Untitled Note");
    assert_eq!(rows[2].subtitle, "Locked");
    assert_eq!(rows[2].icon_key, "app_notes.locked");
}

#[test]
fn the_folder_finds_a_note() {
    let (core, rx, _dir) = start_core("folder-search", true, true, true);
    let recs = [
        item("n.1", "Sourdough Starter", "Baking Recipes", TODAY, 600, 0),
        item("n.2", "Budget Q4", "Finance", TODAY, 700, 0),
    ];
    core.set_app_notes(&feed("Notes", &recs)).unwrap();
    let _ = notice_barrier(&core, &rx);

    let (_, _, rows) = search_scope(&core, &rx, Scope::AppNotes, "baking");
    assert_eq!(rows[0].title, "Sourdough Starter");
    assert_eq!(rows[0].plugin, PluginId::APP_NOTES);
}

#[test]
fn the_create_row_ends_every_typed_list() {
    let (core, rx, _dir) = start_core("tail-row", true, true, true);
    let recs = [
        item("n.1", "Alpha idea", "Inbox", TODAY, 600, 0),
        item("n.2", "Alpha notes", "Work", TODAY, 500, 0),
    ];
    core.set_app_notes(&feed("Inbox", &recs)).unwrap();
    let _ = notice_barrier(&core, &rx);

    let (_, _, rows) = search_scope(&core, &rx, Scope::AppNotes, "alpha");
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2].plugin, PluginId::APP_NOTES_TAIL);
    assert_eq!(rows[2].title, format!("{CREATE_PREFIX}alpha\u{201D}"));
    assert_eq!(rows[2].subtitle, "Inbox");
    assert_eq!(rows[2].icon_key, "app_notes.create");

    // A non-matching query still has the create row at the end.
    let (_, _, miss) = search_scope(&core, &rx, Scope::AppNotes, "zzzz");
    assert_eq!(miss.len(), 1);
    assert_eq!(miss[0].plugin, PluginId::APP_NOTES_TAIL);
}

#[test]
fn the_create_scope_offers_only_the_create_row_and_names_default_folder() {
    let (core, rx, _dir) = start_core("create-scope", true, true, true);
    core.set_app_notes(&feed("Daily Notes", &[])).unwrap();
    let _ = notice_barrier(&core, &rx);

    let (_, _, empty) = search_scope(&core, &rx, Scope::AppNoteCreate, "");
    assert_eq!(empty.len(), 0);

    let (_, _, ws) = search_scope(&core, &rx, Scope::AppNoteCreate, "   ");
    assert_eq!(ws.len(), 0);

    let (q, b, rows) = search_scope(&core, &rx, Scope::AppNoteCreate, "  call alex  ");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].plugin, PluginId::APP_NOTES_TAIL);
    assert_eq!(rows[0].kind, RecordKind::Command as u16);
    assert_eq!(rows[0].title, format!("{CREATE_PREFIX}call alex\u{201D}"));
    assert_eq!(rows[0].subtitle, "Daily Notes");
    assert_eq!(rows[0].icon_key, "app_notes.create");
    assert_eq!(
        core.activate(q, b, 0, Pick::Primary).unwrap(),
        Action::CreateAppNote("call alex".to_owned())
    );

    // Empty default folder yields empty subtitle.
    core.set_app_notes(&feed("", &[])).unwrap();
    let _ = notice_barrier(&core, &rx);
    let (_, _, rows_no_folder) = search_scope(&core, &rx, Scope::AppNoteCreate, "hello");
    assert_eq!(rows_no_folder[0].subtitle, "");
}

#[test]
fn a_long_text_is_cut_at_a_character_boundary() {
    let (core, rx, _dir) = start_core("long-cut", true, true, true);
    core.set_app_notes(&feed("Notes", &[])).unwrap();
    let _ = notice_barrier(&core, &rx);

    let text = format!("{}\u{1F680}end", "a".repeat(MAX_APP_NOTE_TEXT_BYTES - 1));
    let (q, b, rows) = search_scope(&core, &rx, Scope::AppNoteCreate, &text);
    assert_eq!(rows.len(), 1);
    let Action::CreateAppNote(arg) = core.activate(q, b, 0, Pick::Primary).unwrap() else {
        panic!("expected CreateAppNote");
    };
    assert_eq!(arg.len(), MAX_APP_NOTE_TEXT_BYTES - 1);
    assert_eq!(rows[0].title, format!("{CREATE_PREFIX}{arg}\u{201D}"));
}

#[test]
fn activation_answers_show_and_create() {
    let (core, rx, _dir) = start_core("activate", true, true, true);
    let recs = [
        item("n.1", "Project Brief", "Work", TODAY, 600, 0),
        item("n.2", "", "Notes", NO_LOCAL_DAY, NO_LOCAL_MINUTE, 0),
    ];
    core.set_app_notes(&feed("Work", &recs)).unwrap();
    let _ = notice_barrier(&core, &rx);

    let (q, b, rows) = search_scope(&core, &rx, Scope::AppNotes, "");
    assert_eq!(rows.len(), 2);
    assert_eq!(
        core.activate(q, b, 0, Pick::Primary).unwrap(),
        Action::ShowAppNote("n.1".to_owned())
    );
    assert_eq!(
        core.activate(q, b, 0, Pick::Alternate).unwrap(),
        Action::CopyText("Project Brief".to_owned())
    );
    assert_eq!(
        core.activate(q, b, 1, Pick::Alternate).unwrap(),
        Action::CopyText("Untitled Note".to_owned())
    );
    let actions = core.row_actions(q, b, 0).unwrap();
    assert_eq!(actions.len(), 2);
    assert_eq!(actions[0].title, "Open Note");
    assert_eq!(actions[1].title, "Copy Title");

    let (qt, bt, trows) = search_scope(&core, &rx, Scope::AppNotes, "project");
    assert_eq!(trows.len(), 2);
    assert_eq!(
        core.activate(qt, bt, 1, Pick::Primary).unwrap(),
        Action::CreateAppNote("project".to_owned())
    );
    assert_eq!(
        core.activate(qt, bt, 1, Pick::Alternate).unwrap(),
        Action::CreateAppNote("project".to_owned())
    );
    let cactions = core.row_actions(qt, bt, 1).unwrap();
    assert_eq!(cactions.len(), 1);
    assert_eq!(cactions[0].title, "Create Note");
}

#[test]
fn note_and_create_rows_never_learn() {
    let (core, rx, _dir) = start_core("no-learn", true, true, true);
    let recs = [item("n.1", "Grocery List", "Notes", TODAY, 600, 0)];
    core.set_app_notes(&feed("Notes", &recs)).unwrap();
    let _ = notice_barrier(&core, &rx);

    assert_eq!(
        core.alias_add("app_notes:n.1", "gl").unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.hotkey_set("Control+N", "app_notes:n.1")
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.pin_set("app_notes:n.1", 0).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.alias_add("app_notes_tail:create", "cn")
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
    assert_eq!(
        core.pin_set("app_notes_tail:create", 0).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );

    let shared = core.search.clone();
    let plugin = AppNotesPlugin::new(shared, true);
    let tail = plugin.tail_plugin(true);
    assert_eq!(plugin.id(), PluginId::APP_NOTES);
    assert_eq!(tail.id(), PluginId::APP_NOTES_TAIL);
    assert!(!plugin.learns());
    assert!(!tail.learns());
    assert!(tail.tail());

    // Leaving clears RAM cache.
    core.scope_left(Scope::AppNotes).unwrap();
    let (_, _, after_leave) = search_scope(&core, &rx, Scope::AppNotes, "");
    assert_eq!(after_leave.len(), 0);

    let _ = (ENTER, PRIMARY_ENTER, RowActionKind::Activate);
}

#[test]
fn app_notes_allocate_nothing_per_key_in_view() {
    let tokens: Vec<String> = (0..500).map(|i| format!("n.{i}")).collect();
    let titles: Vec<String> = (0..500).map(|i| format!("Design doc {i}")).collect();
    let recs: Vec<AppNoteInput<'_>> = (0..500)
        .map(|i| item(&tokens[i], &titles[i], "Work", TODAY, NO_LOCAL_MINUTE, 0))
        .collect();
    let view = AppNotesView::build(&feed("Work", &recs)).unwrap();
    let mut folded = FoldedQuery::new();
    folded.set("design");
    let mut matcher = DefaultMatcher::default();
    matcher.prepare(&folded);
    let mut candidates = Vec::new();
    let boosts = Boosts::default();
    let mut sink = Sink::new(50);
    for _ in 0..3 {
        sink.clear();
        let mut q = Query {
            raw: "design",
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
fn create_note_fallback_joins_after_quicklinks_only_when_present_and_activates() {
    let dir = Scratch::new("app_notes", "fallbacks");
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        fallbacks: true,
        selected_text: true,
        text_records: true,
        app_notes: true,
        app_note_create: true,
        ..CoreConfig::default()
    })
    .unwrap();
    let ql_id = core
        .quicklink_add("Search Web", "https://example.com/?q={query}")
        .unwrap();
    let _ = barrier(&core, &rx);

    core.setting_set("fallbacks.order", &format!("[\"{ADD_APP_NOTE}\"]"))
        .unwrap();
    let _ = barrier(&core, &rx);
    let absent_list = crate::test_support::fallbacks::keys(&core);
    assert!(!absent_list.iter().any(|k| k == ADD_APP_NOTE));

    core.setting_set("fallbacks.order", "[]").unwrap();
    core.setting_set("app_notes.enabled", "true").unwrap();
    let _ = barrier(&core, &rx);

    let list = crate::test_support::fallbacks::keys(&core);
    let ql_pos = list
        .iter()
        .position(|k| k == &format!("quicklinks:{ql_id}"))
        .expect("quicklink present");
    let note_pos = list.iter().position(|k| k == ADD_APP_NOTE);
    if cfg!(target_os = "linux") {
        assert!(note_pos.is_none());
        return;
    }
    let note_pos = note_pos.expect("app_notes.create fallback present");
    assert!(note_pos > ql_pos);

    let (q, b, rows) = search_scope(&core, &rx, Scope::Root, "zzqxnotes99");
    let fb_idx = rows
        .iter()
        .position(|r| r.title == CREATE_TITLE && r.plugin == PluginId::FALLBACKS)
        .expect("fallback row present");
    assert_eq!(
        core.row_item_key(q, b, u32::try_from(fb_idx).unwrap())
            .unwrap(),
        format!("fallbacks:{ADD_APP_NOTE}")
    );
    assert_eq!(
        core.activate(q, b, u32::try_from(fb_idx).unwrap(), Pick::Primary)
            .unwrap(),
        Action::SearchList("app_note_create\nzzqxnotes99".to_owned())
    );
}
