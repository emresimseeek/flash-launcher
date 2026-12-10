//! Unit tests for M5 multi-command plugins, persisted command metadata (`plugin_command_meta`),
//! inline arguments, `flash://plugin/...` deeplinks, plugin fallbacks, `PINNABLE`, and
//! `command.updateMetadata` / `command.launch` capabilities.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use flash_plugin_capabilities::system::{HandleTable, SystemCapContext};
use flash_plugin_protocol::capability::{CapMethod, ChannelKind};
use flash_plugin_protocol::commands::{
    CommandArgChoice, CommandArgKind, CommandArgument, CommandMode, CommandSpec,
};
use flash_plugin_protocol::manifest::{Manifest, Runtime};
use serde_json::json;

use super::commands_meta::{
    CommandCapsRefs, CommandMetaStore, build_command_rows, call_command_cap,
};
use super::config::folder_key;
use super::entries::InstalledView;
use super::installed::{Manifests, PluginEntry};
use super::service::{ExternalDeps, ExternalPlugins};
use crate::abi::PluginState;
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig};
use crate::plugin::PluginView;
use crate::plugins::external::test_support::{FakeHost, deps, path_str, plugin_folder};
use crate::plugins::external::wiring::DiskManifests;
use crate::test_support::fallbacks::fallback_list;

fn multi_cmd_manifest(id: &str) -> Manifest {
    Manifest {
        id: id.to_owned(),
        name: "GitHub".to_owned(),
        version: "1.0.0".to_owned(),
        description: "GitHub tools".to_owned(),
        author: "Acme".to_owned(),
        api: "1.0".to_owned(),
        platforms: None,
        keyword: None,
        icon: None,
        runtime: Some(Runtime::Node),
        main: Some("main.mjs".to_owned()),
        exec: None,
        permissions: None,
        settings: Vec::new(),
        menu_bar: None,
        oauth: None,
        instant: false,
        window: None,
        commands: vec![
            CommandSpec {
                id: "search-repos".to_owned(),
                title: "Search Repos".to_owned(),
                subtitle: Some("Browse GitHub repos".to_owned()),
                keyword: Some("ghr".to_owned()),
                mode: CommandMode::View,
                interval_minutes: None,
                arguments: vec![CommandArgument {
                    name: "org".to_owned(),
                    placeholder: "Organization".to_owned(),
                    kind: CommandArgKind::Dropdown,
                    required: true,
                    data: vec![CommandArgChoice {
                        title: "Acme".to_owned(),
                        value: "acme".to_owned(),
                    }],
                }],
                fallback: true,
                instant: false,
                window: None,
                settings: Vec::new(),
            },
            CommandSpec {
                id: "sync-prs".to_owned(),
                title: "Sync PRs".to_owned(),
                subtitle: None,
                keyword: None,
                mode: CommandMode::NoView,
                interval_minutes: Some(15),
                arguments: Vec::new(),
                fallback: false,
                instant: false,
                window: None,
                settings: Vec::new(),
            },
        ],
    }
}

fn ready_entry(id: &str, folder: &str) -> PluginEntry {
    PluginEntry {
        folder: folder.to_owned(),
        id: id.to_owned(),
        name: "GitHub".to_owned(),
        keyword: String::new(),
        keyword_folded: String::new(),
        description: "GitHub tools".to_owned(),
        icon_path: String::new(),
        state: PluginState::Ready,
        detail: String::new(),
        is_running: false,
        is_scripts: false,
        is_box: false,
        is_git: false,
        is_store: false,
        has_menu_bar: false,
        menu_bar_on: false,
        menu_bar_icon_path: String::new(),
        input_selection: false,
        input_clipboard: false,
        input_allowed: false,
        is_dev: false,
        has_sign_in: false,
        is_instant: false,
        window_preset: flash_plugin_protocol::pages::WindowPreset::Default,
        has_root_commands: false,
        version: "1.0.0".to_owned(),
        author: "Acme".to_owned(),
        source: String::new(),
        missing_setting_title: String::new(),
        rows: None,
    }
}

