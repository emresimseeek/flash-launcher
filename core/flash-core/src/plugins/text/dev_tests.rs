//! Integration tests for developer text tools inside the text scope.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use super::built_titles_for_test;
use super::devtools::{dev_full_call_counts, reset_dev_full_call_counts};
use super::transforms::PREVIEW_MAX_CHARS;
use crate::abi::{Pick, Scope, TEXT_INPUT_MAX_BYTES, TEXT_RESULT_MAX_BYTES, TextSource};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::core::{Core, CoreConfig, Event};
use crate::devtools::hash::HASH_PREVIEW_MAX_BYTES;
use crate::search::SearchRequest;
use crate::test_support::block::{Row, read_block};
use crate::test_support::wait::EVENT_WAIT;
use crate::text_input::TextInput;

const TEST_KEY: [u8; 32] = [0x42; 32];
const RFC_JWT: &str = "eyJ0eXAiOiJKV1QiLA0KICJhbGciOiJIUzI1NiJ9.\
eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFtcGxlLmNvbS9pc19yb290Ijp0cnVlfQ.\
dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

struct DevTextFixture {
    core: Core,
    rx: Receiver<crate::AlignedBytes>,
    _dir: flash_testkit::Scratch,
}

impl DevTextFixture {
    fn new(name: &str, dev_tools: bool) -> Self {
        let dir = flash_testkit::Scratch::new("text-dev", name);
        let (tx, rx) = mpsc::channel();
        let core = Core::new(CoreConfig {
            data_dir: dir.path().to_path_buf(),
            events: Some(Arc::new(move |ev| {
                if let Event::Results(block) = ev {
                    let _ = tx.send(block);
                }
            })),
            clock: Some(Arc::new(CoreClock::fixed(1_700_000_000_000))),
            selected_text: true,
            dev_tools,
            random_key: dev_tools.then_some(TEST_KEY),
            ..CoreConfig::default()
        })
        .unwrap();
        Self {
            core,
            rx,
            _dir: dir,
        }
    }

    fn search(&self, scope: Scope, text: &str) -> (u64, u64, Vec<Row>) {
        let q = self
            .core
            .search(&SearchRequest {
                text,
                scope,
                limit: 50,
                offset: 0,
                plugin: "",
                clip_kinds: 0,
                tag: "",
            })
            .unwrap();
        loop {
            let bytes = self.rx.recv_timeout(EVENT_WAIT).unwrap();
            let block = read_block(&bytes);
            if block.query_no == q {
                return (block.query_no, block.block_no, block.rows);
            }
        }
    }
}

