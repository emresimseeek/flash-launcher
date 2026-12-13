use crate::abi::Pick;
use crate::action::Action;
use crate::error::{Error, ErrorKind};
use crate::plugin::Plugin;
use crate::plugins::quicklinks::{
    MAX_NAME_BYTES, MAX_QUICKLINKS, MAX_URL_BYTES, QuicklinksPlugin, check_url, expand,
    inline_argument,
};
use crate::plugins::user_items::{self, parse_id};
use crate::test_support::records::ok;

#[test]
fn expand_encodes_the_argument() {
    let t = "https://x.test/s?q={query}";
    assert_eq!(expand(t, "rust lang"), "https://x.test/s?q=rust%20lang");
    assert_eq!(expand(t, "çay"), "https://x.test/s?q=%C3%A7ay");
    assert_eq!(expand(t, "a&b=c"), "https://x.test/s?q=a%26b%3Dc");
    assert_eq!(expand(t, "~-._"), "https://x.test/s?q=~-._");
    assert_eq!(
        expand("https://x.test/{query}/{query}", "a b"),
        "https://x.test/a%20b/a%20b"
    );
    assert_eq!(expand(t, ""), "https://x.test/s?q=");
    assert_eq!(expand("https://x.test/{q}", "z"), "https://x.test/{q}");
}

#[test]
fn names_are_validated() {
    assert_eq!(
        user_items::check_name("  gh  ", "quicklink name").unwrap(),
        "gh"
    );
    for bad in ["", "   ", "a\u{7}b"] {
        assert!(
            matches!(
                user_items::check_name(bad, "quicklink name"),
                Err(Error::InvalidArgument {
                    what: "quicklink name"
                })
            ),
            "{bad:?}"
        );
    }
    assert_eq!(
        user_items::check_name(&"n".repeat(MAX_NAME_BYTES), "quicklink name").unwrap(),
        "n".repeat(MAX_NAME_BYTES)
    );
    assert!(matches!(
        user_items::check_name(&"n".repeat(MAX_NAME_BYTES + 1), "quicklink name"),
        Err(Error::InvalidArgument {
            what: "quicklink name"
        })
    ));
}

#[test]
fn urls_are_validated() {
    for good in [
        "https://github.com/search?q={query}",
        "mailto:a@b.c",
        "x-y+z.1:rest",
    ] {
        assert!(check_url(good).is_ok(), "{good:?}");
    }
    for bad in [
        "",
        "github.com",
        "https://a b",
        "https://a\tb",
        "1http://a",
        ":nope",
        "ht tp://a",
    ] {
        assert!(
            matches!(
                check_url(bad),
                Err(Error::InvalidArgument {
                    what: "quicklink url_template"
                })
            ),
            "{bad:?}"
        );
    }
    let long = format!("https://{}", "a".repeat(MAX_URL_BYTES - 8));
    assert_eq!(long.len(), MAX_URL_BYTES);
    assert!(check_url(&long).is_ok());
    assert!(matches!(
        check_url(&format!("{long}a")),
        Err(Error::InvalidArgument {
            what: "quicklink url_template"
        })
    ));
}

#[test]
fn the_inline_argument_keeps_case_and_inner_text() {
    assert_eq!(inline_argument("gh Rust Lang"), "Rust Lang");
    assert_eq!(inline_argument("  wiki   İstanbul  "), "İstanbul");
    assert_eq!(inline_argument("gh"), "");
}

#[test]
fn ids_are_plain_decimals() {
    assert_eq!(parse_id("7"), Some(7));
    assert_eq!(parse_id("07"), None);
    assert_eq!(parse_id("+7"), None);
    assert_eq!(parse_id(""), None);
}

#[test]
fn add_update_remove_publish_only_after_the_commit() {
    let p = QuicklinksPlugin::new();
    let id = p
        .add("gh", "https://github.com/search?q={query}", [], ok)
        .unwrap();
    assert_eq!(id, 1);
    let failed = p.add("wiki", "https://w.test/{query}", [], |_| {
        Err(Error::DatabaseBusy)
    });
    assert_eq!(failed.map_err(|e| e.kind()), Err(ErrorKind::DatabaseBusy));
    assert_eq!(p.list().len(), 1);
    assert_eq!(p.ids.peek(), 2, "a failed add hands out no id");
    p.update(1, "github", "https://github.com/?q={query}", ok)
        .unwrap();
    assert_eq!(p.list()[0].name, "github");
    p.remove(1, ok).unwrap();
    assert_eq!(p.list().len(), 0);
}

