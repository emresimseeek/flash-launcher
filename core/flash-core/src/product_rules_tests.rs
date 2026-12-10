//! Long queries, repeated ids, learned history, the database folder, the calculator separator and
//! shortcut cleanup, through a real core.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use crate::abi::Pick;
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, db_dir};
use crate::error::ErrorKind;
use crate::plugins::calculator::DecimalSeparator;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::query::{pick, search};
use crate::test_support::records::{app, db_reader};
use crate::test_support::start::{T0, config, temp_dir};
use crate::test_support::wait::{barrier, wait_for};

fn core_in(dir: &Path) -> (Core, Receiver<Got>) {
    let (sink, rx) = channel_sink();
    let core = Core::new(config(dir, Some(sink), &Arc::new(CoreClock::fixed(T0)))).unwrap();
    core.apps_sync(&[
        app("com.apple.Safari", "Safari"),
        app("com.tinyspeck.slackmacgap", "Slack"),
        app("com.apple.Notes", "Notes"),
    ])
    .unwrap();
    (core, rx)
}

fn rows_on_disk(dir: &Path, table: &str) -> i64 {
    db_reader(dir)
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

/// The first-run top for "s" and the first row that differs from it (never hard-coded, so a corpus change cannot break it).
fn top_and_other(core: &Core, rx: &Receiver<Got>) -> (String, String) {
    let titles = search(core, rx, "s").1;
    let top = titles[0].clone();
    let other = titles.iter().find(|t| **t != top).unwrap().clone();
    (top, other)
}

fn first(core: &Core, rx: &Receiver<Got>, text: &str) -> String {
    search(core, rx, text)
        .1
        .into_iter()
        .next()
        .unwrap_or_default()
}

// --- Clear learned history, the learning switch ----------------------------------------------

#[test]
fn clearing_learned_history_returns_to_the_first_run_order() {
    let dir = temp_dir("clear-history");
    let (core, rx) = core_in(&dir);
    let (top, other) = top_and_other(&core, &rx);
    for _ in 0..3 {
        pick(&core, &rx, "s", &other, Pick::Primary);
    }
    assert_eq!(first(&core, &rx, "s"), other);
    core.clear_learned().unwrap();
    assert_eq!(first(&core, &rx, "s"), top);
    core.flush(Duration::from_secs(5)).unwrap();
    assert_eq!(rows_on_disk(&dir, "frecency"), 0);
    assert_eq!(rows_on_disk(&dir, "query_picks"), 0);
    drop(core);
    let (core, rx) = core_in(&dir);
    assert_eq!(
        first(&core, &rx, "s"),
        top,
        "cleared for good after a restart"
    );
}

#[test]
fn a_pick_still_queued_in_the_writer_is_cleared_too() {
    let dir = temp_dir("clear-history-queued");
    let (core, rx) = core_in(&dir);
    let (_, other) = top_and_other(&core, &rx);
    let stats = core.writer_stats().unwrap();
    // Holds the writer before its commit, so the pick below is still in its batch.
    stats.delay_ms.store(300, Ordering::SeqCst);
    pick(&core, &rx, "s", &other, Pick::Primary);
    core.clear_learned().unwrap();
    stats.delay_ms.store(0, Ordering::SeqCst);
    core.flush(Duration::from_secs(5)).unwrap();
    assert_eq!(rows_on_disk(&dir, "frecency"), 0);
    assert_eq!(rows_on_disk(&dir, "query_picks"), 0);
    assert_eq!(core.ranking_snapshot().picks_for("s").len(), 0);
}

#[test]
fn a_busy_database_fails_the_clear_and_ram_keeps_its_ranking() {
    let dir = temp_dir("clear-history-busy");
    let (core, rx) = core_in(&dir);
    let (_, other) = top_and_other(&core, &rx);
    for _ in 0..3 {
        pick(&core, &rx, "s", &other, Pick::Primary);
    }
    core.flush(Duration::from_secs(5)).unwrap();
    let stats = core.writer_stats().unwrap();
    stats.busy_timeout_ms.store(50, Ordering::SeqCst);
    let holder = flash_store::rusqlite::Connection::open(db_dir(&dir).join("flash.db")).unwrap();
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();
    let before = core.ranking_snapshot().generation();
    let err = core.clear_learned().unwrap_err();
    assert_eq!(err.kind(), ErrorKind::DatabaseBusy, "{err:?}");
    assert_eq!(core.ranking_snapshot().generation(), before);
    assert_eq!(first(&core, &rx, "s"), other);
    holder.execute_batch("ROLLBACK").unwrap();
}

#[test]
fn learning_off_records_nothing_and_back_on_learns_again() {
    let dir = temp_dir("clear-history-learning");
    let (core, rx) = core_in(&dir);
    let (top, other) = top_and_other(&core, &rx);
    core.setting_set("core.learning", "false").unwrap();
    let generation = core.ranking_snapshot().generation();
    for _ in 0..3 {
        pick(&core, &rx, "s", &other, Pick::Primary);
    }
    core.hotkey_set("apps:com.apple.Notes", "F7").unwrap();
    assert_ne!(core.hotkey_fired("F7").unwrap(), Action::None);
    assert_eq!(core.ranking_snapshot().generation(), generation);
    core.flush(Duration::from_secs(5)).unwrap();
    assert_eq!(rows_on_disk(&dir, "frecency"), 0);
    assert_eq!(rows_on_disk(&dir, "query_picks"), 0);
    assert_eq!(first(&core, &rx, "s"), top);
    core.setting_set("core.learning", "true").unwrap();
    for _ in 0..3 {
        pick(&core, &rx, "s", &other, Pick::Primary);
    }
    assert_eq!(first(&core, &rx, "s"), other);
}

// `[core]` is read by its own path in `settings::read`, so the hand-edit route needs its own
// proof beside the `setting_set` one above.
#[test]
fn a_hand_edit_of_learning_applies_live() {
    let dir = temp_dir("clear-history-learning-hand-edit");
    let (core, rx) = core_in(&dir);
    let (top, other) = top_and_other(&core, &rx);
    std::fs::write(dir.join("config.toml"), "[core]\nlearning = false\n").unwrap();
    wait_for(&rx, |g| matches!(g, Got::Settings("core")));
    let generation = core.ranking_snapshot().generation();
    for _ in 0..3 {
        pick(&core, &rx, "s", &other, Pick::Primary);
    }
    assert_eq!(core.ranking_snapshot().generation(), generation);
    assert_eq!(first(&core, &rx, "s"), top);
    std::fs::write(dir.join("config.toml"), "[core]\nlearning = true\n").unwrap();
    wait_for(&rx, |g| matches!(g, Got::Settings("core")));
    for _ in 0..3 {
        pick(&core, &rx, "s", &other, Pick::Primary);
    }
    assert_eq!(first(&core, &rx, "s"), other);
}

#[test]
fn clearing_after_shutdown_started_is_cancelled() {
    let (core, _rx) = core_in(&temp_dir("clear-history-after-shutdown"));
    core.shutdown();
    assert_eq!(
        core.clear_learned().map_err(|e| e.kind()),
        Err(ErrorKind::Cancelled)
    );
}

// --- The database lives in db/ ----------------------------------------------------------------

#[test]
fn a_fresh_core_keeps_its_database_in_db() {
    let dir = temp_dir("db-folder-fresh");
    let (core, _rx) = core_in(&dir);
    assert!(db_dir(&dir).join("flash.db").exists());
    assert!(!dir.join("flash.db").exists());
    drop(core);
}

#[test]
fn a_root_database_left_by_hand_is_ignored_and_untouched() {
    let dir = temp_dir("db-folder-root-left");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("flash.db"), b"an old file").unwrap();
    let (core, rx) = core_in(&dir);
    pick(&core, &rx, "slack", "Slack", Pick::Primary);
    core.flush(Duration::from_secs(5)).unwrap();
    drop(core);
    assert_eq!(std::fs::read(dir.join("flash.db")).unwrap(), b"an old file");
    assert!(!dir.join("flash.db-wal").exists());
}

