//! The wire rules end to end: the committed fixtures, the bad-input table, the caps and cuts, and
//! the plugin.json rules.
#![expect(
    clippy::unwrap_used,
    reason = "the helpers fail the test loudly on a fixture that does not parse"
)]

use std::fmt::Write as _;
use std::path::PathBuf;

use flash_plugin_protocol::decode::{
    self, ActionOutcome, Broken, Incoming, Line, Reply, ResponseId,
};
use flash_plugin_protocol::limits::{
    ACTIONS_PER_ROW, QUERY_TEXT_BYTES, QUERY_TEXT_MULTILINE_BYTES, ROWS_PER_REPLY, TEXT_BYTES,
};
use flash_plugin_protocol::manifest::{Entry, Manifest, Refusal};
use flash_plugin_protocol::message::{
    ActionId, ActionResponse, ErrorResponse, FlashNotification, LogLevel, Os, PluginNotification,
    QueryResponse, Request, StartResponse,
};
use flash_plugin_protocol::row::{self, Action, FollowUp};
use serde_json::Value;
use serde_json::value::RawValue;

fn examples() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../sdk/schema/v1/examples")
}

fn round_trips<T: serde::de::DeserializeOwned + serde::Serialize>(text: &str) {
    let value: T = serde_json::from_str(text).unwrap();
    let again: Value = serde_json::to_value(&value).unwrap();
    let original: Value = serde_json::from_str(text).unwrap();
    assert_eq!(again, original, "{text}");
}

#[test]
fn every_fixture_parses_as_its_kind_and_round_trips() {
    let mut seen = 0;
    for entry in std::fs::read_dir(examples()).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        let text = std::fs::read_to_string(&path).unwrap();
        let text = text.trim_end();
        let (method, kind) = name
            .trim_end_matches(".json")
            .split_once('.')
            .unwrap_or_else(|| panic!("{name} is not <method>.<kind>.json"));
        match (method, kind) {
            ("start" | "query" | "action", "request") => round_trips::<Request>(text),
            ("cancel" | "settingsChanged" | "shutdown", "notification") => {
                round_trips::<FlashNotification>(text);
            }
            ("loading" | "log", "notification") => {
                round_trips::<PluginNotification>(text);
                assert!(matches!(
                    decode::decode_line(text),
                    Ok(Line::Message(Incoming::Loading(_) | Incoming::Log(..)))
                ));
            }
            ("start", "response") => {
                round_trips::<StartResponse>(text);
                let raw = result_of(text, ResponseId::Start);
                decode::start_result(raw).unwrap();
            }
            ("query", "response") => {
                round_trips::<QueryResponse>(text);
                let rows = decode::query_result(result_of(text, ResponseId::Query(42))).unwrap();
                assert_eq!(rows.rows.len(), 2);
                assert_eq!(rows.rows[0].actions.len(), 3);
                assert_eq!(rows.rows[1].actions.len(), 1);
                assert_eq!(rows.dropped_rows + rows.dropped_actions, 0);
            }
            ("action", "response") => {
                round_trips::<ActionResponse>(text);
                let outcome =
                    decode::action_result(result_of(text, ResponseId::Action(ActionId(1))))
                        .unwrap();
                assert_eq!(
                    outcome,
                    ActionOutcome {
                        then: Some(Ok(FollowUp::CopyText {
                            text: "starred".to_owned()
                        })),
                        refresh: true,
                        message: None,
                        hud: None,
                    }
                );
            }
            (_, "cancelled" | "error") => {
                round_trips::<ErrorResponse>(text);
                assert!(matches!(
                    decode::decode_line(text),
                    Ok(Line::Message(Incoming::Response(_, Reply::Error(_))))
                ));
            }
            _ => panic!("{name}: no rule for this fixture"),
        }
        seen += 1;
    }
    assert_eq!(
        seen, 13,
        "one fixture per v1 method row plus the error and cancelled responses"
    );
}

fn result_of(line: &str, want: ResponseId) -> &RawValue {
    match decode::decode_line(line) {
        Ok(Line::Message(Incoming::Response(id, Reply::Result(raw)))) => {
            assert_eq!(id, want);
            raw
        }
        other => panic!("not a result: {other:?}"),
    }
}

#[test]
fn an_empty_result_answers_start_and_an_action_alike() {
    let start = r#"{"jsonrpc":"2.0","id":"start","result":{}}"#;
    let action = r#"{"jsonrpc":"2.0","id":"a1","result":{}}"#;
    decode::start_result(result_of(start, ResponseId::Start)).unwrap();
    assert_eq!(
        decode::action_result(result_of(action, ResponseId::Action(ActionId(1)))).unwrap(),
        ActionOutcome::default()
    );
}

