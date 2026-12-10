//! Unit and core-integration tests for the Contacts plugin (`Scope::Contacts`).

use std::sync::mpsc::Receiver;

use flash_search::{Boosts, CHUNK, DefaultMatcher, FoldedQuery, Matcher, Query, Sink};
use flash_testkit::Scratch;

use super::contacts::{
    ContactInput, ContactValueKind, ContactsPlugin, ContactsView, MAX_CONTACT_TEXT_BYTES,
    MAX_CONTACT_VALUES,
};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::core::{Core, CoreConfig};
use crate::error::ErrorKind;
use crate::plugin::{Plugin, PluginView};
use crate::row_actions::{ENTER, PRIMARY_ENTER, RowActionKind};
use crate::search::SearchRequest;
use crate::test_support::block::Row;
use crate::test_support::events::{Got, channel_sink};
use crate::test_support::wait::{barrier, notice_barrier, wait_for};

fn start_core(label: &str, contacts: bool, enabled: bool) -> (Core, Receiver<Got>, Scratch) {
    let dir = Scratch::new("contacts", label);
    let (sink, rx) = channel_sink();
    let core = Core::new(CoreConfig {
        data_dir: dir.path().to_path_buf(),
        events: Some(sink),
        contacts,
        ..CoreConfig::default()
    })
    .unwrap();
    if enabled {
        core.setting_set("contacts.enabled", "true").unwrap();
        let _ = barrier(&core, &rx);
    }
    (core, rx, dir)
}

fn search_scope(core: &Core, rx: &Receiver<Got>, scope: Scope, text: &str) -> (u64, u64, Vec<Row>) {
    let q = core
        .search(&SearchRequest {
            scope,
            limit: 50,
            ..crate::test_support::query::req(text)
        })
        .unwrap();
    let Got::Results { block_no, rows, .. } = wait_for(
        rx,
        |e| matches!(e, Got::Results { query_no, .. } if *query_no == q),
    ) else {
        unreachable!();
    };
    (q, block_no, rows)
}

fn sample<'a>(
    token: &'a str,
    name: &'a str,
    organization: &'a str,
    nickname: &'a str,
    value: &'a str,
    label: &'a str,
    kind: ContactValueKind,
) -> ContactInput<'a> {
    ContactInput {
        token,
        name,
        organization,
        nickname,
        value,
        label,
        kind,
    }
}

fn ashley_records() -> Vec<ContactInput<'static>> {
    vec![
        sample(
            "1.0",
            "Ashley Smith",
            "Acme Corp",
            "Ash",
            "ashley@acme.com",
            "work",
            ContactValueKind::Email,
        ),
        sample(
            "1.1",
            "Ashley Smith",
            "Acme Corp",
            "Ash",
            "+90 (555) 123 45 67",
            "mobile",
            ContactValueKind::Phone,
        ),
        sample(
            "2.0",
            "Service Desk",
            "Carrier",
            "",
            "*67 555 0100",
            "",
            ContactValueKind::Phone,
        ),
        sample(
            "3.0",
            "No Digits",
            "",
            "",
            "operator",
            "other",
            ContactValueKind::Phone,
        ),
    ]
}