fn edit_core_section(dir: &Path, developer_mode: bool) {
    // Written in place, not renamed over: a temp file next to config.toml would be an event path
    // of its own and blur what the counter measures.
    std::fs::write(
        dir.join("config.toml"),
        format!("[core]\ndeveloper_mode = {developer_mode}\n"),
    )
    .unwrap();
}

// Two halves, because they bite on different backends. The root listing fails before the move on
// every OS. The counter equality fails only where the backend reports writes to files SQLite keeps
// open: on macOS 27 FSEvents reported none even with the store at the root, so there the
// listing is the guard and the counter half is a guard for the other backends. The probe at the
// end shows the counter is live here, so its equality is not read off a dead counter.
#[test]
fn database_commits_never_wake_the_config_watcher() {
    let dir = temp_dir("db-folder-wake");
    let (core, rx) = core_in(&dir);
    edit_core_section(&dir, true);
    wait_for(&rx, |g| matches!(g, Got::Settings("core")));
    let c0 = core.watcher_other_paths().unwrap();
    for _ in 0..30 {
        pick(&core, &rx, "s", "Safari", Pick::Primary);
        core.flush(Duration::from_secs(5)).unwrap();
    }
    edit_core_section(&dir, false);
    wait_for(&rx, |g| matches!(g, Got::Settings("core")));
    let c1 = core.watcher_other_paths().unwrap();
    assert_eq!(c1, c0, "database writes reached the watcher thread");

    // DEVELOPMENT.md: nothing that writes often may live at the root the watcher watches.
    let allowed = ["config.toml", "db", "images", "rich", "logs"];
    for entry in std::fs::read_dir(&dir).unwrap() {
        let name = entry.unwrap().file_name();
        assert!(
            allowed.iter().any(|a| name == *a),
            "{name:?} lives at the watched root"
        );
    }

    std::fs::write(dir.join("probe"), b"a root write").unwrap();
    crate::test_support::wait::wait_until("root write to reach watcher counter", || {
        core.watcher_other_paths().unwrap() != c1
    });
}