#[test]
fn dev_entries_need_the_bit() {
    let f = DevTextFixture::new("off", false);
    f.core
        .text_input_set(r#"{"a":1}"#, TextSource::Selection, 0)
        .unwrap();
    let (_, _, rows) = f.search(Scope::Text, "");
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert!(!titles.contains(&"Format JSON"));
    assert!(!titles.contains(&"Encode Base64"));
    assert!(!titles.contains(&"SHA-256 Hash"));
}

#[test]
fn a_failed_entry_is_left_out() {
    let f = DevTextFixture::new("failed", true);
    f.core
        .text_input_set("not valid json or jwt!", TextSource::Selection, 0)
        .unwrap();
    let (_, _, rows) = f.search(Scope::Text, "");
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert!(!titles.contains(&"Format JSON"));
    assert!(!titles.contains(&"Minify JSON"));
    assert!(!titles.contains(&"Decode Base64"));
    assert!(!titles.contains(&"Decode JWT"));

    // Pure whitespace must not offer Decode Base64.
    f.core
        .text_input_set("   \t\n  ", TextSource::Selection, 0)
        .unwrap();
    let (_, _, ws_rows) = f.search(Scope::Text, "");
    let ws_titles: Vec<&str> = ws_rows.iter().map(|r| r.title.as_str()).collect();
    assert!(!ws_titles.contains(&"Decode Base64"));
}

#[test]
fn an_unchanged_result_is_left_out() {
    let f = DevTextFixture::new("unchanged", true);
    // Already formatted JSON: Format JSON is omitted, Minify JSON is shown.
    f.core
        .text_input_set("{\n  \"a\": 1\n}", TextSource::Selection, 0)
        .unwrap();
    let (_, _, rows) = f.search(Scope::Text, "");
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert!(!titles.contains(&"Format JSON"));
    assert!(titles.contains(&"Minify JSON"));

    // Unreserved ASCII only: URL Encode and URL Decode are both omitted.
    f.core
        .text_input_set("alpha_123-ok.tilde~", TextSource::Selection, 0)
        .unwrap();
    let (_, _, rows2) = f.search(Scope::Text, "");
    let titles2: Vec<&str> = rows2.iter().map(|r| r.title.as_str()).collect();
    assert!(!titles2.contains(&"URL Encode"));
    assert!(!titles2.contains(&"URL Decode"));
}

#[test]
fn plain_prose_lists_encoders_and_hashes_only() {
    let f = DevTextFixture::new("prose", true);
    f.core
        .text_input_set("hello world", TextSource::Selection, 0)
        .unwrap();
    let (_, _, rows) = f.search(Scope::Text, "");
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    for expected in [
        "Encode Base64",
        "URL Encode",
        "MD5 Hash",
        "SHA-1 Hash",
        "SHA-256 Hash",
        "SHA-384 Hash",
        "SHA-512 Hash",
    ] {
        assert!(titles.contains(&expected), "missing {expected}");
    }
    for omitted in [
        "Format JSON",
        "Minify JSON",
        "Decode Base64",
        "URL Decode",
        "Decode JWT",
    ] {
        assert!(!titles.contains(&omitted), "unexpected {omitted}");
    }
}

#[test]
fn encoders_and_hashes_are_listed_without_a_full_apply() {
    let large = "hello world! ".repeat(8_000);
    assert!(large.len() > HASH_PREVIEW_MAX_BYTES);
    let input = TextInput {
        text: Arc::from(large),
        source: TextSource::Selection,
        flags: 0,
        generation: 1,
        target: crate::text_input::TextInputTarget::TextScope,
    };
    reset_dev_full_call_counts();
    let titles = built_titles_for_test(&input, true, 1_700_000_000_000);
    assert!(titles.iter().any(|t| t == "Encode Base64"));
    assert!(titles.iter().any(|t| t == "URL Encode"));
    assert!(titles.iter().any(|t| t == "SHA-256 Hash"));
    assert_eq!(dev_full_call_counts(), (0, 0, 0));
}

#[test]
fn url_encode_of_1mib_reserved_bytes_is_exactly_the_cap() {
    let f = DevTextFixture::new("url-cap", true);
    let spaces = " ".repeat(TEXT_INPUT_MAX_BYTES);
    f.core
        .text_input_set(&spaces, TextSource::Selection, 0)
        .unwrap();
    let (q, b, rows) = f.search(Scope::Text, "url encode");
    assert_eq!(rows[0].title, "URL Encode");
    let Action::PasteText(encoded) = f.core.activate(q, b, 0, Pick::Primary).unwrap() else {
        panic!("expected PasteText");
    };
    assert_eq!(encoded.len(), TEXT_RESULT_MAX_BYTES);
}

#[test]
fn json_previews_are_one_line() {
    let f = DevTextFixture::new("json-preview", true);
    f.core
        .text_input_set(r#"{"a":1,"b":[true]}"#, TextSource::Selection, 0)
        .unwrap();
    let (_, _, rows) = f.search(Scope::Text, "format json");
    assert_eq!(rows[0].title, "Format JSON");
    assert_eq!(rows[0].subtitle, r#"{ "a": 1, "b": [true] }"#);
    assert!(!rows[0].subtitle.contains('\n'));
}

#[test]
fn hash_previews_above_64k_say_made_on_enter() {
    let f = DevTextFixture::new("hash-64k", true);
    let over = "a".repeat(HASH_PREVIEW_MAX_BYTES + 1);
    f.core
        .text_input_set(&over, TextSource::Selection, 0)
        .unwrap();
    let (q, b, rows) = f.search(Scope::Text, "sha-256");
    assert_eq!(rows[0].title, "SHA-256 Hash");
    assert_eq!(rows[0].subtitle, "Made on Enter");
    let Action::CopyText(digest) = f.core.activate(q, b, 0, Pick::Primary).unwrap() else {
        panic!("expected CopyText");
    };
    assert_eq!(digest.len(), 64);
}

#[test]
fn copy_only_rows_never_paste() {
    let f = DevTextFixture::new("copy-only", true);
    f.core
        .text_input_set(RFC_JWT, TextSource::Selection, 0)
        .unwrap();
    let (q_jwt, b_jwt, rows_jwt) = f.search(Scope::Text, "decode jwt");
    assert_eq!(rows_jwt[0].title, "Decode JWT");
    assert!(matches!(
        f.core.activate(q_jwt, b_jwt, 0, Pick::Primary).unwrap(),
        Action::CopyText(_)
    ));
    assert!(matches!(
        f.core.activate(q_jwt, b_jwt, 0, Pick::Alternate).unwrap(),
        Action::CopyText(_)
    ));
    let jwt_actions = f.core.row_actions(q_jwt, b_jwt, 0).unwrap();
    assert_eq!(jwt_actions.len(), 1);
    assert_eq!(jwt_actions[0].title, "Copy Decoded JWT");

    let (q_h, b_h, rows_h) = f.search(Scope::Text, "md5");
    assert_eq!(rows_h[0].title, "MD5 Hash");
    assert!(matches!(
        f.core.activate(q_h, b_h, 0, Pick::Primary).unwrap(),
        Action::CopyText(_)
    ));
    assert!(matches!(
        f.core.activate(q_h, b_h, 0, Pick::Alternate).unwrap(),
        Action::CopyText(_)
    ));
    let hash_actions = f.core.row_actions(q_h, b_h, 0).unwrap();
    assert_eq!(hash_actions.len(), 1);
    assert_eq!(hash_actions[0].title, "Copy Hash");
}

#[test]
fn transform_rows_take_sel1s_words() {
    let f = DevTextFixture::new("transform-words", true);
    f.core
        .text_input_set(r#"{"a":1}"#, TextSource::Selection, 0)
        .unwrap();
    let (q, b, rows) = f.search(Scope::Text, "format json");
    assert_eq!(rows[0].title, "Format JSON");
    let actions = f.core.row_actions(q, b, 0).unwrap();
    assert_eq!(actions.len(), 2);
    assert_eq!(actions[0].title, "Replace Text");
    assert_eq!(actions[1].title, "Copy Result");
}

#[test]
fn previews_agree_with_the_full_result() {
    let f = DevTextFixture::new("preview-agree", true);
    let long_plain = "hello world & friends! ".repeat(20);
    f.core
        .text_input_set(&long_plain, TextSource::Selection, 0)
        .unwrap();

    for query in ["encode base64", "url encode", "md5", "sha-256", "sha-512"] {
        let (q, b, rows) = f.search(Scope::Text, query);
        let preview = rows[0].subtitle.clone();
        let full = match f.core.activate(q, b, 0, Pick::Alternate).unwrap() {
            Action::CopyText(s) | Action::PasteText(s) => s,
            other => panic!("unexpected action {other:?}"),
        };
        let expected = if full.chars().count() > PREVIEW_MAX_CHARS {
            let prefix: String = full.chars().take(PREVIEW_MAX_CHARS).collect();
            format!("{prefix}…")
        } else {
            full
        };
        assert_eq!(preview, expected, "query {query}");
    }
}

#[test]
fn selected_text_finds_the_tool_names() {
    let f = DevTextFixture::new("root-alt-names", true);
    for query in [
        "format json",
        "base64",
        "url encode",
        "decode jwt",
        "hash",
        "sha-256",
        "md5",
    ] {
        let (_, _, rows) = f.search(Scope::Root, query);
        assert_eq!(
            rows.first().map(|r| r.title.as_str()),
            Some("Selected Text"),
            "query {query}"
        );
    }
}