#[test]
fn a_line_that_is_not_json_is_skipped_not_a_crash() {
    for line in ["", "hello", "{\"jsonrpc\":", "{\"a\":1} x", "\u{feff}{}"] {
        assert_eq!(decode::decode_line(line), Ok(Line::NotJson), "{line:?}");
    }
}

fn is_envelope_error(line: &str) -> bool {
    matches!(decode::decode_line(line), Err(Broken::Envelope(_)))
}

#[test]
fn broken_envelopes_are_crashes() {
    for line in [
        "[]",
        r#"[{"jsonrpc":"2.0","method":"log","params":{"level":"info","message":"x"}}]"#,
        "1",
        "\"x\"",
        r#"{"id":1,"result":{}}"#,
        r#"{"jsonrpc":"1.0","id":1,"result":{}}"#,
        r#"{"jsonrpc":2,"id":1,"result":{}}"#,
        r#"{"jsonrpc":"2.0","id":9007199254740992,"result":{"rows":[]}}"#,
        r#"{"jsonrpc":"2.0","id":-1,"result":{}}"#,
        r#"{"jsonrpc":"2.0","id":1.5,"result":{}}"#,
        r#"{"jsonrpc":"2.0","id":true,"result":{}}"#,
        r#"{"jsonrpc":"2.0","id":1,"result":{},"error":{"code":1,"message":"x"}}"#,
        r#"{"jsonrpc":"2.0","id":1}"#,
        r#"{"jsonrpc":"2.0"}"#,
        r#"{"jsonrpc":"2.0","id":1,"error":{"code":"x","message":"y"}}"#,
        r#"{"jsonrpc":"2.0","id":1,"error":{"code":1.5,"message":"y"}}"#,
        r#"{"jsonrpc":"2.0","method":"loading"}"#,
        r#"{"jsonrpc":"2.0","method":"loading","params":{"id":"x"}}"#,
        r#"{"jsonrpc":"2.0","method":"log","params":{"level":"loud","message":"x"}}"#,
    ] {
        assert!(is_envelope_error(line), "{line}");
    }
}