// --- The calculator's decimal separator --------------------------------------------------------

#[test]
fn the_separator_setting_overrides_the_system_one() {
    let dir = temp_dir("decimal-dot-system");
    let (core, rx) = core_in(&dir);
    assert_eq!(first(&core, &rx, "3.5*2"), "7");
    core.setting_set("calculator.decimal_separator", "\",\"")
        .unwrap();
    assert_eq!(first(&core, &rx, "3,5*2"), "7");
    assert_ne!(first(&core, &rx, "3.5*2"), "7");
    core.setting_set("calculator.decimal_separator", "\"auto\"")
        .unwrap();
    assert_eq!(first(&core, &rx, "3.5*2"), "7");
    assert_eq!(
        core.setting_set("calculator.decimal_separator", "\";\"")
            .map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(
        core.setting_get("calculator.decimal_separator").unwrap(),
        "\"auto\""
    );
}

#[test]
fn a_comma_system_with_a_dot_setting_reads_dots() {
    let dir = temp_dir("decimal-comma-system");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("config.toml"),
        "[calculator]\ndecimal_separator = \".\"\n",
    )
    .unwrap();
    let (sink, rx) = channel_sink();
    let mut cfg = config(&dir, Some(sink), &Arc::new(CoreClock::fixed(T0)));
    cfg.decimal_separator = DecimalSeparator::Comma;
    let core = Core::new(cfg).unwrap();
    assert_eq!(first(&core, &rx, "3.5*2"), "7");
}

#[test]
fn a_hand_edit_applies_live_and_a_bad_value_keeps_the_last_good_one() {
    let dir = temp_dir("decimal-hand-edit");
    let (core, rx) = core_in(&dir);
    std::fs::write(
        dir.join("config.toml"),
        "[calculator]\ndecimal_separator = \",\"\n",
    )
    .unwrap();
    wait_for(&rx, |g| matches!(g, Got::Settings("calculator")));
    assert_eq!(first(&core, &rx, "3,5*2"), "7");
    std::fs::write(
        dir.join("config.toml"),
        "[calculator]\ndecimal_separator = \"x\"\n",
    )
    .unwrap();
    match wait_for(&rx, |g| matches!(g, Got::Error { .. })) {
        Got::Error { kind, message, .. } => {
            assert_eq!(kind, ErrorKind::ConfigInvalid);
            assert!(message.contains("line 2"), "{message}");
        }
        _ => unreachable!(),
    }
    assert_eq!(
        core.setting_get("calculator.decimal_separator").unwrap(),
        "\",\""
    );
    assert_eq!(first(&core, &rx, "3,5*2"), "7");
}

// --- Removing a quicklink cleans its shortcuts; the dangling count ---------------------

fn settings_notices(core: &Core, rx: &Receiver<Got>) -> usize {
    barrier(core, rx)
        .iter()
        .filter(|g| matches!(g, Got::Settings("commands")))
        .count()
}

#[test]
fn removing_a_quicklink_removes_its_alias_and_hotkey() {
    let dir = temp_dir("quicklink-remove");
    let (core, rx) = core_in(&dir);
    assert_eq!(
        core.quicklink_add("gh", "https://github.com/search?q={query}")
            .unwrap(),
        1
    );
    core.alias_add("quicklinks:1", "gh").unwrap();
    core.hotkey_set("quicklinks:1", "cmd+shift+KeyG").unwrap();
    core.alias_add("apps:com.apple.Safari", "web").unwrap();
    core.hotkey_set("apps:com.apple.Safari", "F8").unwrap();
    let _ = settings_notices(&core, &rx);
    core.quicklink_remove(1).unwrap();
    assert_eq!(settings_notices(&core, &rx), 1);
    assert!(
        core.aliases()
            .unwrap()
            .iter()
            .all(|(_, k)| k != "quicklinks:1")
    );
    assert!(
        core.hotkeys()
            .unwrap()
            .iter()
            .all(|(_, k)| k != "quicklinks:1")
    );
    let text = std::fs::read_to_string(dir.join("config.toml")).unwrap();
    assert!(!text.contains("quicklinks:1"), "{text}");
    // Another item's entries stay.
    assert!(text.contains("apps:com.apple.Safari"), "{text}");
    assert_eq!(core.aliases().unwrap().len(), 1);
    assert_eq!(core.hotkeys().unwrap().len(), 1);
    // Ids are never reused.
    assert_eq!(
        core.quicklink_add("go", "https://go.dev/search?q={query}")
            .unwrap(),
        2
    );
}