#[test]
fn build_command_rows_resolves_overrides_and_installed_view_maps_o1() {
    let manifest = Arc::new(multi_cmd_manifest("acme/github"));
    let mut entries = vec![ready_entry("acme/github", "/tmp/acme-github")];
    let mut manifests = Manifests::new();
    manifests.insert(folder_key("/tmp/acme-github"), Ok(manifest));

    let mut overrides = HashMap::new();
    overrides.insert(
        "acme/github#search-repos".to_owned(),
        "42 starred repos".to_owned(),
    );
    let mut used_kw = HashSet::new();
    let cmds = build_command_rows(&mut entries, &manifests, true, &overrides, &mut used_kw);

    assert!(entries[0].has_root_commands);
    assert!(!entries[0].has_entry_row());
    assert_eq!(cmds.len(), 2);
    assert_eq!(cmds[0].subtitle, "42 starred repos");
    assert_eq!(cmds[1].subtitle, "GitHub");

    let view = InstalledView::build_with_commands(entries, Vec::new(), cmds, None);
    assert!(view.is_dangling_ready());
    let slot = view.slot_of("acme/github#search-repos").expect("slot");
    let mut scratch = crate::plugin::RowScratch::default();
    let row = view
        .item_row_with_arg(slot, "flash", &mut scratch)
        .expect("row");
    assert_eq!(row.title, "Search Repos");
    assert_eq!(row.subtitle, "42 starred repos");
    assert_eq!(row.arg, "flash");

    // Loading entry marks view as not dangling-ready.
    let mut loading = ready_entry("acme/other", "/tmp/acme-other");
    loading.state = PluginState::Loading;
    let loading_view = InstalledView::build(vec![loading], Vec::new(), None);
    assert!(!loading_view.is_dangling_ready());
}

const MULTI_CMD_MANIFEST_JSON: &str = r#"{
    "id": "acme/github",
    "name": "GitHub",
    "version": "1.0.0",
    "description": "GitHub tools",
    "author": "Acme",
    "api": "1.0",
    "runtime": "node",
    "main": "main.mts",
    "commands": [
        {
            "id": "search-repos",
            "title": "Search Repos",
            "subtitle": "Browse GitHub repos",
            "keyword": "ghr",
            "mode": "view",
            "fallback": true,
            "arguments": [
                {
                    "name": "org",
                    "placeholder": "Organization",
                    "kind": "dropdown",
                    "required": true,
                    "data": [{ "title": "Acme", "value": "acme" }]
                }
            ]
        },
        {
            "id": "sync-prs",
            "title": "Sync PRs",
            "mode": "noView",
            "intervalMinutes": 15
        }
    ]
}"#;

