//! Root search controls: source toggles, root sensitivity, disabled items, per-item ranking
//! reset, late section merge order, and row-control actions.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use flash_search::{Query, Sink};

use crate::abi::{Pick, RecordKind};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig};
use crate::error::{Error, ErrorKind};
use crate::home::HomeRequest;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::row_actions::{MAX_ROW_ACTIONS, RowActionKind};
use crate::settings::{CONFIG_FILE, LATE_SECTIONS, MAX_DISABLED, MAX_SOURCES_OFF};
use crate::test_support::block::read_block;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::query::{pick, search};
use crate::test_support::records::app;
use crate::test_support::start::{T0, config as core_config, temp_dir_in};

const SAFARI: &str = "apps:com.apple.Safari";
const CHROME: &str = "apps:com.google.Chrome";
const SLACK: &str = "apps:com.tinyspeck.slackmacgap";
const LOCK: &str = "commands:system.lock";

struct Fixture {
    core: Core,
    rx: Receiver<Got>,
    dir: std::path::PathBuf,
}

fn start(name: &str, mut tweak: impl FnMut(&mut CoreConfig)) -> Fixture {
    let dir = temp_dir_in("flash-core-root", name);
    let (sink, rx) = channel_sink();
    let mut cfg = core_config(&dir, Some(sink), &Arc::new(CoreClock::fixed(T0)));
    tweak(&mut cfg);
    let core = Core::new(cfg).unwrap();
    core.apps_sync(&[
        app("com.apple.Safari", "Safari"),
        app("com.google.Chrome", "Google Chrome"),
        app("com.tinyspeck.slackmacgap", "Slack"),
    ])
    .unwrap();
    Fixture { core, rx, dir }
}

fn config_text(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(CONFIG_FILE)).unwrap()
}

#[test]
fn late_sections_keep_their_merge_order() {
    let f = start("late-order", |_| {});
    let mut sections: Vec<String> = Vec::new();
    for (key, _) in f.core.setting_descriptors() {
        let section = key.split_once('.').unwrap().0.to_owned();
        if sections.last() != Some(&section) {
            sections.push(section);
        }
    }
    assert_eq!(
        sections,
        [
            "core",
            "commands",
            "calculator",
            "clipboard",
            "snippets",
            "files",
            "ui",
            "home",
            "fallbacks",
            "plugins",
            "timers",
            "text",
            "windows",
            "root",
            "devtools",
            "launcher",
            "projects",
            "obsidian",
            "shell",
            "terminals",
            "packages",
            "onepassword",
            "bitwarden",
            "network",
            "cloud",
            "sync",
            "store",
            "browsers",
            "web",
            "screenshots",
            "text_in_images",
            "contacts",
            "calendar",
            "reminders",
            "app_notes",
            "emoji",
            "hyperkey",
            "auto_quit",
            "notes",
            "quicklinks",
            "paste",
            "clipboard_history",
            "focus",
            "dictation",
            "ai",
            "mcp",
            "browser",
            "theme_studio",
            "widgets",
            "backup",
            "byo_sync",
            "sync_e2ee",
            "dictation_locale",
            "ai_routing",
            "widgets_layout",
            "agents",
            "dictation_smart",
        ]
    );
    let after_home: Vec<&str> = sections
        .iter()
        .skip_while(|s| s.as_str() != "home")
        .skip(1)
        .map(String::as_str)
        .collect();
    assert_eq!(after_home, LATE_SECTIONS);
}

