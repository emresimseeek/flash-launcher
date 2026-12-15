//! The empty window inside the core: the `[ui]` and `[home]` sections, the home builder, pins and
//! hidden suggestions, and how a home block and search blocks supersede each other.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::abi::{Pick, RecordKind, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig};
use crate::error::ErrorKind;
use crate::home::{self, HomeInput, HomeRequest, HomeSections};
use crate::plugin::{Plugin, PluginEvent};
use crate::plugins::apps::AppsPlugin;
use crate::plugins::commands::CommandsPlugin;
use crate::ranking::Ranking;
use crate::results::BlockBuilder;
use crate::search::{LastBlock, SearchRequest};
use crate::settings::{CORE_SCHEMA, HOME_SCHEMA, Schema, UI_SCHEMA, parse};
use crate::test_support::block::read_block;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::fakes::HomeGate as Gate;
use crate::test_support::query::search;
use crate::test_support::records::{app, kind};
use crate::test_support::start::{T0, config as core_config, temp_dir_in};
use crate::test_support::wait::{barrier, notice_barrier, wait_for, wait_until};

const SAFARI: &str = "apps:com.apple.Safari";
const SLACK: &str = "apps:com.tinyspeck.slackmacgap";
const NOTES: &str = "apps:com.apple.Notes";
const MAIL: &str = "apps:com.apple.Mail";
const TERMINAL: &str = "apps:com.apple.Terminal";
const LOCK: &str = "commands:system.lock";
const SETTINGS: &str = "commands:flash.settings";
const WHATS_NEW: &str = "commands:flash.whats_new";

fn temp_dir(name: &str) -> PathBuf {
    temp_dir_in("flash-core-home", name)
}

struct F {
    core: Core,
    rx: Receiver<Got>,
    dir: PathBuf,
}

fn config(dir: &Path, sink: crate::core::EventSink) -> CoreConfig {
    core_config(dir, Some(sink), &Arc::new(CoreClock::fixed(T0)))
}

fn start_in(dir: &Path) -> F {
    let (sink, rx) = channel_sink();
    let core = Core::new(config(dir, sink)).unwrap();
    core.apps_sync(&[
        app("com.apple.Safari", "Safari"),
        app("com.tinyspeck.slackmacgap", "Slack"),
        app("com.apple.Notes", "Notes"),
        app("com.apple.Mail", "Mail"),
        app("com.apple.Terminal", "Terminal"),
    ])
    .unwrap();
    F {
        core,
        rx,
        dir: dir.to_owned(),
    }
}

fn start(name: &str) -> F {
    start_in(&temp_dir(name))
}

/// One decoded home block.
#[derive(Debug)]
struct Home {
    query_no: u64,
    block_no: u64,
    titles: Vec<String>,
    kinds: Vec<u16>,
    sections: HomeSections,
}

fn decode(raw: &[u8], sections: HomeSections) -> Home {
    let block = read_block(raw);
    let titles = block.titles();
    let kinds = block.rows.iter().map(|r| r.kind).collect();
    Home {
        query_no: block.query_no,
        block_no: block.block_no,
        titles,
        kinds,
        sections,
    }
}

fn home_of(core: &Core, suggestion_limit: u32, whats_new: bool) -> Home {
    let (block, sections) = core
        .home(&HomeRequest {
            suggestion_limit,
            whats_new,
            fill_rows: 0,
            ..HomeRequest::default()
        })
        .unwrap();
    decode(&block, sections)
}

impl F {
    fn home(&self) -> Home {
        home_of(&self.core, 0, false)
    }

    fn keys(&self, h: &Home) -> Vec<String> {
        (0..h.titles.len())
            .map(|row| {
                self.core
                    .row_item_key(h.query_no, h.block_no, u32::try_from(row).unwrap())
                    .unwrap()
            })
            .collect()
    }

    fn file(&self) -> String {
        std::fs::read_to_string(self.dir.join("config.toml")).unwrap()
    }

    fn uses(&self, key: &str, n: usize) {
        for _ in 0..n {
            self.core.test_use(key);
        }
    }
}

fn sections(flash_rows: u32, pinned: u32, suggested: u32) -> HomeSections {
    HomeSections {
        flash_rows,
        pinned,
        suggested,
        ..HomeSections::default()
    }
}

// --- settings ------------------------------------------------------------------------------------

#[test]
fn ui_and_home_sections_have_descriptors() {
    let text = "[ui]\nappearance = \"dark\"\nwindow_mode = \"compact\"\nsuggestions = false\nsuggestion_count = 3\n\n[home]\npins = [\"apps:com.apple.Safari\"]\nhidden = [\"commands:system.sleep\"]\n";
    let (snapshot, warnings) = parse(text, &[&CORE_SCHEMA, &UI_SCHEMA, &HOME_SCHEMA]).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(snapshot.get("ui.appearance").as_deref(), Some("\"dark\""));
    assert_eq!(snapshot.get("ui.suggestion_count").as_deref(), Some("3"));
    assert_eq!(
        snapshot.get("home.pins").as_deref(),
        Some("[\"apps:com.apple.Safari\"]")
    );
    let f = start("descriptors");
    assert_eq!(
        f.core.setting_get("ui.window_mode").unwrap(),
        "\"expanded\""
    );
    assert_eq!(f.core.setting_get("ui.suggestions").unwrap(), "true");
    assert_eq!(f.core.setting_get("ui.suggestion_count").unwrap(), "6");
    assert_eq!(f.core.setting_get("home.hidden").unwrap(), "[]");
}