#[test]
fn update_and_remove_of_unknown_ids_return_not_found() {
    let p = QuicklinksPlugin::new();
    assert_eq!(
        p.update(9, "x", "https://x", ok).map_err(|e| e.kind()),
        Err(ErrorKind::NotFound)
    );
    assert_eq!(
        p.remove(1, ok).map_err(|e| e.kind()),
        Err(ErrorKind::NotFound)
    );
}

#[test]
fn removed_ids_are_not_reused() {
    let p = QuicklinksPlugin::new();
    let id = p
        .add("gh", "https://github.com/search?q={query}", [], ok)
        .unwrap();
    assert_eq!(id, 1);
    p.remove(id, ok).unwrap();
    assert_eq!(p.add("again", "https://a", [], ok).unwrap(), 2);
}

#[test]
fn the_cap_refuses_the_next_add() {
    let p = QuicklinksPlugin::new();
    let cap = i64::try_from(MAX_QUICKLINKS).unwrap();
    p.load(
        (1..=cap)
            .map(|id| flash_store::QuicklinkRow {
                id,
                name: format!("l{id}"),
                url_template: "https://x".into(),
                open_with: String::new(),
                tags: String::new(),
                sync_id: None,
                opens_in: 0,
                prefer_existing_tab: false,
            })
            .collect(),
        cap + 1,
    );
    assert_eq!(
        p.add("one more", "https://x", [], ok).map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
}

#[test]
fn activate_expands_the_template() {
    let p = QuicklinksPlugin::new();
    p.add("gh", "https://github.com/search?q={query}", [], ok)
        .unwrap();
    assert_eq!(
        p.activate("1", "Rust Lang", Pick::Alternate).unwrap(),
        Action::OpenUrl("https://github.com/search?q=Rust%20Lang".into())
    );
    assert_eq!(
        p.activate("2", "", Pick::Primary).map_err(|e| e.kind()),
        Err(ErrorKind::NotFound)
    );
}

#[test]
fn slot_of_maps_quicklink_ids() {
    let p = QuicklinksPlugin::new();
    p.add("gh", "https://github.com/search?q={query}", [], ok)
        .unwrap();
    let view = p.view();
    assert_eq!(view.slot_of("1"), Some(0));
    assert_eq!(view.slot_of("2"), None);
}

#[test]
fn a_new_id_is_above_every_quicklink_id_config_names() {
    let p = QuicklinksPlugin::new();
    let named = ["quicklinks:7", "apps:99", "quicklinks:07", "quicklinks:x"];
    assert_eq!(p.add("a", "https://a", named, ok).unwrap(), 8);
    assert_eq!(p.add("b", "https://b", ["quicklinks:3"], ok).unwrap(), 9);
}

#[test]
fn the_last_id_is_refused_instead_of_overflowing() {
    let p = QuicklinksPlugin::new();
    let top = format!("quicklinks:{}", i64::MAX);
    assert_eq!(
        p.add("a", "https://a", [top.as_str()], ok)
            .map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
    p.load(Vec::new(), i64::MAX);
    assert_eq!(
        p.add("a", "https://a", [], ok).map_err(|e| e.kind()),
        Err(ErrorKind::InvalidArgument)
    );
    assert_eq!(p.list().len(), 0);
}

#[test]
fn is_panel_template_handles_multibyte_utf8_without_panic() {
    use crate::plugins::quicklinks::is_panel_template;

    assert!(!is_panel_template("~/çalışma"));
    assert!(!is_panel_template("/tmp/aış/notes"));
    assert!(!is_panel_template("€€€://example.com"));
    assert!(!is_panel_template("http://€€€"));
    assert!(!is_panel_template("https://example.com/ara?q=çalışma"));
    assert!(is_panel_template(
        "https://example.com/ara?q={argument name=\"çalışma\"}"
    ));
}
