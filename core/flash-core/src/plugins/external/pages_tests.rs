use std::collections::BTreeMap;

use flash_plugin_protocol::pages::{Field, Page};
use flash_plugin_protocol::row::{Action as PluginAction, FollowUp, Lenient, Row};

use super::box_actions::resolve_follow_up;
use super::pages::{PageActionLookup, PageStore};

#[test]
fn follow_up_close_is_dropped_by_box_actions_when_views_disabled() {
    let dir = std::env::temp_dir();
    assert!(resolve_follow_up(FollowUp::Close, false, "me/p", &dir, false).is_none());
    assert!(resolve_follow_up(FollowUp::Close, true, "me/p", &dir, false).is_none());
}

#[test]
fn form_submit_reply_with_empty_errors_clears_submitting_state() {
    let store = PageStore::new(120_000);
    let page = Page::Form {
        id: "f1".to_owned(),
        title: Some("Form".to_owned()),
        actions: Lenient::default(),
        fields: vec![Field::Text {
            id: "title".to_owned(),
            title: "Title".to_owned(),
            required: true,
            info: None,
            placeholder: None,
            default: None,
            max_chars: None,
        }],
        submit_title: Some("Save".to_owned()),
    };
    let compiled = store.compile(page, "Form", false, true);
    let page_no = store.push("me/p", compiled).expect("pushed");

    let mut vals = BTreeMap::new();
    vals.insert("title".to_owned(), "Hello".to_owned());
    let prepared = store
        .prepare_form_submit("me/p", page_no, &vals)
        .expect("ok");
    assert!(prepared.is_some());

    // A second submit while in-flight is ignored.
    assert!(
        store
            .prepare_form_submit("me/p", page_no, &vals)
            .expect("ok")
            .is_none()
    );

    // Empty errors map still clears `submitting = false`.
    let cleared = store.finish_submit_errors("me/p", &BTreeMap::new());
    assert_eq!(cleared, Some(page_no));

    // A subsequent submit is now accepted again.
    assert!(
        store
            .prepare_form_submit("me/p", page_no, &vals)
            .expect("ok")
            .is_some()
    );
}

#[test]
fn form_page_actions_have_distinct_picks_and_pick_zero_submits() {
    let store = PageStore::new(120_000);
    let page = Page::Form {
        id: "f1".to_owned(),
        title: Some("Compose".to_owned()),
        actions: Lenient::of(vec![PluginAction::CopyText {
            title: "Copy Draft".to_owned(),
            destructive: false,
            meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
            text: "draft".to_owned(),
        }]),
        fields: vec![Field::Text {
            id: "subject".to_owned(),
            title: "Subject".to_owned(),
            required: false,
            info: None,
            placeholder: None,
            default: Some("Hi".to_owned()),
            max_chars: None,
        }],
        submit_title: Some("Send".to_owned()),
    };
    let compiled = store.compile(page, "Compose", false, true);
    let page_no = store.push("me/p", compiled).expect("pushed");

    let actions = store.page_actions("me/p", page_no).expect("actions");
    assert_eq!(actions.len(), 2);
    assert_eq!(actions[0].pick as u32, 0);
    assert_eq!(actions[0].title, "Send");
    assert_eq!(actions[1].pick as u32, 1);
    assert_eq!(actions[1].title, "Copy Draft");

    assert!(matches!(
        store.lookup_page_action("me/p", page_no, 0).expect("pick 0"),
        PageActionLookup::FormSubmit { defaults } if defaults.get("subject").map(String::as_str) == Some("Hi")
    ));
    assert!(matches!(
        store.lookup_page_action("me/p", page_no, 1).expect("pick 1"),
        PageActionLookup::Plugin { action, .. }
            if matches!(action.as_ref(), PluginAction::CopyText { text, .. } if text == "draft")
    ));
}

#[test]
fn active_list_page_retains_view_id_and_rows_for_page_rows_activation() {
    let store = PageStore::new(120_000);
    let page = Page::List {
        id: "list-view".to_owned(),
        title: Some("Items".to_owned()),
        actions: Lenient::default(),
        rows: Lenient::of(vec![Row {
            id: "r1".to_owned(),
            title: "Café Mocha".to_owned(),
            subtitle: None,
            accessory: None,
            image: None,
            start: None,
            end: None,
            all_day: false,
            section: None,
            icon: None,
            badges: Vec::new(),
            detail: None,
            metric: None,
            color: None,
            glyph: None,
            visual: None,
            cell: None,
            indent: None,
            disclosure: None,
            actions: Lenient::of(vec![PluginAction::CopyText {
                title: "Copy".to_owned(),
                destructive: false,
                meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
                text: "mocha".to_owned(),
            }]),
        }]),
        layout: None,
        filter: true,
        dynamic: false,
        filter_options: None,
        empty_view: None,
        pagination: None,
        hero: None,
        window: None,
        filters: Vec::new(),
        backdrop: None,
        progress: None,
        multiline: false,
    };
    let compiled = store.compile(page, "Items", false, true);
    let page_no = store.push("me/p", compiled).expect("pushed");
    let active = store.active_list_page("me/p").expect("active");
    assert_eq!(active.page_no, page_no);
    assert_eq!(active.id, "list-view");
    assert_eq!(active.rows.len(), 1);
}

#[test]
fn save_file_keeps_a_plain_path_and_name() {
    let dir = flash_testkit::Scratch::new("pages", "save-plain");
    std::fs::write(dir.path().join("report.csv"), b"a,b").unwrap();
    let action =
        PageStore::resolve_save_file(dir.path(), true, "report.csv", "Report.csv").unwrap();
    let abs = dir.path().join("report.csv");
    assert_eq!(
        action,
        crate::action::Action::SaveFile(format!("{}\nReport.csv", abs.to_str().unwrap()))
    );
}

#[test]
fn save_file_refuses_a_control_character_in_its_path_or_name() {
    let dir = flash_testkit::Scratch::new("pages", "save-control");
    std::fs::write(dir.path().join("report.csv"), b"a,b").unwrap();
    for name in ["Report\n.csv", "Report\r.csv", "Report\0.csv"] {
        assert!(
            PageStore::resolve_save_file(dir.path(), true, "report.csv", name).is_err(),
            "{name:?}"
        );
    }
    // Only a Unix file name can hold a line break; elsewhere the path is refused anyway.
    if !cfg!(windows) {
        std::fs::write(dir.path().join("report\n.csv"), b"a,b").unwrap();
    }
    assert!(PageStore::resolve_save_file(dir.path(), true, "report\n.csv", "Report.csv").is_err());
}