#[test]
fn a_request_or_an_unknown_method_from_the_plugin_is_a_crash() {
    assert_eq!(
        decode::decode_line(r#"{"jsonrpc":"2.0","id":1,"method":"query","params":{}}"#),
        Err(Broken::Request)
    );
    assert_eq!(
        decode::decode_line(r#"{"jsonrpc":"2.0","method":"hello","params":{}}"#),
        Err(Broken::UnknownMethod)
    );
}

#[test]
fn unknown_fields_are_ignored_everywhere() {
    let line = r#"{"jsonrpc":"2.0","id":7,"extra":1,"result":{"more":true,"rows":[{"id":"x","title":"X","colour":"red","actions":[{"kind":"copyText","title":"C","text":"t","icon":"y"}]}]}}"#;
    let rows = decode::query_result(result_of(line, ResponseId::Query(7))).unwrap();
    assert_eq!(rows.rows.len(), 1);
    assert_eq!(rows.rows[0].actions.len(), 1);
    let start = r#"{"jsonrpc":"2.0","id":"start","result":{"version":"1"}}"#;
    decode::start_result(result_of(start, ResponseId::Start)).unwrap();
}

#[test]
fn a_string_id_flash_never_sends_is_not_in_flight() {
    let line = r#"{"jsonrpc":"2.0","id":"q7","result":{}}"#;
    assert!(matches!(
        decode::decode_line(line),
        Ok(Line::Message(Incoming::Response(ResponseId::Other, _)))
    ));
}

#[test]
fn a_wrong_result_shape_for_its_kind_is_a_crash() {
    let shape = |raw: &str| RawValue::from_string(raw.to_owned()).unwrap();
    for raw in [
        "[]",
        "1",
        "null",
        "{}",
        r#"{"rows":{}}"#,
        r#"{"rows":"x"}"#,
        "[[]]",
    ] {
        assert!(
            matches!(
                decode::query_result(&shape(raw)),
                Err(Broken::ResultShape(_))
            ),
            "{raw}"
        );
    }
    for raw in ["[]", "\"x\"", "1"] {
        assert!(decode::start_result(&shape(raw)).is_err(), "{raw}");
    }
    for raw in [
        "[]",
        r#"{"then":1}"#,
        r#"{"then":"copy"}"#,
        r#"{"refresh":"yes"}"#,
    ] {
        assert!(decode::action_result(&shape(raw)).is_err(), "{raw}");
    }
}

#[test]
fn an_invalid_then_is_kept_as_an_error_not_a_crash() {
    let raw = RawValue::from_string(
        r#"{"then":{"kind":"openUrl","url":"file:///etc/passwd"},"refresh":true}"#.to_owned(),
    )
    .unwrap();
    let outcome = decode::action_result(&raw).unwrap();
    assert!(matches!(outcome.then, Some(Err(_))));
    assert!(outcome.refresh);
    let raw = RawValue::from_string(r#"{"then":{"kind":"run","id":"x"}}"#.to_owned()).unwrap();
    assert!(matches!(
        decode::action_result(&raw).unwrap().then,
        Some(Err(_))
    ));
}

fn rows_of(rows_json: &str) -> row::Rows {
    let raw = RawValue::from_string(format!(r#"{{"rows":{rows_json}}}"#)).unwrap();
    decode::query_result(&raw).unwrap()
}

#[test]
fn a_bad_row_drops_only_itself_and_is_never_cut() {
    let long_id = "x".repeat(513);
    let rows = rows_of(&format!(
        r#"[
        {{"id":"a","title":"A"}},
        {{"id":"b"}},
        {{"id":"","title":"empty id"}},
        {{"id":"{long_id}","title":"long id"}},
        {{"id":"a","title":"repeated"}},
        {{"id":"c\u0007","title":"control"}},
        {{"id":"d","title":""}},
        7,
        {{"id":"e","title":"E","actions":"x"}},
        {{"id":"f","title":"F"}}
    ]"#
    ));
    let ids: Vec<&str> = rows.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["a", "f"]);
    assert_eq!(rows.dropped_rows, 8);
    for kept in &rows.rows {
        let key = format!("pluginrows:kenny/x#{}", kept.id);
        assert!(!key.chars().any(char::is_control) && key.len() <= 4096 + 64);
    }
    let exactly_512 = "y".repeat(512);
    let rows = rows_of(&format!(r#"[{{"id":"{exactly_512}","title":"ok"}}]"#));
    assert_eq!(rows.rows.len(), 1);
}

#[test]
fn a_bad_or_unknown_action_drops_only_itself() {
    let rows = rows_of(
        r#"[{"id":"r","title":"R","actions":[
        {"kind":"copyText","title":"Copy","text":"t"},
        {"kind":"openUrl","title":"No url"},
        {"kind":"showDetail","title":"Newer API"},
        {"kind":"openUrl","title":"Bad scheme","url":"javascript:alert(1)"},
        {"kind":"openFile","title":"Relative","path":"a/b"},
        {"kind":"run","title":"Empty id","id":""},
        {"kind":"setQuery","title":"Too long","text":"TOO_LONG"},
        {"kind":"openUrl","title":"Mail","url":"mailto:a@b.c","destructive":true}
    ]}]"#
            .replace("TOO_LONG", &"q".repeat(1025))
            .as_str(),
    );
    let actions = &rows.rows[0].actions;
    assert_eq!(actions.len(), 2);
    assert_eq!(actions[0].title(), "Copy");
    assert!(actions[1].destructive());
    assert_eq!(rows.dropped_actions, 6);
}

#[test]
fn paths_must_be_absolute_on_this_os() {
    let (good, bad) = if cfg!(windows) {
        (r"C:\\Users\\me\\a.txt", "/tmp/a.txt")
    } else {
        ("/tmp/a.txt", r"C:\\Users\\me\\a.txt")
    };
    let rows = rows_of(&format!(
        r#"[{{"id":"r","title":"R","actions":[
        {{"kind":"openFile","title":"Good","path":"{good}"}},
        {{"kind":"revealFile","title":"Bad","path":"{bad}"}}
    ]}}]"#
    ));
    assert_eq!(rows.rows[0].actions.len(), 1);
    assert_eq!(rows.rows[0].actions[0].title(), "Good");
}

#[test]
fn run_data_over_four_kib_drops_the_action() {
    let big = "z".repeat(4100);
    let rows = rows_of(&format!(
        r#"[{{"id":"r","title":"R","actions":[
        {{"kind":"run","title":"Small","id":"s","data":{{"n":1}}}},
        {{"kind":"run","title":"Big","id":"b","data":"{big}"}}
    ]}}]"#
    ));
    assert_eq!(rows.rows[0].actions.len(), 1);
    assert!(matches!(&rows.rows[0].actions[0], Action::Run { id, .. } if id == "s"));
}