#[test]
fn an_off_source_leaves_the_root_list() {
    let f = start("sources-off", |cfg| {
        cfg.fallbacks = true;
    });
    let _ = f
        .core
        .quicklink_add("Homepage", "https://example.com")
        .unwrap();
    let _ = f.core.snippet_add("Signature", ";sig", "Best,").unwrap();

    assert!(search(&f.core, &f.rx, "2+2").1.contains(&"4".to_owned()));
    assert!(
        search(&f.core, &f.rx, "Signature")
            .1
            .contains(&"Signature".to_owned())
    );
    assert!(
        search(&f.core, &f.rx, "Homepage")
            .1
            .contains(&"Homepage".to_owned())
    );

    f.core
        .setting_set(
            "root.sources_off",
            "[\"calculator\", \"snippets\", \"quicklinks\", \"files\"]",
        )
        .unwrap();

    assert!(!search(&f.core, &f.rx, "2+2").1.contains(&"4".to_owned()));
    assert!(
        !search(&f.core, &f.rx, "Signature")
            .1
            .contains(&"Signature".to_owned())
    );
    assert!(
        !search(&f.core, &f.rx, "Homepage")
            .1
            .contains(&"Homepage".to_owned())
    );

    // Fallback row for Search Files stays even when files is off in root.
    let (_, got) = search(&f.core, &f.rx, "anything");
    assert!(got.iter().any(|t| t == "Search Files"), "got {got:?}");
}

#[test]
fn an_off_source_pins_no_view() {
    struct CountingPlugin {
        views: Arc<AtomicUsize>,
    }
    struct EmptyView;
    impl PluginView for EmptyView {
        fn search<'v>(&'v self, _q: &mut Query<'_>, _out: &mut Sink<'v>) {}
        fn row<'a>(
            &'a self,
            _hit: &flash_search::Hit<'_>,
            _input: &RowInput<'a>,
            _scratch: &'a mut RowScratch,
        ) -> Option<Row<'a>> {
            None
        }
        fn slot_of(&self, _stable_id: &str) -> Option<u32> {
            None
        }
    }
    impl Plugin for CountingPlugin {
        fn id(&self) -> u16 {
            999
        }
        fn name(&self) -> &'static str {
            "counter"
        }
        fn source_title(&self) -> Option<&'static str> {
            Some("Counter")
        }
        fn view(&self) -> Arc<dyn PluginView> {
            self.views.fetch_add(1, Ordering::Relaxed);
            Arc::new(EmptyView)
        }
        fn activate(&self, _: &str, _: &str, _: Pick) -> Result<Action, Error> {
            Err(Error::NotFound { what: "item" })
        }
    }

    let dir = temp_dir_in("flash-core-root", "off-no-view");
    let (sink, rx) = channel_sink();
    let cfg = core_config(&dir, Some(sink), &Arc::new(CoreClock::fixed(T0)));
    let views = Arc::new(AtomicUsize::new(0));
    let plugin: Arc<dyn Plugin> = Arc::new(CountingPlugin {
        views: Arc::clone(&views),
    });
    let core = Core::with_plugins(cfg, vec![plugin]).unwrap();
    core.setting_set("root.sources_off", "[\"counter\"]")
        .unwrap();
    let before = views.load(Ordering::Relaxed);
    let _ = search(&core, &rx, "hello");
    assert_eq!(views.load(Ordering::Relaxed), before);
}

#[test]
fn an_off_source_answers_its_aliases() {
    let f = start("off-aliases", |_| {});
    let sid = f.core.snippet_add("Signature", ";sig", "Best,").unwrap();
    let qid = f
        .core
        .quicklink_add("GitHub", "https://github.com/search?q={query}")
        .unwrap();
    f.core.alias_add(&format!("snippets:{sid}"), "sig").unwrap();
    f.core
        .alias_add(&format!("quicklinks:{qid}"), "gh")
        .unwrap();
    f.core
        .setting_set("root.sources_off", "[\"snippets\", \"quicklinks\"]")
        .unwrap();

    // Non-alias query omits both off sources.
    assert!(
        !search(&f.core, &f.rx, "Signature")
            .1
            .contains(&"Signature".to_owned())
    );
    assert!(
        !search(&f.core, &f.rx, "GitHub")
            .1
            .contains(&"GitHub".to_owned())
    );

    // Exact alias and keyword alias still answer in root (Windows also matches "Sign Out" for "sig").
    let sig_rows = search(&f.core, &f.rx, "sig").1;
    assert_eq!(sig_rows.first().map(String::as_str), Some("Signature"));
    assert_eq!(search(&f.core, &f.rx, "gh rust").1, ["GitHub"]);
}

