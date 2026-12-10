//! Search quality set v1 through the real core: every `cases-v1.toml` case with
//! every built-in plugin registered and the corpus synced must give the same first title as
//! the pure flash-search runner, so a system command or a calculation never takes an app's place.

#[expect(dead_code, reason = "shared integration test helpers")]
mod common;

use flash_core::DecimalSeparator;
use flash_search::fold;

use crate::common::{Live, support};

#[test]
fn quality_v1_through_the_core() {
    let live = Live::start("quality-core", DecimalSeparator::Dot);
    let cases = support::cases();
    let mut failures = Vec::new();
    for case in &cases {
        let block = live.search(&case.query);
        let first = block.rows.first();
        let ok = match (&case.top, first) {
            (None, None) => true,
            (Some(want), Some(got)) => fold(&got.title) == fold(want),
            _ => false,
        };
        if !ok {
            let top: Vec<&str> = block
                .rows
                .iter()
                .take(3)
                .map(|r| r.title.as_str())
                .collect();
            failures.push(format!(
                "  {:?} ({}): want {:?}, got {top:?}",
                case.query, case.kind, case.top
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{}/{} quality cases passed through the core:\n{}",
        cases.len() - failures.len(),
        cases.len(),
        failures.join("\n")
    );
    assert_eq!(cases.len(), 71);
}