#[test]
fn rows_and_actions_past_their_caps_are_never_decoded() {
    // Elements past the cap are not even rows; decoding them would drop and count them.
    let mut rows = String::from("[");
    for i in 0..ROWS_PER_REPLY {
        write!(rows, r#"{{"id":"r{i}","title":"T"}},"#).unwrap();
    }
    rows.push_str("1,2,3]");
    let decoded = rows_of(&rows);
    assert_eq!(decoded.rows.len(), ROWS_PER_REPLY);
    assert_eq!(decoded.skipped_rows, 3);
    assert_eq!(decoded.dropped_rows, 0);

    let mut actions = String::from("[");
    for i in 0..ACTIONS_PER_ROW {
        write!(
            actions,
            r#"{{"kind":"copyText","title":"C{i}","text":"t"}},"#
        )
        .unwrap();
    }
    actions.push_str(r#"{"kind":"nope"},{}]"#);
    let decoded = rows_of(&format!(
        r#"[{{"id":"r","title":"T","actions":{actions}}}]"#
    ));
    assert_eq!(decoded.rows[0].actions.len(), ACTIONS_PER_ROW);
    assert_eq!(decoded.skipped_actions, 2);
    assert_eq!(decoded.dropped_actions, 0);
}

#[test]
fn display_texts_are_cut_on_a_char_boundary() {
    // A 4-byte scalar straddles the 4 KiB limit.
    let title = format!("{}\u{1F600}tail", "a".repeat(TEXT_BYTES - 2));
    let rows = rows_of(&format!(
        r#"[{{"id":"r","title":"{title}","subtitle":"{title}","accessory":"{title}","actions":[{{"kind":"copyText","title":"{title}","text":"t"}}]}}]"#
    ));
    let row = &rows.rows[0];
    for text in [
        row.title.as_str(),
        row.subtitle.as_deref().unwrap(),
        row.accessory.as_deref().unwrap(),
        row.actions[0].title(),
    ] {
        assert_eq!(text.len(), TEXT_BYTES - 2);
        assert!(text.bytes().all(|b| b == b'a'));
    }
}

#[test]
fn query_text_is_cut_to_1024_bytes_on_a_char_boundary() {
    let text = format!("{}é", "a".repeat(1023));
    assert_eq!(row::cut_query_text(&text, false).len(), 1023);
    assert_eq!(row::cut_query_text("short", false), "short");
}

#[test]
fn multiline_query_text_is_cut_to_sixteen_kib_on_a_char_boundary() {
    let fits = "line\n".repeat(QUERY_TEXT_MULTILINE_BYTES / 5);
    assert_eq!(row::cut_query_text(&fits, true), fits);
    let text = format!("{}é", "a".repeat(QUERY_TEXT_MULTILINE_BYTES - 1));
    assert_eq!(
        row::cut_query_text(&text, true),
        "a".repeat(QUERY_TEXT_MULTILINE_BYTES - 1)
    );
    assert_eq!(row::cut_query_text(&text, false).len(), QUERY_TEXT_BYTES);
}

#[test]
fn error_messages_are_cut_at_four_kib_and_log_lines_kept_whole() {
    let long = "m".repeat(5000);
    let line =
        format!(r#"{{"jsonrpc":"2.0","id":3,"error":{{"code":-32603,"message":"{long}"}}}}"#);
    match decode::decode_line(&line) {
        Ok(Line::Message(Incoming::Response(_, Reply::Error(e)))) => {
            assert_eq!(e.message.len(), 4096);
        }
        other => panic!("{other:?}"),
    }
    let line = format!(
        r#"{{"jsonrpc":"2.0","method":"log","params":{{"level":"error","message":"{long}"}}}}"#
    );
    match decode::decode_line(&line) {
        Ok(Line::Message(Incoming::Log(LogLevel::Error, m))) => assert_eq!(m.len(), 5000),
        other => panic!("{other:?}"),
    }
}

fn manifest(json: &str) -> Manifest {
    serde_json::from_str(json).unwrap()
}

const NODE: &str = r#"{"id":"kenny/uuid","name":"UUID","version":"1.0.0","api":"1.0","runtime":"node","main":"main.ts"}"#;

fn with(field: &str, value: &str) -> String {
    let mut v: Value = serde_json::from_str(NODE).unwrap();
    v[field] = serde_json::from_str(value).unwrap();
    v.to_string()
}

fn refused_field(json: &str) -> &'static str {
    match manifest(json).check() {
        Err(Refusal::Invalid { field, .. }) => field,
        other => panic!("{json}: {other:?}"),
    }
}

#[test]
fn a_good_manifest_passes_and_ignores_unknown_fields() {
    let m = manifest(&with("future", "{\"x\":1}"));
    m.check().unwrap();
    assert_eq!(m.entry(Os::Macos), Some(Entry::Node { main: "main.ts" }));
}

#[test]
fn manifest_ids_have_the_store_shape() {
    for good in ["\"a/b\"", "\"kenny/gh-search\"", "\"0x/9-\""] {
        manifest(&with("id", good)).check().unwrap();
    }
    let long = format!("\"a/{}\"", "b".repeat(33));
    for bad in [
        "\"ab\"",
        "\"A/b\"",
        "\"a/b/c\"",
        "\"a_b/c\"",
        "\"-a/b\"",
        "\"a/b#c\"",
        "\"a:b/c\"",
        "\"a/\"",
        long.as_str(),
    ] {
        assert_eq!(refused_field(&with("id", bad)), "id", "{bad}");
    }
}

#[test]
fn manifest_texts_keep_their_byte_caps() {
    assert_eq!(refused_field(&with("name", "\"\"")), "name");
    assert_eq!(
        refused_field(&with("name", &format!("\"{}\"", "n".repeat(65)))),
        "name"
    );
    assert_eq!(
        refused_field(&with("version", &format!("\"{}\"", "1".repeat(33)))),
        "version"
    );
    assert_eq!(
        refused_field(&with("description", &format!("\"{}\"", "d".repeat(257)))),
        "description"
    );
    assert_eq!(
        refused_field(&with("author", &format!("\"{}\"", "a".repeat(65)))),
        "author"
    );
}

#[test]
fn an_api_above_ours_needs_a_newer_flash() {
    assert_eq!(manifest(&with("api", "\"1.0\"")).check(), Ok(()));
    for future in ["1.1", "1.14", "9.0"] {
        assert_eq!(
            manifest(&with("api", &format!("\"{future}\""))).check(),
            Err(Refusal::NeedsNewerFlash(future.to_owned()))
        );
    }
    for bad in ["\"1\"", "\"one\"", "\"0.9\"", "\"1.0.0\"", "\"\""] {
        assert_eq!(refused_field(&with("api", bad)), "api", "{bad}");
    }
}

#[test]
fn keywords_are_short_words() {
    for good in ["\"uuid\"", "\"gh-x\"", "\"ağaç\"", "\"a234567890123456\""] {
        manifest(&with("keyword", good)).check().unwrap();
    }
    for bad in ["\"\"", "\"a b\"", "\"a_b\"", "\"a2345678901234567\""] {
        assert_eq!(refused_field(&with("keyword", bad)), "keyword", "{bad}");
    }
}

#[test]
fn capability_requests_updates_and_cancels_decode() {
    use flash_plugin_protocol::capability::{CapId, CapMethod};

    let req = r#"{"jsonrpc":"2.0","id":"c1","method":"storage.get","params":{"key":"k"}}"#;
    match decode::decode_line(req).unwrap() {
        Line::Message(Incoming::CapRequest { id, method, params }) => {
            assert_eq!(id, CapId(1));
            assert_eq!(method, CapMethod::StorageGet);
            assert!(params.is_some());
        }
        other => panic!("expected CapRequest, got {other:?}"),
    }

    // Bad id on a known capability method is an envelope error.
    assert!(matches!(
        decode::decode_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"storage.get","params":{"key":"k"}}"#
        ),
        Err(Broken::Envelope(_))
    ));
    assert!(matches!(
        decode::decode_line(
            r#"{"jsonrpc":"2.0","id":"c0","method":"storage.get","params":{"key":"k"}}"#
        ),
        Err(Broken::Envelope(_))
    ));

    let upd = r#"{"jsonrpc":"2.0","method":"update","params":{"id":9,"rows":[{"id":"r1","title":"Draft"}]}}"#;
    match decode::decode_line(upd).unwrap() {
        Line::Message(Incoming::Update(id, raw)) => {
            assert_eq!(id, 9);
            let rows = decode::update_rows_for(raw, false).unwrap();
            assert_eq!(rows.rows.len(), 1);
            assert_eq!(rows.rows[0].title, "Draft");
        }
        other => panic!("expected Update, got {other:?}"),
    }

    let cancel = r#"{"jsonrpc":"2.0","method":"cancel","params":{"id":"c7"}}"#;
    assert_eq!(
        decode::decode_line(cancel).unwrap(),
        Line::Message(Incoming::CancelCap(CapId(7)))
    );
}