#[test]
fn ui_values_are_checked() {
    let f = start("ui-checks");
    for (key, value) in [
        ("ui.appearance", "\"blue\""),
        ("ui.window_mode", "\"tiny\""),
        ("ui.suggestion_count", "0"),
        ("ui.suggestion_count", "13"),
        ("ui.suggestions", "\"yes\""),
        ("ui.theme", "\"solarized\""),
        ("ui.accent", "\"teal\""),
        ("ui.window_size", "\"huge\""),
    ] {
        assert_eq!(
            kind(f.core.setting_set(key, value)),
            Err(ErrorKind::InvalidArgument),
            "{key} = {value}"
        );
    }
    f.core.setting_set("ui.appearance", "\"light\"").unwrap();
    f.core.setting_set("ui.suggestion_count", "12").unwrap();
    for (key, value) in [
        ("ui.theme", "\"system\""),
        ("ui.theme", "\"flash_classic\""),
        ("ui.theme", "\"midnight\""),
        ("ui.theme", "\"sunset\""),
        ("ui.theme", "\"light\""),
        ("ui.theme", "\"nord\""),
        ("ui.theme", "\"warm_paper\""),
        ("ui.theme", "\"high_contrast\""),
        ("ui.accent", "\"blue\""),
        ("ui.accent", "\"graphite\""),
        ("ui.accent", "\"windows\""),
        ("ui.accent", "\"ember\""),
        ("ui.window_size", "\"compact\""),
        ("ui.window_size", "\"large\""),
    ] {
        f.core.setting_set(key, value).unwrap();
        assert_eq!(f.core.setting_get(key).unwrap(), value);
    }
    let schemas: &[&Schema] = &[&UI_SCHEMA];
    let err = parse("[ui]\nwindow_mode = \"wide\"\n", schemas).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::ConfigInvalid);
}

#[test]
fn home_lists_are_checked() {
    let schemas: &[&Schema] = &[&HOME_SCHEMA];
    let pins = |n: usize| {
        let keys: Vec<String> = (0..n).map(|i| format!("\"apps:a{i}\"")).collect();
        format!("[home]\npins = [{}]\n", keys.join(", "))
    };
    let hidden = |n: usize| {
        let keys: Vec<String> = (0..n).map(|i| format!("\"apps:a{i}\"")).collect();
        format!("[home]\nhidden = [{}]\n", keys.join(", "))
    };
    assert!(parse(&pins(20), schemas).is_ok());
    assert!(parse(&hidden(500), schemas).is_ok());
    for text in [
        "[home]\npins = [\"no-colon\"]\n".to_owned(),
        "[home]\npins = [\"apps:a\", \"apps:a\"]\n".to_owned(),
        "[home]\nhidden = [\"Apps:a\"]\n".to_owned(),
        pins(21),
        hidden(501),
    ] {
        let err = parse(&text, schemas).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::ConfigInvalid, "{text}");
    }
}

#[test]
fn disallowed_plugin_pin_in_file_is_skipped_not_refused() {
    let dir = temp_dir("disallowed-in-file");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("config.toml"),
        "[home]\npins = [\"files:/Users/me/a.txt\", \"apps:com.apple.Safari\"]\n",
    )
    .unwrap();
    let f = start_in(&dir);
    let h = f.home();
    assert_eq!(h.titles, ["Safari"]);
    assert_eq!(h.sections, sections(0, 1, 0));
    assert_eq!(f.core.pins().unwrap().len(), 2, "the file keeps it");
}

// --- the builder ---------------------------------------------------------------------------------

#[test]
fn home_orders_flash_rows_pins_suggestions() {
    let f = start("order");
    f.core.pin_set(NOTES, u32::MAX).unwrap();
    f.core.pin_set(LOCK, u32::MAX).unwrap();
    f.uses(SLACK, 3);
    f.uses(MAIL, 2);
    let h = home_of(&f.core, 0, true);
    assert_eq!(
        f.keys(&h),
        [WHATS_NEW, NOTES, LOCK, SLACK, MAIL],
        "{:?}",
        h.titles
    );
    assert_eq!(h.sections, sections(1, 2, 2));
    assert_eq!(h.kinds[1], RecordKind::App as u16);
    assert_eq!(h.kinds[2], RecordKind::Command as u16);
}

#[test]
fn sections_count_each_part() {
    let f = start("sections");
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    f.uses(SLACK, 1);
    f.uses(MAIL, 1);
    f.uses(NOTES, 1);
    assert_eq!(f.home().sections, sections(0, 1, 3));
    assert_eq!(home_of(&f.core, 2, false).sections, sections(0, 1, 2));
    assert_eq!(home_of(&f.core, 2, true).sections, sections(1, 1, 2));
}

#[test]
fn pinned_and_hidden_never_suggested() {
    let f = start("pinned-hidden");
    f.uses(SAFARI, 4);
    f.uses(SLACK, 3);
    f.uses(MAIL, 2);
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    f.core.suggestion_hide(SLACK).unwrap();
    let h = f.home();
    assert_eq!(f.keys(&h), [SAFARI, MAIL]);
    assert_eq!(h.sections, sections(0, 1, 1));
}

