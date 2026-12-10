//! Tests for protocol 1.2 manifest rules, setting value validation, and wire additions.

use flash_plugin_protocol::decode::start_result;
use flash_plugin_protocol::limits::{
    MAX_SETTINGS, SECRET_VALUE_BYTES, SETTING_DESCRIPTION_BYTES, SETTING_PLACEHOLDER_BYTES,
    SETTING_TEXT_BYTES,
};
use flash_plugin_protocol::manifest::{
    ExecPaths, Manifest, Refusal, Runtime, Setting, SettingKind, ValueRefusal,
};
use flash_plugin_protocol::message::{Os, StartResult};
use flash_plugin_protocol::row::{Action, FollowUp, check_action, check_follow_up};
use serde_json::{Value, json, value::RawValue};

fn base_manifest(api: &str) -> Manifest {
    Manifest {
        id: "you/demo".to_owned(),
        name: "Demo".to_owned(),
        version: "1.0.0".to_owned(),
        description: String::new(),
        author: String::new(),
        api: api.to_owned(),
        platforms: None,
        keyword: None,
        icon: None,
        runtime: Some(Runtime::Node),
        main: Some("main.ts".to_owned()),
        exec: None,
        permissions: None,
        settings: Vec::new(),
        menu_bar: None,
        oauth: None,
        instant: false,
        window: None,
        commands: Vec::new(),
    }
}

fn text_setting(key: &str) -> Setting {
    Setting {
        key: key.to_owned(),
        kind: SettingKind::Text,
        title: "Title".to_owned(),
        default: None,
        choices: None,
        required: false,
        description: None,
        placeholder: None,
    }
}

#[test]
fn api_1_0_accepts_all_v1_fields_and_refuses_newer_api() {
    let mut m = base_manifest("1.0");
    m.platforms = Some(vec!["macos".to_owned(), "windows".to_owned()]);
    let mut s = text_setting("k");
    s.required = true;
    s.description = Some("help".to_owned());
    s.placeholder = Some("hint".to_owned());
    m.settings.push(s);
    m.permissions = Some(flash_plugin_protocol::manifest::Permissions {
        measure: true,
        ..Default::default()
    });
    assert_eq!(m.check(), Ok(()));

    for future in ["1.1", "1.14", "2.0"] {
        let future_manifest = base_manifest(future);
        assert_eq!(
            future_manifest.check(),
            Err(Refusal::NeedsNewerFlash(future.to_owned()))
        );
    }
}

#[test]
fn local_network_permission_validates_on_api_1_0() {
    let mut local_new = base_manifest("1.0");
    local_new.permissions = Some(flash_plugin_protocol::manifest::Permissions {
        local_network: Some(flash_plugin_protocol::manifest::LocalNetworkPermissions {
            loopback: vec!["127.0.0.1:11434".to_owned()],
            lan: Vec::new(),
        }),
        ..Default::default()
    });
    assert_eq!(local_new.check(), Ok(()));
}

#[test]
fn data_permissions_validate_on_api_1_0() {
    use flash_plugin_protocol::manifest::{DataPermission, Permissions};

    let mut dup = base_manifest("1.0");
    dup.permissions = Some(Permissions {
        data: vec![DataPermission::Util, DataPermission::Util],
        ..Default::default()
    });
    assert!(matches!(
        dup.check(),
        Err(Refusal::Invalid {
            field: "permissions.data",
            ..
        })
    ));

    let mut ok = base_manifest("1.0");
    ok.permissions = Some(Permissions {
        data: vec![DataPermission::NotesRead, DataPermission::Util],
        ..Default::default()
    });
    assert_eq!(ok.check(), Ok(()));
}

#[test]
fn system_permissions_validate_on_api_1_0() {
    use flash_plugin_protocol::manifest::{Permissions, SystemPermission};

    let mut dup = base_manifest("1.0");
    dup.permissions = Some(Permissions {
        system: vec![SystemPermission::Apps, SystemPermission::Apps],
        ..Default::default()
    });
    assert!(matches!(
        dup.check(),
        Err(Refusal::Invalid {
            field: "permissions.system",
            ..
        })
    ));

    let mut ok = base_manifest("1.0");
    ok.permissions = Some(Permissions {
        system: vec![SystemPermission::Apps, SystemPermission::WindowsWrite],
        ..Default::default()
    });
    assert_eq!(ok.check(), Ok(()));
}