#[test]
fn an_off_quicklink_keeps_its_fallback_row() {
    let f = start("off-quicklink-fallback", |cfg| {
        cfg.fallbacks = true;
    });
    let qid = f
        .core
        .quicklink_add("Google", "https://google.com/search?q={query}")
        .unwrap();
    let qkey = format!("quicklinks:{qid}");

    // With quicklinks on and enabled, "google rust" shows the keyword row in Results and skips the
    // fallback row.
    let (_, got) = search(&f.core, &f.rx, "google rust");
    assert_eq!(got.iter().filter(|t| *t == "Google").count(), 1);

    // With quicklinks source off, the fallback row offers Google.
    f.core
        .setting_set("root.sources_off", "[\"quicklinks\"]")
        .unwrap();
    let (shown, got) = search(&f.core, &f.rx, "google rust");
    assert_eq!(got.iter().filter(|t| *t == "Google").count(), 1);
    let sections = f
        .core
        .block_sections(shown.query_no, shown.block_no)
        .unwrap();
    assert_eq!(sections.results, 0);
    assert!(sections.fallbacks >= 1);

    // Re-enable quicklinks source, disable just that quicklink: fallback row still offers Google.
    f.core.setting_set("root.sources_off", "[]").unwrap();
    f.core.item_disable(&qkey).unwrap();
    let (shown, got) = search(&f.core, &f.rx, "google rust");
    assert_eq!(got.iter().filter(|t| *t == "Google").count(), 1);
    let sections = f
        .core
        .block_sections(shown.query_no, shown.block_no)
        .unwrap();
    assert_eq!(sections.results, 0);
    assert!(sections.fallbacks >= 1);
}

#[test]
fn apps_and_commands_cannot_be_turned_off_and_unknown_source_is_ignored() {
    let f = start("sources-validation", |_| {});
    for bad in ["[\"apps\"]", "[\"commands\"]"] {
        assert_eq!(
            f.core
                .setting_set("root.sources_off", bad)
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidArgument
        );
    }
    f.core
        .setting_set("root.sources_off", "[\"future-store-source\"]")
        .unwrap();
    assert_eq!(
        f.core.setting_get("root.sources_off").unwrap(),
        "[\"future-store-source\"]"
    );
}

