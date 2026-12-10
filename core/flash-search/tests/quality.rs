//! Search quality set v1: every case through the real ranking loop.

#[path = "../benches/support/mod.rs"]
#[expect(dead_code, reason = "the generators are for the benches")]
mod support;

use std::collections::HashSet;

use flash_search::{DefaultMatcher, Matcher, Sink, Tier, fold};
use support::{BENCH_SINK_CAP, BuiltCorpus, Keystroke, corpus_set};

fn top3(built: &BuiltCorpus, matcher: &mut dyn Matcher, query: &str) -> Vec<(String, Tier)> {
    let mut keystroke = Keystroke::new();
    let mut sink = Sink::new(BENCH_SINK_CAP);
    keystroke.run(&built.set, query, matcher, &mut sink);
    sink.finish()
        .iter()
        .take(3)
        .map(|h| (built.titles[h.slot as usize].clone(), h.tier))
        .collect()
}

/// Runs every case; returns (passed, total, failure lines).
fn run(matcher: &mut dyn Matcher) -> (usize, usize, Vec<String>) {
    let built = corpus_set();
    let cases = support::cases();
    let mut failures = Vec::new();
    for case in &cases {
        let top = top3(&built, matcher, &case.query);
        let ok = match (&case.top, top.first()) {
            (None, None) => true,
            (Some(want), Some((got, _))) => fold(got) == fold(want),
            _ => false,
        };
        if !ok {
            failures.push(format!(
                "  {:?} ({}): want {:?}, got {:?}",
                case.query, case.kind, case.top, top
            ));
        }
    }
    (cases.len() - failures.len(), cases.len(), failures)
}

#[test]
fn quality_v1_default() {
    let (passed, total, failures) = run(&mut DefaultMatcher::new());
    assert!(
        failures.is_empty(),
        "{passed}/{total} quality cases passed; failing queries with their top 3:\n{}",
        failures.join("\n")
    );
    assert!(total >= 42);
}

/// The quality cases the comparison matcher passed when it was last measured; it misses the four
/// typo cases, since it has no typo pass. A ranking change or a nucleo bump that loses a case
/// fails here, and the floor is lowered only on purpose.
#[cfg(feature = "nucleo")]
const NUCLEO_PASS_FLOOR: usize = 67;

#[cfg(feature = "nucleo")]
#[test]
fn nucleo_passes_at_least_its_measured_share_of_the_quality_set() {
    let (passed, total, failures) = run(&mut flash_search::NucleoMatcher::new());
    assert!(
        passed >= NUCLEO_PASS_FLOOR,
        "nucleo: {passed}/{total}, floor {NUCLEO_PASS_FLOOR}; failing queries with their top 3:\n{}",
        failures.join("\n")
    );
}

#[test]
fn corpus_titles_are_unique_after_folding() {
    let mut seen = HashSet::new();
    for app in support::corpus() {
        assert!(
            seen.insert(fold(&app.name)),
            "duplicate title {:?}",
            app.name
        );
    }
    assert!(seen.len() >= 150);
}

/// Every string the clipboard set copies or asks for (`text`, `query`, `top`, paths), read from
/// `tests/search/clipboard-v1.toml` without knowing its layout.
fn clipboard_strings() -> Vec<String> {
    fn walk_value(value: &toml_edit::Value, out: &mut Vec<String>) {
        match value {
            toml_edit::Value::String(s) => out.push(s.value().clone()),
            toml_edit::Value::Array(items) => items.iter().for_each(|v| walk_value(v, out)),
            toml_edit::Value::InlineTable(table) => {
                table.iter().for_each(|(_, v)| walk_value(v, out));
            }
            _ => {}
        }
    }
    fn walk(item: &toml_edit::Item, out: &mut Vec<String>) {
        match item {
            toml_edit::Item::Value(value) => walk_value(value, out),
            toml_edit::Item::Table(table) => table.iter().for_each(|(_, v)| walk(v, out)),
            toml_edit::Item::ArrayOfTables(tables) => tables
                .iter()
                .for_each(|t| t.iter().for_each(|(_, v)| walk(v, out))),
            toml_edit::Item::None => {}
        }
    }
    let path = support::search_dir().join("clipboard-v1.toml");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
    let doc = toml_edit::Document::parse(text)
        .unwrap_or_else(|e| panic!("parsing {}: {e}", path.display()));
    let mut out = Vec::new();
    walk(doc.as_item(), &mut out);
    out
}

// The clipboard mirror stores keys already folded and copies them into new key sets, which fold
// again on the way in, so folding twice must change nothing.
#[test]
fn fold_is_idempotent_over_the_quality_and_clipboard_corpora() {
    let mut inputs: Vec<String> = support::corpus()
        .into_iter()
        .flat_map(|app| std::iter::once(app.name).chain(app.alt))
        .collect();
    inputs.extend(support::cases().into_iter().map(|c| c.query));
    inputs.extend(clipboard_strings());
    assert!(inputs.len() > 200, "{}", inputs.len());
    for input in &inputs {
        let once = fold(input);
        assert_eq!(fold(&once), once, "{input:?}");
    }
}