#[test]
fn box_rows_refuse_open_file_and_accept_relative_copy_paths() {
    let abs = if cfg!(windows) {
        r"C:\\Windows\\System32\\cmd.exe"
    } else {
        "/etc/passwd"
    };
    let line = format!(
        r#"{{"jsonrpc":"2.0","id":3,"result":{{"rows":[{{"id":"r1","title":"Gif","actions":[{{"kind":"openFile","title":"Open","path":"a.gif"}},{{"kind":"copyImage","title":"Img","path":"a.png"}},{{"kind":"copyFile","title":"File","path":"dir/a.gif"}},{{"kind":"revealFile","title":"Show","path":"dir/a.gif"}},{{"kind":"copyFile","title":"Abs","path":"{abs}"}}]}}]}}}}"#
    );
    let rows = decode::query_result_for(result_of(&line, ResponseId::Query(3)), true).unwrap();
    assert_eq!(rows.rows.len(), 1);
    assert_eq!(rows.rows[0].actions.len(), 3);
    assert_eq!(rows.dropped_actions, 2);
}

#[test]
fn box_manifest_forbids_runtime_main_and_exec() {
    let raw = r#"{"id":"acme/gif","name":"GIF","version":"1.0.0","api":"1.0"}"#;
    let m: Manifest = serde_json::from_str(raw).unwrap();
    assert_eq!(m.check_box(), Ok(()));

    let bad = manifest(&with("api", "\"1.0\""));
    assert!(bad.check_box().is_err());
}

