//! config.toml end to end inside the core.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flash_search::{Hit, Query, Sink};
use serde::Deserialize;

use crate::abi::{Pick, SettingKind};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, DeveloperModeHook};
use crate::error::{Error, ErrorKind};
use crate::image_text::TEXT_IN_IMAGES_SCHEMA;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch};
use crate::settings::{
    AGENTS_SCHEMA, AI_ROUTING_SCHEMA, AI_SCHEMA, AUTO_QUIT_SCHEMA, BACKUP_SCHEMA,
    BROWSER_EXTENSION_SCHEMA, BYO_SYNC_SCHEMA, CLIPBOARD_HISTORY_SCHEMA, CLOUD_SCHEMA,
    COMMANDS_SCHEMA, CORE_SCHEMA, DICTATION_LOCALE_SCHEMA, DICTATION_SCHEMA,
    DICTATION_SMART_SCHEMA, FOCUS_SCHEMA, HOME_SCHEMA, HYPERKEY_SCHEMA, LAUNCHER_SCHEMA,
    MCP_SCHEMA, NETWORK_SCHEMA, NOTES_SCHEMA, PASTE_SCHEMA, QUICKLINKS_SCHEMA, ROOT_SCHEMA,
    SYNC_E2EE_SCHEMA, SYNC_SCHEMA, Schema, SettingDescriptor, SyncRule, THEME_STUDIO_SCHEMA,
    UI_SCHEMA, Value, WIDGETS_LAYOUT_SCHEMA, WIDGETS_SCHEMA, Warning, default_file, parse,
};
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::start::{T0, temp_dir};
use crate::test_support::wait::{barrier, wait_for, wait_until};

fn at_most_a_thousand(value: &Value) -> Result<(), &'static str> {
    match value.as_integer() {
        Some(n) if (0..=1000).contains(&n) => Ok(()),
        _ => Err("must be between 0 and 1000"),
    }
}

static TEST_SCHEMA: Schema = Schema {
    section: "test",
    settings: &[
        SettingDescriptor {
            key: "flag",
            kind: SettingKind::Bool,
            default: "false",
            doc: "A switch.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "count",
            kind: SettingKind::Integer,
            default: "10",
            doc: "A number of things.",
            check: Some(at_most_a_thousand),
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "ratio",
            kind: SettingKind::Float,
            default: "0.5",
            doc: "A share.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "name",
            kind: SettingKind::String,
            default: "\"flash\"",
            doc: "A name.",
            check: None,
            sync: SyncRule::PLAIN,
        },
        SettingDescriptor {
            key: "tags",
            kind: SettingKind::StringList,
            default: "[\"a\", \"b\"]",
            doc: "Some tags.",
            check: None,
            sync: SyncRule::PLAIN,
        },
    ],
    check: None,
};

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
struct TestSettings {
    flag: bool,
    count: i64,
    ratio: f64,
    name: String,
    tags: Vec<String>,
}

/// Declares `[test]` and records what it is told.
#[derive(Default)]
struct SettingsPlugin {
    heard: Mutex<Vec<TestSettings>>,
}

struct NoView;

impl PluginView for NoView {
    fn search<'v>(&'v self, _q: &mut Query<'_>, _out: &mut Sink<'v>) {}
    fn row<'a>(
        &'a self,
        _hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        None
    }
}

impl Plugin for SettingsPlugin {
    fn id(&self) -> u16 {
        11
    }
    fn name(&self) -> &'static str {
        "test"
    }
    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(NoView)
    }
    fn activate(&self, _stable_id: &str, _arg: &str, _pick: Pick) -> Result<Action, Error> {
        Ok(Action::None)
    }
    fn settings(&self) -> Option<&'static Schema> {
        Some(&TEST_SCHEMA)
    }
    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        if let PluginEvent::SettingsChanged { section, values } = event {
            assert_eq!(*section, "test");
            let typed = crate::settings::typed::<TestSettings>(values).unwrap();
            self.heard.lock().unwrap().push(typed);
        }
        Ok(Reply::None)
    }
}