#[test]
fn core_m5_deeplinks_pinning_arguments_command_run_and_fallbacks() {
    let dir = flash_testkit::Scratch::new("core", "m5_commands");
    let root = flash_testkit::Scratch::new("core", "m5_commands_plugins");
    let plugin_dir = plugin_folder(root.path(), "gh-plugin", MULTI_CMD_MANIFEST_JSON);
    let fake_host = Arc::new(FakeHost::default());

    let core = Core::with_external(
        CoreConfig {
            data_dir: dir.path().to_path_buf(),
            fallbacks: true,
            plugin_commands: true,
            arguments: true,
            random_key: Some([7u8; 32]),
            ..CoreConfig::default()
        },
        deps(&fake_host, Arc::new(DiskManifests)),
    )
    .expect("core");

    core.plugin_install(path_str(&plugin_dir)).expect("install");

    // 1. `flash://plugin/<author>/<name>/<cmd>?text=...` resolves to item link and carries arg!
    let parsed = core
        .link_parse("flash://plugin/acme/github/search-repos?text=rust")
        .expect("parse");
    assert_eq!(parsed.item_key, "plugins:acme/github#search-repos");
    assert_eq!(parsed.text, "rust");

    // 2. Pinning a plugin command succeeds (`"plugins"` in PINNABLE).
    core.pin_set("plugins:acme/github#search-repos", 0)
        .expect("pin plugin command");
    assert!(
        core.pins()
            .expect("pins")
            .iter()
            .any(|k| k == "plugins:acme/github#search-repos")
    );

    // 3. Inline argument declarations flow through `item_arguments`.
    let args = core
        .item_arguments("plugins:acme/github#search-repos")
        .expect("item_arguments");
    assert_eq!(args.len(), 1);
    assert_eq!(args[0].name, "Organization");
    assert_eq!(args[0].options, vec!["acme".to_owned()]);
    assert!(args[0].is_required);

    // 4. `plugin_command_run` enforces required arguments and returns OpenPlugin / Pending.
    assert!(
        core.plugin_command_run("acme/github", "search-repos", &[])
            .is_err()
    );
    let open = core
        .plugin_command_run("acme/github", "search-repos", &["acme"])
        .expect("run view cmd");
    assert_eq!(
        open,
        Action::OpenPlugin("acme/github#search-repos\n".to_owned())
    );

    let noview = core
        .plugin_command_run("acme/github", "sync-prs", &[])
        .expect("run noview cmd");
    assert_eq!(noview, Action::Pending);

    // 5. Fallback list includes `plugins:acme/github#search-repos`.
    let fallbacks = fallback_list(&core);
    assert!(
        fallbacks
            .iter()
            .any(|(key, _, _, _)| key == "plugins:acme/github#search-repos"),
        "expected plugin command in fallbacks: {fallbacks:?}"
    );

    // 6. Persisted `CommandMetaStore` round-trip in `flash.db`.
    let store = CommandMetaStore::new();
    store.set("acme/github", "search-repos", "Live Sub", 1000);
    assert_eq!(
        store
            .snapshot()
            .get("acme/github#search-repos")
            .map(String::as_str),
        Some("Live Sub")
    );
    store.set("acme/github", "search-repos", "", 2000);
    assert!(!store.snapshot().contains_key("acme/github#search-repos"));

    core.shutdown();
}

#[test]
fn launch_command_blocks_cross_plugin_without_permission_and_never_suggested_commands() {
    let dir = flash_testkit::Scratch::new("core", "m5_launch_guard");
    let ext = ExternalPlugins::new(ExternalDeps::production());
    let search = crate::search::Shared::new();
    let host: Arc<dyn flash_plugin_host::ProcessHost> = Arc::new(FakeHost::default());
    let refs = CommandCapsRefs {
        commands_enabled: true,
        external: Arc::downgrade(&ext),
        commands: None,
        search,
        clock: Arc::new(CoreClock::fixed(1_700_000_000_000)),
    };
    let handles = Arc::new(HandleTable::new());
    let data_dir = dir.path().to_path_buf();

    // Cross-plugin without `commands:launch` is DENIED.
    let ctx_no_perm = SystemCapContext {
        plugin_id: "me/caller",
        channel: ChannelKind::Box,
        data_dir: &data_dir,
        handles: &handles,
        can_launch_external: false,
    };
    let err = call_command_cap(
        &refs,
        &host,
        &ctx_no_perm,
        CapMethod::CommandLaunch,
        Some(&json!({ "plugin": "other/plugin", "command": "run" }).to_string()),
    )
    .unwrap_err();
    assert_eq!(err.code, flash_plugin_protocol::message::error_code::DENIED);

    // Even WITH `commands:launch`, destructive built-ins (`NEVER_SUGGESTED` / `NEVER_LINKED`) are DENIED.
    let ctx_perm = SystemCapContext {
        plugin_id: "me/caller",
        channel: ChannelKind::Box,
        data_dir: &data_dir,
        handles: &handles,
        can_launch_external: true,
    };
    for forbidden in [
        "system.restart",
        "system.shut_down",
        "system.empty_trash",
        "system.quit_all_apps",
        "flash.quit",
    ] {
        let err = call_command_cap(
            &refs,
            &host,
            &ctx_perm,
            CapMethod::CommandLaunch,
            Some(&json!({ "plugin": "commands", "command": forbidden }).to_string()),
        )
        .unwrap_err();
        assert_eq!(
            err.code,
            flash_plugin_protocol::message::error_code::DENIED,
            "{forbidden} must be denied"
        );
    }
}