#[test]
fn manifest_paths_stay_inside_the_folder() {
    for bad in [
        "\"../x.ts\"",
        "\"/abs.ts\"",
        "\"a/../../x.ts\"",
        "\"C:\\\\x.ts\"",
        "\"\\\\\\\\srv\\\\x.ts\"",
        "\"main.js\"",
    ] {
        assert_eq!(refused_field(&with("main", bad)), "main", "{bad}");
    }
    for good in ["\"src/main.mts\"", "\"./main.mjs\"", "\"src\\\\main.ts\""] {
        manifest(&with("main", good)).check().unwrap();
    }
    assert_eq!(refused_field(&with("icon", "\"icon.jpg\"")), "icon");
    assert_eq!(refused_field(&with("icon", "\"../icon.png\"")), "icon");
    manifest(&with("icon", "\"assets/icon.PNG\""))
        .check()
        .unwrap();
}

#[test]
fn exactly_one_of_node_and_exec() {
    let exec = r#"{"id":"a/b","name":"B","version":"1","api":"1.0","exec":{"macos":"bin/b"}}"#;
    let m = manifest(exec);
    m.check().unwrap();
    assert_eq!(m.entry(Os::Macos), Some(Entry::Exec { program: "bin/b" }));
    assert_eq!(m.entry(Os::Windows), None, "no build for this OS");
    let both = r#"{"id":"a/b","name":"B","version":"1","api":"1.0","exec":{"macos":"b"},"runtime":"node","main":"m.ts"}"#;
    assert!(manifest(both).check().is_err());
    let neither = r#"{"id":"a/b","name":"B","version":"1","api":"1.0"}"#;
    assert_eq!(refused_field(neither), "exec");
    let no_main = r#"{"id":"a/b","name":"B","version":"1","api":"1.0","runtime":"node"}"#;
    assert_eq!(refused_field(no_main), "main");
    let outside =
        r#"{"id":"a/b","name":"B","version":"1","api":"1.0","exec":{"windows":"..\\b.exe"}}"#;
    assert_eq!(refused_field(outside), "exec");
    let bad_runtime =
        r#"{"id":"a/b","name":"B","version":"1","api":"1.0","runtime":"deno","main":"m.ts"}"#;
    assert!(serde_json::from_str::<Manifest>(bad_runtime).is_err());
}

#[test]
fn settings_are_checked_and_their_defaults_sent() {
    let m = manifest(&with(
        "settings",
        r#"[
        {"key":"token","type":"secret","title":"Token"},
        {"key":"limit","type":"number","title":"Limit","default":10},
        {"key":"mode","type":"choice","title":"Mode","choices":["a","b"],"default":"b"},
        {"key":"on","type":"toggle","title":"On","default":true}
    ]"#,
    ));
    m.check().unwrap();
    let defaults = m.default_settings();
    assert_eq!(
        serde_json::to_string(&defaults).unwrap(),
        r#"{"limit":10,"mode":"b","on":true}"#
    );
    for bad in [
        r#"[{"key":"a","type":"text","title":"A"},{"key":"a","type":"text","title":"B"}]"#,
        r#"[{"key":"a","type":"number","title":"A","default":"x"}]"#,
        r#"[{"key":"a","type":"choice","title":"A"}]"#,
        r#"[{"key":"a","type":"choice","title":"A","choices":["x"],"default":"y"}]"#,
        r#"[{"key":"a","type":"text","title":"A","choices":["x"]}]"#,
        r#"[{"key":"","type":"text","title":"A"}]"#,
    ] {
        assert_eq!(refused_field(&with("settings", bad)), "settings", "{bad}");
    }
}