#[test]
fn root_settings_are_checked() {
    let f = start("root-checks", |_| {});
    let too_many = format!(
        "[{}]",
        (0..=MAX_SOURCES_OFF)
            .map(|i| format!("\"s{i}\""))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let long_name = format!("[\"{}\"]", "a".repeat(65));
    for (key, value) in [
        ("root.sources_off", too_many.as_str()),
        ("root.sources_off", "[\"Upper\"]"),
        ("root.sources_off", "[\"has space\"]"),
        ("root.sources_off", long_name.as_str()),
        ("root.sensitivity", "\"medium\""),
    ] {
        assert_eq!(
            f.core.setting_set(key, value).unwrap_err().kind(),
            ErrorKind::InvalidArgument,
            "{key} = {value}"
        );
    }
    f.core
        .setting_set("root.sources_off", "[\"my-source_1\"]")
        .unwrap();
    assert_eq!(f.core.setting_get("root.sensitivity").unwrap(), "\"low\"");
}

#[test]
fn high_sensitivity_drops_fuzzy_and_typo_and_keeps_word_starts_and_aliases() {
    let f = start("high-sensitivity", |cfg| {
        cfg.fallbacks = true;
    });
    f.core.alias_add(CHROME, "gcx").unwrap();
    assert!(
        search(&f.core, &f.rx, "gchr")
            .1
            .contains(&"Google Chrome".to_owned())
    );
    assert!(
        search(&f.core, &f.rx, "chorme")
            .1
            .contains(&"Google Chrome".to_owned())
    );

    f.core.setting_set("root.sensitivity", "\"high\"").unwrap();

    assert!(
        !search(&f.core, &f.rx, "gchr")
            .1
            .contains(&"Google Chrome".to_owned())
    );
    assert!(
        !search(&f.core, &f.rx, "chorme")
            .1
            .contains(&"Google Chrome".to_owned())
    );
    assert!(
        search(&f.core, &f.rx, "gc")
            .1
            .contains(&"Google Chrome".to_owned())
    );
    assert!(
        search(&f.core, &f.rx, "chrom")
            .1
            .contains(&"Google Chrome".to_owned())
    );
    assert!(
        search(&f.core, &f.rx, "gcx")
            .1
            .contains(&"Google Chrome".to_owned())
    );
    assert!(search(&f.core, &f.rx, "2+2").1.contains(&"4".to_owned()));
}

#[test]
fn a_disabled_item_leaves_search_home_and_the_fill() {
    let f = start("disable-home-fill", |_| {});
    f.core.pin_set(SAFARI, u32::MAX).unwrap();
    pick(&f.core, &f.rx, "slack", "Slack", Pick::Primary);
    f.core.item_disable(SAFARI).unwrap();
    f.core.item_disable(SLACK).unwrap();
    f.core.item_disable("commands:files.search").unwrap();

    assert!(
        !search(&f.core, &f.rx, "safari")
            .1
            .contains(&"Safari".to_owned())
    );
    assert!(
        !search(&f.core, &f.rx, "slack")
            .1
            .contains(&"Slack".to_owned())
    );

    // Pin stays in config, but is not drawn in home; disabled Slack is not suggested; disabled
    // Search Files is skipped in the fill.
    assert_eq!(f.core.pins().unwrap(), [SAFARI]);
    let (bytes, sections) = f
        .core
        .home(&HomeRequest {
            suggestion_limit: 6,
            whats_new: false,
            fill_rows: 4,
            ..HomeRequest::default()
        })
        .unwrap();
    let home = read_block(&bytes);
    let home_titles: Vec<&str> = home.rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(sections.pinned, 0);
    assert_eq!(sections.suggested, 0);
    assert!(!home_titles.contains(&"Safari"));
    assert!(!home_titles.contains(&"Slack"));
    assert!(!home_titles.contains(&"Search Files"));
    assert!(sections.commands >= 1);
}

#[test]
fn a_disabled_item_answers_its_alias_and_hotkey_and_is_not_dangling() {
    let f = start("disable-shortcuts", |_| {});
    f.core.alias_add(SAFARI, "sf").unwrap();
    f.core.hotkey_set(SAFARI, "cmd+shift+KeyS").unwrap();
    f.core.item_disable(SAFARI).unwrap();

    assert_eq!(search(&f.core, &f.rx, "sf").1[0], "Safari");
    assert!(matches!(
        f.core.hotkey_fired("cmd+shift+KeyS").unwrap(),
        Action::OpenApp(_)
    ));
    let dangling = f.core.dangling_shortcuts().unwrap();
    assert_eq!((dangling.aliases, dangling.hotkeys), (0, 0));
}

#[test]
fn disabled_validation_missing_keys_and_cap() {
    let f = start("disable-cap", |_| {});
    for bad in [
        "files:/tmp/a.txt",
        "clipboard:abc",
        "calculator:1",
        "fallbacks:commands:files.search",
    ] {
        assert_eq!(
            f.core.item_disable(bad).unwrap_err().kind(),
            ErrorKind::InvalidArgument,
            "{bad}"
        );
    }

    // Hand-written key of an unregistered plugin loads, lists as missing, and filters nothing.
    f.core
        .setting_set("root.disabled", "[\"unregistered:item1\"]")
        .unwrap();
    let list = f.core.disabled_items().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].item_key, "unregistered:item1");
    assert!(list[0].is_missing);
    assert_eq!(list[0].title, "");

    // Cap of 500: missing entries are dropped first in the same write.
    let mut keys: Vec<String> = (0..MAX_DISABLED)
        .map(|i| format!("\"apps:missing.{i}\""))
        .collect();
    f.core
        .setting_set("root.disabled", &format!("[{}]", keys.join(", ")))
        .unwrap();
    f.core.item_disable(SAFARI).unwrap();
    let list = f.core.disabled_items().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].item_key, SAFARI);

    // A hand-edited list of 501 is refused.
    keys.push("\"apps:missing.500\"".to_owned());
    assert_eq!(
        f.core
            .setting_set("root.disabled", &format!("[{}]", keys.join(", ")))
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
}