const MULTI_CMD_TOP_KEYWORD_MANIFEST_JSON: &str = r#"{
    "id": "flash/color-palette",
    "name": "Color Palette Studio",
    "version": "1.0.0",
    "description": "Palette tools",
    "author": "Flash",
    "api": "1.0",
    "keyword": "palette",
    "runtime": "node",
    "main": "main.mts",
    "commands": [
        {
            "id": "palette-scale",
            "title": "Color Scale Studio",
            "subtitle": "Generate tonal scales",
            "mode": "view"
        },
        {
            "id": "contrast",
            "title": "Contrast Checker",
            "keyword": "contrast",
            "mode": "view"
        }
    ]
}"#;

fn wait_query_block(rx: &std::sync::mpsc::Receiver<crate::core::Event>, want_qno: u64) -> u64 {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        if let Ok(crate::core::Event::Results(block)) =
            rx.recv_timeout(std::time::Duration::from_millis(50))
        {
            let qno = u64::from_le_bytes(block[8..16].try_into().unwrap());
            let bno = u64::from_le_bytes(block[24..32].try_into().unwrap());
            if qno == want_qno {
                return bno;
            }
        }
    }
    panic!("timed out waiting for block of query {want_qno}");
}

fn open_multi_cmd_core(
    tag: &str,
) -> (
    flash_testkit::Scratch,
    flash_testkit::Scratch,
    Core,
    std::sync::mpsc::Receiver<crate::core::Event>,
) {
    let dir = flash_testkit::Scratch::new("core", tag);
    let root = flash_testkit::Scratch::new("core", &format!("{tag}_plugins"));
    let plugin_dir = plugin_folder(
        root.path(),
        "color-palette",
        MULTI_CMD_TOP_KEYWORD_MANIFEST_JSON,
    );
    let fake_host = Arc::new(FakeHost::default());
    let (tx, rx) = std::sync::mpsc::channel();
    let sink: crate::core::EventSink = Arc::new(move |ev| {
        let _ = tx.send(ev);
    });
    let core = Core::with_external(
        CoreConfig {
            data_dir: dir.path().to_path_buf(),
            events: Some(sink),
            plugin_commands: true,
            plugin_views: true,
            plugin_rich_ui: true,
            ..CoreConfig::default()
        },
        deps(&fake_host, Arc::new(DiskManifests)),
    )
    .expect("core");
    core.plugin_install(path_str(&plugin_dir)).expect("install");
    (dir, root, core, rx)
}