// The service always reads the core-owned sections first: [core], then [commands].
// The order the core registers them in: its own two, the plugins, then the empty window's two.
const SCHEMAS: &[&Schema] = &[
    &CORE_SCHEMA,
    &COMMANDS_SCHEMA,
    &TEST_SCHEMA,
    &UI_SCHEMA,
    &HOME_SCHEMA,
    &ROOT_SCHEMA,
    &LAUNCHER_SCHEMA,
    &NETWORK_SCHEMA,
    &CLOUD_SCHEMA,
    &SYNC_SCHEMA,
    &TEXT_IN_IMAGES_SCHEMA,
    &HYPERKEY_SCHEMA,
    &AUTO_QUIT_SCHEMA,
    &NOTES_SCHEMA,
    &QUICKLINKS_SCHEMA,
    &PASTE_SCHEMA,
    &CLIPBOARD_HISTORY_SCHEMA,
    &FOCUS_SCHEMA,
    &DICTATION_SCHEMA,
    &AI_SCHEMA,
    &MCP_SCHEMA,
    &BROWSER_EXTENSION_SCHEMA,
    &THEME_STUDIO_SCHEMA,
    &WIDGETS_SCHEMA,
    &BACKUP_SCHEMA,
    &BYO_SYNC_SCHEMA,
    &SYNC_E2EE_SCHEMA,
    &DICTATION_LOCALE_SCHEMA,
    &AI_ROUTING_SCHEMA,
    &WIDGETS_LAYOUT_SCHEMA,
    &AGENTS_SCHEMA,
    &DICTATION_SMART_SCHEMA,
];

struct Fixture {
    core: Core,
    rx: Receiver<Got>,
    plugin: Arc<SettingsPlugin>,
    dir: std::path::PathBuf,
    modes: Arc<Mutex<Vec<bool>>>,
}

fn start(name: &str, file: Option<&str>) -> Fixture {
    let dir = temp_dir(name);
    std::fs::create_dir_all(&dir).unwrap();
    if let Some(text) = file {
        std::fs::write(dir.join("config.toml"), text).unwrap();
    }
    restart(&dir)
}

fn restart(dir: &Path) -> Fixture {
    let (sink, rx) = channel_sink();
    let plugin = Arc::new(SettingsPlugin::default());
    let modes = Arc::new(Mutex::new(Vec::new()));
    let hook: DeveloperModeHook = {
        let modes = Arc::clone(&modes);
        Arc::new(move |on| modes.lock().unwrap().push(on))
    };
    let core = Core::with_plugins(
        CoreConfig {
            data_dir: dir.to_owned(),
            events: Some(sink),
            clock: Some(Arc::new(CoreClock::fixed(T0))),
            developer_mode: Some(hook),
            ..CoreConfig::default()
        },
        vec![Arc::clone(&plugin) as Arc<dyn Plugin>],
    )
    .unwrap();
    Fixture {
        core,
        rx,
        plugin,
        dir: dir.to_owned(),
        modes,
    }
}

fn file(f: &Fixture) -> String {
    std::fs::read_to_string(f.dir.join("config.toml")).unwrap()
}

fn settings_changed(rx: &Receiver<Got>, section: &'static str) {
    wait_for(rx, |g| matches!(g, Got::Settings(s) if *s == section));
}

fn config_error(rx: &Receiver<Got>) -> String {
    match wait_for(rx, |g| matches!(g, Got::Error { .. })) {
        Got::Error { kind, message, .. } => {
            assert_eq!(kind, ErrorKind::ConfigInvalid);
            message
        }
        other => panic!("{other:?}"),
    }
}

fn wait_reload(core: &Core, after: u64) {
    wait_until("config watcher reload", || {
        core.watcher_reloads().unwrap() > after
    });
}

fn count_settings(events: &[Got]) -> usize {
    events
        .iter()
        .filter(|g| matches!(g, Got::Settings(_)))
        .count()
}

// Replaces config.toml the way most editors save: write a sibling, then rename it over.
fn save_by_rename(dir: &Path, text: &str) {
    let tmp = dir.join("config.toml.edit~");
    std::fs::write(&tmp, text).unwrap();
    std::fs::rename(&tmp, dir.join("config.toml")).unwrap();
}

// --- the model ------------------------------------------------------------------------------------

#[test]
fn the_first_run_writes_the_commented_default_file() {
    let f = start("first-run", None);
    let text = file(&f);
    assert_eq!(text, default_file(SCHEMAS));
    assert!(text.contains("[core]\n# Write debug detail"));
    assert!(text.contains("# developer_mode = false\n"));
    assert!(text.contains("[test]\n# A switch.\n# flag = false\n"));
    let (snapshot, warnings) = parse(&text, SCHEMAS).unwrap();
    assert_eq!(warnings.len(), 0);
    let (defaults, _) = parse("", SCHEMAS).unwrap();
    assert_eq!(snapshot, defaults);
    for (key, value) in [
        ("core.developer_mode", "false"),
        ("test.flag", "false"),
        ("test.count", "10"),
        ("test.ratio", "0.5"),
        ("test.name", "\"flash\""),
        ("test.tags", "[\"a\", \"b\"]"),
    ] {
        assert_eq!(f.core.setting_get(key).unwrap(), value, "{key}");
    }
    assert!(barrier(&f.core, &f.rx).is_empty());
}