#[test]
fn only_apps_and_commands_are_suggested() {
    let f = start("only-apps-commands");
    let id = f
        .core
        .quicklink_add("Docs", "https://docs.example.com")
        .unwrap();
    for key in [
        format!("quicklinks:{id}"),
        "files:/Users/me/report.pdf".to_owned(),
        "clipboard:0123".to_owned(),
        "snippets:1".to_owned(),
        "calculator:result".to_owned(),
    ] {
        f.uses(&key, 9);
    }
    f.uses(MAIL, 1);
    f.uses("commands:system.sleep", 1);
    let h = f.home();
    let mut keys = f.keys(&h);
    keys.sort();
    assert_eq!(keys, ["apps:com.apple.Mail", "commands:system.sleep"]);
    // A quicklink may still be pinned.
    f.core.pin_set(&format!("quicklinks:{id}"), 0).unwrap();
    assert_eq!(f.home().titles[0], "Docs");
}

#[test]
fn destructive_commands_are_never_suggested() {
    let f = start("destructive");
    for id in [
        "system.restart",
        "system.shut_down",
        "system.log_out",
        "system.empty_trash",
        "system.eject_all",
        "flash.quit",
    ] {
        f.uses(&format!("commands:{id}"), 9);
    }
    f.uses(LOCK, 1);
    let h = f.home();
    assert_eq!(f.keys(&h), [LOCK]);
    f.core.pin_set("commands:system.restart", u32::MAX).unwrap();
    let h = f.home();
    assert_eq!(f.keys(&h), ["commands:system.restart", LOCK]);
}

#[test]
fn whats_new_never_suggested() {
    let f = start("whats-new-not-suggested");
    f.uses(WHATS_NEW, 9);
    f.uses(MAIL, 1);
    let h = f.home();
    assert_eq!(f.keys(&h), [MAIL]);
}

#[test]
fn limit_zero_uses_ui_suggestion_count() {
    let f = start("limit-zero");
    for key in [SAFARI, SLACK, NOTES, MAIL, TERMINAL] {
        f.uses(key, 1);
    }
    f.uses(LOCK, 1);
    f.uses("commands:system.sleep", 1);
    assert_eq!(f.home().sections.suggested, 6);
    f.core.setting_set("ui.suggestion_count", "2").unwrap();
    assert_eq!(f.home().sections.suggested, 2);
    assert_eq!(home_of(&f.core, 4, false).sections.suggested, 4);
}

#[test]
fn limit_above_twelve_is_invalid() {
    let f = start("limit-13");
    assert_eq!(
        kind(f.core.home(&HomeRequest {
            suggestion_limit: 13,
            whats_new: false,
            fill_rows: 0,
            ..HomeRequest::default()
        })),
        Err(ErrorKind::InvalidArgument)
    );
    assert!(
        f.core
            .home(&HomeRequest {
                suggestion_limit: 12,
                whats_new: false,
                fill_rows: 0,
                ..HomeRequest::default()
            })
            .is_ok()
    );
}

#[test]
fn suggestions_off_shows_pins_only() {
    let f = start("suggestions-off");
    f.uses(MAIL, 3);
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    f.core.setting_set("ui.suggestions", "false").unwrap();
    let h = home_of(&f.core, 12, false);
    assert_eq!(f.keys(&h), [SAFARI]);
    assert_eq!(h.sections, sections(0, 1, 0));
}

#[test]
fn cold_start_shows_flash_settings_row() {
    let f = start("cold");
    let h = f.home();
    assert_eq!(h.titles, ["Flash Settings"]);
    assert_eq!(f.keys(&h), [SETTINGS]);
    assert_eq!(h.sections, sections(1, 0, 0));
    let h = home_of(&f.core, 0, true);
    assert_eq!(f.keys(&h), [WHATS_NEW, SETTINGS]);
    assert_eq!(h.sections, sections(2, 0, 0));
    f.uses(MAIL, 1);
    let h = f.home();
    assert_eq!(f.keys(&h), [MAIL], "not cold any more");
}

#[test]
fn whats_new_flag_puts_it_first() {
    let f = start("whats-new-first");
    f.core.pin_set(WHATS_NEW, u32::MAX).unwrap();
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    let h = home_of(&f.core, 0, true);
    assert_eq!(
        f.keys(&h),
        [WHATS_NEW, SAFARI],
        "the pin is not shown twice"
    );
    assert!(h.titles[0].starts_with("What's New in Flash "));
    assert_eq!(h.sections, sections(1, 1, 0));
    let h = f.home();
    assert_eq!(
        f.keys(&h),
        [WHATS_NEW, SAFARI],
        "without the flag the pin shows"
    );
    assert_eq!(h.sections, sections(0, 2, 0));
}

#[test]
fn missing_pinned_item_is_skipped() {
    let f = start("missing-pin");
    f.core.pin_set("apps:com.example.Gone", u32::MAX).unwrap();
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    let h = f.home();
    assert_eq!(f.keys(&h), [SAFARI]);
    assert_eq!(f.core.pins().unwrap(), ["apps:com.example.Gone", SAFARI]);
    f.core
        .apps_changed(&[app("com.example.Gone", "Back Again")], &[])
        .unwrap();
    assert_eq!(f.keys(&f.home()), ["apps:com.example.Gone", SAFARI]);
}

#[test]
fn ties_follow_key_bytes() {
    let f = start("ties");
    // One use each at the same fixed time: equal stamps.
    for key in [TERMINAL, LOCK, MAIL, SAFARI] {
        f.uses(key, 1);
    }
    let h = f.home();
    assert_eq!(f.keys(&h), [MAIL, SAFARI, TERMINAL, LOCK]);
}