#[test]
fn platforms_validation_and_exec_consistency() {
    for bad in [
        vec![],
        vec!["macos".to_owned(), "macos".to_owned()],
        vec!["macOS".to_owned()],
        vec!["linux".to_owned()],
    ] {
        let mut m = base_manifest("1.0");
        m.platforms = Some(bad);
        assert!(matches!(
            m.check(),
            Err(Refusal::Invalid {
                field: "platforms",
                ..
            })
        ));
    }

    let mut m = base_manifest("1.0");
    m.platforms = Some(vec!["macos".to_owned()]);
    assert!(m.supports_os(Os::Macos));
    assert!(!m.supports_os(Os::Windows));

    let mut exec_m = base_manifest("1.0");
    exec_m.runtime = None;
    exec_m.main = None;
    exec_m.platforms = Some(vec!["macos".to_owned(), "windows".to_owned()]);
    exec_m.exec = Some(ExecPaths {
        macos: Some("bin/mac".to_owned()),
        windows: None,
    });
    assert_eq!(exec_m.platforms_exec_missing(), Some(Os::Windows));
    assert!(matches!(
        exec_m.check(),
        Err(Refusal::Invalid {
            field: "platforms",
            ..
        })
    ));

    exec_m.platforms = Some(vec!["macos".to_owned()]);
    exec_m.exec = Some(ExecPaths {
        macos: Some("bin/mac".to_owned()),
        windows: Some("bin/win.exe".to_owned()),
    });
    assert_eq!(exec_m.platforms_exec_missing(), None);
    assert_eq!(exec_m.platforms_exec_unused(), Some(Os::Windows));
    assert_eq!(exec_m.check(), Ok(()));
}

#[test]
fn setting_field_limits_and_secret_default_refusal() {
    let mut m = base_manifest("1.0");
    for i in 0..MAX_SETTINGS {
        m.settings.push(text_setting(&format!("k{i}")));
    }
    assert_eq!(m.check(), Ok(()));
    m.settings.push(text_setting("overflow"));
    assert!(m.check().is_err());

    let mut m = base_manifest("1.0");
    let mut s = text_setting("tok");
    s.kind = SettingKind::Secret;
    s.default = Some(json!("plain"));
    m.settings.push(s);
    assert!(m.check().is_err());

    let mut m = base_manifest("1.0");
    let mut s = text_setting("k");
    s.description = Some("a".repeat(SETTING_DESCRIPTION_BYTES));
    s.placeholder = Some("p".repeat(SETTING_PLACEHOLDER_BYTES));
    m.settings.push(s);
    assert_eq!(m.check(), Ok(()));

    m.settings[0].description = Some("a".repeat(SETTING_DESCRIPTION_BYTES + 1));
    assert!(m.check().is_err());
    m.settings[0].description = Some("bad\nline".to_owned());
    assert!(m.check().is_err());
    m.settings[0].description = None;

    m.settings[0].placeholder = Some("p".repeat(SETTING_PLACEHOLDER_BYTES + 1));
    assert!(m.check().is_err());
    m.settings[0].placeholder = Some("hint".to_owned());
    m.settings[0].kind = SettingKind::Toggle;
    assert!(m.check().is_err());
}

