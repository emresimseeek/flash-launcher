//! End-to-end tests for Pack-16 Batch 2e (`PACK16_F`): Floating Web Docs and Hyper Key.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event, EventSink};
use crate::error::Error;
use crate::plugins::hyperkey::HyperTargetKind;
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::start::{T0, temp_dir_in};
use crate::test_support::wait::EVENT_WAIT;

fn open_pack16_f_core(dir: &Path, enabled: bool, web_panel: bool) -> (Core, Receiver<Event>) {
    fs::create_dir_all(dir).expect("create data_dir");
    let (tx, rx) = mpsc::channel();
    let tx_lock = std::sync::Mutex::new(tx);
    let sink: EventSink = Arc::new(move |ev| {
        let _ = tx_lock.lock().unwrap().send(ev);
    });
    let core = Core::new(CoreConfig {
        data_dir: dir.to_path_buf(),
        events: Some(sink),
        clock: Some(Arc::new(CoreClock::fixed(T0))),
        pack16_f: enabled,
        web_panel,
        ..CoreConfig::default()
    })
    .expect("open core");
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
        .expect("search");
    let deadline = Instant::now() + EVENT_WAIT;
    while Instant::now() < deadline {
        let remain = deadline.saturating_duration_since(Instant::now());
        if let Ok(Event::Results(block)) = rx.recv_timeout(remain) {
            let parsed = read_block(&block);
            if parsed.query_no == q {
                return (q, parsed.block_no, parsed.rows);
            }
        }
    }
    panic!("timed out waiting for block {q}");
}

#[test]
fn pack16_f_scopes_are_gated_by_flag() {
    let dir = temp_dir_in("flash-core-pack16f", "gated");
    let (core, _rx) = open_pack16_f_core(&dir, false, false);
    for scope in [Scope::FloatingWebDocs, Scope::HyperKey] {
        let err = core
            .search(&SearchRequest {
                text: "",
                scope,
                limit: 0,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .expect_err("scope must be refused when pack16_f is off");
        assert!(matches!(err, Error::InvalidArgument { what: "scope" }));
    }
    core.shutdown();
}

#[test]
fn floating_web_docs_scope_is_retired_even_when_pack16_f_is_on() {
    let dir = temp_dir_in("flash-core-pack16f", "webdocs-retired");
    let (core, _rx) = open_pack16_f_core(&dir, true, true);
    let err = core
        .search(&SearchRequest {
            text: "",
            scope: Scope::FloatingWebDocs,
            limit: 0,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .expect_err("retired FloatingWebDocs scope must be refused");
    assert!(matches!(err, Error::InvalidArgument { what: "scope" }));
    core.shutdown();
}

#[test]
fn hyperkey_crud_toggle_resolution_and_persistence() {
    let dir = temp_dir_in("flash-core-pack16f", "hyperkey");
    let (core, rx) = open_pack16_f_core(&dir, true, true);

    let state = core.hyperkey_state().expect("hyperkey state");
    assert!(
        !state.is_enabled(),
        "Hyper Key must be opt-in off by default"
    );

    // Inline bind via query.
    let (q_bind, b_bind, rows_bind) = search_rows(
        &core,
        &rx,
        Scope::HyperKey,
        "bind g url https://github.com GitHub",
    );
    assert_eq!(rows_bind[0].title, "Bind Hyper+G -> GitHub");
    let msg = core
        .activate(q_bind, b_bind, 0, Pick::Primary)
        .expect("save bind");
    assert_eq!(
        msg,
        Action::ShowMessage("Bound Hyper+G -> GitHub".to_owned())
    );

    // Disabled -> resolve_action returns None.
    assert_eq!(state.resolve_action("g"), None);

    // Toggle enabled via row 0 in empty query.
    let (q_list, b_list, rows_list) = search_rows(&core, &rx, Scope::HyperKey, "");
    assert_eq!(rows_list.len(), 2);
    assert_eq!(rows_list[0].title, "Enable Hyper Key (Caps Lock)");
    let toggle_msg = core
        .activate(q_list, b_list, 0, Pick::Primary)
        .expect("toggle hyperkey");
    assert_eq!(
        toggle_msg,
        Action::ShowMessage("Hyper Key enabled (hold Caps Lock + key)".to_owned())
    );
    assert!(state.is_enabled());
    assert_eq!(
        state.resolve_action("G"),
        Some(Action::OpenUrl("https://github.com".to_owned()))
    );

    // Add a snippet binding and activate it.
    state
        .upsert(
            "s",
            HyperTargetKind::Snippet,
            "hello@flash.dev",
            Some("Email"),
        )
        .expect("upsert snippet");
    assert_eq!(
        state.resolve_action("s"),
        Some(Action::PasteText("hello@flash.dev".to_owned()))
    );

    // Activate binding row directly.
    let open_gh = core
        .activate(q_list, b_list, 1, Pick::Primary)
        .expect("activate binding");
    assert_eq!(open_gh, Action::OpenUrl("https://github.com".to_owned()));

    core.shutdown();

    // Persistence across restart.
    let (core2, _rx2) = open_pack16_f_core(&dir, true, true);
    let state2 = core2.hyperkey_state().expect("hyperkey state 2");
    assert!(state2.is_enabled());
    assert_eq!(state2.list().len(), 2);
    state2.remove("g").expect("remove g");
    assert_eq!(state2.list().len(), 1);
    core2.shutdown();
}