#[test]
fn unknown_sections_and_keys_are_warnings() {
    let text = "[core]\ndeveloper_mode = true\nlater = 1\n\n[plugins_from_the_future]\nx = 1\n";
    let (snapshot, warnings) = parse(text, SCHEMAS).unwrap();
    assert!(snapshot.core().developer_mode);
    assert_eq!(
        warnings,
        [
            Warning {
                key_path: "core.later".into(),
                line: 3
            },
            Warning {
                key_path: "plugins_from_the_future".into(),
                line: 5
            },
        ]
    );
}

#[test]
fn a_wrong_kind_names_its_line_and_column() {
    let text = "# settings\n[core]\ndeveloper_mode = 5\n";
    let err = parse(text, SCHEMAS).unwrap_err();
    assert!(
        matches!(&err, Error::ConfigInvalid { line: 3, column: 18, reason } if reason == "core.developer_mode must be a boolean"),
        "{err:?}"
    );
    assert_eq!(
        err.to_string(),
        "config.toml line 3: core.developer_mode must be a boolean"
    );
    assert_eq!(err.details(), "line 3, column 18");
    let err = parse("[test]\ncount = 5000\n", SCHEMAS).unwrap_err();
    assert!(
        matches!(&err, Error::ConfigInvalid { line: 2, reason, .. } if reason == "test.count: must be between 0 and 1000"),
        "{err:?}"
    );
    let err = parse("[test]\ntags = [\"a\", 1]\n", SCHEMAS).unwrap_err();
    assert!(
        matches!(err, Error::ConfigInvalid { line: 2, .. }),
        "{err:?}"
    );
    let err = parse("[core\n", SCHEMAS).unwrap_err();
    assert!(
        matches!(err, Error::ConfigInvalid { line: 1, .. }),
        "{err:?}"
    );
    // An integer is read as a float.
    let (snapshot, _) = parse("[test]\nratio = 2\n", SCHEMAS).unwrap();
    assert_eq!(snapshot.get("test.ratio").unwrap(), "2.0");
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "asserts the full ordered descriptor table across all core sections"
)]
fn descriptors_come_core_first_then_plugins_in_declared_order() {
    let f = start("descriptors", None);
    let keys: Vec<String> = f
        .core
        .setting_descriptors()
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    assert_eq!(
        keys,
        [
            "core.developer_mode",
            // The second [core] key.
            "core.learning",
            "commands.launcher_hotkey",
            "commands.hotkeys",
            "commands.aliases",
            "test.flag",
            "test.count",
            "test.ratio",
            "test.name",
            "test.tags",
            // The empty window's sections come after every plugin, so the indexes above stay.
            "ui.appearance",
            "ui.window_mode",
            "ui.suggestions",
            "ui.suggestion_count",
            "ui.theme",
            "ui.accent",
            "ui.window_size",
            "home.pins",
            "home.hidden",
            "root.sources_off",
            "root.sensitivity",
            "root.disabled",
            "launcher.navigation_keys",
            "launcher.show_on",
            "launcher.pop_to_root_seconds",
            "launcher.input_source_macos",
            "launcher.escape_behavior",
            "network.proxy",
            "cloud.origin",
            "sync.enabled",
            "sync.settings",
            "sync.snippets",
            "sync.quicklinks",
            "sync.plugins",
            "text_in_images.enabled",
            "hyperkey.enabled",
            "hyperkey.tap_action",
            "hyperkey.include_shift",
            "auto_quit.enabled",
            "auto_quit.idle_minutes",
            "auto_quit.excluded_apps",
            "auto_quit.app_timeouts",
            "notes.hide_when_sharing",
            "notes.move_checked_tasks_down",
            "notes.show_pinned_in_root",
            "quicklinks.favicon_provider",
            "quicklinks.pass_selected_text",
            "paste.app_shortcuts",
            "clipboard_history.retention_days",
            "clipboard_history.encrypt_at_rest",
            "clipboard_history.app_tags",
            "focus.default_duration_min",
            "focus.default_mode",
            "focus.snooze_policy",
            "focus.restore_terminated_apps",
            "focus.pair_focus_dimmer",
            "focus.pair_ambient_noise",
            "focus.pair_pomodoro",
            "focus.show_menubar_countdown",
            "dictation.enabled",
            "dictation.engine",
            "dictation.whisper_model",
            "dictation.hotkey_mode",
            "dictation.duck_audio",
            "dictation.keep_history",
            "dictation.auto_styling",
            "dictation.vocabulary",
            "dictation.app_styles",
            "dictation.live_typing",
            "ai.enabled",
            "ai.default_provider",
            "ai.default_model",
            "ai.quick_ai_tab",
            "ai.temperature",
            "ai.reasoning_effort",
            "ai.ollama_url",
            "ai.lmstudio_url",
            "ai.mlx_url",
            "ai.profile",
            "ai.memory_enabled",
            "ai.system_prompt",
            "mcp.enabled",
            "mcp.gateway_autostart",
            "mcp.bind_host",
            "mcp.port",
            "mcp.require_auth",
            "mcp.local_server_enabled",
            "mcp.local_server_write_enabled",
            "mcp.ai_tools_enabled",
            "mcp.capture_mode",
            "mcp.config_path",
            "browser.enabled",
            "browser.allow_page_content",
            "browser.allow_incognito_context",
            "browser.focus_website_blocking",
            "browser.prefer_existing_tab_match",
            "browser.sensitive_domains",
            "theme_studio.active_theme_id",
            "theme_studio.live_preview",
            "widgets.enabled",
            "widgets.order",
            "widgets.compact",
            "widgets.show_shortcuts",
            "widgets.plugin_slots",
            "backup.enabled",
            "backup.schedule",
            "backup.directory",
            "backup.keep_last_n",
            "backup.skip_on_battery",
            "byo_sync.enabled",
            "byo_sync.folder",
            "byo_sync.auto_watch",
            "byo_sync.settings",
            "byo_sync.snippets",
            "byo_sync.quicklinks",
            "byo_sync.notes",
            "byo_sync.themes",
            "byo_sync.ai_commands",
            "sync_e2ee.enabled",
            "sync_e2ee.key_fingerprint",
            "dictation_locale.language",
            "ai_routing.quick_provider",
            "ai_routing.quick_model",
            "ai_routing.quick_prefix_enabled",
            "ai_routing.quick_inline_mode",
            "ai_routing.custom_openai_name",
            "ai_routing.custom_openai_url",
            "ai_routing.chat_pinned",
            "ai_routing.chat_send_on_enter",
            "ai_routing.auto_mcp_tools",
            "ai_routing.mcp_allow_readonly_session",
            "widgets_layout.layout",
            "widgets_layout.shortcut_display",
            "widgets_layout.sizes",
            "widgets_layout.config",
            "agents.enabled",
            "agents.default_driver",
            "agents.default_provider",
            "agents.default_model",
            "agents.default_worktree_mode",
            "agents.default_approval_policy",
            "agents.max_concurrent_runs",
            "agents.max_steps_per_run",
            "agents.step_timeout_ms",
            "agents.run_timeout_ms",
            "agents.retention_days",
            "agents.ambient_hud_enabled",
            "agents.mcp_bridge_enabled",
            "agents.acp_binary",
            "agents.acp_args",
            "agents.remote_daemon_enabled",
            "agents.remote_daemon_port",
            "agents.remote_tailscale_port",
            "agents.remote_policy_ceiling",
            "agents.remote_auto_wake_parent",
            "dictation_smart.phonetic_correction",
            "dictation_smart.auto_context",
            "dictation_smart.ai_cleanup",
            "dictation_smart.auto_download_turbo",
            "dictation_smart.replacements",
        ]
    );
    let (key, desc) = f.core.setting_descriptor(0).unwrap();
    assert_eq!(
        (key, desc.kind, desc.default),
        ("core.developer_mode", SettingKind::Bool, "false")
    );
    // Every index after core.developer_mode moves by one.
    let (key, desc) = f.core.setting_descriptor(1).unwrap();
    assert_eq!(
        (key, desc.kind, desc.default),
        ("core.learning", SettingKind::Bool, "true")
    );
    let (key, desc) = f.core.setting_descriptor(3).unwrap();
    assert_eq!(
        (key, desc.kind),
        ("commands.hotkeys", SettingKind::StringMap)
    );
    let (last_key, _) = f.core.setting_descriptor(21).unwrap();
    assert_eq!(last_key, "root.disabled");
    assert!(f.core.setting_descriptor(keys.len()).is_none());
}

