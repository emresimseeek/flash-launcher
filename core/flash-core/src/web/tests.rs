//! Unit and integration tests for the web panel URL rules, history scope, quicklinks, fallbacks,
//! and privacy logging guarantees.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use flash_plugin_protocol::row::{Action as PluginAction, FollowUp, OpenUrlTarget};

use crate::abi::{
    Pick, QUICKLINK_OPENS_IN_DEFAULT, QUICKLINK_OPENS_IN_FLASH, RecordKind, Scope,
    WEB_VISIT_FLAG_TITLE_ONLY,
};
use crate::action::Action;
use crate::core::{Core, CoreConfig, Event};
use crate::error::Error;
use crate::export::ExportKind;
use crate::home::HomeRequest;
use crate::plugins::quicklinks::{QuicklinkInput, is_panel_template};
use crate::plugins::snippets::SnippetRenderRequest;
use crate::search::SearchRequest;
use crate::test_log;
use crate::test_support::block::{Block, read_block};

struct Collector {
    blocks: Mutex<Vec<Block>>,
    stale: Mutex<usize>,
}

impl Collector {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            blocks: Mutex::new(Vec::new()),
            stale: Mutex::new(0),
        })
    }

    fn wait_query(&self, query_no: u64) -> Block {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            {
                let guard = crate::sync::lock(&self.blocks);
                if let Some(block) = guard.iter().rev().find(|b| b.query_no == query_no) {
                    return block.clone();
                }
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for query {query_no}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Waits for a block of `query_no` with at least `min_rows` rows. History scope is
    /// fast-then-slow: before the view is built the fast pass posts an empty block and the rows
    /// arrive in a later block, so the first block seen is not the answer.
    fn wait_query_rows(&self, query_no: u64, min_rows: usize) -> Block {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let latest = {
                let guard = crate::sync::lock(&self.blocks);
                guard.iter().rev().find(|b| b.query_no == query_no).cloned()
            };
            if let Some(block) = latest
                && (block.rows.len() >= min_rows || std::time::Instant::now() >= deadline)
            {
                return block;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for query {query_no}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn stale_count(&self) -> usize {
        *crate::sync::lock(&self.stale)
    }

    fn wait_stale(&self, before: usize) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while self.stale_count() <= before {
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for ResultsStale"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

fn start_core(name: &str, web_panel: bool) -> (Core, Arc<Collector>, std::path::PathBuf) {
    let dir = flash_testkit::held("flash-core-web", name);
    let collector = Collector::new();
    let c = Arc::clone(&collector);
    let sink = Arc::new(move |event: Event| match event {
        Event::Results(bytes) => {
            crate::sync::lock(&c.blocks).push(read_block(&bytes));
        }
        Event::ResultsStale => {
            *crate::sync::lock(&c.stale) += 1;
        }
        _ => {}
    });
    let cfg = CoreConfig {
        data_dir: dir.clone(),
        events: Some(sink),
        fallbacks: true,
        seed_web_searches: true,
        web_panel,
        ..CoreConfig::default()
    };
    let core = Core::new(cfg).unwrap();
    (core, collector, dir)
}

fn req_root(text: &str) -> SearchRequest<'_> {
    SearchRequest {
        text,
        scope: Scope::Root,
        limit: 0,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    }
}

fn req_web_history(text: &str) -> SearchRequest<'_> {
    SearchRequest {
        text,
        scope: Scope::WebHistory,
        limit: 0,
        offset: 0,
        plugin: "",
        clip_kinds: 0,
        tag: "",
    }
}

const FLUSH_WAIT: Duration = Duration::from_secs(5);

#[test]
fn visit_normalization_title_only_refused_and_history_off() {
    let (core, sink, _dir) = start_core("visit-norm", true);
    core.test_set_clock(1_700_000_000_000).unwrap();

    core.web_visit("HTTPS://Example.COM:443/docs#intro", "Docs", 0)
        .unwrap();
    core.test_set_clock(1_700_000_001_000).unwrap();
    core.web_visit("https://example.com/docs#other", "", 0)
        .unwrap();
    core.test_set_clock(1_700_000_002_000).unwrap();
    core.web_visit(
        "https://example.com/docs",
        "Updated Docs",
        WEB_VISIT_FLAG_TITLE_ONLY,
    )
    .unwrap();
    // Refused address is silently ignored.
    core.web_visit("javascript:alert(1)", "Evil", 0).unwrap();
    // Long title is cut on a UTF-8 char boundary.
    let long_title = "é".repeat(600);
    core.test_set_clock(1_700_000_003_000).unwrap();
    core.web_visit("https://long.example/", &long_title, 0)
        .unwrap();
    core.flush(FLUSH_WAIT).unwrap();

    let q = core.search(&req_web_history("")).unwrap();
    let block = sink.wait_query_rows(q, 2);
    assert_eq!(block.rows.len(), 2);
    assert_eq!(block.rows[0].kind, RecordKind::WebPage as u16);
    assert!(block.rows[0].title.len() <= crate::web::HISTORY_TITLE_BYTES);
    assert_eq!(block.rows[0].icon_key, "https://long.example/");
    assert_eq!(block.rows[1].title, "Updated Docs");
    assert_eq!(block.rows[1].icon_key, "https://example.com/docs");

    // Primary opens in Flash, Alternate opens in Browser.
    let primary = core.activate(q, block.block_no, 1, Pick::Primary).unwrap();
    assert_eq!(
        primary,
        Action::OpenWebPanel("https://example.com/docs".to_owned())
    );
    let alt = core
        .activate(q, block.block_no, 1, Pick::Alternate)
        .unwrap();
    assert_eq!(alt, Action::OpenUrl("https://example.com/docs".to_owned()));

    // Turning `[web] history` off records nothing new.
    core.setting_set("web.history", "false").unwrap();
    core.web_visit("https://ignored.example/", "Ignored", 0)
        .unwrap();
    core.flush(FLUSH_WAIT).unwrap();
    let q2 = core.search(&req_web_history("")).unwrap();
    let block2 = sink.wait_query_rows(q2, 2);
    assert_eq!(block2.rows.len(), 2);
}

#[test]
fn view_lifecycle_stale_delete_clear_and_never_in_root() {
    let (core, sink, _dir) = start_core("view-life", true);
    core.test_set_clock(1_700_000_000_000).unwrap();
    core.web_visit("https://rust-lang.org/", "Rust Language", 0)
        .unwrap();
    core.test_set_clock(1_700_000_010_000).unwrap();
    core.web_visit("https://developer.mozilla.org/css", "Flexbox MDN", 0)
        .unwrap();
    core.flush(FLUSH_WAIT).unwrap();

    assert!(!core.web_history_has_view(), "unused scope holds no view");

    // History never answers in root search.
    let q_root = core.search(&req_root("Flexbox")).unwrap();
    let root_block = sink.wait_query(q_root);
    assert!(
        root_block
            .rows
            .iter()
            .all(|r| r.kind != RecordKind::WebPage as u16)
    );
    assert!(!core.web_history_has_view());

    // Entering scope builds the view.
    let q_scope = core.search(&req_web_history("flexbox")).unwrap();
    let scope_block = sink.wait_query_rows(q_scope, 1);
    assert_eq!(scope_block.rows.len(), 1);
    assert_eq!(scope_block.rows[0].title, "Flexbox MDN");
    assert!(core.web_history_has_view());

    // A visit while the view exists posts RESULTS_STALE.
    let stale_before = sink.stale_count();
    core.web_visit("https://docs.rs/", "Docs.rs", 0).unwrap();
    sink.wait_stale(stale_before);

    // Delete by id from item key.
    let key = core.row_item_key(q_scope, scope_block.block_no, 0).unwrap();
    let id: i64 = key.strip_prefix("webhistory:").unwrap().parse().unwrap();
    core.web_history_delete(id).unwrap();

    // Leaving scope via Home drops the view.
    let _ = core.home(&HomeRequest::default()).unwrap();
    assert!(!core.web_history_has_view());

    // Clear removes remaining entries and reports count.
    core.flush(FLUSH_WAIT).unwrap();
    let removed = core.web_history_clear().unwrap();
    assert_eq!(removed, 2);
}

#[test]
fn quicklinks_and_fallbacks_open_in_flash_and_round_trip() {
    let (core, sink, _dir) = start_core("ql-flash", true);
    let id = core
        .quicklink_put(&QuicklinkInput {
            id: 0,
            name: "mdn",
            link: "https://developer.mozilla.org/search?q={query}",
            open_with: "",
            tags: "",
            opens_in: QUICKLINK_OPENS_IN_FLASH,
            prefer_existing_tab: false,
        })
        .unwrap();
    let list = core.quicklinks().unwrap();
    let saved = list.iter().find(|q| q.id == id).unwrap();
    assert_eq!(saved.opens_in, QUICKLINK_OPENS_IN_FLASH);

    // Invalid opens_in: non-panel scheme or non-empty open_with refused.
    assert!(matches!(
        core.quicklink_put(&QuicklinkInput {
            id: 0,
            name: "bad",
            link: "mailto:a@b.c",
            open_with: "",
            tags: "",
            opens_in: QUICKLINK_OPENS_IN_FLASH,
            prefer_existing_tab: false,
        }),
        Err(Error::InvalidArgument { what: "opens_in" })
    ));
    assert!(matches!(
        core.quicklink_put(&QuicklinkInput {
            id: 0,
            name: "bad2",
            link: "https://example.com/",
            open_with: "com.apple.Safari",
            tags: "",
            opens_in: QUICKLINK_OPENS_IN_FLASH,
            prefer_existing_tab: false,
        }),
        Err(Error::InvalidArgument { what: "opens_in" })
    ));

    // Primary on opens_in=flash opens web panel; Alternate opens browser.
    let q = core.search(&req_root("mdn grid")).unwrap();
    let block = sink.wait_query(q);
    let idx = block
        .rows
        .iter()
        .position(|r| r.title == "mdn")
        .expect("mdn quicklink row");
    assert_eq!(
        core.activate(
            q,
            block.block_no,
            u32::try_from(idx).unwrap(),
            Pick::Primary
        )
        .unwrap(),
        Action::OpenWebPanel("https://developer.mozilla.org/search?q=grid".to_owned())
    );
    assert_eq!(
        core.activate(
            q,
            block.block_no,
            u32::try_from(idx).unwrap(),
            Pick::Alternate
        )
        .unwrap(),
        Action::OpenUrl("https://developer.mozilla.org/search?q=grid".to_owned())
    );

    // Seeded Google fallback: Primary opens browser, Alternate opens Flash web panel.
    let q_fb = core.search(&req_root("rustlang")).unwrap();
    let fb_block = sink.wait_query(q_fb);
    let g_idx = fb_block
        .rows
        .iter()
        .position(|r| r.title.contains("Google"))
        .expect("Google fallback row");
    let g_row = u32::try_from(g_idx).unwrap();
    assert!(matches!(
        core.activate(q_fb, fb_block.block_no, g_row, Pick::Primary)
            .unwrap(),
        Action::OpenUrl(_)
    ));
    assert!(matches!(
        core.activate(q_fb, fb_block.block_no, g_row, Pick::Alternate)
            .unwrap(),
        Action::OpenWebPanel(_)
    ));
}

#[test]
fn without_web_panel_flag_quicklinks_and_plugins_stay_in_browser() {
    let (core, sink, _dir) = start_core("no-flag", false);
    core.quicklink_put(&QuicklinkInput {
        id: 0,
        name: "docs",
        link: "https://example.com/?q={query}",
        open_with: "",
        tags: "",
        opens_in: QUICKLINK_OPENS_IN_DEFAULT,
        prefer_existing_tab: false,
    })
    .unwrap();
    let q = core.search(&req_root("docs hi")).unwrap();
    let block = sink.wait_query(q);
    let idx = block.rows.iter().position(|r| r.title == "docs").unwrap();
    assert_eq!(
        core.activate(
            q,
            block.block_no,
            u32::try_from(idx).unwrap(),
            Pick::Alternate
        )
        .unwrap(),
        Action::OpenUrl("https://example.com/?q=hi".to_owned())
    );
    assert!(matches!(
        core.search(&req_web_history("")),
        Err(Error::InvalidArgument { what: "scope" })
    ));

    // Plugin openUrl panel target: box is https-only; without flag opens browser.
    let local_http = PluginAction::OpenUrl {
        title: "Local".to_owned(),
        destructive: false,
        url: "http://localhost:3000/".to_owned(),
        target: OpenUrlTarget::Panel,
        meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
    };
    let box_https = FollowUp::OpenUrl {
        url: "https://docs.rs/".to_owned(),
        target: OpenUrlTarget::Panel,
    };
    assert!(matches!(
        crate::plugins::external::box_actions_resolve_test(&local_http, true, true),
        Err(Error::PluginRefused { .. })
    ));
    assert_eq!(
        crate::plugins::external::box_actions_resolve_test(&local_http, false, true).unwrap(),
        Action::OpenWebPanel("http://localhost:3000/".to_owned())
    );
    assert_eq!(
        crate::plugins::external::box_actions_resolve_test(&local_http, false, false).unwrap(),
        Action::OpenUrl("http://localhost:3000/".to_owned())
    );
    assert_eq!(
        crate::plugins::external::box_follow_up_test(box_https, true, true),
        Some(Action::OpenWebPanel("https://docs.rs/".to_owned()))
    );
}

#[test]
fn web_never_logs_addresses() {
    let cap = test_log::capture();
    let (core, _sink, _dir) = start_core("no-log", true);
    let secret_url = "https://secret-host-9911.example/private-path?token=xyz";
    let secret_title = "SecretPageTitle9911";
    let _ = core.web_check(secret_url).unwrap();
    core.web_visit(secret_url, secret_title, 0).unwrap();
    core.flush(FLUSH_WAIT).unwrap();
    let _ = core.web_history_clear().unwrap();

    for line in cap.all_lines() {
        assert!(!line.contains("secret-host-9911"), "logged host: {line}");
        assert!(!line.contains("private-path"), "logged path: {line}");
        assert!(!line.contains(secret_title), "logged title: {line}");
    }
}

#[test]
fn non_empty_web_history_sorts_newest_then_visits() {
    let (core, sink, _dir) = start_core("history-sort", true);

    core.test_set_clock(1_700_000_000_000).unwrap();
    core.web_visit("https://old-many.example/alpha", "Guide Alpha", 0)
        .unwrap();
    core.test_set_clock(1_700_000_000_001).unwrap();
    core.web_visit("https://old-many.example/alpha", "Guide Alpha", 0)
        .unwrap();
    core.test_set_clock(1_700_000_000_002).unwrap();
    core.web_visit("https://old-many.example/alpha", "Guide Alpha", 0)
        .unwrap();

    core.test_set_clock(1_700_000_010_000).unwrap();
    core.web_visit("https://mid-one.example/beta", "Guide Beta", 0)
        .unwrap();
    core.web_visit("https://mid-two.example/gamma", "Guide Gamma", 0)
        .unwrap();
    core.web_visit("https://mid-two.example/gamma", "Guide Gamma", 0)
        .unwrap();

    core.test_set_clock(1_700_000_020_000).unwrap();
    core.web_visit("https://new-one.example/delta", "Guide Delta", 0)
        .unwrap();
    core.flush(FLUSH_WAIT).unwrap();

    let q = core.search(&req_web_history("Guide")).unwrap();
    let block = sink.wait_query_rows(q, 4);
    let urls: Vec<&str> = block.rows.iter().map(|r| r.icon_key.as_str()).collect();
    assert_eq!(
        urls,
        vec![
            "https://new-one.example/delta",
            "https://mid-two.example/gamma",
            "https://mid-one.example/beta",
            "https://old-many.example/alpha",
        ]
    );
}

#[test]
fn visit_marks_stale_only_after_commit_and_drop_view_clears_ram() {
    let (core, sink, _dir) = start_core("stale-after-commit", true);
    core.test_set_clock(1_700_000_000_000).unwrap();
    core.web_visit("https://initial.example/one", "Initial", 0)
        .unwrap();
    core.flush(FLUSH_WAIT).unwrap();

    let q1 = core.search(&req_web_history("")).unwrap();
    let b1 = sink.wait_query_rows(q1, 1);
    assert_eq!(b1.rows.len(), 1);
    assert!(core.web_history_has_view());

    let before = sink.stale_count();
    core.test_set_clock(1_700_000_005_000).unwrap();
    core.web_visit("https://committed.example/two", "Committed", 0)
        .unwrap();
    sink.wait_stale(before);

    // Search immediately upon receiving ResultsStale without calling flush(): commit must be visible.
    let q2 = core.search(&req_web_history("")).unwrap();
    let b2 = sink.wait_query_rows(q2, 2);
    assert_eq!(b2.rows.len(), 2);
    assert_eq!(b2.rows[0].icon_key, "https://committed.example/two");

    core.scope_left(Scope::WebHistory).unwrap();
    assert!(!core.web_history_has_view());
}

#[test]
fn is_panel_template_and_quicklink_update_validate_opens_in() {
    assert!(!is_panel_template("https://docs.example.com/{unclosed"));
    assert!(!is_panel_template("http://{host}.local/app"));
    assert!(!is_panel_template("http://localhost:{port}/app"));
    assert!(is_panel_template("http://localhost:3000/{path}"));
    assert!(is_panel_template("https://example.com/{query}"));

    let (core, _sink, _dir) = start_core("ql-update", true);
    let id = core
        .quicklink_put(&QuicklinkInput {
            id: 0,
            name: "mdn",
            link: "https://developer.mozilla.org/search?q={query}",
            open_with: "",
            tags: "",
            opens_in: QUICKLINK_OPENS_IN_FLASH,
            prefer_existing_tab: false,
        })
        .unwrap();

    assert!(matches!(
        core.quicklink_update(id, "mdn", "mailto:a@b.c"),
        Err(Error::InvalidArgument { what: "opens_in" })
    ));
    assert!(matches!(
        core.quicklink_update(id, "mdn", "http://example.com/"),
        Err(Error::InvalidArgument { what: "opens_in" })
    ));
    core.quicklink_update(id, "mdn", "https://docs.example.com/?q={query}")
        .unwrap();
    let list = core.quicklinks().unwrap();
    let updated = list.iter().find(|q| q.id == id).unwrap();
    assert_eq!(updated.opens_in, QUICKLINK_OPENS_IN_FLASH);
}

#[test]
fn extended_quicklink_render_alt_pick_and_backup_preserve_opens_in() {
    let dir1 = flash_testkit::held("flash-core-web", "ext-ql-backup-1");
    let collector1 = Collector::new();
    let c1 = Arc::clone(&collector1);
    let core = Core::new(CoreConfig {
        data_dir: dir1,
        events: Some(Arc::new(move |event| match event {
            Event::Results(bytes) => crate::sync::lock(&c1.blocks).push(read_block(&bytes)),
            Event::ResultsStale => *crate::sync::lock(&c1.stale) += 1,
            _ => {}
        })),
        arguments: true,
        web_panel: true,
        random_key: Some([7; 32]),
        ..CoreConfig::default()
    })
    .unwrap();

    let id = core
        .quicklink_put(&QuicklinkInput {
            id: 0,
            name: "Dated Docs",
            link: "https://docs.example.com/?q={argument name=\"topic\"}&d={date}",
            open_with: "",
            tags: "",
            opens_in: QUICKLINK_OPENS_IN_FLASH,
            prefer_existing_tab: false,
        })
        .unwrap();

    let rendered = core
        .quicklink_render(
            id,
            &SnippetRenderRequest {
                flags: 0,
                utc_offset_s: 0,
                date_words: "",
                argument_values: Some(&["rust"]),
            },
        )
        .unwrap();
    assert_eq!(rendered.opens_in, QUICKLINK_OPENS_IN_FLASH);

    let q = core.search(&req_root("Dated Docs")).unwrap();
    let block = collector1.wait_query(q);
    let idx = block
        .rows
        .iter()
        .position(|r| r.title == "Dated Docs")
        .expect("Dated Docs quicklink");
    let row = u32::try_from(idx).unwrap();
    assert_eq!(
        core.activate(q, block.block_no, row, Pick::Primary)
            .unwrap(),
        Action::OpenQuicklink(format!("{id}\n"))
    );
    assert_eq!(
        core.activate(q, block.block_no, row, Pick::Alternate)
            .unwrap(),
        Action::OpenQuicklink(format!("{id}:alt\n"))
    );

    let exported = core.export(ExportKind::Backup).unwrap();
    let dir2 = flash_testkit::held("flash-core-web", "ext-ql-backup-2");
    let core2 = Core::new(CoreConfig {
        data_dir: dir2,
        arguments: true,
        web_panel: true,
        random_key: Some([7; 32]),
        ..CoreConfig::default()
    })
    .unwrap();
    let counts = core2.backup_restore(exported.bytes.as_bytes()).unwrap();
    assert_eq!(counts.added, 1);
    let restored = core2.quicklinks().unwrap();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].opens_in, QUICKLINK_OPENS_IN_FLASH);

    let bad_backup = exported.bytes.replace("\"opensIn\": 1", "\"opensIn\": 99");
    assert!(core2.backup_restore(bad_backup.as_bytes()).is_err());
}

#[test]
fn drop_view_during_in_flight_load_discards_snapshot_without_pinning_ram() {
    let dir = flash_testkit::held("flash-core-web", "drop-view-inflight");
    let hold_gate = dir.join("history-load-hold");
    let core = Arc::new(
        Core::new(CoreConfig {
            data_dir: dir,
            web_panel: true,
            ..CoreConfig::default()
        })
        .unwrap(),
    );
    core.test_set_clock(1_700_000_000_000).unwrap();
    core.web_visit("https://inflight.example/page", "InFlight Page", 0)
        .unwrap();
    core.flush(FLUSH_WAIT).unwrap();
    assert!(!core.web_history_has_view());

    core.web_history
        .as_ref()
        .unwrap()
        .set_load_hold(hold_gate.clone());
    crate::test_support::load_hold::hold(&hold_gate);

    let bg = Arc::clone(&core);
    let handle = std::thread::spawn(move || {
        let _ = bg.search(&req_web_history(""));
    });
    assert!(
        crate::test_support::load_hold::wait_until_waiting(
            &hold_gate,
            std::time::Duration::from_secs(5),
        ),
        "load_snapshot must pause inside in-flight SQLite build"
    );

    // Leave scope while loaded is still None and load_snapshot is mid-flight.
    core.scope_left(Scope::WebHistory).unwrap();
    crate::test_support::load_hold::release(&hold_gate);
    handle.join().unwrap();
    core.flush(FLUSH_WAIT).unwrap();

    assert!(
        !core.web_history_has_view(),
        "stale in-flight snapshot must not stay pinned in RAM after scope_left"
    );
}

#[test]
fn web_history_disabled_at_start_ignores_visits() {
    let dir = flash_testkit::held("flash-core-web", "history-off-at-start");
    std::fs::write(dir.join("config.toml"), "[web]\nhistory = false\n").unwrap();
    let collector = Collector::new();
    let c = Arc::clone(&collector);
    let sink = Arc::new(move |event: Event| {
        if let Event::Results(bytes) = event {
            crate::sync::lock(&c.blocks).push(read_block(&bytes));
        }
    });
    let core = Core::new(CoreConfig {
        data_dir: dir,
        events: Some(sink),
        web_panel: true,
        ..CoreConfig::default()
    })
    .unwrap();
    core.test_set_clock(1_700_000_000_000).unwrap();
    core.web_visit("https://disabled-start.example/page", "Should Not Save", 0)
        .unwrap();
    core.flush(FLUSH_WAIT).unwrap();

    let q = core.search(&req_web_history("")).unwrap();
    let block = collector.wait_query(q);
    assert!(
        block.rows.is_empty(),
        "[web] history = false from config.toml must disable recording on startup"
    );
}