#[test]
fn a_row_or_an_action_written_as_an_array_is_dropped() {
    let rows = rows_of(
        r#"[
        ["a", "array row"],
        {"id":"b","title":"B","actions":[["copyText","Copy","t"],{"kind":"copyText","title":"Copy","text":"t"}]}
    ]"#,
    );
    let ids: Vec<&str> = rows.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["b"]);
    assert_eq!(rows.dropped_rows, 1);
    assert_eq!(rows.rows[0].actions.len(), 1);
    assert_eq!(rows.dropped_actions, 1);
}

#[test]
fn image_ref_utf8_and_case_insensitive_schemes_and_page_validation_regressions() {
    use flash_plugin_protocol::pages::{AttachmentEntry, Page, validate_page};
    use flash_plugin_protocol::row::{Lenient, image_ref_ok};

    // Multi-byte UTF-8 under 8 bytes must never panic on byte-index slicing.
    assert!(image_ref_ok("🎉🎉", false));
    assert!(image_ref_ok("é/a.png", true));
    // Case-insensitive scheme rejection for data: / file:.
    assert!(!image_ref_ok("DATA:image/png;base64,AA==", false));
    assert!(!image_ref_ok("FiLe:///etc/passwd", false));
    assert!(image_ref_ok("HTTPS://cdn.example/img.png", true));

    // Attachment names with leading dot (e.g. .bashrc) are refused.
    let dot_att = Page::Reading {
        id: "r1".to_owned(),
        title: None,
        actions: Lenient::default(),
        html: "<p>hi</p>".to_owned(),
        headers: Vec::new(),
        images: std::collections::BTreeMap::new(),
        attachments: vec![AttachmentEntry {
            name: ".bashrc".to_owned(),
            path: "a".to_owned(),
            size_bytes: None,
        }],
    };
    assert!(validate_page(&dot_att, 0).is_err());
}

#[test]
fn page_nest_depth_beyond_limit_is_refused() {
    use flash_plugin_protocol::pages::{Page, validate_page};
    use flash_plugin_protocol::row::{Action, Lenient, Row};

    // Inline Page::List nesting beyond PAGE_NEST_DEPTH (2) is refused.
    let leaf = Page::Detail {
        id: "d3".to_owned(),
        title: None,
        actions: Lenient::default(),
        markdown: "deep".to_owned(),
        metadata: Vec::new(),
        window: None,
    };
    let mid = Page::List {
        id: "l2".to_owned(),
        title: None,
        actions: Lenient::default(),
        rows: Lenient::of(vec![Row {
            id: "r2".to_owned(),
            title: "Row 2".to_owned(),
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
            actions: Lenient::of(vec![Action::Push {
                title: "Open".to_owned(),
                destructive: false,
                meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
                view: Box::new(leaf),
            }]),
        }]),
        layout: None,
        filter: false,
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
    let root = Page::List {
        id: "l1".to_owned(),
        title: None,
        actions: Lenient::default(),
        rows: Lenient::of(vec![Row {
            id: "r1".to_owned(),
            title: "Row 1".to_owned(),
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
            actions: Lenient::of(vec![Action::Push {
                title: "Open".to_owned(),
                destructive: false,
                meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
                view: Box::new(mid),
            }]),
        }]),
        layout: None,
        filter: false,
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
    assert!(validate_page(&root, 0).is_err());
}

#[test]
fn lenient_list_rows_deserialize_inside_push_and_replace_pages() {
    use flash_plugin_protocol::pages::Page;
    use flash_plugin_protocol::row::FollowUp;

    let list_json = r#"{
        "then": {
            "kind": "push",
            "view": {
                "kind": "list",
                "id": "results",
                "title": "Results",
                "rows": [
                    {
                        "id": "good-row",
                        "title": "First Video",
                        "actions": [
                            {"kind": "openUrl", "title": "Watch", "url": "https://example.com/watch"},
                            {"kind": "unknownAction", "title": "Skip"},
                            {"kind": "copyText", "title": "Copy", "text": "https://example.com/watch"}
                        ]
                    },
                    ["bad-array-row"],
                    {"id": "missing-title"}
                ]
            }
        }
    }"#;
    let raw = RawValue::from_string(list_json.to_owned()).unwrap();
    let outcome = decode::action_result(&raw).unwrap();
    let Some(Ok(FollowUp::Push { view })) = outcome.then else {
        panic!("expected Push(List), got {:?}", outcome.then);
    };
    let Page::List { rows, .. } = *view else {
        panic!("expected List page");
    };
    let kept_rows: Vec<_> = rows.items.iter().filter_map(|r| r.as_ref().ok()).collect();
    assert_eq!(kept_rows.len(), 1);
    assert_eq!(kept_rows[0].id, "good-row");
    let kept_actions: Vec<_> = kept_rows[0]
        .actions
        .items
        .iter()
        .filter_map(|a| a.as_ref().ok())
        .collect();
    assert_eq!(kept_actions.len(), 2);

    let replace_json = r#"{
        "then": {
            "kind": "replace",
            "view": {
                "kind": "list",
                "id": "day",
                "rows": [{"id": "h00", "title": "00:00"}]
            }
        }
    }"#;
    let rep =
        decode::action_result(&RawValue::from_string(replace_json.to_owned()).unwrap()).unwrap();
    assert!(matches!(rep.then, Some(Ok(FollowUp::Replace { .. }))));
}

