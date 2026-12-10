//! Wire contract, item key grammar, conflict resolution, limits and redaction for sync types.

use flash_types::account::{Account, AccountParts, SignInMethods};
use flash_types::sync::limits::{
    ACCOUNT_BYTES, ACCOUNT_ITEMS, CONFLICT_KEEP_DAYS, ITEM_KEY_BYTES, ITEM_VALUE_BYTES,
    PULL_BODY_BYTES, PULL_ITEMS, PUSH_BODY_BYTES, PUSH_ITEMS, TOMBSTONE_KEEP_DAYS, WRITE_BURST,
    WRITES_PER_MINUTE,
};
use flash_types::sync::rule::{
    ChangeFacts, ConflictCopy, Decision, Head, Outcome, counts_as_writes, decide,
    effective_changed_at,
};
use flash_types::sync::{
    Change, ChangeResult, ChangesPage, Conflict, ConflictParts, ItemKey, ItemKind, ItemState,
    PushReply, PushRequest, Scope, SyncMarker, SyncSummary, SyncSummaryParts,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

const CANARY: &str = "canary-9c31-sync-secret";
const RECORD_ID: &str = "0123456789abcdef0123456789abcdef";

fn round_trip<T>(value: &T, literal: &str)
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let written = serde_json::to_string(value).unwrap_or_else(|e| panic!("{literal}: {e}"));
    assert_eq!(written, literal);
    let read: T = serde_json::from_str(literal).unwrap_or_else(|e| panic!("{literal}: {e}"));
    assert_eq!(&read, value);
}

#[test]
fn limits_match_contract() {
    assert_eq!(ITEM_KEY_BYTES, 256);
    assert_eq!(ITEM_VALUE_BYTES, 65_536);
    assert_eq!(ACCOUNT_ITEMS, 5_000);
    assert_eq!(ACCOUNT_BYTES, 10_485_760);
    assert_eq!(WRITES_PER_MINUTE, 120);
    assert_eq!(WRITE_BURST, 5_000);
    assert_eq!(CONFLICT_KEEP_DAYS, 30);
    assert_eq!(TOMBSTONE_KEEP_DAYS, 180);
    assert_eq!(PUSH_ITEMS, 500);
    assert_eq!(PUSH_BODY_BYTES, 2_097_152);
    assert_eq!(PULL_ITEMS, 500);
    assert_eq!(PULL_BODY_BYTES, 2_097_152);
}

#[test]
fn item_key_accepts_every_valid_form() {
    let cases = [
        (
            "setting/macos/commands.launcher_hotkey",
            ItemKind::Setting,
            Scope::Macos,
        ),
        (
            "setting/windows/general.theme",
            ItemKind::Setting,
            Scope::Windows,
        ),
        (
            "setting/macos/section.sub.key",
            ItemKind::Setting,
            Scope::Macos,
        ),
        (
            "plugin_settings/macos/kenny/gif-search",
            ItemKind::PluginSettings,
            Scope::Macos,
        ),
        (
            "plugin_settings/windows/a0/b-1",
            ItemKind::PluginSettings,
            Scope::Windows,
        ),
        (
            "snippet/0123456789abcdef0123456789abcdef",
            ItemKind::Snippet,
            Scope::All,
        ),
        (
            "quicklink/fedcba9876543210fedcba9876543210",
            ItemKind::Quicklink,
            Scope::All,
        ),
        ("plugin/kenny/gif-search", ItemKind::Plugin, Scope::All),
    ];

    for (raw, kind, scope) in cases {
        let parsed = ItemKey::parse(raw).unwrap_or_else(|e| panic!("{raw}: {e}"));
        assert_eq!(parsed.kind(), kind, "{raw}");
        assert_eq!(parsed.scope(), scope, "{raw}");
        assert_eq!(parsed.as_str(), raw);
        assert_eq!(parsed.to_string(), raw);
        assert_eq!(raw.parse::<ItemKey>(), Ok(parsed.clone()));
        assert_eq!(ItemKey::parse_lenient(raw), Ok(parsed));
    }

    // Exact maximum length (256 bytes) is accepted.
    let prefix = "setting/macos/a.";
    let max_len = format!("{prefix}{}", "x".repeat(ITEM_KEY_BYTES - prefix.len()));
    assert_eq!(max_len.len(), ITEM_KEY_BYTES);
    let parsed = ItemKey::parse(&max_len).unwrap();
    assert_eq!(parsed.kind(), ItemKind::Setting);
    assert_eq!(parsed.scope(), Scope::Macos);
}