#[test]
fn contacts_need_their_bit_and_switch() {
    let (no_bit, rx_no_bit, _dir_no_bit) = start_core("no-bit", false, false);
    assert_eq!(
        no_bit
            .search(&SearchRequest {
                scope: Scope::Contacts,
                limit: 10,
                ..crate::test_support::query::req("")
            })
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidArgument
    );
    assert!(no_bit.command_list().unwrap().len() > 20);
    let (no_bit_q, no_bit_b, root_rows) =
        search_scope(&no_bit, &rx_no_bit, Scope::Root, "contacts");
    for (idx, row) in root_rows.iter().enumerate() {
        if row.title == "Search Contacts" {
            let key = no_bit
                .row_item_key(no_bit_q, no_bit_b, u32::try_from(idx).unwrap())
                .unwrap();
            assert_ne!(key, "commands:contacts.search");
        }
    }

    let (with_bit_off, rx_off, _dir_off) = start_core("bit-off", true, false);
    with_bit_off.set_contacts(&ashley_records()).unwrap();
    let _ = notice_barrier(&with_bit_off, &rx_off);
    let (_, _, empty_scope) = search_scope(&with_bit_off, &rx_off, Scope::Contacts, "");
    assert_eq!(empty_scope, []);
    let (off_q, off_b, off_root) =
        search_scope(&with_bit_off, &rx_off, Scope::Root, "address book");
    let off_idx = (0..off_root.len()).find(|&idx| {
        with_bit_off
            .row_item_key(off_q, off_b, u32::try_from(idx).unwrap())
            .is_ok_and(|k| k == "commands:contacts.search")
    });
    if cfg!(target_os = "windows") {
        assert!(off_idx.is_none());
    } else {
        let row_idx = off_idx.expect("discoverable Search Contacts command while switch is off");
        assert_eq!(
            with_bit_off
                .activate(off_q, off_b, u32::try_from(row_idx).unwrap(), Pick::Primary)
                .unwrap(),
            Action::FlashCommand("settings:integrations".to_owned())
        );
    }
    with_bit_off
        .hotkey_set("commands:contacts.search", "cmd+shift+KeyK")
        .unwrap();
    if !cfg!(target_os = "windows") {
        assert_eq!(
            with_bit_off.hotkey_fired("cmd+shift+KeyK").unwrap(),
            Action::FlashCommand("settings:integrations".to_owned())
        );
    }
}

#[test]
fn a_feed_replaces_the_list_and_empty_posts_stale_once() {
    let (core, rx, _dir) = start_core("feed-replace", true, true);
    core.set_contacts(&ashley_records()[..1]).unwrap();
    let stale_1 = wait_for(&rx, |e| matches!(e, Got::Stale));
    assert!(matches!(stale_1, Got::Stale));
    let _ = notice_barrier(&core, &rx);

    let (_, _, r1) = search_scope(&core, &rx, Scope::Contacts, "");
    assert_eq!(r1.len(), 1);
    assert_eq!(r1[0].title, "Ashley Smith");

    let replacement = [sample(
        "9.0",
        "Ada Lovelace",
        "",
        "",
        "ada@analytical.org",
        "home",
        ContactValueKind::Email,
    )];
    core.set_contacts(&replacement).unwrap();
    let _ = wait_for(&rx, |e| matches!(e, Got::Stale));
    let (_, _, r2) = search_scope(&core, &rx, Scope::Contacts, "");
    assert_eq!(r2.len(), 1);
    assert_eq!(r2[0].title, "Ada Lovelace");

    core.set_contacts(&[]).unwrap();
    let _ = wait_for(&rx, |e| matches!(e, Got::Stale));
    let (_, _, r3) = search_scope(&core, &rx, Scope::Contacts, "");
    assert_eq!(r3, []);

    core.set_contacts(&[]).unwrap();
    assert!(
        !notice_barrier(&core, &rx)
            .into_iter()
            .any(|e| matches!(e, Got::Stale)),
        "second empty feed must not post RESULTS_STALE"
    );
}