#[test]
fn lenient_detail_and_row_push_actions_deserialize_cleanly() {
    use flash_plugin_protocol::pages::Page;
    use flash_plugin_protocol::row::{Action, FollowUp, OpenUrlTarget};

    let detail_json = r###"{
        "then": {
            "kind": "push",
            "view": {
                "kind": "detail",
                "id": "licence",
                "markdown": "## MIT",
                "actions": [
                    {"kind": "openUrl", "title": "Open", "url": "https://example.com/", "target": "panel"},
                    "not-an-action"
                ]
            }
        }
    }"###;
    let det =
        decode::action_result(&RawValue::from_string(detail_json.to_owned()).unwrap()).unwrap();
    let Some(Ok(FollowUp::Push { view: det_view })) = det.then else {
        panic!("expected Push(Detail), got {:?}", det.then);
    };
    let Page::Detail { actions, .. } = *det_view else {
        panic!("expected Detail page");
    };
    let det_actions: Vec<_> = actions
        .items
        .iter()
        .filter_map(|a| a.as_ref().ok())
        .collect();
    assert_eq!(det_actions.len(), 1);
    assert!(matches!(
        det_actions[0],
        Action::OpenUrl {
            target: OpenUrlTarget::Panel,
            ..
        }
    ));

    let row_push = r#"[{
        "id": "open-sub",
        "title": "Open Sublist",
        "actions": [{
            "kind": "push",
            "title": "Open",
            "view": {
                "kind": "list",
                "id": "sub",
                "rows": [{"id": "s-row", "title": "Inside"}]
            }
        }]
    }]"#;
    let rows_reply = rows_of(row_push);
    assert_eq!(rows_reply.rows.len(), 1);
    assert!(matches!(
        rows_reply.rows[0].actions.as_slice(),
        [Action::Push { .. }]
    ));
}

#[test]
fn push_pages_with_rows_and_actions_round_trip_through_wire_json() {
    let query_json = RawValue::from_string(
        r#"{"rows":[{"id":"item-1","title":"Issue 1","actions":[{"kind":"push","title":"Show Details","view":{"id":"issue:1","kind":"detail","title":"Detail","markdown":"Body","actions":[{"kind":"openUrl","title":"Open","url":"https://example.com"}]}}]}]}"#
            .to_owned(),
    )
    .unwrap();
    let rows = decode::query_result_for(&query_json, true).unwrap();
    assert_eq!(rows.rows.len(), 1);
    assert_eq!(rows.dropped_actions, 0);
    assert_eq!(rows.rows[0].actions.len(), 1);

    let list_push = RawValue::from_string(
        r#"{"then":{"kind":"push","view":{"id":"list-1","kind":"list","title":"Sub-list","rows":[{"id":"sub-1","title":"Child","actions":[{"kind":"openUrl","title":"Open","url":"https://example.com"}]}],"actions":[{"kind":"copyText","title":"Copy All","text":"all"}]}}}"#
            .to_owned(),
    )
    .unwrap();
    let outcome = decode::action_result_for(&list_push, true).unwrap();
    assert!(matches!(outcome.then, Some(Ok(FollowUp::Push { .. }))));
}
