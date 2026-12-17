//! Commands inside the core: hotkeys, aliases, `[commands]` settings, quicklinks,
//! the plugin contract changes, system commands and the writer's synchronous commits.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use flash_search::KeySet;

use crate::abi::{Pick, RecordKind};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event};
use crate::error::{Error, ErrorKind};
use crate::plugin::Plugin;
use crate::plugins::calculator::DecimalSeparator;
use crate::settings::{COMMANDS_SCHEMA, CORE_SCHEMA, Schema, parse};
use crate::test_support::block::Row;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::fakes::Echo;
use crate::test_support::query::{Shown as At, req};
use crate::test_support::records::{app, db_reader, db_writer, kind};
use crate::test_support::start::{T0, config, temp_dir_in};
use crate::test_support::wait::{EVENT_WAIT, barrier, wait_until};

const SCHEMAS: &[&Schema] = &[&CORE_SCHEMA, &COMMANDS_SCHEMA];

fn temp_dir(name: &str) -> PathBuf {
    temp_dir_in("flash-core-commands", name)
}

#[test]
fn the_sink_leaves_index_progress_out() {
    // Every `Core::new` posts one at start-up; `got` has no row for it.
    let (sink, rx) = channel_sink();
    sink(Event::IndexProgress(crate::plugins::files::IndexStatus {
        state: crate::plugins::files::IndexState::Empty,
        cursor: 0,
        entries: 0,
        scanned: 0,
        skipped: 0,
        flags: 0,
    }));
    assert!(rx.try_recv().is_err());
}

struct Fixture {
    core: Core,
    rx: Receiver<Got>,
    dir: PathBuf,
}

fn start_in(dir: &Path) -> Fixture {
    let (events, rx) = channel_sink();
    let core = Core::new(config(dir, Some(events), &Arc::new(CoreClock::fixed(T0)))).unwrap();
    core.apps_sync(&[
        app("com.apple.Safari", "Safari"),
        app("com.tinyspeck.slackmacgap", "Slack"),
        app("com.apple.Notes", "Notes"),
        app("com.apple.Mail", "Mail"),
    ])
    .unwrap();
    Fixture {
        core,
        rx,
        dir: dir.to_owned(),
    }
}

fn start(name: &str) -> Fixture {
    start_in(&temp_dir(name))
}

impl Fixture {
    fn search(&self, text: &str) -> (At, Vec<Row>) {
        let n = self.core.search(&req(text)).unwrap();
        let deadline = Instant::now() + EVENT_WAIT;
        loop {
            match self
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(Got::Results {
                    query_no,
                    block_no,
                    rows,
                    ..
                }) if query_no == n => {
                    return (At { query_no, block_no }, rows);
                }
                Ok(_) => {}
                Err(e) => panic!("no block for {text:?}: {e}"),
            }
        }
    }

    fn titles(&self, text: &str) -> Vec<String> {
        self.search(text).1.into_iter().map(|r| r.title).collect()
    }

    fn activate_title(&self, text: &str, title: &str) -> Action {
        let (n, rows) = self.search(text);
        let row = rows
            .iter()
            .position(|r| r.title == title)
            .unwrap_or_else(|| panic!("{title:?} not in {rows:?}"));
        self.core
            .activate(
                n.query_no,
                n.block_no,
                u32::try_from(row).unwrap(),
                Pick::Primary,
            )
            .unwrap()
    }

    fn file(&self) -> String {
        std::fs::read_to_string(self.dir.join("config.toml")).unwrap()
    }

    fn flush(&self) {
        self.core.flush(Duration::from_secs(30)).unwrap();
    }

    fn rows_on_disk(&self, table: &str) -> Vec<String> {
        let conn = db_reader(&self.dir);
        let sql = format!("SELECT item_key FROM {table} ORDER BY item_key");
        let mut stmt = conn.prepare(&sql).unwrap();
        stmt.query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }
}

const SAFARI: &str = "apps:com.apple.Safari";
const SLACK: &str = "apps:com.tinyspeck.slackmacgap";
const GH: &str = "https://github.com/search?q={query}";

// --- hotkeys --------------------------------------------------------------------------------------

#[test]
fn a_fired_hotkey_returns_the_action_and_teaches_frecency_only() {
    let f = start("hotkey-fired");
    f.core.hotkey_set(SAFARI, "cmd+shift+KeyS").unwrap();
    assert_eq!(
        f.core.hotkeys().unwrap(),
        [("shift+cmd+KeyS".to_owned(), SAFARI.to_owned())]
    );
    assert_eq!(
        f.core.hotkey_fired("cmd+shift+KeyS").unwrap(),
        Action::OpenApp("/Applications/Safari.app".into())
    );
    f.flush();
    assert_eq!(f.rows_on_disk("frecency"), [SAFARI]);
    assert_eq!(f.rows_on_disk("query_picks").len(), 0);
}