#[test]
fn setting_accepts_covers_every_type_and_edge() {
    let text = text_setting("t");
    assert_eq!(text.accepts(&json!("")), Ok(()));
    assert_eq!(text.accepts(&json!("a".repeat(SETTING_TEXT_BYTES))), Ok(()));
    assert_eq!(
        text.accepts(&json!("a".repeat(SETTING_TEXT_BYTES + 1))),
        Err(ValueRefusal::TooLong {
            max_bytes: SETTING_TEXT_BYTES
        })
    );
    assert_eq!(text.accepts(&json!("a\0b")), Err(ValueRefusal::ContainsNul));
    assert_eq!(text.accepts(&json!(42)), Err(ValueRefusal::WrongType));

    let mut secret = text_setting("s");
    secret.kind = SettingKind::Secret;
    assert_eq!(secret.accepts(&json!("")), Err(ValueRefusal::EmptySecret));
    assert_eq!(
        secret.accepts(&json!("x".repeat(SECRET_VALUE_BYTES))),
        Ok(())
    );
    assert_eq!(
        secret.accepts(&json!("x".repeat(SECRET_VALUE_BYTES + 1))),
        Err(ValueRefusal::TooLong {
            max_bytes: SECRET_VALUE_BYTES
        })
    );
    assert_eq!(
        secret.accepts(&json!("a\0b")),
        Err(ValueRefusal::ContainsNul)
    );

    let mut num = text_setting("n");
    num.kind = SettingKind::Number;
    let int_val = json!(42);
    assert_eq!(num.accepts(&int_val), Ok(()));
    assert!(int_val.is_i64() || int_val.is_u64());
    assert_eq!(num.accepts(&json!(1.25)), Ok(()));
    assert_eq!(num.accepts(&json!("42")), Err(ValueRefusal::WrongType));

    let mut toggle = text_setting("b");
    toggle.kind = SettingKind::Toggle;
    assert_eq!(toggle.accepts(&json!(true)), Ok(()));
    assert_eq!(toggle.accepts(&json!(false)), Ok(()));
    assert_eq!(toggle.accepts(&json!("true")), Err(ValueRefusal::WrongType));

    let mut choice = text_setting("c");
    choice.kind = SettingKind::Choice;
    choice.choices = Some(vec!["10".to_owned(), "25".to_owned()]);
    assert_eq!(choice.accepts(&json!("10")), Ok(()));
    assert_eq!(
        choice.accepts(&json!("50")),
        Err(ValueRefusal::UnknownChoice)
    );
    assert_eq!(choice.accepts(&json!(10)), Err(ValueRefusal::WrongType));
}