#[test]
fn unknown_keys_are_not_found() {
    let f = start("get-set-not-found", None);
    let kind = |r: Result<String, Error>| r.map_err(|e| e.kind());
    assert_eq!(
        kind(f.core.setting_get("core.nope")),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(kind(f.core.setting_get("nope.x")), Err(ErrorKind::NotFound));
    assert_eq!(
        f.core
            .setting_set("core.nope", "true")
            .map_err(|e| e.kind()),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(
        file(&f),
        default_file(SCHEMAS),
        "refused sets change nothing"
    );
}

#[test]
fn bad_keys_and_values_are_invalid_and_change_nothing() {
    let f = start("get-set-invalid", None);
    let kind = |r: Result<String, Error>| r.map_err(|e| e.kind());
    assert_eq!(
        kind(f.core.setting_get("core")),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(
        kind(f.core.setting_get(&"k".repeat(257))),
        Err(ErrorKind::InvalidArgument)
    );
    let set = |k: &str, v: &str| f.core.setting_set(k, v).map_err(|e| e.kind());
    assert_eq!(
        set("core.developer_mode", "\"yes\""),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(
        set("core.developer_mode", "tru"),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(set("test.count", "5000"), Err(ErrorKind::InvalidArgument));
    assert_eq!(
        set("test.name", &format!("\"{}\"", "x".repeat(70_000))),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(
        file(&f),
        default_file(SCHEMAS),
        "refused sets change nothing"
    );
}

// --- start-up and hand edits -----------------------------------------------------------------------

#[test]
fn a_broken_file_at_start_gives_defaults_and_one_notice() {
    let broken = "[core]\ndeveloper_mode = maybe\n";
    let f = start("broken-at-start", Some(broken));
    assert_eq!(file(&f), broken);
    assert_eq!(f.core.setting_get("core.developer_mode").unwrap(), "false");
    let message = config_error(&f.rx);
    assert!(message.starts_with("config.toml line 2"), "{message}");
    let events = barrier(&f.core, &f.rx);
    assert!(
        !events.iter().any(|g| matches!(g, Got::Error { .. })),
        "{events:?}"
    );
    assert_eq!(*f.modes.lock().unwrap(), [false]);
}

#[test]
fn a_broken_hand_edit_keeps_the_last_good_settings() {
    let f = start("broken-later", Some("[core]\ndeveloper_mode = true\n"));
    assert_eq!(f.core.setting_get("core.developer_mode").unwrap(), "true");
    save_by_rename(&f.dir, "[core]\ndeveloper_mode = true\n[test\n");
    let message = config_error(&f.rx);
    assert!(message.contains("line 3"), "{message}");
    assert_eq!(f.core.setting_get("core.developer_mode").unwrap(), "true");
    let events = barrier(&f.core, &f.rx);
    assert!(events.is_empty(), "{events:?}");
}

#[test]
fn an_atomic_rename_save_reloads() {
    let f = start("rename-save", None);
    save_by_rename(&f.dir, "[test]\ncount = 42\n");
    settings_changed(&f.rx, "test");
    assert_eq!(f.core.setting_get("test.count").unwrap(), "42");
    assert_eq!(f.plugin.heard.lock().unwrap().last().unwrap().count, 42);
}

#[test]
fn an_in_place_write_reloads() {
    let f = start("in-place", None);
    std::fs::write(f.dir.join("config.toml"), "[test]\nname = \"other\"\n").unwrap();
    settings_changed(&f.rx, "test");
    assert_eq!(f.core.setting_get("test.name").unwrap(), "\"other\"");
}

#[test]
fn delete_then_recreate_reloads() {
    let f = start("delete-recreate", None);
    let before = f.core.watcher_reloads().unwrap();
    std::fs::remove_file(f.dir.join("config.toml")).unwrap();
    wait_reload(&f.core, before);
    let events = barrier(&f.core, &f.rx);
    assert!(
        events.is_empty(),
        "a missing file keeps the settings quietly: {events:?}"
    );
    assert_eq!(f.core.setting_get("test.flag").unwrap(), "false");
    std::fs::write(f.dir.join("config.toml"), "[test]\nflag = true\n").unwrap();
    settings_changed(&f.rx, "test");
    assert_eq!(f.core.setting_get("test.flag").unwrap(), "true");
}

#[test]
fn a_comment_only_edit_posts_nothing() {
    let f = start("comment-only", Some("[test]\ncount = 3\n"));
    let before = f.core.watcher_reloads().unwrap();
    save_by_rename(&f.dir, "# a note\n[test]\ncount = 3 # still three\n");
    wait_reload(&f.core, before);
    let events = barrier(&f.core, &f.rx);
    assert_eq!(count_settings(&events), 0, "{events:?}");
    assert_eq!(f.plugin.heard.lock().unwrap().len(), 0);
}

#[test]
fn the_developer_mode_hook_follows_the_file() {
    let f = start("dev-mode-hook", None);
    assert_eq!(*f.modes.lock().unwrap(), [false]);
    save_by_rename(&f.dir, "[core]\ndeveloper_mode = true\n");
    settings_changed(&f.rx, "core");
    assert_eq!(*f.modes.lock().unwrap(), [false, true]);
    // The plugin's section did not change, so it heard nothing.
    assert!(f.plugin.heard.lock().unwrap().is_empty());
}

// --- setting_set ------------------------------------------------------------------------------------

#[test]
fn an_own_write_gives_exactly_one_notice() {
    let f = start("own-write", None);
    let before = f.core.watcher_reloads().unwrap();
    f.core.setting_set("core.developer_mode", "true").unwrap();
    settings_changed(&f.rx, "core");
    wait_reload(&f.core, before);
    let events = barrier(&f.core, &f.rx);
    assert_eq!(
        count_settings(&events),
        0,
        "the watcher repeated it: {events:?}"
    );
    assert_eq!(f.core.setting_get("core.developer_mode").unwrap(), "true");
    assert!(file(&f).contains("\ndeveloper_mode = true\n"));
    assert_eq!(*f.modes.lock().unwrap(), [false, true]);
    // The same value again still writes but posts nothing.
    let before = f.core.watcher_reloads().unwrap();
    f.core.setting_set("core.developer_mode", "true").unwrap();
    wait_reload(&f.core, before);
    let events = barrier(&f.core, &f.rx);
    assert_eq!(count_settings(&events), 0, "{events:?}");
}

#[test]
fn set_keeps_the_users_comments_and_order() {
    let user = "# my flash settings\n\n[test]\n# how many\ncount = 1 # keep small\nname = \"me\"\n\n[core]\n# Write debug detail to the log file while flash runs.\n# developer_mode = false\n";
    let f = start("set-keeps-comments", Some(user));
    f.core.setting_set("test.count", "7").unwrap();
    f.core.setting_set("test.tags", "[\"x\",\"y\"]").unwrap();
    f.core.setting_set("core.developer_mode", "true").unwrap();
    // The written key's commented default
    // line goes; its doc line stays.
    let expected = "# my flash settings\n\n[test]\n# how many\ncount = 7 # keep small\nname = \"me\"\ntags = [\"x\",\"y\"]\n\n[core]\ndeveloper_mode = true\n# Write debug detail to the log file while flash runs.\n";
    // The commented lines after an empty section belong to the text that follows it, so the new
    // key lands right under the header and the comments stay below it.
    assert_eq!(file(&f), expected);
    assert_eq!(f.core.setting_get("test.tags").unwrap(), "[\"x\", \"y\"]");
    assert!(!f.dir.join("config.toml.tmp").exists());
}

#[test]
fn set_refuses_to_overwrite_a_broken_file() {
    let broken = "[core]\ndeveloper_mode = \n";
    let f = start("set-on-broken", Some(broken));
    let err = f.core.setting_set("test.flag", "true").unwrap_err();
    assert!(
        matches!(err, Error::ConfigInvalid { line: 2, .. }),
        "{err:?}"
    );
    assert_eq!(file(&f), broken);
}

#[test]
fn settings_survive_a_restart() {
    let f = start("set-restart", None);
    f.core.setting_set("test.count", "99").unwrap();
    let dir = f.dir.clone();
    drop(f);
    let f = restart(&dir);
    assert_eq!(f.core.setting_get("test.count").unwrap(), "99");
}

#[test]
fn a_watcher_event_while_closing_is_harmless() {
    let f = start("close-during-edit", None);
    // Confirm the watcher is live before hammering the file during shutdown:
    // rapid writes faster than the 250 ms debounce can starve a reload on Windows.
    std::fs::write(f.dir.join("config.toml"), "[test]\ncount = 0\n").unwrap();
    wait_reload(&f.core, 0);
    let stop = Arc::new(AtomicBool::new(false));
    let writer = {
        let dir = f.dir.clone();
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            let mut i = 1;
            while !stop.load(Ordering::SeqCst) {
                let _ = std::fs::write(dir.join("config.toml"), format!("[test]\ncount = {i}\n"));
                i = (i + 1) % 1000;
                std::thread::sleep(Duration::from_millis(80));
            }
        })
    };
    std::thread::sleep(Duration::from_millis(100));
    drop(f);
    stop.store(true, Ordering::SeqCst);
    writer.join().unwrap();
}

// --- own Value type --------------------------------------------------------

#[test]
fn every_value_kind_round_trips_through_a_fragment() {
    use crate::settings::{fragment, read_document};
    let text = "s = \"a \\\"q\\\"\"\ni = -7\nf = 2.5\nb = true\nd = 1979-05-27T07:32:00Z\n\
                a = [1, \"x\", [false]]\nt = { k = \"v\", n = { m = 1 } }\n";
    let table = read_document(text).unwrap();
    assert_eq!(table.len(), 7);
    for (key, value) in &table {
        let again = read_document(&format!("{key} = {}\n", fragment(value))).unwrap();
        assert_eq!(again.get(key), Some(value), "{key}");
    }
    assert_eq!(table["i"].as_integer(), Some(-7));
    assert_eq!(table["f"].as_float(), Some(2.5));
    assert_eq!(table["b"].as_bool(), Some(true));
    assert!(matches!(table["d"], Value::Datetime(_)));
    assert_eq!(table["a"].as_array().map(<[Value]>::len), Some(3));
    assert_eq!(
        table["t"].get("n").and_then(|n| n.get("m")),
        Some(&Value::Integer(1))
    );
}

#[test]
fn a_header_table_and_an_inline_table_give_equal_snapshots() {
    let schemas: &[&Schema] = &[&CORE_SCHEMA, &COMMANDS_SCHEMA];
    let inline = "[commands]\naliases = { \"apps:a\" = [\"x\"] }\n";
    let header = "[commands]\n\n[commands.aliases]\n\"apps:a\" = [\"x\"]\n";
    let dotted = "[commands]\naliases.\"apps:a\" = [\"x\"]\n";
    let (a, _) = parse(inline, schemas).unwrap();
    let (b, _) = parse(header, schemas).unwrap();
    let (c, _) = parse(dotted, schemas).unwrap();
    assert_eq!(a, b);
    assert_eq!(a, c);
    assert_eq!(
        a.get("commands.aliases").as_deref(),
        Some("{ \"apps:a\" = [\"x\"] }")
    );
}

#[test]
fn learning_defaults_to_on() {
    let f = start("learning-default", None);
    assert_eq!(f.core.setting_get("core.learning").unwrap(), "true");
    f.core.setting_set("core.learning", "false").unwrap();
    assert_eq!(f.core.setting_get("core.learning").unwrap(), "false");
}

#[test]
fn learning_must_be_a_boolean() {
    let f = start("learning-bool", None);
    assert_eq!(
        f.core
            .setting_set("core.learning", "1")
            .map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
    let bad = "[core]\nlearning = \"no\"\n";
    let err = parse(bad, SCHEMAS).unwrap_err();
    assert!(
        matches!(&err, Error::ConfigInvalid { line: 2, reason, .. } if reason == "core.learning must be a boolean"),
        "{err:?}"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "explicit pinned list of every describe-order key"
)]
fn describe_order_keeps_existing_indexes() {
    let dir = crate::test_support::start::temp_dir_in("flash-core-settings", "describe-order");
    let (sink, _rx) = crate::test_support::events::channel_sink();
    let clock = std::sync::Arc::new(crate::clock::CoreClock::fixed(
        crate::test_support::start::T0,
    ));
    let core = crate::core::Core::new(crate::test_support::start::config(&dir, Some(sink), &clock))
        .unwrap();
    let paths: Vec<String> = core
        .setting_descriptors()
        .into_iter()
        .map(|(path, _)| path)
        .collect();
    let first_new = paths.iter().position(|p| p == "ui.appearance").unwrap();
    assert_eq!(
        &paths[first_new..],
        [
            "ui.appearance",
            "ui.window_mode",
            "ui.suggestions",
            "ui.suggestion_count",
            "ui.theme",
            "ui.accent",
            "ui.window_size",
            "home.pins",
            "home.hidden",
            // Sections of plugins that joined later follow, so no earlier index moves.
            "fallbacks.order",
            "fallbacks.hidden",
            "plugins.local",
            "plugins.disabled",
            "plugins.node",
            "plugins.scripts",
            "plugins.box",
            "plugins.store",
            "plugins.menu_bar",
            "plugins.input",
            "plugins.dev",
            "plugins.author",
            "plugins.create_folder",
            "plugins.editor",
            "timers.pomodoro_focus_minutes",
            "timers.pomodoro_short_break_minutes",
            "timers.pomodoro_long_break_minutes",
            "timers.pomodoro_rounds",
            "timers.keep_awake_display",
            "text.copy_fallback",
            "windows.gap",
            "windows.repeat",
            "windows.screen_gap",
            "windows.respect_stage_manager",
            "root.sources_off",
            "root.sensitivity",
            "root.disabled",
            "devtools.password_length",
            "devtools.password_symbols",
            "launcher.navigation_keys",
            "launcher.show_on",
            "launcher.pop_to_root_seconds",
            "launcher.input_source_macos",
            "launcher.escape_behavior",
            "projects.enabled",
            "obsidian.enabled",
            "shell.history",
            "terminals.preferred",
            "packages.enabled",
            "onepassword.enabled",
            "onepassword.clear_after_s",
            "bitwarden.enabled",
            "bitwarden.clear_after_s",
            "bitwarden.lock_after_min",
            "network.proxy",
            "cloud.origin",
            "sync.enabled",
            "sync.settings",
            "sync.snippets",
            "sync.quicklinks",
            "sync.plugins",
            "store.auto_update",
            "store.development_root",
            "browsers.enabled",
            "web.history",
            "screenshots.folders",
            "text_in_images.enabled",
            "contacts.enabled",
            "calendar.enabled",
            "calendar.upcoming_minutes",
            "reminders.enabled",
            "app_notes.enabled",
            "emoji.skin_tone",
            "hyperkey.enabled",
            "hyperkey.tap_action",
            "hyperkey.include_shift",
            "auto_quit.enabled",
            "auto_quit.idle_minutes",
            "auto_quit.excluded_apps",
            "auto_quit.app_timeouts",
            "notes.hide_when_sharing",
            "notes.move_checked_tasks_down",
            "notes.show_pinned_in_root",
            "quicklinks.favicon_provider",
            "quicklinks.pass_selected_text",
            "paste.app_shortcuts",
            "clipboard_history.retention_days",
            "clipboard_history.encrypt_at_rest",
            "clipboard_history.app_tags",
            "focus.default_duration_min",
            "focus.default_mode",
            "focus.snooze_policy",
            "focus.restore_terminated_apps",
            "focus.pair_focus_dimmer",
            "focus.pair_ambient_noise",
            "focus.pair_pomodoro",
            "focus.show_menubar_countdown",
            "dictation.enabled",
            "dictation.engine",
            "dictation.whisper_model",
            "dictation.hotkey_mode",
            "dictation.duck_audio",
            "dictation.keep_history",
            "dictation.auto_styling",
            "dictation.vocabulary",
            "dictation.app_styles",
            "dictation.live_typing",
            "ai.enabled",
            "ai.default_provider",
            "ai.default_model",
            "ai.quick_ai_tab",
            "ai.temperature",
            "ai.reasoning_effort",
            "ai.ollama_url",
            "ai.lmstudio_url",
            "ai.mlx_url",
            "ai.profile",
            "ai.memory_enabled",
            "ai.system_prompt",
            "mcp.enabled",
            "mcp.gateway_autostart",
            "mcp.bind_host",
            "mcp.port",
            "mcp.require_auth",
            "mcp.local_server_enabled",
            "mcp.local_server_write_enabled",
            "mcp.ai_tools_enabled",
            "mcp.capture_mode",
            "mcp.config_path",
            "browser.enabled",
            "browser.allow_page_content",
            "browser.allow_incognito_context",
            "browser.focus_website_blocking",
            "browser.prefer_existing_tab_match",
            "browser.sensitive_domains",
            "theme_studio.active_theme_id",
            "theme_studio.live_preview",
            "widgets.enabled",
            "widgets.order",
            "widgets.compact",
            "widgets.show_shortcuts",
            "widgets.plugin_slots",
            "backup.enabled",
            "backup.schedule",
            "backup.directory",
            "backup.keep_last_n",
            "backup.skip_on_battery",
            "byo_sync.enabled",
            "byo_sync.folder",
            "byo_sync.auto_watch",
            "byo_sync.settings",
            "byo_sync.snippets",
            "byo_sync.quicklinks",
            "byo_sync.notes",
            "byo_sync.themes",
            "byo_sync.ai_commands",
            "sync_e2ee.enabled",
            "sync_e2ee.key_fingerprint",
            "dictation_locale.language",
            "ai_routing.quick_provider",
            "ai_routing.quick_model",
            "ai_routing.quick_prefix_enabled",
            "ai_routing.quick_inline_mode",
            "ai_routing.custom_openai_name",
            "ai_routing.custom_openai_url",
            "ai_routing.chat_pinned",
            "ai_routing.chat_send_on_enter",
            "ai_routing.auto_mcp_tools",
            "ai_routing.mcp_allow_readonly_session",
            "widgets_layout.layout",
            "widgets_layout.shortcut_display",
            "widgets_layout.sizes",
            "widgets_layout.config",
            "agents.enabled",
            "agents.default_driver",
            "agents.default_provider",
            "agents.default_model",
            "agents.default_worktree_mode",
            "agents.default_approval_policy",
            "agents.max_concurrent_runs",
            "agents.max_steps_per_run",
            "agents.step_timeout_ms",
            "agents.run_timeout_ms",
            "agents.retention_days",
            "agents.ambient_hud_enabled",
            "agents.mcp_bridge_enabled",
            "agents.acp_binary",
            "agents.acp_args",
            "agents.remote_daemon_enabled",
            "agents.remote_daemon_port",
            "agents.remote_tailscale_port",
            "agents.remote_policy_ceiling",
            "agents.remote_auto_wake_parent",
            "dictation_smart.phonetic_correction",
            "dictation_smart.auto_context",
            "dictation_smart.ai_cleanup",
            "dictation_smart.auto_download_turbo",
            "dictation_smart.replacements",
        ]
    );
    // Everything before them is the list the apps knew before, in the same order.
    assert_eq!(paths[0], "core.developer_mode");
    assert_eq!(paths[2], "commands.launcher_hotkey");
    assert!(
        paths[..first_new]
            .iter()
            .all(|p| !p.starts_with("ui.") && !p.starts_with("home."))
    );
}