#[test]
fn every_disable_able_plugin_draws_an_item_row() {
    let f = start("disable-item-row", |cfg| {
        cfg.settings_panes = true;
        cfg.timers = true;
        cfg.windows = true;
    });
    let qid = f.core.quicklink_add("Docs", "https://example.com").unwrap();
    let sid = f.core.snippet_add("Sig", ";sig", "Best").unwrap();
    let keys = [
        SAFARI.to_owned(),
        LOCK.to_owned(),
        format!("quicklinks:{qid}"),
        format!("snippets:{sid}"),
        "timers:pomodoro".to_owned(),
        "windows:left_half".to_owned(),
    ];
    for key in &keys {
        f.core.item_disable(key).unwrap();
    }
    let list = f.core.disabled_items().unwrap();
    assert_eq!(list.len(), keys.len());
    for item in &list {
        assert!(!item.is_missing, "{} was missing", item.item_key);
        assert!(!item.title.is_empty(), "{} had empty title", item.item_key);
        assert!(item.kind.is_some(), "{} had no kind", item.item_key);
    }
}

#[test]
fn disable_and_enable_write_one_typed_edit_and_not_found() {
    let f = start("disable-edit", |_| {});
    let before = config_text(&f.dir);
    let before_count = before.matches("# disabled = []").count();
    assert_eq!(before_count, 2);
    f.core.item_disable(SAFARI).unwrap();
    let after = config_text(&f.dir);
    assert_eq!(after.matches("# disabled = []").count(), 1);
    assert!(after.contains("disabled = [\"apps:com.apple.Safari\"]"));
    f.core.item_enable(SAFARI).unwrap();
    assert_eq!(
        f.core.item_enable(SAFARI).unwrap_err().kind(),
        ErrorKind::NotFound
    );
}

#[test]
fn removing_a_quicklink_cleans_the_disabled_list_and_id_is_not_reused() {
    let f = start("quicklink-cleanup", |_| {});
    let id1 = f
        .core
        .quicklink_add("First", "https://example.com/1")
        .unwrap();
    let key1 = format!("quicklinks:{id1}");
    f.core.item_disable(&key1).unwrap();
    f.core.quicklink_remove(id1).unwrap();
    assert_eq!(f.core.disabled_items().unwrap(), []);

    // A hand-listed disabled quicklink id is never reused by a new quicklink.
    let reserved_id = id1 + 10;
    f.core
        .setting_set("root.disabled", &format!("[\"quicklinks:{reserved_id}\"]"))
        .unwrap();
    let id2 = f
        .core
        .quicklink_add("Second", "https://example.com/2")
        .unwrap();
    assert!(id2 > reserved_id, "id2={id2}, reserved={reserved_id}");
}