#[test]
fn open_settings_and_start_result_wire_round_trip() {
    let action: Action =
        serde_json::from_str(r#"{"kind":"openSettings","title":"Configure"}"#).unwrap();
    assert_eq!(
        check_action(action.clone()),
        Some(Action::OpenSettings {
            title: "Configure".to_owned(),
            destructive: false,
            meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
        })
    );
    let follow: FollowUp = serde_json::from_str(r#"{"kind":"openSettings"}"#).unwrap();
    assert_eq!(follow, FollowUp::OpenSettings);
    assert_eq!(check_follow_up(&follow), Ok(()));

    let raw_empty: Box<RawValue> = serde_json::from_str("{}").unwrap();
    assert_eq!(
        start_result(&raw_empty),
        Ok(StartResult {
            handles_settings_changed: false
        })
    );
    let raw_true: Box<RawValue> =
        serde_json::from_str(r#"{"handlesSettingsChanged":true,"extra":1}"#).unwrap();
    assert_eq!(
        start_result(&raw_true),
        Ok(StartResult {
            handles_settings_changed: true
        })
    );
    let raw_false: Box<RawValue> =
        serde_json::from_str(r#"{"handlesSettingsChanged":false}"#).unwrap();
    assert_eq!(
        start_result(&raw_false),
        Ok(StartResult {
            handles_settings_changed: false
        })
    );
    let bad: Value = json!([1, 2]);
    let raw_bad: Box<RawValue> = serde_json::from_str(&bad.to_string()).unwrap();
    assert!(start_result(&raw_bad).is_err());
}

#[test]
fn open_url_panel_target_enforces_rfc3986_and_box_rules_on_actions_and_follow_ups() {
    use flash_plugin_protocol::row::{OpenUrlTarget, check_action_for, check_follow_up_for};

    let allowed = [
        ("https://example.com/docs?q=1#top", false),
        ("https://example.com/docs", true),
        ("http://localhost:3000/", false),
        ("http://[::1]:8080/app", false),
    ];
    for (url, is_box) in allowed {
        let action = Action::OpenUrl {
            title: "Open".to_owned(),
            destructive: false,
            url: url.to_owned(),
            target: OpenUrlTarget::Panel,
            meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
        };
        assert!(check_action_for(action, is_box).is_some(), "{url} {is_box}");
        let follow = FollowUp::OpenUrl {
            url: url.to_owned(),
            target: OpenUrlTarget::Panel,
        };
        assert_eq!(
            check_follow_up_for(&follow, is_box),
            Ok(()),
            "{url} {is_box}"
        );
    }

    let refused = [
        ("http://localhost:3000/", true),
        ("http://example.com/", false),
        ("https://user:pass@example.com/", false),
        ("https://example.com/with space", false),
        ("https://example.com/\x01", false),
        ("https:///no-host", false),
        ("https://example.com:99999/", false),
        ("https://[::1/", false),
        ("mailto:user@example.com", false),
    ];
    for (url, is_box) in refused {
        let action = Action::OpenUrl {
            title: "Open".to_owned(),
            destructive: false,
            url: url.to_owned(),
            target: OpenUrlTarget::Panel,
            meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
        };
        assert!(
            check_action_for(action, is_box).is_none(),
            "action should refuse {url} is_box={is_box}"
        );
        let follow = FollowUp::OpenUrl {
            url: url.to_owned(),
            target: OpenUrlTarget::Panel,
        };
        assert_eq!(
            check_follow_up_for(&follow, is_box),
            Err("url"),
            "follow_up should refuse {url} is_box={is_box}"
        );
    }
}

fn sample_api_1_11_command(id: &str) -> flash_plugin_protocol::commands::CommandSpec {
    use flash_plugin_protocol::commands::{
        CommandArgKind, CommandArgument, CommandMode, CommandSpec,
    };
    CommandSpec {
        id: id.to_owned(),
        title: "Search".to_owned(),
        subtitle: Some("Browse items".to_owned()),
        keyword: Some("sr".to_owned()),
        mode: CommandMode::View,
        interval_minutes: None,
        arguments: vec![CommandArgument {
            name: "q".to_owned(),
            placeholder: "Query".to_owned(),
            kind: CommandArgKind::Text,
            required: false,
            data: Vec::new(),
        }],
        fallback: true,
        instant: false,
        window: None,
        settings: Vec::new(),
    }
}

#[test]
fn command_manifest_rules_on_api_1_0() {
    use flash_plugin_protocol::commands::{
        CommandArgChoice, CommandArgKind, CommandArgument, CommandMode, CommandSpec,
    };
    use flash_plugin_protocol::manifest::{DataPermission, Permissions};

    let sample_cmd = sample_api_1_11_command;

    // Valid api 1.0 manifest passes.
    let mut valid = base_manifest("1.0");
    valid.commands.push(sample_cmd("search"));
    valid.commands.push(CommandSpec {
        id: "sync".to_owned(),
        title: "Sync".to_owned(),
        subtitle: None,
        keyword: None,
        mode: CommandMode::NoView,
        interval_minutes: Some(15),
        arguments: vec![CommandArgument {
            name: "env".to_owned(),
            placeholder: "Environment".to_owned(),
            kind: CommandArgKind::Dropdown,
            required: true,
            data: vec![CommandArgChoice {
                title: "Prod".to_owned(),
                value: "prod".to_owned(),
            }],
        }],
        fallback: false,
        instant: false,
        window: None,
        settings: Vec::new(),
    });
    valid.permissions = Some(Permissions {
        data: vec![DataPermission::CommandsLaunch],
        ..Default::default()
    });
    assert_eq!(valid.check(), Ok(()));

    // intervalMinutes on View mode or < 5 fails.
    let mut bad_interval = base_manifest("1.0");
    let mut c = sample_cmd("bad");
    c.interval_minutes = Some(10);
    bad_interval.commands.push(c);
    assert!(bad_interval.check().is_err());

    let mut too_fast = base_manifest("1.0");
    let mut c = sample_cmd("fast");
    c.mode = CommandMode::NoView;
    c.interval_minutes = Some(4);
    too_fast.commands.push(c);
    assert!(too_fast.check().is_err());

    // More than 3 arguments fails.
    let mut too_many_args = base_manifest("1.0");
    let mut c = sample_cmd("many");
    c.arguments = (0..4)
        .map(|i| CommandArgument {
            name: format!("a{i}"),
            placeholder: "P".to_owned(),
            kind: CommandArgKind::Text,
            required: false,
            data: Vec::new(),
        })
        .collect();
    too_many_args.commands.push(c);
    assert!(too_many_args.check().is_err());

    // Duplicate command ids fail.
    let mut dup = base_manifest("1.0");
    dup.commands.push(sample_cmd("dup"));
    dup.commands.push(sample_cmd("dup"));
    assert!(dup.check().is_err());
}

#[test]
fn api_1_12_rich_ui_wire_roundtrip_and_caps() {
    use flash_plugin_protocol::decode::{Incoming, Line, decode_line, query_result};
    use flash_plugin_protocol::pages::Layout;
    use flash_plugin_protocol::rich_ui::{BadgeTone, ToastStyle};
    use serde_json::value::RawValue;

    let reply_json = r###"{
        "layout": { "kind": "list", "splitView": true },
        "filter": {
            "placeholder": "Status",
            "selected": "open",
            "options": [
                { "value": "open", "title": "Open" },
                { "value": "closed", "title": "Closed" }
            ]
        },
        "emptyView": { "title": "No issues", "description": "Try another filter", "icon": "check" },
        "pagination": { "hasMore": true, "cursor": "page-2" },
        "rows": [{
            "id": "r1",
            "title": "Fix bug",
            "section": "Pinned",
            "icon": "code",
            "badges": [
                { "text": "Open", "tone": "success", "icon": "check" },
                { "text": "Urgent", "tone": "danger" }
            ],
            "detail": {
                "markdown": "## Summary\nDetails here",
                "metadata": [{ "label": "Author", "text": "Alice" }]
            },
            "actions": [
                {
                    "kind": "run",
                    "id": "del",
                    "title": "Delete Issue",
                    "destructive": true,
                    "section": "Danger",
                    "icon": "trash",
                    "shortcut": "cmd+shift+d",
                    "confirm": { "title": "Delete?", "message": "Cannot undo", "primary": "Delete" }
                }
            ]
        }]
    }"###;
    let raw = RawValue::from_string(reply_json.to_owned()).unwrap();
    let rows = query_result(&raw).expect("decode v1.12 query result");
    assert_eq!(rows.layout, Layout::List { split_view: true });
    assert_eq!(rows.filter.as_ref().unwrap().options.len(), 2);
    assert_eq!(rows.empty_view.as_ref().unwrap().title, "No issues");
    assert!(rows.pagination.as_ref().unwrap().has_more);
    assert_eq!(rows.rows.len(), 1);
    let r = &rows.rows[0];
    assert_eq!(r.section.as_deref(), Some("Pinned"));
    assert_eq!(r.icon.as_deref(), Some("code"));
    assert_eq!(r.badges.len(), 2);
    assert_eq!(r.badges[0].tone, BadgeTone::Success);
    assert!(r.detail.is_some());
    assert_eq!(r.actions[0].meta().section.as_deref(), Some("Danger"));
    assert_eq!(
        r.actions[0].meta().confirm.as_ref().unwrap().title,
        "Delete?"
    );

    // Live toast & HUD notifications decode cleanly.
    let toast_line = r#"{"jsonrpc":"2.0","method":"toast","params":{"id":"t1","style":"animated","title":"Syncing","message":"42%"}}"#;
    let Line::Message(Incoming::Toast(t)) = decode_line(toast_line).unwrap() else {
        panic!("expected toast");
    };
    assert_eq!(t.id.as_deref(), Some("t1"));
    assert_eq!(t.style, ToastStyle::Animated);
    assert_eq!(t.title, "Syncing");

    let hud_line = r#"{"jsonrpc":"2.0","method":"hud","params":{"title":"Copied","icon":"check"}}"#;
    let Line::Message(Incoming::Hud(h)) = decode_line(hud_line).unwrap() else {
        panic!("expected hud");
    };
    assert_eq!(h.title, "Copied");
    assert_eq!(h.icon.as_deref(), Some("check"));
}

#[test]
fn api_1_12_password_and_file_picker_fields_validate() {
    use flash_plugin_protocol::pages::{Field, Page, validate_page};
    use flash_plugin_protocol::row::Lenient;

    // Password & FilePicker fields validate cleanly.
    let form = Page::Form {
        id: "auth".to_owned(),
        title: Some("Auth".to_owned()),
        actions: Lenient::default(),
        submit_title: None,
        fields: vec![
            Field::Password {
                id: "secret".to_owned(),
                title: "API Key".to_owned(),
                required: true,
                info: None,
                placeholder: Some("sk-...".to_owned()),
                max_chars: Some(256),
            },
            Field::FilePicker {
                id: "files".to_owned(),
                title: "Input Files".to_owned(),
                required: false,
                info: None,
                allow_multiple: true,
                can_choose_directories: false,
                can_choose_files: true,
                extensions: vec!["png".to_owned(), "jpg".to_owned()],
            },
        ],
    };
    assert_eq!(validate_page(&form, 0), Ok(()));
}
