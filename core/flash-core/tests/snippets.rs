//! Snippets set v1: `tests/search/snippets-v1.toml` through `Core::new` and the
//! public API. Every failing case is printed with its typed keys escaped and the decisions seen;
//! the test fails at the end if any case failed.

#[expect(dead_code, reason = "shared integration test helpers")]
mod common;

use std::fmt::Write as _;

use flash_core::abi::RecordKind;
use flash_core::settings::{Table, Value};
use flash_core::{DecimalSeparator, ExpandMode, Key, KeyDecision};

use crate::common::{Live, load_set, req_str as str_of};

fn strings(t: &Value, key: &str) -> Vec<String> {
    t.get(key)
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
}

fn entries<'a>(doc: &'a Table, key: &str) -> &'a [Value] {
    doc.get(key).and_then(Value::as_array).unwrap_or(&[])
}

/// The file's key encoding.
fn key_of(c: char) -> Key {
    match c {
        '\u{8}' => Key::Backspace,
        '\n' => Key::Enter,
        '\u{1b}' => Key::Other,
        c => Key::Char(c),
    }
}

struct Snippet {
    name: String,
    keyword: String,
    text: String,
}

/// One case's result: the keywords that fired with their modes, and what went wrong.
#[derive(Default)]
struct Seen {
    fired: Vec<String>,
    modes: Vec<String>,
    problems: Vec<String>,
}

fn run_stream(live: &Live, snippets: &[Snippet], typed: &str, echo: Option<&str>) -> Seen {
    let mut seen = Seen::default();
    // A fresh window and no echo, whatever the previous case left.
    live.core
        .key_typed(Key::Other)
        .unwrap_or_else(|e| panic!("key: {e}"));
    for c in typed.chars() {
        let decision = live
            .core
            .key_typed(key_of(c))
            .unwrap_or_else(|e| panic!("key: {e}"));
        let KeyDecision::Expand(e) = decision else {
            continue;
        };
        let Some(snippet) = snippets.iter().find(|s| *s.text == *e.text) else {
            seen.problems
                .push("expanded to a text no snippet has".to_owned());
            continue;
        };
        let scalars = u32::try_from(snippet.keyword.chars().count()).unwrap_or(u32::MAX);
        if e.erase != scalars {
            seen.problems.push(format!(
                "erase {} for {:?}, want {scalars}",
                e.erase, snippet.keyword
            ));
        }
        seen.fired.push(snippet.keyword.clone());
        let mode = match e.mode {
            ExpandMode::Type => "type",
            ExpandMode::Paste => "paste",
            ExpandMode::None => "none",
        };
        seen.modes.push(mode.to_owned());
        let mut echoed: Vec<Key> = Vec::new();
        match echo {
            Some("full") => {
                echoed.extend((0..e.erase).map(|_| Key::Backspace));
                if e.mode == ExpandMode::Type {
                    echoed.extend(e.text.chars().map(Key::Char));
                }
            }
            Some("text_only") if e.mode == ExpandMode::Type => {
                echoed.extend(e.text.chars().map(Key::Char));
            }
            _ => {}
        }
        for key in echoed {
            let d = live
                .core
                .key_typed(key)
                .unwrap_or_else(|e| panic!("key: {e}"));
            if d != KeyDecision::None {
                seen.problems
                    .push(format!("the echo of {:?} expanded again", snippet.keyword));
            }
        }
    }
    seen
}

#[test]
fn snippets_v1() {
    let doc = load_set("snippets-v1.toml");
    let live = Live::start("snippets-v1", DecimalSeparator::Dot);
    let mut snippets = Vec::new();
    for s in entries(&doc, "snippet") {
        live.core
            .snippet_add(str_of(s, "name"), str_of(s, "keyword"), str_of(s, "text"))
            .unwrap_or_else(|e| panic!("adding {:?}: {e}", str_of(s, "keyword")));
        snippets.push(Snippet {
            name: str_of(s, "name").to_owned(),
            keyword: str_of(s, "keyword").to_owned(),
            text: str_of(s, "text").to_owned(),
        });
    }
    let mut failures = String::new();
    let mut ran = 0;
    for case in entries(&doc, "stream") {
        ran += 1;
        let typed = str_of(case, "typed");
        let echo = case.get("echo").and_then(Value::as_str);
        let want = strings(case, "fires");
        let want_modes = strings(case, "modes");
        let seen = run_stream(&live, &snippets, typed, echo);
        let modes_ok = want_modes.is_empty() || seen.modes == want_modes;
        if seen.fired != want || !modes_ok || !seen.problems.is_empty() {
            let _ = writeln!(
                failures,
                "stream {:?} (echo {echo:?}): fired {:?} modes {:?}, want {want:?} modes {want_modes:?}; {:?}",
                typed.escape_debug().to_string(),
                seen.fired,
                seen.modes,
                seen.problems
            );
        }
    }
    for case in entries(&doc, "root") {
        ran += 1;
        let query = str_of(case, "query");
        let top = str_of(case, "top");
        let block = live.search(query);
        let first = block.rows.first();
        // The row's accessory is the snippet's keyword.
        let keyword = snippets
            .iter()
            .find(|s| s.name == top)
            .map_or("", |s| s.keyword.as_str());
        let ok = first.is_some_and(|r| {
            r.title == top && r.kind == RecordKind::Snippet as u16 && r.accessory == keyword
        });
        if !ok {
            let rows: Vec<&str> = block
                .rows
                .iter()
                .take(3)
                .map(|r| r.title.as_str())
                .collect();
            let _ = writeln!(
                failures,
                "root {query:?}: top 3 {rows:?}, want {top:?} (kind snippet)"
            );
        }
    }
    assert!(ran > 0, "the file has no cases");
    assert!(failures.is_empty(), "snippets-v1 failures:\n{failures}");
}