#[test]
fn forget_drops_frecency_and_picks_of_one_item() {
    let f = start("forget-one", |_| {});
    // Shorter title ("Slack") leads "Safari" before learning.
    assert_eq!(search(&f.core, &f.rx, "s").1[0], "Slack");
    pick(&f.core, &f.rx, "s", "Safari", Pick::Primary);
    assert_eq!(search(&f.core, &f.rx, "s").1[0], "Safari");

    // Works with learning off too.
    f.core.setting_set("core.learning", "false").unwrap();
    f.core.forget_ranking(SAFARI).unwrap();
    f.core.flush(Duration::from_secs(5)).unwrap();
    assert_eq!(search(&f.core, &f.rx, "s").1[0], "Slack");
    assert_eq!(search(&f.core, &f.rx, "safari").1[0], "Safari");
}

#[test]
fn the_row_controls_follow_the_flag_and_fit_the_cap() {
    let f_off = start("controls-off", |cfg| {
        cfg.app_actions = true;
        cfg.row_controls = false;
    });
    let (shown, _) = search(&f_off.core, &f_off.rx, "safari");
    let actions = f_off
        .core
        .row_actions(shown.query_no, shown.block_no, 0)
        .unwrap();
    assert!(!actions.iter().any(|a| matches!(
        a.kind,
        RowActionKind::DisableItem | RowActionKind::ResetRanking
    )));

    let f_on = start("controls-on", |cfg| {
        cfg.app_actions = true;
        cfg.row_controls = true;
    });
    f_on.core.pin_set(SAFARI, 0).unwrap();
    let (bytes, _) = f_on.core.home(&HomeRequest::default()).unwrap();
    let home = read_block(&bytes);
    let actions = f_on
        .core
        .row_actions(home.query_no, home.block_no, 0)
        .unwrap();
    assert!(actions.len() <= MAX_ROW_ACTIONS, "len={}", actions.len());
    let disable_at = actions
        .iter()
        .position(|a| a.kind == RowActionKind::DisableItem)
        .expect("Disable entry");
    let reset_at = actions
        .iter()
        .position(|a| a.kind == RowActionKind::ResetRanking)
        .expect("Reset Ranking entry");
    let move_up_at = actions
        .iter()
        .position(|a| a.kind == RowActionKind::MoveUp)
        .expect("Move Up entry");
    assert!(disable_at < reset_at && reset_at < move_up_at);

    // Non-learning calculator row gets neither Disable nor Reset Ranking.
    let (calc, _) = search(&f_on.core, &f_on.rx, "2+2");
    let calc_actions = f_on
        .core
        .row_actions(calc.query_no, calc.block_no, 0)
        .unwrap();
    assert!(!calc_actions.iter().any(|a| matches!(
        a.kind,
        RowActionKind::DisableItem | RowActionKind::ResetRanking
    )));
}

#[test]
fn pins_lead_the_empty_window_core_side() {
    let f = start("pins-lead", |_| {});
    let qid = f.core.quicklink_add("Docs", "https://example.com").unwrap();
    let qkey = format!("quicklinks:{qid}");
    f.core.pin_set(SAFARI, 0).unwrap();
    f.core.pin_set(LOCK, 1).unwrap();
    f.core.pin_set(&qkey, 2).unwrap();

    let (bytes, sections) = f.core.home(&HomeRequest::default()).unwrap();
    let home = read_block(&bytes);
    assert_eq!(sections.flash_rows, 0);
    assert_eq!(sections.pinned, 3);
    let lock_title = if cfg!(target_os = "windows") {
        "Lock"
    } else {
        "Lock Screen"
    };
    assert_eq!(
        home.rows
            .iter()
            .take(3)
            .map(|r| r.title.as_str())
            .collect::<Vec<_>>(),
        ["Safari", lock_title, "Docs"]
    );
    assert_eq!(home.rows[0].kind, RecordKind::App as u16);
    assert_eq!(home.rows[1].kind, RecordKind::Command as u16);
    assert_eq!(home.rows[2].kind, RecordKind::Quicklink as u16);
}