#[test]
fn home_does_no_disk_io() {
    // The builder takes only RAM snapshots: no core, no data folder, no database exists here.
    let apps = AppsPlugin::new();
    apps.on_event(&PluginEvent::AppsSync(&[
        app("com.apple.Safari", "Safari"),
        app("com.apple.Mail", "Mail"),
    ]))
    .unwrap();
    let plugins: Vec<Arc<dyn Plugin>> = vec![Arc::new(apps), Arc::new(CommandsPlugin::new())];
    let (settings, _) = parse(
        "[home]\npins = [\"apps:com.apple.Mail\"]\n",
        &[&CORE_SCHEMA, &UI_SCHEMA, &HOME_SCHEMA],
    )
    .unwrap();
    let ranking = Ranking::from_rows(flash_store::RankRows::default());
    ranking.record_use(SAFARI, 1.0, |_| {});
    let snapshot = ranking.snapshot();
    let root_rules = crate::root::RootRules::default();
    let input = HomeInput::basic(&plugins, &settings, &snapshot, &root_rules);
    let mut builder = BlockBuilder::new();
    let mut last = LastBlock::default();
    let (block, got) =
        home::build(&input, HomeRequest::default(), 7, &mut builder, &mut last).unwrap();
    let h = decode(&block, got);
    assert_eq!(h.titles, ["Mail", "Safari"]);
    assert_eq!(h.query_no, 7);
    assert_eq!(h.block_no, 0, "numbered only when the core keeps it");
}

#[test]
fn core_home_reads_nothing_from_disk() {
    // The whole path the app calls: the core with a quicklink pinned, an app pinned, learned stamps
    // for suggestions and the clipboard readers open. Every read of the store on this thread counts.
    let f = start("core-home-no-reads");
    let id = f
        .core
        .quicklink_add("Docs", "https://docs.example.com")
        .unwrap();
    f.core.pin_set(&format!("quicklinks:{id}"), 0).unwrap();
    f.core.pin_set(MAIL, 1).unwrap();
    f.uses(SAFARI, 3);
    f.uses(LOCK, 1);
    f.core.flush(Duration::from_secs(2)).unwrap();
    let before = flash_store::reads_on_this_thread();
    let h = f.home();
    assert_eq!(
        flash_store::reads_on_this_thread(),
        before,
        "Core::home read the store"
    );
    assert_eq!(h.titles[..2], ["Docs", "Mail"]);
    assert!(
        h.sections.suggested > 0,
        "the suggestions came from the RAM stamps"
    );
    // The count is live: one real read on this thread moves it.
    let reader = flash_store::open_reader(&f.dir.join(crate::core::DB_DIR)).unwrap();
    let _ = reader.load_quicklinks().unwrap();
    assert!(flash_store::reads_on_this_thread() > before);
}

// --- supersede -----------------------------------------------------------------------------------

fn gated(name: &str) -> (Core, Receiver<Got>, Arc<Gate>) {
    let (sink, rx) = channel_sink();
    let gate = Gate::new();
    let core = Core::with_plugins(
        config(&temp_dir(name), sink),
        vec![
            Arc::new(AppsPlugin::new()),
            Arc::new(CommandsPlugin::new()),
            Arc::clone(&gate) as Arc<dyn Plugin>,
        ],
    )
    .unwrap();
    (core, rx, gate)
}

fn submit(core: &Core, text: &str) -> u64 {
    core.search(&SearchRequest {
        text,
        scope: Scope::Root,
        limit: 0,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    })
    .unwrap()
}

fn results_for(events: &[Got], query_no: u64) -> usize {
    events
        .iter()
        .filter(|g| matches!(g, Got::Results { query_no: n, .. } if *n == query_no))
        .count()
}

#[test]
fn home_supersedes_a_queued_search() {
    let (core, rx, gate) = gated("supersede-queued");
    let held = submit(&core, "hold");
    wait_until("the held search", || {
        gate.view.running.load(Ordering::SeqCst)
    });
    let queued = submit(&core, "other");
    let h = home_of(&core, 0, false);
    assert!(
        !core.has_pending_query(),
        "begin_home dropped the queued search"
    );
    gate.view.release.store(true, Ordering::SeqCst);
    let events = notice_barrier(&core, &rx);
    assert_eq!(
        *gate.view.ran.lock().unwrap(),
        ["hold"],
        "the queued search never ran"
    );
    assert_eq!(results_for(&events, held), 0);
    assert_eq!(results_for(&events, queued), 0);
    assert_eq!(
        core.row_item_key(h.query_no, h.block_no, 0).unwrap(),
        SETTINGS
    );
}

#[test]
fn home_stops_a_running_search() {
    let (core, rx, gate) = gated("supersede-running");
    let running = submit(&core, "spin");
    wait_until("the running search", || {
        gate.view.running.load(Ordering::SeqCst)
    });
    let _ = home_of(&core, 0, false);
    wait_until("the stop", || {
        gate.view.stopped_by_newer.load(Ordering::SeqCst)
    });
    assert_eq!(results_for(&notice_barrier(&core, &rx), running), 0);
}

#[test]
fn older_search_never_resurrects_after_home() {
    let (core, rx, _gate) = gated("no-resurrect");
    let core = Arc::new(core);
    let paused = Arc::new(AtomicUsize::new(0));
    let home_done = Arc::new(Mutex::new(None));
    {
        let core_in = Arc::downgrade(&core);
        let paused = Arc::clone(&paused);
        let home_done = Arc::clone(&home_done);
        // The search has passed its last cancellation check: an empty-window call lands now.
        core.test_pause_delivery(Some(Arc::new(move || {
            if paused.fetch_add(1, Ordering::SeqCst) == 0
                && let Some(core) = core_in.upgrade()
            {
                *home_done.lock().unwrap() = Some(home_of(&core, 0, false));
            }
        })));
    }
    let searched = submit(&core, "other");
    wait_until("the paused delivery", || {
        home_done.lock().unwrap().is_some()
    });
    let h = home_done.lock().unwrap().take().unwrap();
    let events = notice_barrier(&core, &rx);
    assert_eq!(results_for(&events, searched), 0, "the search block fired");
    assert_eq!(
        core.row_item_key(h.query_no, h.block_no, 0).unwrap(),
        SETTINGS
    );
    assert_eq!(
        kind(core.row_item_key(searched, 1, 0)),
        Err(ErrorKind::NotFound)
    );
    core.test_pause_delivery(None);
}