#[test]
fn launcher_and_unknown_combos_are_not_found() {
    let f = start("hotkey-not-found");
    assert_eq!(
        kind(f.core.hotkey_fired("alt+Space")),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(
        kind(f.core.hotkey_fired("ctrl+KeyQ")),
        Err(ErrorKind::NotFound)
    );
}

#[test]
fn invalid_combo_is_refused() {
    let f = start("hotkey-invalid");
    assert_eq!(
        kind(f.core.hotkey_fired("cmd+k")),
        Err(ErrorKind::InvalidArgument)
    );
}

#[test]
fn gone_item_and_colliding_combos_follow_hotkey_rules() {
    let f = start("hotkey-gone-collide");
    f.core.hotkey_set("apps:gone.app", "F5").unwrap();
    assert_eq!(kind(f.core.hotkey_fired("F5")), Err(ErrorKind::NotFound));
    assert_eq!(
        kind(f.core.hotkey_set(SLACK, "F5")),
        Err(ErrorKind::InvalidArgument),
        "another item's combo"
    );
    assert_eq!(
        kind(f.core.hotkey_set(SLACK, "alt+Space")),
        Err(ErrorKind::InvalidArgument),
        "the launcher combo"
    );
    assert_eq!(kind(f.core.hotkey_remove(SLACK)), Err(ErrorKind::NotFound));
    f.core.hotkey_remove("apps:gone.app").unwrap();
    assert_eq!(f.core.hotkeys().unwrap().len(), 0);
}

#[test]
fn a_new_hotkey_replaces_the_items_old_one() {
    let f = start("hotkey-replace");
    f.core.hotkey_set(SAFARI, "F5").unwrap();
    f.core.hotkey_set(SAFARI, "F6").unwrap();
    assert_eq!(
        f.core.hotkeys().unwrap(),
        [("F6".to_owned(), SAFARI.to_owned())]
    );
    assert_eq!(kind(f.core.hotkey_fired("F5")), Err(ErrorKind::NotFound));
}

// --- aliases --------------------------------------------------------------------------------------

#[test]
fn aliases_fold_and_collide_across_items() {
    let f = start("alias-fold");
    f.core.alias_add(SLACK, "ÇAĞRI").unwrap();
    assert_eq!(
        kind(f.core.alias_add(SAFARI, "cagri")),
        Err(ErrorKind::InvalidArgument)
    );
    let before = f.file();
    f.core.alias_add(SLACK, "Cagri").unwrap();
    assert_eq!(
        f.file(),
        before,
        "the same alias on the same item writes nothing"
    );
    assert_eq!(
        f.core.aliases().unwrap(),
        [("ÇAĞRI".to_owned(), SLACK.to_owned())]
    );
    assert_eq!(kind(f.core.alias_remove("nope")), Err(ErrorKind::NotFound));
    f.core.alias_remove("cagri").unwrap();
    assert_eq!(f.core.aliases().unwrap().len(), 0);
    assert!(!f.file().contains(SLACK), "the empty entry is removed");
}

#[test]
fn alias_add_refuses_bad_alias_text_and_targets() {
    let f = start("alias-bad");
    for bad in ["two words", "", &"a".repeat(65)] {
        assert_eq!(
            kind(f.core.alias_add(SLACK, bad)),
            Err(ErrorKind::InvalidArgument),
            "{bad:?}"
        );
    }
    for target in ["calculator:result", "nobody:x", "apps", "Apps:x"] {
        assert_eq!(
            kind(f.core.alias_add(target, "fine")),
            Err(ErrorKind::InvalidArgument),
            "{target:?}"
        );
    }
    assert_eq!(f.core.aliases().unwrap().len(), 0);
}

#[test]
fn an_exact_alias_beats_an_exact_name_and_a_prefix_finds_it() {
    let f = start("alias-tiers");
    f.core.alias_add(SLACK, "notes").unwrap();
    let (_, rows) = f.search("notes");
    assert_eq!(rows[0].title, "Slack");
    assert_eq!(rows[0].tier(), 6, "Alias tier");
    assert_eq!(rows[1].title, "Notes");
    f.core.alias_add(SLACK, "work").unwrap();
    let (_, rows) = f.search("wor");
    let slack = rows.iter().find(|r| r.title == "Slack").unwrap();
    assert!(slack.tier() >= 4, "at least Prefix: {slack:?}");
    assert!(
        !f.titles("worker").contains(&"Slack".to_owned()),
        "a query longer than the alias has no alias effect"
    );
}

#[test]
fn an_alias_change_sends_one_stale_event_and_one_notice() {
    let f = start("alias-events");
    let _ = barrier(&f.core, &f.rx);
    f.core.alias_add(SLACK, "chat").unwrap();
    let seen = barrier(&f.core, &f.rx);
    let stale = seen.iter().filter(|g| matches!(g, Got::Stale)).count();
    let notices = seen
        .iter()
        .filter(|g| matches!(g, Got::Settings("commands")))
        .count();
    assert_eq!((stale, notices), (1, 1), "{seen:?}");
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn capture_command_alias_persists_ranks_first_and_removes_cleanly() {
    const CAPTURE_AREA: &str = "commands:capture.area";
    let dir = temp_dir("capture-alias");
    let (events, rx) = channel_sink();
    let mut cfg = config(&dir, Some(events), &Arc::new(CoreClock::fixed(T0)));
    cfg.capture = true;
    let core = Core::new(cfg).unwrap();
    let f = Fixture { core, rx, dir };

    f.core.alias_add(CAPTURE_AREA, "captest").unwrap();
    assert!(
        f.file().contains(CAPTURE_AREA) && f.file().contains("captest"),
        "alias must persist to config.toml: {}",
        f.file()
    );
    assert_eq!(
        f.core.aliases().unwrap(),
        [("captest".to_owned(), CAPTURE_AREA.to_owned())]
    );

    let (_, rows) = f.search("captest");
    assert_eq!(rows[0].title, "Capture Area");
    assert_eq!(rows[0].tier(), 6, "Alias tier");

    f.core.alias_remove("captest").unwrap();
    assert_eq!(f.core.aliases().unwrap().len(), 0);
    assert!(!f.file().contains(CAPTURE_AREA));
}

// --- [commands] settings ----------------------------------------------------------------------------

fn line_of(err: Error) -> u32 {
    match err {
        Error::ConfigInvalid { line, .. } => line,
        other => panic!("expected ConfigInvalid, got {other:?}"),
    }
}

#[test]
fn map_kinds_conform_and_reject_wrong_shapes() {
    let ok = "[commands]\nhotkeys = { \"apps:a\" = \"F5\" }\naliases = { \"apps:a\" = [\"x\", \"y\"] }\n";
    let (snapshot, _) = parse(ok, SCHEMAS).unwrap();
    assert_eq!(
        snapshot.get("commands.hotkeys").unwrap(),
        "{ \"apps:a\" = \"F5\" }"
    );
    for bad in [
        "[commands]\nhotkeys = [\"F5\"]\n",
        "[commands]\nhotkeys = { \"apps:a\" = 5 }\n",
        "[commands]\naliases = { \"apps:a\" = \"x\" }\n",
        "[commands]\naliases = { \"apps:a\" = [1] }\n",
        "[commands]\nlauncher_hotkey = \"space\"\n",
        "[commands]\nhotkeys = { \"nope\" = \"F5\" }\n",
    ] {
        assert!(
            matches!(parse(bad, SCHEMAS), Err(Error::ConfigInvalid { .. })),
            "{bad:?}"
        );
    }
}

#[test]
fn rule_breaks_in_the_file_name_their_line() {
    let shared = "[core]\n\n[commands]\nlauncher_hotkey = \"alt+Space\"\n\n[commands.hotkeys]\n\"apps:a\" = \"F5\"\n\"apps:b\" = \"F5\"\n";
    assert_eq!(line_of(parse(shared, SCHEMAS).err().unwrap()), 6);
    let launcher =
        "[commands]\nlauncher_hotkey = \"alt+Space\"\nhotkeys = { \"apps:a\" = \"Space+alt\" }\n";
    assert!(parse(launcher, SCHEMAS).is_err(), "an unknown code");
    let launcher =
        "[commands]\nlauncher_hotkey = \"alt+Space\"\n\nhotkeys = { \"apps:a\" = \"alt+Space\" }\n";
    let err = parse(launcher, SCHEMAS).err().unwrap();
    assert!(err.to_string().contains("launcher"), "{err}");
    assert_eq!(line_of(err), 4);
    let dup = "[commands]\naliases = { \"apps:a\" = [\"chat\"], \"apps:b\" = [\"CHAT\"] }\n";
    assert_eq!(line_of(parse(dup, SCHEMAS).err().unwrap()), 2);
}

#[test]
fn a_non_canonical_combo_in_the_file_is_listed_canonically_and_never_rewritten() {
    let dir = temp_dir("non-canonical");
    std::fs::create_dir_all(&dir).unwrap();
    let text = "[commands]\nhotkeys = { \"apps:com.apple.Safari\" = \"cmd+shift+KeyS\" }\n";
    std::fs::write(dir.join("config.toml"), text).unwrap();
    let f = start_in(&dir);
    assert_eq!(
        f.core.hotkeys().unwrap(),
        [("shift+cmd+KeyS".to_owned(), SAFARI.to_owned())]
    );
    assert_eq!(
        f.core.hotkey_fired("shift+cmd+KeyS").unwrap(),
        Action::OpenApp("/Applications/Safari.app".into())
    );
    assert_eq!(f.file(), text);
}

// A command one platform's table lacks (Scroll Capture on Windows) keeps a hotkey and an alias
// synced from the other platform: the file still loads, and firing the hotkey finds nothing.
#[test]
fn a_hotkey_and_alias_on_a_command_this_table_lacks_still_load() {
    let dir = temp_dir("absent-command");
    std::fs::create_dir_all(&dir).unwrap();
    let text = "[commands]\nhotkeys = { \"commands:tool.scroll_stitcher\" = \"ctrl+alt+KeyS\" }\naliases = { \"commands:tool.scroll_stitcher\" = [\"longshot\"] }\n";
    std::fs::write(dir.join("config.toml"), text).unwrap();
    let f = start_in(&dir);
    assert_eq!(
        f.core.hotkeys().unwrap(),
        [(
            "ctrl+alt+KeyS".to_owned(),
            "commands:tool.scroll_stitcher".to_owned()
        )]
    );
    if cfg!(target_os = "windows") {
        assert_eq!(
            kind(f.core.hotkey_fired("ctrl+alt+KeyS")),
            Err(ErrorKind::NotFound)
        );
    }
    assert_eq!(f.file(), text);
}

#[test]
fn re_setting_a_non_canonical_combo_in_the_file_writes_nothing_and_sends_no_notice() {
    let dir = temp_dir("non-canonical-reset");
    std::fs::create_dir_all(&dir).unwrap();
    let text = "[commands]\nhotkeys = { \"apps:com.apple.Safari\" = \"cmd+shift+KeyS\" }\n";
    std::fs::write(dir.join("config.toml"), text).unwrap();
    let f = start_in(&dir);
    let _ = barrier(&f.core, &f.rx);
    f.core.hotkey_set(SAFARI, "cmd+shift+KeyS").unwrap();
    f.core.hotkey_set(SAFARI, "shift+cmd+KeyS").unwrap();
    assert_eq!(f.file(), text);
    let seen = barrier(&f.core, &f.rx);
    assert!(
        !seen.iter().any(|g| matches!(g, Got::Settings("commands"))),
        "{seen:?}"
    );
}

#[test]
fn typed_edits_keep_comments_and_order_and_edit_hand_written_tables_in_place() {
    let dir = temp_dir("typed-keep");
    std::fs::create_dir_all(&dir).unwrap();
    let text = "# mine\n[commands]\n# my launcher\nlauncher_hotkey = \"ctrl+alt+KeyL\" # keep\n\n[commands.aliases]\n# chat apps\n\"apps:com.tinyspeck.slackmacgap\" = [\"sl\"]\n";
    std::fs::write(dir.join("config.toml"), text).unwrap();
    let f = start_in(&dir);
    f.core.alias_add(SLACK, "chat").unwrap();
    f.core.alias_add(SAFARI, "web").unwrap();
    assert_eq!(
        f.file(),
        "# mine\n[commands]\n# my launcher\nlauncher_hotkey = \"ctrl+alt+KeyL\" # keep\n\n[commands.aliases]\n# chat apps\n\"apps:com.tinyspeck.slackmacgap\" = [\"sl\", \"chat\"]\n\"apps:com.apple.Safari\" = [\"web\"]\n"
    );
}

#[test]
fn typed_edits_on_a_broken_file_are_config_invalid_and_change_nothing() {
    let dir = temp_dir("typed-broken");
    std::fs::create_dir_all(&dir).unwrap();
    let text = "[commands\nbroken";
    std::fs::write(dir.join("config.toml"), text).unwrap();
    let f = start_in(&dir);
    assert_eq!(
        kind(f.core.alias_add(SLACK, "chat")),
        Err(ErrorKind::ConfigInvalid)
    );
    assert_eq!(
        kind(f.core.hotkey_set(SLACK, "F5")),
        Err(ErrorKind::ConfigInvalid)
    );
    assert_eq!(f.file(), text);
}

#[test]
fn first_run_placement_survives_uncommenting_the_launcher_line() {
    let f = start("first-run-placement");
    f.core.alias_add(SLACK, "chat").unwrap();
    f.core.hotkey_set(SAFARI, "cmd+shift+KeyS").unwrap();
    let text = f.file();
    let line = "# launcher_hotkey = \"alt+Space\"";
    assert!(text.contains(line), "{text}");
    let edited = text.replacen(line, "launcher_hotkey = \"ctrl+alt+KeyL\"", 1);
    let (snapshot, _) = parse(&edited, SCHEMAS).unwrap();
    assert_eq!(
        snapshot.get("commands.launcher_hotkey").unwrap(),
        "\"ctrl+alt+KeyL\""
    );
    let aliases = snapshot.section("commands").unwrap()["aliases"]
        .as_table()
        .unwrap()
        .clone();
    assert!(aliases.contains_key(SLACK), "{edited}");
    let hotkeys = snapshot.section("commands").unwrap()["hotkeys"]
        .as_table()
        .unwrap()
        .clone();
    assert_eq!(hotkeys[SAFARI].as_str(), Some("shift+cmd+KeyS"));
}

#[test]
fn each_typed_edit_posts_one_notice_and_the_watcher_none() {
    let f = start("typed-notices");
    let _ = barrier(&f.core, &f.rx);
    let reloads_before = f.core.watcher_reloads().unwrap();
    f.core.alias_add(SLACK, "chat").unwrap();
    f.core.hotkey_set(SAFARI, "F5").unwrap();
    wait_until("watcher reload after typed edits", || {
        f.core.watcher_reloads().unwrap() > reloads_before
    });
    let seen = barrier(&f.core, &f.rx);
    let notices = seen
        .iter()
        .filter(|g| matches!(g, Got::Settings("commands")))
        .count();
    assert_eq!(notices, 2, "{seen:?}");
}

#[test]
fn the_whole_map_can_be_set_through_setting_set_with_the_same_checks() {
    let f = start("set-map");
    f.core
        .setting_set("commands.hotkeys", "{ \"apps:com.apple.Safari\" = \"F5\" }")
        .unwrap();
    assert_eq!(
        f.core.hotkey_fired("F5").unwrap(),
        Action::OpenApp("/Applications/Safari.app".into())
    );
    assert_eq!(
        kind(
            f.core
                .setting_set("commands.hotkeys", "{ \"apps:a\" = \"alt+Space\" }")
        ),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(
        kind(f.core.setting_set(
            "commands.hotkeys",
            "{ \"apps:a\" = \"F5\", \"apps:b\" = \"F5\" }"
        )),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(
        f.core.setting_get("commands.launcher_hotkey").unwrap(),
        "\"alt+Space\""
    );
}

// --- quicklinks -----------------------------------------------------------------------------------

#[test]
fn keyword_hits_by_name_and_by_alias_keep_the_argument_as_typed() {
    let f = start("ql-keyword");
    let gh = f.core.quicklink_add("gh", GH).unwrap();
    let wiki = f
        .core
        .quicklink_add(
            "Search Wikipedia",
            "https://en.wikipedia.org/w/index.php?search={query}",
        )
        .unwrap();
    f.core
        .alias_add(&format!("quicklinks:{wiki}"), "wiki")
        .unwrap();
    let (n, rows) = f.search("gh Rust Lang");
    assert_eq!(rows[0].title, "gh");
    assert_eq!(rows[0].kind, RecordKind::Quicklink as u16);
    assert_eq!(rows[0].tier(), 5, "Exact by name");
    assert_eq!(rows[0].accessory, "Rust Lang");
    assert_eq!(
        f.core
            .activate(n.query_no, n.block_no, 0, Pick::Primary)
            .unwrap(),
        Action::OpenUrl("https://github.com/search?q=Rust%20Lang".into())
    );
    let (_, rows) = f.search("wiki İstanbul");
    assert_eq!(rows[0].title, "Search Wikipedia");
    assert_eq!(rows[0].tier(), 6, "Alias");
    assert_eq!(rows[0].accessory, "İstanbul");
    let _ = gh;
}

#[test]
fn a_keyword_skips_name_hits_and_needs_a_placeholder() {
    let f = start("ql-keyword-rules");
    f.core.quicklink_add("gh", GH).unwrap();
    f.core.quicklink_add("gh issues", GH).unwrap();
    let (_, rows) = f.search("gh issues");
    let quicklinks: Vec<&Row> = rows
        .iter()
        .filter(|r| r.kind == RecordKind::Quicklink as u16)
        .collect();
    assert_eq!(quicklinks.len(), 1, "{rows:?}");
    assert_eq!(quicklinks[0].title, "gh");
    let g = start("ql-no-placeholder");
    g.core
        .quicklink_add("home", "https://example.com/")
        .unwrap();
    let (_, rows) = g.search("home page");
    assert!(
        rows.iter().all(|r| r.accessory.is_empty()),
        "no keyword hit without {{query}}: {rows:?}"
    );
}

#[test]
fn an_activation_with_an_argument_teaches_frecency_only() {
    let f = start("ql-learn");
    let id = f.core.quicklink_add("gh", GH).unwrap();
    f.activate_title("gh rust", "gh");
    f.flush();
    assert_eq!(f.rows_on_disk("frecency"), [format!("quicklinks:{id}")]);
    assert_eq!(f.rows_on_disk("query_picks").len(), 0);
    f.activate_title("gh", "gh");
    f.flush();
    assert_eq!(f.rows_on_disk("query_picks"), [format!("quicklinks:{id}")]);
}

#[test]
fn a_busy_database_fails_the_add_and_changes_nothing() {
    let f = start("ql-busy");
    let stats = f.core.writer_stats().unwrap();
    stats.busy_timeout_ms.store(50, Ordering::SeqCst);
    let other = db_writer(&f.dir);
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(
        kind(f.core.quicklink_add("gh", GH)),
        Err(ErrorKind::DatabaseBusy)
    );
    assert_eq!(f.core.quicklinks().unwrap().len(), 0);
    other.execute_batch("ROLLBACK").unwrap();
    let count: i64 = db_reader(&f.dir)
        .query_row("SELECT count(*) FROM quicklink", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
    assert_eq!(
        f.core.quicklink_add("gh", GH).unwrap(),
        1,
        "the id was not used up"
    );
    let errors: Vec<Got> = barrier(&f.core, &f.rx)
        .into_iter()
        .filter(|g| matches!(g, Got::Error { .. }))
        .collect();
    assert!(
        errors.is_empty(),
        "a failed commit posts no notice: {errors:?}"
    );
}

#[test]
fn a_slow_commit_is_waited_for_and_everything_agrees() {
    let f = start("ql-slow");
    f.core
        .writer_stats()
        .unwrap()
        .delay_ms
        .store(3000, Ordering::SeqCst);
    let started = Instant::now();
    let id = f.core.quicklink_add("gh", GH).unwrap();
    assert!(started.elapsed() >= Duration::from_secs(3));
    assert_eq!(id, 1);
    assert_eq!(f.core.quicklinks().unwrap().len(), 1);
    let on_disk: i64 = db_reader(&f.dir)
        .query_row("SELECT id FROM quicklink", [], |r| r.get(0))
        .unwrap();
    assert_eq!(on_disk, id);
    f.core
        .writer_stats()
        .unwrap()
        .delay_ms
        .store(0, Ordering::SeqCst);
    assert_eq!(f.core.quicklink_add("wiki", GH).unwrap(), 2);
}

#[test]
fn quicklink_calls_after_shutdown_are_cancelled() {
    let f = start("ql-shutdown");
    f.core.shutdown();
    assert_eq!(
        kind(f.core.quicklink_add("gh", GH)),
        Err(ErrorKind::Cancelled)
    );
    assert_eq!(kind(f.core.quicklinks()), Err(ErrorKind::Cancelled));
    assert_eq!(
        kind(f.core.alias_add(SLACK, "x")),
        Err(ErrorKind::Cancelled)
    );
    assert_eq!(kind(f.core.hotkey_fired("F5")), Err(ErrorKind::Cancelled));
}

#[test]
fn ids_are_never_reused_across_a_restart() {
    let dir = temp_dir("ql-restart");
    {
        let f = start_in(&dir);
        assert_eq!(f.core.quicklink_add("a", GH).unwrap(), 1);
        assert_eq!(f.core.quicklink_add("b", GH).unwrap(), 2);
        f.core.quicklink_remove(2).unwrap();
    }
    let f = start_in(&dir);
    let names: Vec<String> = f
        .core
        .quicklinks()
        .unwrap()
        .into_iter()
        .map(|q| q.name)
        .collect();
    assert_eq!(names, ["a"]);
    assert_eq!(f.core.quicklink_add("c", GH).unwrap(), 3);
}

#[test]
fn a_moved_aside_database_never_hands_out_an_id_config_still_names() {
    let dir = temp_dir("ql-move-aside");
    {
        let f = start_in(&dir);
        assert_eq!(f.core.quicklink_add("old", "https://old.test/").unwrap(), 1);
        f.core.alias_add("quicklinks:1", "x").unwrap();
        f.core.hotkey_set("quicklinks:1", "F6").unwrap();
    }
    for name in ["flash.db-wal", "flash.db-shm"] {
        let _ = std::fs::remove_file(crate::db_dir(&dir).join(name));
    }
    std::fs::write(crate::db_dir(&dir).join("flash.db"), vec![7_u8; 4096]).unwrap();
    let f = start_in(&dir);
    assert!(
        crate::db_dir(&dir)
            .join("flash.db.corrupt-2026-11-25")
            .exists()
    );
    assert_eq!(f.core.quicklinks().unwrap().len(), 0);
    let id = f.core.quicklink_add("new", "https://new.test/").unwrap();
    assert_eq!(id, 2, "config.toml still names quicklinks:1");
    assert_eq!(
        kind(f.core.hotkey_fired("F6")),
        Err(ErrorKind::NotFound),
        "the old hotkey must not open the new quicklink"
    );
    assert!(!f.titles("x").contains(&"new".to_owned()));
}

#[test]
fn an_alias_set_before_its_quicklink_exists_is_never_retargeted() {
    let f = start("ql-alias-first");
    f.core.alias_add("quicklinks:3", "later").unwrap();
    assert_eq!(f.core.quicklink_add("a", GH).unwrap(), 4);
    assert_eq!(f.core.quicklink_add("b", GH).unwrap(), 5);
}

#[test]
fn registries_without_quicklinks_say_not_found() {
    let (events, _rx) = channel_sink();
    let core = Core::with_plugins(
        config(
            &temp_dir("ql-none"),
            Some(events),
            &Arc::new(CoreClock::fixed(T0)),
        ),
        Vec::new(),
    )
    .unwrap();
    assert_eq!(kind(core.quicklink_add("gh", GH)), Err(ErrorKind::NotFound));
}

// --- the contract ---------------------------------------------------------------------------------

#[test]
fn the_calculator_teaches_nothing() {
    let f = start("calc-learns");
    let before = f.core.ranking_snapshot().generation();
    let (n, rows) = f.search("5/2");
    assert_eq!(rows[0].kind, RecordKind::Calc as u16);
    assert_eq!(rows[0].title, "2.5");
    assert_eq!(
        f.core
            .activate(n.query_no, n.block_no, 0, Pick::Primary)
            .unwrap(),
        Action::CopyText("2.5".into())
    );
    assert_eq!(f.core.ranking_snapshot().generation(), before);
    assert_eq!(
        kind(f.core.alias_add("calculator:result", "calc")),
        Err(ErrorKind::InvalidArgument)
    );
}

#[test]
fn the_row_argument_reaches_activate_and_the_scratch_is_cleared_between_rows() {
    let mut b = KeySet::builder();
    b.push_item("echo one", &[]);
    b.push_item("echo two", &[]);
    let plugin = Echo::new(b.build());
    let (events, rx) = channel_sink();
    let core = Core::with_plugins(
        config(
            &temp_dir("echo"),
            Some(events),
            &Arc::new(CoreClock::fixed(T0)),
        ),
        vec![Arc::new(plugin) as Arc<dyn Plugin>],
    )
    .unwrap();
    let f = Fixture {
        core,
        rx,
        dir: temp_dir("echo-unused"),
    };
    let (n, rows) = f.search("echo");
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["first", "second"]);
    assert_eq!(
        f.core
            .activate(n.query_no, n.block_no, 1, Pick::Primary)
            .unwrap(),
        Action::CopyText("b|echo1".into())
    );
    let (newer, _) = f.search("echo t");
    assert_eq!(
        kind(f.core.activate(n.query_no, n.block_no, 0, Pick::Primary)),
        Err(ErrorKind::NotFound),
        "a stale query"
    );
    assert!(
        f.core
            .activate(newer.query_no, newer.block_no, 0, Pick::Primary)
            .is_ok()
    );
}

#[test]
fn the_default_config_uses_a_dot() {
    assert_eq!(
        CoreConfig::default().decimal_separator,
        DecimalSeparator::Dot
    );
}

// --- system commands ------------------------------------------------------------------------------

#[test]
fn system_commands_show_and_return_their_actions() {
    let f = start("system");
    // Checked before any pick: both are Prefix with equal scores, so the folded key decides.
    let titles = f.titles("sl");
    let slack = titles.iter().position(|t| t == "Slack").unwrap();
    let sleep = titles.iter().position(|t| t == "Sleep").unwrap();
    assert!(slack < sleep, "{titles:?}");
    // Each OS's own words; "Empty Trash" stays an alternative name on Windows.
    let windows = cfg!(target_os = "windows");
    for (query, title, system) in [
        ("lock", if windows { "Lock" } else { "Lock Screen" }, "lock"),
        ("sleep", "Sleep", "sleep"),
        (
            "empty trash",
            if windows {
                "Empty Recycle Bin"
            } else {
                "Empty Trash"
            },
            "empty_trash",
        ),
    ] {
        let (n, rows) = f.search(query);
        assert_eq!(rows[0].title, title);
        assert_eq!(rows[0].kind, RecordKind::Command as u16);
        assert_eq!(
            f.core
                .activate(n.query_no, n.block_no, 0, Pick::Primary)
                .unwrap(),
            Action::System(system.into())
        );
    }
}

// --- the writer -----------------------------------------------------------------------------------

#[test]
fn a_commit_after_queued_writes_commits_both() {
    let f = start("commit-after-batch");
    f.core.test_write(flash_store::WriteOp::Frecency {
        item_key: SAFARI.into(),
        stamp: 1.0,
    });
    f.core.quicklink_add("gh", GH).unwrap();
    assert_eq!(f.rows_on_disk("frecency"), [SAFARI]);
    let count: i64 = db_reader(&f.dir)
        .query_row("SELECT count(*) FROM quicklink", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn a_commit_past_the_stop_cap_is_shutting_down() {
    let f = start("commit-past-cap");
    let stats = f.core.writer_stats().unwrap();
    // The batch sleeps well past the 2 s cap (counted from shutdown, ~0.3 s in), so neither
    // queued commit can run inside it, even on a slow machine.
    stats.delay_ms.store(3500, Ordering::SeqCst);
    f.core.test_write(flash_store::WriteOp::Frecency {
        item_key: SAFARI.into(),
        stamp: 1.0,
    });
    wait_until("initial batch commit to finish", || {
        stats.commits.load(Ordering::SeqCst) > 0
    });
    // Sent from this thread, so it is surely queued before shutdown, and its receiver tells an
    // answered ShuttingDown from a sender dropped without one.
    let raw = f
        .core
        .test_writer()
        .unwrap()
        .send_commit(vec![flash_store::WriteOp::Frecency {
            item_key: SLACK.into(),
            stamp: 1.0,
        }])
        .unwrap();
    let sends_before = stats.commit_sends.load(Ordering::SeqCst);
    let core = Arc::new(f.core);
    let adder = {
        let core = Arc::clone(&core);
        // Queued behind the sleeping batch, so it is still waiting when the stop cap runs out.
        std::thread::spawn(move || core.quicklink_add("gh", GH).map_err(|e| e.kind()))
    };
    wait_until("quicklink commit queued behind sleeping batch", || {
        stats.commit_sends.load(Ordering::SeqCst) > sends_before
    });
    core.shutdown();
    let answer = adder.join().unwrap();
    assert_eq!(answer, Err(ErrorKind::Cancelled));
    assert!(
        matches!(raw.recv(), Ok(Err(Error::ShuttingDown))),
        "the writer answers a commit past the cap, it does not just drop it"
    );
    // The Frecency batch was written before the sleep; both commits' ops were dropped. A
    // `quicklink_add` refused before reaching the writer would leave this at 1.
    assert_eq!(stats.dropped.load(Ordering::SeqCst), 2);
}

// --- A typed edit drops the written key's commented default line -------

#[test]
fn a_typed_edit_drops_the_commented_default_line_of_its_key() {
    let f = start("typed-edit-drops-default");
    let first = f.file();
    assert!(first.contains("\n# aliases = {}\n"), "{first}");
    assert!(first.contains("\n# hotkeys = {}\n"), "{first}");
    f.core.alias_add(SLACK, "chat").unwrap();
    let text = f.file();
    assert!(!text.contains("# aliases = {}"), "{text}");
    assert_eq!(text.matches("aliases =").count(), 1, "{text}");
    // The doc line above it stays, and other keys keep theirs.
    assert!(
        text.contains("# Short names that put one item first, as item key = [names].\n"),
        "{text}"
    );
    assert!(text.contains("\n# hotkeys = {}\n"), "{text}");
    f.core.hotkey_set(SAFARI, "cmd+shift+KeyS").unwrap();
    let text = f.file();
    assert!(!text.contains("# hotkeys = {}"), "{text}");
    assert_eq!(text.matches("hotkeys =").count(), 1, "{text}");
    assert!(
        text.contains("# Shortcuts that run one item each, as item key = shortcut.\n"),
        "{text}"
    );
    f.core.setting_set("core.developer_mode", "true").unwrap();
    let text = f.file();
    assert!(!text.contains("# developer_mode = false"), "{text}");
    assert!(text.contains("\n# learning = true\n"), "{text}");
    // Uncommenting what is left gives no duplicate key.
    let edited = text.replacen("# launcher_hotkey = ", "launcher_hotkey = ", 1);
    assert!(parse(&edited, SCHEMAS).is_ok(), "{edited}");
}

#[test]
fn a_comment_the_user_changed_is_never_touched() {
    let dir = temp_dir("typed-edit-user-comment");
    std::fs::create_dir_all(&dir).unwrap();
    let user = "[commands]\n# Short names.\n# aliases = { x }\n";
    std::fs::write(dir.join("config.toml"), user).unwrap();
    let f = start_in(&dir);
    f.core.alias_add(SLACK, "chat").unwrap();
    let text = f.file();
    assert!(text.contains("# aliases = { x }\n"), "{text}");
    assert!(text.contains("# Short names.\n"), "{text}");
}