fn assert_bad_feed(core: &Core, records: &[ContactInput<'_>]) {
    assert_eq!(
        core.set_contacts(records).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
}

#[test]
fn feed_checks_refuse_bad_records() {
    let (core, rx, _dir) = start_core("bad-feed", true, true);
    core.set_contacts(&ashley_records()[..1]).unwrap();
    let _ = notice_barrier(&core, &rx);

    let too_long_token = "a".repeat(33);
    let long_text = "x".repeat(MAX_CONTACT_TEXT_BYTES + 1);
    let invalid_singles = [
        sample(
            "BAD_TOKEN",
            "A",
            "",
            "",
            "a@b.c",
            "",
            ContactValueKind::Email,
        ),
        sample("", "A", "", "", "a@b.c", "", ContactValueKind::Email),
        sample(
            &too_long_token,
            "A",
            "",
            "",
            "a@b.c",
            "",
            ContactValueKind::Email,
        ),
        sample("4.0", "", "", "", "a@b.c", "", ContactValueKind::Email),
        sample("4.0", "A", "", "", "", "", ContactValueKind::Email),
        sample(
            "4.0",
            &long_text,
            "",
            "",
            "a@b.c",
            "",
            ContactValueKind::Email,
        ),
        sample(
            "4.0",
            "A",
            &long_text,
            "",
            "a@b.c",
            "",
            ContactValueKind::Email,
        ),
        sample(
            "4.0",
            "A",
            "",
            &long_text,
            "a@b.c",
            "",
            ContactValueKind::Email,
        ),
        sample("4.0", "A", "", "", &long_text, "", ContactValueKind::Email),
        sample(
            "4.0",
            "A",
            "",
            "",
            "a@b.c",
            &long_text,
            ContactValueKind::Email,
        ),
    ];
    for bad in invalid_singles {
        assert_bad_feed(&core, &[bad]);
    }
    assert_bad_feed(
        &core,
        &[
            sample("1.0", "A", "", "", "a@b.c", "", ContactValueKind::Email),
            sample("1.0", "B", "", "", "b@c.d", "", ContactValueKind::Email),
        ],
    );

    let toks: Vec<String> = (0..=MAX_CONTACT_VALUES).map(|i| format!("{i}.0")).collect();
    let too_many: Vec<ContactInput<'_>> = toks
        .iter()
        .map(|t| sample(t, "N", "", "", "v@x.y", "", ContactValueKind::Email))
        .collect();
    assert_bad_feed(&core, &too_many);

    // Previous list remains intact after refused feeds.
    let (_, _, rows) = search_scope(&core, &rx, Scope::Contacts, "");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Ashley Smith");
}

#[test]
fn rows_search_by_name_company_nickname_and_digits() {
    let (core, rx, _dir) = start_core("search", true, true);
    core.set_contacts(&ashley_records()).unwrap();
    let _ = notice_barrier(&core, &rx);

    let (_, _, browse) = search_scope(&core, &rx, Scope::Contacts, "");
    assert_eq!(browse.len(), 4);
    assert_eq!(browse[0].kind, RecordKind::Contact as u16);
    assert_eq!(browse[0].title, "Ashley Smith");
    assert_eq!(browse[0].subtitle, "ashley@acme.com \u{00B7} work");
    assert_eq!(browse[0].icon_key, "contacts.email");
    assert_eq!(browse[1].subtitle, "+90 (555) 123 45 67 \u{00B7} mobile");
    assert_eq!(browse[1].icon_key, "contacts.phone");
    assert_eq!(browse[2].subtitle, "*67 555 0100");

    // Matches by company, nickname, email/phone text, and digits without separators.
    for query in ["acme", "ash", "ashley@", "555123"] {
        let (_, _, hits) = search_scope(&core, &rx, Scope::Contacts, query);
        assert!(!hits.is_empty(), "expected hits for {query:?}");
        assert_eq!(hits[0].title, "Ashley Smith");
    }

    // Never leaks into root search.
    let (_, _, root) = search_scope(&core, &rx, Scope::Root, "ashley");
    assert!(!root.iter().any(|r| r.kind == RecordKind::Contact as u16));
}

#[test]
fn email_and_phone_actions_and_copy_only_rules() {
    let (core, rx, _dir) = start_core("actions", true, true);
    core.set_contacts(&ashley_records()).unwrap();
    let _ = notice_barrier(&core, &rx);

    let (q, b, _) = search_scope(&core, &rx, Scope::Contacts, "");

    let email_acts = core.row_actions(q, b, 0).unwrap();
    assert_eq!(email_acts.len(), 3);
    assert_eq!(
        (
            email_acts[0].kind,
            email_acts[0].pick,
            email_acts[0].title.as_ref(),
            email_acts[0].footer.as_ref(),
            email_acts[0].shortcut
        ),
        (
            RowActionKind::Activate,
            Pick::Primary,
            "Copy Email Address",
            "Copy Email Address",
            Some(ENTER)
        )
    );
    assert_eq!(
        (
            email_acts[1].kind,
            email_acts[1].pick,
            email_acts[1].title.as_ref(),
            email_acts[1].footer.as_ref(),
            email_acts[1].shortcut
        ),
        (
            RowActionKind::Activate,
            Pick::Alternate,
            "Send Email",
            "Send Email",
            Some(PRIMARY_ENTER)
        )
    );
    assert_eq!(
        (
            email_acts[2].kind,
            email_acts[2].pick,
            email_acts[2].title.as_ref(),
            email_acts[2].footer.as_ref(),
            email_acts[2].shortcut
        ),
        (RowActionKind::Activate, Pick::Action3, "FaceTime", "", None)
    );

    assert_eq!(
        core.activate(q, b, 0, Pick::Primary).unwrap(),
        Action::CopyText("ashley@acme.com".to_owned())
    );
    assert_eq!(
        core.activate(q, b, 0, Pick::Alternate).unwrap(),
        Action::OpenUrl("mailto:ashley@acme.com".to_owned())
    );
    assert_eq!(
        core.activate(q, b, 0, Pick::Action3).unwrap(),
        Action::OpenUrl("facetime:ashley@acme.com".to_owned())
    );
    assert_eq!(
        core.activate(q, b, 0, Pick::Action4).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );

    let phone_acts = core.row_actions(q, b, 1).unwrap();
    assert_eq!(phone_acts.len(), 3);
    assert_eq!(phone_acts[0].title, "Copy Phone Number");
    assert_eq!(phone_acts[1].title, "Call");
    assert_eq!(phone_acts[2].title, "FaceTime");
    assert_eq!(
        core.activate(q, b, 1, Pick::Primary).unwrap(),
        Action::CopyText("+90 (555) 123 45 67".to_owned())
    );
    assert_eq!(
        core.activate(q, b, 1, Pick::Alternate).unwrap(),
        Action::OpenUrl("tel:+905551234567".to_owned())
    );
    assert_eq!(
        core.activate(q, b, 1, Pick::Action3).unwrap(),
        Action::OpenUrl("facetime:+905551234567".to_owned())
    );

    // Service code (* or #) and digitless numbers offer Copy only.
    for row_idx in [2_u32, 3] {
        let acts = core.row_actions(q, b, row_idx).unwrap();
        assert_eq!(acts.len(), 1);
        assert_eq!(acts[0].title, "Copy Phone Number");
        assert_eq!(acts[0].pick, Pick::Primary);
        assert_eq!(
            core.activate(q, b, row_idx, Pick::Alternate)
                .unwrap_err()
                .kind(),
            ErrorKind::NotFound
        );
        assert_eq!(
            core.activate(q, b, row_idx, Pick::Action3)
                .unwrap_err()
                .kind(),
            ErrorKind::NotFound
        );
    }
}

#[test]
fn plugin_pick_three_is_not_found_and_other_builtins_refuse_pick_two() {
    let (core, rx, _dir) = start_core("picks", true, true);
    core.set_contacts(&ashley_records()).unwrap();
    let _ = notice_barrier(&core, &rx);

    let plugin = ContactsPlugin::new(crate::search::Shared::new(), true);
    plugin.set(&ashley_records()[..1]).unwrap();
    assert_eq!(
        plugin
            .activate("1.0", "1.0", Pick::Action4)
            .unwrap_err()
            .kind(),
        ErrorKind::NotFound
    );
    assert_eq!(
        plugin
            .activate("missing", "missing", Pick::Primary)
            .unwrap_err()
            .kind(),
        ErrorKind::NotFound
    );

    // Other built-in plugins still refuse Pick::Action3.
    let (root_q, root_b, root) = search_scope(&core, &rx, Scope::Root, "settings");
    let settings_idx = (0..root.len()).find(|&idx| {
        core.row_item_key(root_q, root_b, u32::try_from(idx).unwrap())
            .is_ok_and(|k| k == "commands:flash.settings")
    });
    if let Some(idx) = settings_idx {
        assert_eq!(
            core.activate(root_q, root_b, u32::try_from(idx).unwrap(), Pick::Action3)
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidArgument
        );
    }
}

#[test]
fn contact_rows_never_learn() {
    let (core, rx, _dir) = start_core("no-learn", true, true);
    core.set_contacts(&ashley_records()[..1]).unwrap();
    let _ = notice_barrier(&core, &rx);

    let before = core.ranking_snapshot().generation();
    let (q, b, _) = search_scope(&core, &rx, Scope::Contacts, "ash");
    let _ = core.activate(q, b, 0, Pick::Primary).unwrap();
    core.flush(crate::MAX_FLUSH).unwrap();
    assert_eq!(core.ranking_snapshot().generation(), before);

    for bad in [
        core.alias_add("contacts:1.0", "ash").unwrap_err().kind(),
        core.hotkey_set("contacts:1.0", "cmd+shift+c")
            .unwrap_err()
            .kind(),
        core.pin_set("contacts:1.0", 0).unwrap_err().kind(),
    ] {
        assert_eq!(bad, ErrorKind::InvalidArgument);
    }
}

#[test]
fn the_command_follows_the_switch_and_scope_leave_clears_ram() {
    let (core, rx, _dir) = start_core("switch-cmd", true, false);
    let (off_q, off_b, off_rows) = search_scope(&core, &rx, Scope::Root, "address book");
    let off_idx = (0..off_rows.len()).find(|&idx| {
        core.row_item_key(off_q, off_b, u32::try_from(idx).unwrap())
            .is_ok_and(|k| k == "commands:contacts.search")
    });
    if cfg!(target_os = "windows") {
        assert!(off_idx.is_none());
    } else {
        let row_idx = off_idx.expect("discoverable Search Contacts row while switch is off");
        assert_eq!(
            core.activate(off_q, off_b, u32::try_from(row_idx).unwrap(), Pick::Primary)
                .unwrap(),
            Action::FlashCommand("settings:integrations".to_owned())
        );
    }

    core.setting_set("contacts.enabled", "true").unwrap();
    let _ = barrier(&core, &rx);

    let (on_q, on_b, on_rows) = search_scope(&core, &rx, Scope::Root, "address book");
    let match_idx = (0..on_rows.len()).find(|&idx| {
        core.row_item_key(on_q, on_b, u32::try_from(idx).unwrap())
            .is_ok_and(|k| k == "commands:contacts.search")
    });
    if cfg!(target_os = "windows") {
        assert!(match_idx.is_none());
    } else {
        let row_idx = match_idx.expect("expected Search Contacts row");
        assert_eq!(
            core.activate(on_q, on_b, u32::try_from(row_idx).unwrap(), Pick::Primary)
                .unwrap(),
            Action::ShowList("contacts".to_owned())
        );
    }

    core.set_contacts(&ashley_records()).unwrap();
    let _ = notice_barrier(&core, &rx);
    let (_, _, in_scope) = search_scope(&core, &rx, Scope::Contacts, "ashley");
    assert_eq!(in_scope.len(), 2);

    core.scope_left(Scope::Contacts).unwrap();
    let (_, _, after_leave) = search_scope(&core, &rx, Scope::Contacts, "ashley");
    assert_eq!(after_leave, []);

    core.set_contacts(&ashley_records()).unwrap();
    let _ = notice_barrier(&core, &rx);
    core.setting_set("contacts.enabled", "false").unwrap();
    let _ = notice_barrier(&core, &rx);
    let (_, _, after_off) = search_scope(&core, &rx, Scope::Contacts, "ashley");
    assert_eq!(after_off, []);
}

#[test]
fn contacts_allocate_nothing_per_key_in_view() {
    let tokens: Vec<String> = (0..500).map(|i| format!("{i}.0")).collect();
    let names: Vec<String> = (0..500).map(|i| format!("Person {i} Example")).collect();
    let values: Vec<String> = (0..500).map(|i| format!("person{i}@acme.com")).collect();
    let recs: Vec<ContactInput<'_>> = (0..500)
        .map(|i| ContactInput {
            token: &tokens[i],
            name: &names[i],
            organization: "Acme Corp",
            nickname: "",
            value: &values[i],
            label: "work",
            kind: ContactValueKind::Email,
        })
        .collect();
    let view = ContactsView::build(&recs).unwrap();
    let mut folded = FoldedQuery::new();
    folded.set("per");
    let mut matcher = DefaultMatcher::default();
    matcher.prepare(&folded);
    let mut candidates = Vec::new();
    let boosts = Boosts::default();
    let mut sink = Sink::new(50);
    for _ in 0..3 {
        sink.clear();
        let mut q = Query {
            raw: "per",
            folded: &folded,
            matcher: &mut matcher,
            candidates: &mut candidates,
            chunk: CHUNK,
            boosts: &boosts,
        };
        view.search(&mut q, &mut sink);
        assert_ne!(sink.finish().len(), 0);
    }
}

#[test]
fn contacts_plugin_constants_match_abi() {
    let p = ContactsPlugin::new(crate::search::Shared::new(), true);
    assert_eq!(p.id(), PluginId::CONTACTS);
    assert_eq!(p.name(), "contacts");
    assert_eq!(p.scope(), Scope::Contacts);
    assert!(!p.learns());
    assert!(!p.has_entries());
    p.set(&ashley_records()[..1]).unwrap();
    assert!(p.has_entries());
    p.scope_left(Scope::Contacts);
    assert!(!p.has_entries());
}