#[test]
fn a_header_table_form_is_cleaned_too() {
    let dir = temp_dir("quicklink-remove-header");
    let (core, rx) = core_in(&dir);
    assert_eq!(
        core.quicklink_add("gh", "https://github.com/search?q={query}")
            .unwrap(),
        1
    );
    std::fs::write(
        dir.join("config.toml"),
        "[commands]\n\n[commands.hotkeys]\n\"quicklinks:1\" = \"F9\"\n\"apps:com.apple.Notes\" = \"F10\"\n",
    )
    .unwrap();
    wait_for(&rx, |g| matches!(g, Got::Settings("commands")));
    core.quicklink_remove(1).unwrap();
    let text = std::fs::read_to_string(dir.join("config.toml")).unwrap();
    assert!(!text.contains("quicklinks:1"), "{text}");
    assert!(
        text.contains("[commands.hotkeys]\n\"apps:com.apple.Notes\" = \"F10\""),
        "{text}"
    );
}

#[test]
fn a_broken_file_keeps_the_removal_and_reports_the_config_error() {
    let dir = temp_dir("quicklink-remove-broken");
    let (core, rx) = core_in(&dir);
    assert_eq!(
        core.quicklink_add("gh", "https://github.com/search?q={query}")
            .unwrap(),
        1
    );
    core.alias_add("quicklinks:1", "gh").unwrap();
    let broken = "[commands\naliases = \n";
    std::fs::write(dir.join("config.toml"), broken).unwrap();
    // The watcher reports the broken hand edit first; the next error is the removal's.
    wait_for(&rx, |g| matches!(g, Got::Error { .. }));
    core.quicklink_remove(1).unwrap();
    assert_eq!(core.quicklinks().unwrap().len(), 0);
    assert_eq!(
        std::fs::read_to_string(dir.join("config.toml")).unwrap(),
        broken
    );
    match wait_for(&rx, |g| matches!(g, Got::Error { .. })) {
        Got::Error { kind, .. } => assert_eq!(kind, ErrorKind::ConfigInvalid),
        _ => unreachable!(),
    }
}

#[test]
fn dangling_shortcuts_are_counted_when_asked() {
    let dir = temp_dir("dead-alias-count");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("config.toml"),
        "[commands]\n\
         aliases = { \"apps:com.example.missing\" = [\"miss\", \"mi2\"], \"nope:x\" = [\"np\"], \"calculator:result\" = [\"calc\"] }\n\
         hotkeys = { \"apps:com.example.missing\" = \"cmd+KeyM\", \"commands:system.lock\" = \"cmd+KeyL\" }\n",
    )
    .unwrap();
    let (core, _rx) = core_in(&dir);
    let counts = core.dangling_shortcuts().unwrap();
    // miss, mi2, the unknown plugin and the calculator (which does not learn); one hotkey.
    assert_eq!((counts.aliases, counts.hotkeys), (4, 1));
    let mut apps = vec![
        app("com.apple.Safari", "Safari"),
        app("com.example.missing", "Missing"),
    ];
    core.apps_sync(&apps).unwrap();
    let counts = core.dangling_shortcuts().unwrap();
    assert_eq!((counts.aliases, counts.hotkeys), (2, 0));
    apps.pop();
    core.apps_sync(&apps).unwrap();
    assert_eq!(core.dangling_shortcuts().unwrap().hotkeys, 1);
    core.shutdown();
    assert_eq!(
        core.dangling_shortcuts().map_err(|e| e.kind()),
        Err(ErrorKind::Cancelled)
    );
}

#[test]
fn a_leftover_of_a_removed_quicklink_counts_as_dangling() {
    let dir = temp_dir("dead-alias-leftover");
    let (core, rx) = core_in(&dir);
    assert_eq!(
        core.quicklink_add("gh", "https://github.com/search?q={query}")
            .unwrap(),
        1
    );
    core.alias_add("quicklinks:1", "gh").unwrap();
    assert_eq!(core.dangling_shortcuts().unwrap().aliases, 0);
    std::fs::write(dir.join("config.toml"), "[commands\n").unwrap();
    wait_for(&rx, |g| matches!(g, Got::Error { .. }));
    // The broken file keeps the last good settings, so the alias outlives the removal.
    core.quicklink_remove(1).unwrap();
    assert_eq!(core.dangling_shortcuts().unwrap().aliases, 1);
}