#[test]
fn multi_command_inherits_top_level_keyword_and_resolves_plugin_level_alias_and_hotkey() {
    use crate::abi::{Pick, Scope};
    use crate::search::SearchRequest;

    let (_dir, _root, core, rx) = open_multi_cmd_core("m5_kw_alias_hotkey");

    // 1. Top-level manifest keyword "palette" is inherited by the first non-MenuBar command.
    let q_kw = core
        .search(&SearchRequest {
            text: "palette",
            scope: Scope::Root,
            limit: 20,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .expect("search palette");
    let b_kw = wait_query_block(&rx, q_kw);
    assert_eq!(
        core.row_item_key(q_kw, b_kw, 0).expect("row_key"),
        "plugins:flash/color-palette#palette-scale"
    );

    let q_arg = core
        .search(&SearchRequest {
            text: "palette #635845",
            scope: Scope::Root,
            limit: 20,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .expect("search palette with arg");
    let b_arg = wait_query_block(&rx, q_arg);
    assert_eq!(
        core.row_item_key(q_arg, b_arg, 0).expect("row_key"),
        "plugins:flash/color-palette#palette-scale"
    );
    let opened = core
        .activate(q_arg, b_arg, 0, Pick::Primary)
        .expect("activate keyword+arg");
    assert_eq!(
        opened,
        Action::OpenPlugin("flash/color-palette#palette-scale\n#635845".to_owned())
    );

    // 2. Plugin-level alias (`plugins:<pluginId>`) resolves to the first root command.
    core.alias_add("plugins:flash/color-palette", "cpal")
        .expect("add plugin-level alias");
    let q_alias = core
        .search(&SearchRequest {
            text: "cpal",
            scope: Scope::Root,
            limit: 20,
            offset: 0,
            plugin: "",
            clip_kinds: 0,
            tag: "",
        })
        .expect("search alias");
    let b_alias = wait_query_block(&rx, q_alias);
    assert_eq!(
        core.row_item_key(q_alias, b_alias, 0)
            .expect("alias row_key"),
        "plugins:flash/color-palette#palette-scale"
    );

    // 3. Plugin-level hotkey (`plugins:<pluginId>`) activates the first root command.
    core.hotkey_set("plugins:flash/color-palette", "F8")
        .expect("set plugin-level hotkey");
    let action = core.hotkey_fired("F8").expect("fire plugin-level hotkey");
    assert_eq!(
        action,
        Action::OpenPlugin("flash/color-palette#palette-scale\n".to_owned())
    );

    core.shutdown();
}

#[test]
fn multi_command_scope_preserves_dashboard_layout_images_and_pages() {
    use crate::abi::Scope;
    use crate::abi_pages::{LayoutKind, PageKind};
    use crate::search::SearchRequest;

    let (_dir, _root, core, rx) = open_multi_cmd_core("m5_dash_img_page");

    let dashboard_json = r#"{
        "layout": {"kind": "dashboard", "columns": 3},
        "hero": "m1",
        "rows": [
            {"id": "m1", "title": "Luminance", "subtitle": "Warm Taupe", "metric": {"value": "11.4%", "progress": 0.45, "tone": "accent", "series": [10, 20, 35, 50, 75]}}
        ]
    }"#;
    core.test_plugin_feed("flash/color-palette#palette-scale", "query", dashboard_json)
        .expect("feed dashboard query");

    let q_scope = core
        .search(&SearchRequest {
            text: "#635845",
            scope: Scope::Plugin,
            limit: 20,
            offset: 0,
            plugin: "flash/color-palette#palette-scale",
            clip_kinds: 0,
            tag: "",
        })
        .expect("search plugin scope");
    let b_scope = wait_query_block(&rx, q_scope);
    let (layout_info, layout_bytes) = core
        .block_layout(q_scope, b_scope)
        .expect("block_layout for multi-command scope");
    assert_eq!(layout_info.kind, LayoutKind::Dashboard);
    assert_eq!(layout_info.columns, 3);
    assert!(
        layout_bytes.is_some_and(|b| !b.is_empty()),
        "expected Hero/Metric/Sparkline layout records for multi-command scope"
    );

    // `plugin_image_open` with `<pluginId>#<cmdId>` resolves base plugin instead of NotFound.
    let img_res = core
        .plugin_image_open("flash/color-palette#palette-scale", "missing.png")
        .expect("image_open resolves base plugin");
    assert_ne!(img_res.state, crate::abi_pages::ImageState::Ready);

    // Pushed page queried/read with `<pluginId>#<cmdId>` resolves base plugin's page stack.
    let push_json = r###"{"then":{"kind":"push","view":{"kind":"detail","id":"d1","title":"Scale Detail","markdown":"## Scale"}}}"###;
    core.test_plugin_feed("flash/color-palette#palette-scale", "action", push_json)
        .expect("feed push page");
    let (page_info, _) = core
        .page_get("flash/color-palette#palette-scale", 1)
        .expect("page_get resolves base plugin");
    assert_eq!(page_info.kind, PageKind::Detail);
    assert_eq!(page_info.page_no, 1);

    core.shutdown();
}