#[test]
fn search_after_home_makes_home_not_found() {
    let f = start("search-after-home");
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    let h = f.home();
    let (n, _) = search(&f.core, &f.rx, "slack");
    assert_eq!(
        kind(f.core.activate(h.query_no, h.block_no, 0, Pick::Primary)),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(
        kind(f.core.row_item_key(h.query_no, h.block_no, 0)),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(
        f.core.row_item_key(n.query_no, n.block_no, 0).unwrap(),
        SLACK
    );
}

#[test]
fn block_numbers_are_shared_and_unique() {
    let f = start("block-numbers");
    let mut seen = Vec::new();
    for i in 0..4 {
        let h = f.home();
        seen.push((h.query_no, h.block_no));
        let (n, _) = search(&f.core, &f.rx, if i % 2 == 0 { "saf" } else { "sla" });
        seen.push((n.query_no, n.block_no));
    }
    let blocks: Vec<u64> = seen.iter().map(|s| s.1).collect();
    let queries: Vec<u64> = seen.iter().map(|s| s.0).collect();
    assert!(blocks.windows(2).all(|w| w[0] < w[1]), "{blocks:?}");
    assert!(queries.windows(2).all(|w| w[0] < w[1]), "{queries:?}");
    assert!(blocks.iter().all(|&b| b > 0));
}

#[test]
fn keep_requires_latest_under_the_last_lock() {
    // A home block whose query is no longer the latest when it is kept resolves nothing. The newer
    // search is delivered first, so only the home side's own check can keep its block out: were
    // the search delivered later, it would replace the home block whatever that check did.
    let f = start("keep-latest");
    let query_no = f.core.test_begin_home();
    let newer = submit(&f.core, "saf");
    let Got::Results {
        block_no: newer_block,
        ..
    } = wait_for(
        &f.rx,
        |g| matches!(g, Got::Results { query_no: n, .. } if *n == newer),
    )
    else {
        unreachable!("wait_for returns only the matched event")
    };
    let mut builder = BlockBuilder::new();
    let mut last = LastBlock::default();
    let settings = f.core.test_settings_snapshot();
    let ranking = f.core.ranking_snapshot();
    let plugins = f.core.test_plugins();
    let root_rules = crate::root::RootRules::default();
    let input = HomeInput::basic(&plugins, &settings, &ranking, &root_rules);
    let (mut block, _) = home::build(
        &input,
        HomeRequest::default(),
        query_no,
        &mut builder,
        &mut last,
    )
    .unwrap();
    let block_no = f.core.test_keep_home(&mut block, &mut last);
    assert!(block_no > newer_block);
    assert_eq!(
        kind(f.core.row_item_key(query_no, block_no, 0)),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(
        f.core.row_item_key(newer, newer_block, 0).unwrap(),
        SAFARI,
        "the newer search stays the block that resolves"
    );
}

// --- activation ----------------------------------------------------------------------------------

#[test]
fn activate_on_home_block_records_frecency_only() {
    let f = start("activate-home");
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    let h = f.home();
    assert_eq!(
        f.core
            .activate(h.query_no, h.block_no, 0, Pick::Primary)
            .unwrap(),
        Action::OpenApp("/Applications/Safari.app".into())
    );
    let snap = f.core.ranking_snapshot();
    assert!(
        snap.frecency_of("apps")
            .is_some_and(|m| m.contains_key("com.apple.Safari"))
    );
    assert!(snap.picks_for("").is_empty(), "no pick for the empty text");
}

#[test]
fn learning_off_records_nothing_from_home() {
    let f = start("learning-off-home");
    f.core.setting_set("core.learning", "false").unwrap();
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    let h = f.home();
    f.core
        .activate(h.query_no, h.block_no, 0, Pick::Primary)
        .unwrap();
    assert!(f.core.ranking_snapshot().frecency_of("apps").is_none());
}

#[test]
fn row_item_key_for_each_row_kind() {
    let f = start("row-key-kinds");
    let id = f
        .core
        .quicklink_add("Docs", "https://docs.example.com")
        .unwrap();
    let (n, titles) = search(&f.core, &f.rx, "safari");
    let row = titles.iter().position(|t| t == "Safari").unwrap();
    assert_eq!(
        f.core
            .row_item_key(n.query_no, n.block_no, u32::try_from(row).unwrap())
            .unwrap(),
        SAFARI
    );
    let lock = if cfg!(windows) { "Lock" } else { "Lock Screen" };
    let (n, titles) = search(&f.core, &f.rx, lock);
    let row = titles.iter().position(|t| t == lock).unwrap();
    assert_eq!(
        f.core
            .row_item_key(n.query_no, n.block_no, u32::try_from(row).unwrap())
            .unwrap(),
        LOCK
    );
    let (n, titles) = search(&f.core, &f.rx, "docs");
    let row = titles.iter().position(|t| t == "Docs").unwrap();
    assert_eq!(
        f.core
            .row_item_key(n.query_no, n.block_no, u32::try_from(row).unwrap())
            .unwrap(),
        format!("quicklinks:{id}")
    );
    let (n, titles) = search(&f.core, &f.rx, "2+3");
    let keys: Vec<String> = (0..titles.len())
        .map(|row| {
            f.core
                .row_item_key(n.query_no, n.block_no, u32::try_from(row).unwrap())
                .unwrap()
        })
        .collect();
    assert!(
        keys.iter().any(|k| k.starts_with("calculator:")),
        "{keys:?}"
    );
    f.core.pin_set(LOCK, u32::MAX).unwrap();
    let h = f.home();
    assert_eq!(f.keys(&h), [LOCK]);
}

#[test]
fn row_item_key_stale_block_is_not_found() {
    let f = start("row-key-stale");
    let (old, _) = search(&f.core, &f.rx, "safari");
    let (_, _) = search(&f.core, &f.rx, "slack");
    assert_eq!(
        kind(f.core.row_item_key(old.query_no, old.block_no, 0)),
        Err(ErrorKind::NotFound)
    );
    let h = f.home();
    assert_eq!(
        kind(f.core.row_item_key(h.query_no, h.block_no + 1, 0)),
        Err(ErrorKind::NotFound)
    );
}

#[test]
fn row_item_key_row_past_end_is_invalid() {
    let f = start("row-key-past-end");
    let h = f.home();
    assert_eq!(h.titles.len(), 1);
    assert_eq!(
        kind(f.core.row_item_key(h.query_no, h.block_no, 1)),
        Err(ErrorKind::InvalidArgument)
    );
}

#[test]
fn row_item_key_records_nothing() {
    let f = start("row-key-records-nothing");
    let (n, _) = search(&f.core, &f.rx, "safari");
    let before = f.core.ranking_snapshot().generation();
    f.core.row_item_key(n.query_no, n.block_no, 0).unwrap();
    assert_eq!(f.core.ranking_snapshot().generation(), before);
}

// --- pins and hides ------------------------------------------------------------------------------

#[test]
fn pin_set_appends_and_moves_pins() {
    let f = start("pin-append-move");
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    f.core.pin_set(SLACK, u32::MAX).unwrap();
    f.core.pin_set(MAIL, 99).unwrap();
    assert_eq!(f.core.pins().unwrap(), [SAFARI, SLACK, MAIL]);
    f.core.pin_set(MAIL, 0).unwrap();
    assert_eq!(f.core.pins().unwrap(), [MAIL, SAFARI, SLACK]);
}

#[test]
fn pin_set_caps_at_twenty_but_still_allows_reordering() {
    let f = start("pin-cap");
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    f.core.pin_set(SLACK, u32::MAX).unwrap();
    f.core.pin_set(MAIL, u32::MAX).unwrap();
    for i in 3..20 {
        f.core.pin_set(&format!("apps:x{i}"), u32::MAX).unwrap();
    }
    assert_eq!(f.core.pins().unwrap().len(), 20);
    assert_eq!(
        kind(f.core.pin_set("apps:x20", u32::MAX)),
        Err(ErrorKind::InvalidArgument)
    );
    // Moving one of the twenty is still allowed.
    f.core.pin_set(SLACK, 0).unwrap();
    assert_eq!(f.core.pins().unwrap()[0], SLACK);
}

#[test]
fn pin_set_position_is_the_index_after_removal() {
    let f = start("pin-position");
    for key in [SAFARI, SLACK, MAIL, NOTES] {
        f.core.pin_set(key, u32::MAX).unwrap();
    }
    // Down one: from index 1 to 2 of the list without it.
    f.core.pin_set(SLACK, 2).unwrap();
    assert_eq!(f.core.pins().unwrap(), [SAFARI, MAIL, SLACK, NOTES]);
    // Up one: from index 2 to 1.
    f.core.pin_set(SLACK, 1).unwrap();
    assert_eq!(f.core.pins().unwrap(), [SAFARI, SLACK, MAIL, NOTES]);
    f.core.pin_set(SAFARI, 3).unwrap();
    assert_eq!(f.core.pins().unwrap(), [SLACK, MAIL, NOTES, SAFARI]);
}

#[test]
fn hide_at_cap_prunes_missing_keys_first() {
    let dir = temp_dir("hide-cap-prune");
    std::fs::create_dir_all(&dir).unwrap();
    let mut keys: Vec<String> = (0..499).map(|i| format!("\"apps:gone{i}\"")).collect();
    keys.push(format!("\"{SAFARI}\""));
    std::fs::write(
        dir.join("config.toml"),
        format!("[home]\nhidden = [{}]\n", keys.join(", ")),
    )
    .unwrap();
    let f = start_in(&dir);
    f.core.suggestion_hide(SLACK).unwrap();
    assert_eq!(
        f.core.setting_get("home.hidden").unwrap(),
        format!("[\"{SAFARI}\", \"{SLACK}\"]")
    );
}

#[test]
fn pinned_quicklink_id_is_never_reused() {
    let f = start("quicklink-id-floor");
    let ids: Vec<i64> = ["One", "Two", "Three"]
        .iter()
        .map(|name| f.core.quicklink_add(name, "https://one.example").unwrap())
        .collect();
    assert_eq!(ids, [1, 2, 3]);
    f.core.pin_set("quicklinks:3", u32::MAX).unwrap();
    // A database lost behind the user's back restarts its own count; config.toml still names 3.
    let dir = f.dir.clone();
    drop(f);
    std::fs::remove_dir_all(crate::db_dir(&dir)).unwrap();
    let f = start_in(&dir);
    let next = f.core.quicklink_add("New", "https://new.example").unwrap();
    assert!(next > 3, "{next}");
    let dir2 = temp_dir("quicklink-id-floor-hidden");
    std::fs::create_dir_all(&dir2).unwrap();
    std::fs::write(
        dir2.join("config.toml"),
        "[home]\nhidden = [\"quicklinks:7\"]\n",
    )
    .unwrap();
    let g = start_in(&dir2);
    assert_eq!(g.core.quicklink_add("A", "https://a.example").unwrap(), 8);
}

#[test]
fn quicklink_remove_drops_pin_and_hide() {
    let f = start("quicklink-remove-home");
    let id = f
        .core
        .quicklink_add("Docs", "https://docs.example")
        .unwrap();
    let key = format!("quicklinks:{id}");
    f.core.pin_set(&key, u32::MAX).unwrap();
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    // Hidden by hand: the typed call refuses quicklinks, the file does not.
    f.core
        .setting_set("home.hidden", &format!("[\"{key}\", \"{MAIL}\"]"))
        .unwrap();
    let _ = barrier(&f.core, &f.rx);
    f.core.quicklink_remove(id).unwrap();
    assert_eq!(f.core.pins().unwrap(), [SAFARI]);
    assert_eq!(
        f.core.setting_get("home.hidden").unwrap(),
        format!("[\"{MAIL}\"]")
    );
    wait_for(&f.rx, |g| matches!(g, Got::Settings("home")));
}

#[test]
fn hide_of_a_quicklink_is_invalid() {
    let f = start("hide-quicklink");
    let id = f
        .core
        .quicklink_add("Docs", "https://docs.example")
        .unwrap();
    assert_eq!(
        kind(f.core.suggestion_hide(&format!("quicklinks:{id}"))),
        Err(ErrorKind::InvalidArgument)
    );
    for bad in ["files:/a", "nonsense", "calculator:result"] {
        assert_eq!(
            kind(f.core.suggestion_hide(bad)),
            Err(ErrorKind::InvalidArgument),
            "{bad}"
        );
    }
}

#[test]
fn pin_set_keeps_comments_and_removes_commented_default_line() {
    let f = start("pin-comments");
    let fresh = f.file();
    assert!(fresh.contains("# pins = []"), "{fresh}");
    let with_comment = fresh.replace("[home]\n", "[home] # my own words\n");
    std::fs::write(f.dir.join("config.toml"), &with_comment).unwrap();
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    let text = f.file();
    assert!(text.contains("[home] # my own words"), "{text}");
    assert!(!text.contains("# pins = []"), "{text}");
    assert!(
        text.contains("pins = [\"apps:com.apple.Safari\"]"),
        "{text}"
    );
    assert!(text.contains("# hidden = []"), "the other key's line stays");
    assert!(
        text.contains("# Items shown first in the empty window"),
        "the doc line stays"
    );
}

#[test]
fn pin_remove_unknown_is_not_found() {
    let f = start("pin-remove-unknown");
    assert_eq!(kind(f.core.pin_remove(SAFARI)), Err(ErrorKind::NotFound));
    assert_eq!(
        kind(f.core.pin_remove("bad key")),
        Err(ErrorKind::InvalidArgument)
    );
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    f.core.pin_remove(SAFARI).unwrap();
    assert_eq!(f.core.pins().unwrap(), Vec::<String>::new());
}

#[test]
fn pin_of_disallowed_plugin_is_invalid() {
    let f = start("pin-disallowed");
    for bad in [
        "files:/Users/me/a.txt",
        "clipboard:0123",
        "snippets:1",
        "calculator:result",
        "nosuch:x",
        "apps:",
        "Apps:x",
    ] {
        assert_eq!(
            kind(f.core.pin_set(bad, u32::MAX)),
            Err(ErrorKind::InvalidArgument),
            "{bad}"
        );
    }
}

#[test]
fn pin_change_posts_settings_changed_home() {
    let f = start("pin-event");
    let _ = barrier(&f.core, &f.rx);
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    wait_for(&f.rx, |g| matches!(g, Got::Settings("home")));
    f.core.suggestion_hide(MAIL).unwrap();
    wait_for(&f.rx, |g| matches!(g, Got::Settings("home")));
    f.core.setting_set("ui.window_mode", "\"compact\"").unwrap();
    wait_for(&f.rx, |g| matches!(g, Got::Settings("ui")));
}

#[test]
fn same_pin_position_writes_nothing() {
    let f = start("pin-same");
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    f.core.pin_set(SLACK, u32::MAX).unwrap();
    let _ = barrier(&f.core, &f.rx);
    let before = f.file();
    let stamp = std::fs::metadata(f.dir.join("config.toml"))
        .unwrap()
        .modified()
        .unwrap();
    f.core.pin_set(SLACK, 1).unwrap();
    f.core.pin_set(SLACK, u32::MAX).unwrap();
    assert_eq!(f.file(), before);
    assert_eq!(
        std::fs::metadata(f.dir.join("config.toml"))
            .unwrap()
            .modified()
            .unwrap(),
        stamp
    );
    assert!(
        !barrier(&f.core, &f.rx)
            .iter()
            .any(|g| matches!(g, Got::Settings("home")))
    );
}

#[test]
fn hand_edit_of_pins_reloads_live() {
    let f = start("pins-hand-edit");
    let text = f
        .file()
        .replace("# pins = []", "pins = [\"apps:com.apple.Notes\"]");
    std::fs::write(f.dir.join("config.toml"), text).unwrap();
    wait_for(&f.rx, |g| matches!(g, Got::Settings("home")));
    assert_eq!(f.keys(&f.home()), [NOTES]);
}

#[test]
fn hide_is_idempotent() {
    let f = start("hide-idempotent");
    f.core.suggestion_hide(SAFARI).unwrap();
    let _ = barrier(&f.core, &f.rx);
    let before = f.file();
    f.core.suggestion_hide(SAFARI).unwrap();
    assert_eq!(f.file(), before);
    assert!(
        !barrier(&f.core, &f.rx)
            .iter()
            .any(|g| matches!(g, Got::Settings("home")))
    );
}

#[test]
fn hide_caps_at_500_existing_items() {
    let f = start("hide-cap");
    f.core.suggestion_hide(SAFARI).unwrap();
    // 500 keys of items that exist: the hidden apps are the ones the core knows.
    let apps: Vec<_> = (0..500)
        .map(|i| app(&format!("com.example.a{i}"), &format!("App {i}")))
        .collect();
    f.core.apps_changed(&apps, &[]).unwrap();
    let keys: Vec<String> = (0..499)
        .map(|i| format!("\"apps:com.example.a{i}\""))
        .chain(std::iter::once(format!("\"{SAFARI}\"")))
        .collect();
    f.core
        .setting_set("home.hidden", &format!("[{}]", keys.join(", ")))
        .unwrap();
    assert_eq!(
        kind(f.core.suggestion_hide(SLACK)),
        Err(ErrorKind::InvalidArgument)
    );
}

#[test]
fn unhide_all_on_empty_writes_nothing() {
    let f = start("unhide-empty");
    let _ = barrier(&f.core, &f.rx);
    let before = f.file();
    f.core.suggestion_unhide_all().unwrap();
    assert_eq!(f.file(), before);
    f.core.suggestion_hide(MAIL).unwrap();
    f.core.suggestion_unhide_all().unwrap();
    assert_eq!(f.core.setting_get("home.hidden").unwrap(), "[]");
}

#[test]
fn ranking_clear_leaves_pins_and_hidden() {
    let f = start("clear-keeps-home");
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    f.core.suggestion_hide(MAIL).unwrap();
    f.uses(SLACK, 2);
    f.core.clear_learned().unwrap();
    assert_eq!(f.core.pins().unwrap(), [SAFARI]);
    assert_eq!(
        f.core.setting_get("home.hidden").unwrap(),
        format!("[\"{MAIL}\"]")
    );
    let h = f.home();
    assert_eq!(f.keys(&h), [SAFARI]);
}

// --- commands ------------------------------------------------------------------------------------

#[test]
fn new_system_and_flash_commands_are_listed_and_searchable() {
    let f = start("commands-searchable");
    // Windows titles two of these differently; the macOS words stay alternative names there.
    let (log_out, sleep_displays) = if cfg!(windows) {
        ("Sign Out", "Turn Off Display")
    } else {
        ("Log Out", "Sleep Displays")
    };
    for (title, key) in [
        ("Restart", "commands:system.restart"),
        ("Shut Down", "commands:system.shut_down"),
        (log_out, "commands:system.log_out"),
        ("Start Screen Saver", "commands:system.screen_saver"),
        (sleep_displays, "commands:system.sleep_displays"),
        ("Eject All Disks", "commands:system.eject_all"),
        ("Flash Settings", SETTINGS),
        ("Quit Flash", "commands:flash.quit"),
        ("Reload Apps", "commands:flash.reload_apps"),
    ] {
        let (n, titles) = search(&f.core, &f.rx, title);
        assert_eq!(
            titles.first().map(String::as_str),
            Some(title),
            "{titles:?}"
        );
        assert_eq!(f.core.row_item_key(n.query_no, n.block_no, 0).unwrap(), key);
    }
    // "Preferences" is the macOS word for settings, so only the macOS row carries it.
    if !cfg!(windows) {
        let (_, titles) = search(&f.core, &f.rx, "preferences");
        assert_eq!(titles.first().map(String::as_str), Some("Flash Settings"));
    }
    let whats_new = format!("What's New in Flash {}", env!("CARGO_PKG_VERSION"));
    let (_, titles) = search(&f.core, &f.rx, "what's new");
    assert_eq!(titles.first(), Some(&whats_new));
}

#[test]
fn home_recent_section_shows_last_five_newest_first_and_dedups_suggested() {
    let f = start("home-recent-five");
    // Open Safari repeatedly so it has higher frecency than everything else, then open Mail last.
    f.uses(SAFARI, 4);
    f.uses(MAIL, 1);

    let (raw, sec) = f
        .core
        .home(&HomeRequest {
            suggestion_limit: 5,
            whats_new: false,
            fill_rows: 0,
            include_recent: true,
        })
        .unwrap();
    let h = decode(&raw, sec);
    assert_eq!(sec.recent, 2);
    assert_eq!(
        sec.suggested, 0,
        "items already in Recent are not duplicated in Suggested"
    );
    assert_eq!(
        f.keys(&h),
        [MAIL, SAFARI],
        "Recent must list most recently launched item first even when an older item has higher frecency"
    );

    // Without include_recent, legacy callers keep recent == 0 and frecency order in Suggested.
    let (raw_legacy, sec_legacy) = f
        .core
        .home(&HomeRequest {
            suggestion_limit: 5,
            whats_new: false,
            fill_rows: 0,
            include_recent: false,
        })
        .unwrap();
    let h_legacy = decode(&raw_legacy, sec_legacy);
    assert_eq!(sec_legacy.recent, 0);
    assert_eq!(sec_legacy.suggested, 2);
    assert_eq!(f.keys(&h_legacy), [SAFARI, MAIL]);
}