#[test]
fn item_key_rejects_malformed_inputs() {
    let over_max = format!("setting/macos/a.{}", "x".repeat(ITEM_KEY_BYTES));
    let long_part = "a".repeat(33);
    let long_author = format!("plugin/{long_part}/name");
    let long_name = format!("plugin/author/{long_part}");

    let invalid = [
        "",
        "setting",
        "setting/",
        "/setting/macos/a.b",
        "setting/macos/a.b/",
        "setting//macos/a.b",
        "setting/linux/a.b",
        "setting/all/a.b",
        "setting/macos/nodot",
        "setting/macos/.key",
        "setting/macos/section.",
        "setting/macos/section..key",
        "setting/macos/section.key/extra",
        "setting/macos/a.b c",
        "setting/macos/a.\tb",
        "setting/macos/a.\nb",
        "setting/macos/a.\x7fb",
        "setting/macos/a.b\u{00e9}",
        "plugin_settings/macos/onlyauthor",
        "plugin_settings/macos/author/name/extra",
        "plugin_settings/linux/author/name",
        "plugin_settings/macos/Author/name",
        "plugin_settings/macos/-author/name",
        "plugin_settings/macos/author/-name",
        "snippet/0123456789abcdef0123456789abcde",
        "snippet/0123456789abcdef0123456789abcdef0",
        "snippet/0123456789ABCDEF0123456789abcdef",
        "snippet/0123456789abcdef0123456789abcdeg",
        "snippet/0123456789abcdef0123456789abcdef/extra",
        "quicklink/not-hex",
        "plugin/onlyauthor",
        "plugin/author/name/extra",
        "plugin/Author/name",
        "plugin/author/Name",
        "plugin/author/name_bad",
        "future_kind/macos/something",
        &over_max,
        &long_author,
        &long_name,
    ];

    for raw in invalid {
        assert!(ItemKey::parse(raw).is_err(), "strict accepted {raw:?}");
    }
}

#[test]
fn item_key_parse_lenient_accepts_unknown_kinds_only_when_well_formed() {
    let key = ItemKey::parse_lenient("future_kind/macos/item-1").unwrap();
    assert_eq!(key.kind(), ItemKind::Unknown);
    assert_eq!(key.scope(), Scope::Unknown);
    assert_eq!(key.as_str(), "future_kind/macos/item-1");

    // Known kinds still validate strictly under lenient parsing, and base character/segment rules apply.
    let over_max = format!("future_kind/{}", "a".repeat(ITEM_KEY_BYTES));
    for bad in [
        "",
        "no_slash",
        "future_kind/",
        "/future_kind/a",
        "future_kind//a",
        "future_kind/has space",
        "future_kind/\x01",
        "future_kind/\u{00e9}",
        "setting/linux/a.b",
        "snippet/too_short",
        "plugin/Bad/name",
        &over_max,
    ] {
        assert!(
            ItemKey::parse_lenient(bad).is_err(),
            "lenient accepted {bad:?}"
        );
    }
}

