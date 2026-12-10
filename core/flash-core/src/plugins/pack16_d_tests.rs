//! Integration tests for Pack-16D Workspaces scene launcher (`Scope::Workspaces`, `pack16_d`).

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use crate::abi::{Pick, PluginId, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::error::ErrorKind;
use crate::plugins::workspaces::parse_create_shorthand;
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

fn open_core(data_dir: &Path, pack16_d: bool) -> (Core, Receiver<Event>) {
    fs::create_dir_all(data_dir).unwrap();
    let (tx, rx) = mpsc::channel();
    let tx_lock = std::sync::Mutex::new(tx);
    let sink: EventSink = Arc::new(move |ev| {
        let _ = tx_lock.lock().unwrap().send(ev);
    });
    let core = Core::new(CoreConfig {
        data_dir: data_dir.to_path_buf(),
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(T0))),
        pack16_d,
        ..CoreConfig::default()
    })
    .expect("core starts");
    (core, rx)
}

fn search_rows(
    core: &Core,
    rx: &Receiver<Event>,
    scope: Scope,
    text: &str,
) -> (u64, u64, Vec<Row>) {
    let q = core
        .search(&SearchRequest {
            text,
            scope,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .expect("search succeeds");
    let deadline = Instant::now() + EVENT_WAIT;
    while let Ok(ev) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        if let Event::Results(raw) = ev {
            let block = read_block(&raw);
            if block.query_no == q {
                return (block.query_no, block.block_no, block.rows);
            }
        }
    }
    panic!("timed out waiting for block of {scope:?} query {text:?}");
}

#[test]
fn shorthand_parser_extracts_name_apps_urls_folders_layout_and_awake() {
    let spec = parse_create_shorthand(
        "new Deep Work | https://github.com | /Users/dev/proj | C:\\Dev | app:Code | layout:Coding | awake",
    )
    .expect("valid spec");
    assert_eq!(spec.name, "Deep Work");
    assert_eq!(spec.urls, vec!["https://github.com"]);
    assert_eq!(spec.folders, vec!["/Users/dev/proj", "C:\\Dev"]);
    assert_eq!(spec.apps, vec!["Code"]);
    assert_eq!(spec.window_layout.as_deref(), Some("Coding"));
    assert!(spec.keep_awake);
    assert!(parse_create_shorthand("   ").is_none());
}

#[test]
fn workspaces_scope_refused_and_command_hidden_when_flag_is_off() {
    let dir = temp_dir_in("flash-core-pack16d", "off");
    let (core, rx) = open_core(&dir, false);

    let err = core
        .search(&SearchRequest {
            text: "",
            scope: Scope::Workspaces,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);

    let (_, _, rows) = search_rows(&core, &rx, Scope::Root, "Workspaces");
    assert!(
        !rows.iter().any(|r| r.title == "Workspaces"),
        "Workspaces command should be hidden when pack16_d is false"
    );
}

#[test]
fn workspaces_create_persist_run_export_duplicate_and_delete_roundtrip() {
    let dir = temp_dir_in("flash-core-pack16d", "roundtrip");

    // 1. Open with pack16_d enabled, verify empty hint, create multi-step and single-step scenes.
    {
        let (core, rx) = open_core(&dir, true);

        let (q0, b0, empty_rows) = search_rows(&core, &rx, Scope::Workspaces, "");
        assert_eq!(empty_rows.len(), 1);
        assert_eq!(empty_rows[0].title, "No workspaces saved yet");
        let hint_act = core.activate(q0, b0, 0, Pick::Primary).expect("hint act");
        assert_eq!(hint_act, Action::SetQuery("new ".to_owned()));

        let (qc, bc, create_rows) = search_rows(
            &core,
            &rx,
            Scope::Workspaces,
            "new Deep Work | https://github.com | layout:Coding | awake",
        );
        assert_eq!(create_rows[0].title, "Create Workspace 'Deep Work'");
        let created = core.activate(qc, bc, 0, Pick::Primary).expect("create");
        assert!(matches!(created, Action::ShowMessage(ref s) if s.contains("Deep Work")));

        let (qu, bu, _) = search_rows(&core, &rx, Scope::Workspaces, "new Docs | https://docs.rs");
        let _ = core
            .activate(qu, bu, 0, Pick::Primary)
            .expect("create docs");
    }

    // 2. Re-open on same data_dir to verify persistence across restarts.
    let (core, rx) = open_core(&dir, true);
    let (ql, bl, list_rows) = search_rows(&core, &rx, Scope::Workspaces, "");
    assert_eq!(list_rows.len(), 2);
    assert_eq!(list_rows[0].title, "Deep Work");
    assert_eq!(list_rows[1].title, "Docs");

    // 3. Verify 4 row actions on a workspace row.
    let actions = core.row_actions(ql, bl, 0).expect("row actions");
    assert_eq!(actions.len(), 4);
    assert_eq!(actions[0].title, "Run Workspace");
    assert_eq!(actions[1].title, "Export Workspace JSON");
    assert_eq!(actions[2].title, "Duplicate Workspace");
    assert_eq!(actions[3].title, "Delete Workspace");

    // 4. Primary on multi-step -> ShowMessage; Primary on single-URL -> OpenUrl.
    let run_multi = core.activate(ql, bl, 0, Pick::Primary).expect("run multi");
    assert!(matches!(run_multi, Action::ShowMessage(ref s) if s.contains("Deep Work")));
    let run_url = core.activate(ql, bl, 1, Pick::Primary).expect("run url");
    assert_eq!(run_url, Action::OpenUrl("https://docs.rs".to_owned()));

    // 5. Alternate exports pretty JSON.
    let exported = core.activate(ql, bl, 0, Pick::Alternate).expect("export");
    match exported {
        Action::CopyText(json) => {
            assert!(json.contains("\"Deep Work\""));
            assert!(json.contains("https://github.com"));
            assert!(json.contains("\"Coding\""));
        }
        other => panic!("expected CopyText, got {other:?}"),
    }

    // 6. Action3 duplicates; Action4 deletes.
    let dup = core.activate(ql, bl, 0, Pick::Action3).expect("duplicate");
    assert!(matches!(dup, Action::ShowMessage(ref s) if s.contains("Deep Work Copy")));

    let (qd, bd, after_dup) = search_rows(&core, &rx, Scope::Workspaces, "Deep Work Copy");
    assert_eq!(after_dup[0].title, "Deep Work Copy");
    let del = core.activate(qd, bd, 0, Pick::Action4).expect("delete");
    assert!(matches!(del, Action::ShowMessage(ref s) if s.contains("Deleted workspace")));

    let (_, _, final_rows) = search_rows(&core, &rx, Scope::Workspaces, "");
    assert_eq!(final_rows.len(), 2);
    assert_eq!(PluginId::WORKSPACES, 72);
}