#[test]
fn item_key_serde_round_trip() {
    let key = ItemKey::parse("plugin/kenny/gif-search").unwrap();
    round_trip(&key, r#""plugin/kenny/gif-search""#);
    assert!(serde_json::from_str::<ItemKey>(r#""future_kind/a""#).is_err());
}

#[test]
fn effective_changed_at_handles_skew_defaults_clamping_and_overflow() {
    // Device-made default stays 0 regardless of clocks.
    assert_eq!(effective_changed_at(0, 1_000, 2_000), 0);
    assert_eq!(effective_changed_at(0, i64::MAX, i64::MIN), 0);

    // Normal skew removal: device clock 1 hour ahead of server.
    assert_eq!(effective_changed_at(4_600, 4_700, 1_100), 1_000);

    // Device clock 1 hour behind server.
    assert_eq!(effective_changed_at(1_000, 1_100, 4_700), 4_600);

    // Claimed edit time after sent_at is capped at received_at.
    assert_eq!(effective_changed_at(2_000, 1_000, 1_500), 1_500);

    // Very old edit time producing negative adjusted value clamps to 0.
    assert_eq!(effective_changed_at(10, 5_000, 1_000), 0);

    // Negative received_at clamps safely to 0 without panicking.
    assert_eq!(effective_changed_at(100, 100, -50), 0);

    // Overflow edges handled in i128.
    assert_eq!(effective_changed_at(i64::MAX, i64::MIN, i64::MAX), i64::MAX);
    assert_eq!(effective_changed_at(i64::MIN, i64::MAX, 100), 0);
}

fn head(revision: i64, changed_at: i64, deleted: bool, byte: u8) -> Head {
    Head {
        revision,
        changed_at,
        deleted,
        digest: [byte; 32],
    }
}

fn change(
    base_revision: i64,
    changed_at: i64,
    deleted: bool,
    byte: u8,
    merge: bool,
) -> ChangeFacts {
    ChangeFacts {
        base_revision,
        changed_at,
        deleted,
        digest: [byte; 32],
        merge,
    }
}

#[test]
fn decide_handles_missing_head_and_identical_values() {
    assert_eq!(
        decide(None, &change(0, 100, true, 0, false)),
        Decision {
            outcome: Outcome::Same,
            copy: ConflictCopy::None,
        }
    );
    assert_eq!(
        decide(None, &change(0, 100, false, 1, false)),
        Decision {
            outcome: Outcome::Applied,
            copy: ConflictCopy::None,
        }
    );
    assert_eq!(
        decide(None, &change(0, 0, false, 1, true)),
        Decision {
            outcome: Outcome::Applied,
            copy: ConflictCopy::None,
        }
    );

    // Identical head and change (both tombstones or equal live digests) -> Same, even if base behind.
    assert_eq!(
        decide(
            Some(&head(5, 100, true, 1)),
            &change(1, 200, true, 2, false)
        ),
        Decision {
            outcome: Outcome::Same,
            copy: ConflictCopy::None,
        }
    );
    assert_eq!(
        decide(
            Some(&head(5, 100, false, 7)),
            &change(1, 50, false, 7, true)
        ),
        Decision {
            outcome: Outcome::Same,
            copy: ConflictCopy::None,
        }
    );
}

#[test]
fn decide_applies_matching_base_revision() {
    assert_eq!(
        decide(
            Some(&head(5, 200, false, 1)),
            &change(5, 100, false, 2, false)
        ),
        Decision {
            outcome: Outcome::Applied,
            copy: ConflictCopy::None,
        }
    );
    assert_eq!(
        decide(
            Some(&head(5, 200, false, 1)),
            &change(5, 100, true, 0, false)
        ),
        Decision {
            outcome: Outcome::Applied,
            copy: ConflictCopy::None,
        }
    );
}

#[test]
fn decide_yields_on_merge_and_zero_changed_at() {
    // Base behind + merge: yields to head; live change leaves ConflictCopy::Change, tombstone/eff=0 leave None.
    assert_eq!(
        decide(
            Some(&head(5, 100, false, 1)),
            &change(0, 500, false, 2, true)
        ),
        Decision {
            outcome: Outcome::Kept,
            copy: ConflictCopy::Change,
        }
    );
    assert_eq!(
        decide(
            Some(&head(5, 100, false, 1)),
            &change(0, 500, true, 0, true)
        ),
        Decision {
            outcome: Outcome::Kept,
            copy: ConflictCopy::None,
        }
    );
    assert_eq!(
        decide(Some(&head(5, 100, false, 1)), &change(0, 0, false, 2, true)),
        Decision {
            outcome: Outcome::Kept,
            copy: ConflictCopy::None,
        }
    );

    // Base behind + eff == 0 (device-made default): yields with no copy.
    assert_eq!(
        decide(
            Some(&head(5, 100, false, 1)),
            &change(2, 0, false, 2, false)
        ),
        Decision {
            outcome: Outcome::Kept,
            copy: ConflictCopy::None,
        }
    );
}

#[test]
fn decide_resolves_stale_and_future_base_by_effective_time() {
    // Base behind + change newer than head: Applied; losing live head becomes Head copy,
    // losing tombstone or losing default (head.changed_at == 0) leaves no copy.
    assert_eq!(
        decide(
            Some(&head(5, 100, false, 1)),
            &change(2, 200, false, 2, false)
        ),
        Decision {
            outcome: Outcome::Applied,
            copy: ConflictCopy::Head,
        }
    );
    assert_eq!(
        decide(
            Some(&head(5, 100, false, 1)),
            &change(2, 200, true, 0, false)
        ),
        Decision {
            outcome: Outcome::Applied,
            copy: ConflictCopy::Head,
        }
    );
    assert_eq!(
        decide(
            Some(&head(5, 100, true, 0)),
            &change(2, 200, false, 2, false)
        ),
        Decision {
            outcome: Outcome::Applied,
            copy: ConflictCopy::None,
        }
    );
    assert_eq!(
        decide(
            Some(&head(5, 0, false, 1)),
            &change(2, 200, false, 2, false)
        ),
        Decision {
            outcome: Outcome::Applied,
            copy: ConflictCopy::None,
        }
    );

    // Base behind + tie or older change: Kept; live losing change leaves Change copy, losing tombstone leaves None.
    assert_eq!(
        decide(
            Some(&head(5, 200, false, 1)),
            &change(2, 200, false, 2, false)
        ),
        Decision {
            outcome: Outcome::Kept,
            copy: ConflictCopy::Change,
        }
    );
    assert_eq!(
        decide(
            Some(&head(5, 200, false, 1)),
            &change(2, 150, true, 0, false)
        ),
        Decision {
            outcome: Outcome::Kept,
            copy: ConflictCopy::None,
        }
    );
    assert_eq!(
        decide(
            Some(&head(5, 200, true, 0)),
            &change(2, 150, false, 2, false)
        ),
        Decision {
            outcome: Outcome::Kept,
            copy: ConflictCopy::Change,
        }
    );

    // Base revision above head is treated as behind.
    assert_eq!(
        decide(
            Some(&head(5, 200, false, 1)),
            &change(9, 150, false, 2, false)
        ),
        Decision {
            outcome: Outcome::Kept,
            copy: ConflictCopy::Change,
        }
    );
    assert_eq!(
        decide(
            Some(&head(5, 100, false, 1)),
            &change(9, 250, false, 2, false)
        ),
        Decision {
            outcome: Outcome::Applied,
            copy: ConflictCopy::Head,
        }
    );
}

#[test]
fn counts_as_writes_matches_head_and_copy_deltas() {
    assert_eq!(
        counts_as_writes(&Decision {
            outcome: Outcome::Same,
            copy: ConflictCopy::None,
        }),
        0
    );
    assert_eq!(
        counts_as_writes(&Decision {
            outcome: Outcome::Kept,
            copy: ConflictCopy::None,
        }),
        0
    );
    assert_eq!(
        counts_as_writes(&Decision {
            outcome: Outcome::Applied,
            copy: ConflictCopy::None,
        }),
        1
    );
    assert_eq!(
        counts_as_writes(&Decision {
            outcome: Outcome::Kept,
            copy: ConflictCopy::Change,
        }),
        1
    );
    assert_eq!(
        counts_as_writes(&Decision {
            outcome: Outcome::Applied,
            copy: ConflictCopy::Head,
        }),
        2
    );
}

#[test]
fn wire_types_round_trip_exact_json() {
    let key = format!("snippet/{RECORD_ID}");

    round_trip(
        &PushRequest {
            generation: 1,
            sent_at: 1_764_400_100,
            merge: false,
            changes: vec![
                Change {
                    key: key.clone(),
                    base_revision: 3,
                    changed_at: 1_764_400_050,
                    deleted: false,
                    value: Some(r#"{"name":"sig"}"#.to_owned()),
                },
                Change {
                    key: "setting/macos/general.theme".to_owned(),
                    base_revision: 4,
                    changed_at: 1_764_400_060,
                    deleted: true,
                    value: None,
                },
            ],
        },
        r#"{"generation":1,"sent_at":1764400100,"merge":false,"changes":[{"key":"snippet/0123456789abcdef0123456789abcdef","base_revision":3,"changed_at":1764400050,"deleted":false,"value":"{\"name\":\"sig\"}"},{"key":"setting/macos/general.theme","base_revision":4,"changed_at":1764400060,"deleted":true}]}"#,
    );

    round_trip(
        &PushReply::new(
            1,
            6,
            vec![
                ChangeResult::Applied { revision: 5 },
                ChangeResult::Same { revision: 4 },
                ChangeResult::Kept {
                    revision: 6,
                    changed_at: 1_764_400_090,
                    deleted: false,
                    value: Some("{}".to_owned()),
                },
                ChangeResult::Kept {
                    revision: 7,
                    changed_at: 1_764_400_095,
                    deleted: true,
                    value: None,
                },
            ],
        ),
        r#"{"generation":1,"revision":6,"results":[{"status":"applied","revision":5},{"status":"same","revision":4},{"status":"kept","revision":6,"changed_at":1764400090,"deleted":false,"value":"{}"},{"status":"kept","revision":7,"changed_at":1764400095,"deleted":true}]}"#,
    );

    round_trip(
        &ChangesPage::new(
            1,
            10,
            2,
            vec![
                ItemState::new(key.clone(), 5, 1_764_400_050, false, Some("{}".to_owned())),
                ItemState::new(
                    "setting/macos/general.theme".to_owned(),
                    6,
                    1_764_400_060,
                    true,
                    None,
                ),
            ],
            true,
        ),
        r#"{"generation":1,"revision":10,"pruned_through":2,"items":[{"key":"snippet/0123456789abcdef0123456789abcdef","revision":5,"changed_at":1764400050,"deleted":false,"value":"{}"},{"key":"setting/macos/general.theme","revision":6,"changed_at":1764400060,"deleted":true}],"has_more":true}"#,
    );

    round_trip(
        &SyncSummary::new(SyncSummaryParts {
            generation: 2,
            revision: 42,
            account_ref: "0123456789abcdef0123456789abcdef".to_owned(),
            items_used: 312,
            items_limit: ACCOUNT_ITEMS,
            bytes_used: 1_234_567,
            bytes_limit: ACCOUNT_BYTES,
            conflicts: 1,
        }),
        r#"{"generation":2,"revision":42,"account_ref":"0123456789abcdef0123456789abcdef","items_used":312,"items_limit":5000,"bytes_used":1234567,"bytes_limit":10485760,"conflicts":1}"#,
    );

    round_trip(
        &Conflict::new(ConflictParts {
            id: 9,
            key,
            changed_at: 1_764_400_050,
            lost_at: 1_764_400_100,
            kept_until: 1_766_992_100,
            value: r#"{"name":"old"}"#.to_owned(),
        }),
        r#"{"id":9,"key":"snippet/0123456789abcdef0123456789abcdef","changed_at":1764400050,"lost_at":1764400100,"kept_until":1766992100,"value":"{\"name\":\"old\"}"}"#,
    );

    round_trip(&SyncMarker::new(1, 42), r#"{"generation":1,"revision":42}"#);
}

#[test]
fn account_with_sync_round_trips_and_omits_none() {
    let base = Account::new(AccountParts {
        email: "ada@example.test".to_owned(),
        created_at: 1,
        two_factor: false,
        backup_codes_left: 0,
        deletion: None,
        two_factor_recovery: None,
        email_change: None,
        notification_address: None,
        sign_in: SignInMethods::default(),
        second_factor_on: false,
    });
    assert_eq!(base.sync, None);
    let without = serde_json::to_string(&base).unwrap();
    assert!(!without.contains("\"sync\""), "{without}");

    let with_marker = base.clone().with_sync(Some(SyncMarker::new(2, 99)));
    assert_eq!(with_marker.sync, Some(SyncMarker::new(2, 99)));
    let encoded = serde_json::to_string(&with_marker).unwrap();
    assert!(
        encoded.ends_with(r#","sync":{"generation":2,"revision":99}}"#),
        "{encoded}"
    );
    let decoded: Account = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, with_marker);

    let cleared = with_marker.with_sync(None);
    assert_eq!(cleared, base);
}

#[test]
fn unknown_enum_variants_decode_and_refuse_to_serialize() {
    let newer_result: ChangeResult =
        serde_json::from_str(r#"{"status":"deferred","retry_at":999}"#).unwrap();
    assert_eq!(newer_result, ChangeResult::Unknown);
    assert!(serde_json::to_string(&ChangeResult::Unknown).is_err());

    let newer_kind: ItemKind = serde_json::from_str(r#""workflow""#).unwrap();
    assert_eq!(newer_kind, ItemKind::Unknown);
    assert!(serde_json::to_string(&ItemKind::Unknown).is_err());

    let newer_scope: Scope = serde_json::from_str(r#""linux""#).unwrap();
    assert_eq!(newer_scope, Scope::Unknown);
    assert!(serde_json::to_string(&Scope::Unknown).is_err());
}

#[test]
fn requests_and_responses_ignore_unknown_members() {
    let req: PushRequest = serde_json::from_str(
        r#"{"generation":1,"sent_at":10,"changes":[{"key":"plugin/a/b","base_revision":0,"changed_at":10,"extra":true}],"future":1}"#,
    )
    .unwrap();
    assert!(!req.merge);
    assert_eq!(req.changes.len(), 1);
    assert!(!req.changes[0].deleted);
    assert_eq!(req.changes[0].value, None);
}

#[test]
fn sync_debug_redacts_values_and_keeps_keys() {
    let key = format!("snippet/{RECORD_ID}");
    let change = Change {
        key: key.clone(),
        base_revision: 1,
        changed_at: 10,
        deleted: false,
        value: Some(CANARY.to_owned()),
    };
    let kept = ChangeResult::Kept {
        revision: 2,
        changed_at: 20,
        deleted: false,
        value: Some(CANARY.to_owned()),
    };
    let state = ItemState::new(key.clone(), 2, 20, false, Some(CANARY.to_owned()));
    let conflict = Conflict::new(ConflictParts {
        id: 7,
        key: key.clone(),
        changed_at: 10,
        lost_at: 20,
        kept_until: 30,
        value: CANARY.to_owned(),
    });

    for (name, printed, expects_key) in [
        ("Change", format!("{change:?}"), true),
        ("ChangeResult::Kept", format!("{kept:?}"), false),
        ("ItemState", format!("{state:?}"), true),
        ("Conflict", format!("{conflict:?}"), true),
    ] {
        assert!(!printed.contains(CANARY), "{name}: {printed}");
        assert!(printed.contains("***"), "{name}: {printed}");
        if expects_key {
            assert!(printed.contains(&key), "{name}: {printed}");
        }
    }
}

#[cfg(feature = "openapi")]
#[test]
fn sync_openapi_schemas_build_and_omit_unknown() {
    use utoipa::PartialSchema;

    for (name, schema) in [
        ("ItemKey", serde_json::to_value(ItemKey::schema()).unwrap()),
        (
            "ItemKind",
            serde_json::to_value(ItemKind::schema()).unwrap(),
        ),
        ("Scope", serde_json::to_value(Scope::schema()).unwrap()),
        (
            "SyncMarker",
            serde_json::to_value(SyncMarker::schema()).unwrap(),
        ),
        (
            "PushRequest",
            serde_json::to_value(PushRequest::schema()).unwrap(),
        ),
        ("Change", serde_json::to_value(Change::schema()).unwrap()),
        (
            "PushReply",
            serde_json::to_value(PushReply::schema()).unwrap(),
        ),
        (
            "ChangeResult",
            serde_json::to_value(ChangeResult::schema()).unwrap(),
        ),
        (
            "ChangesPage",
            serde_json::to_value(ChangesPage::schema()).unwrap(),
        ),
        (
            "ItemState",
            serde_json::to_value(ItemState::schema()).unwrap(),
        ),
        (
            "SyncSummary",
            serde_json::to_value(SyncSummary::schema()).unwrap(),
        ),
        (
            "Conflict",
            serde_json::to_value(Conflict::schema()).unwrap(),
        ),
    ] {
        let text = schema.to_string();
        assert!(!text.is_empty(), "{name}");
        assert!(!text.contains("\"unknown\""), "{name}: {text}");
    }
}
