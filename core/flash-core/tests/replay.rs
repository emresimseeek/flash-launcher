//! Ranking replay v1: `tests/search/replay-v1.toml` scenarios of picks over
//! time, run through the public `Core` API on a shared fake clock.
//!
//! Every failing step is printed with its scenario, query, expectation and the first rows seen;
//! the other scenarios still run, and the test fails at the end if any step failed.

#[expect(dead_code, reason = "shared integration test helpers")]
mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use flash_core::abi::Pick;
use flash_core::clock::MS_PER_DAY;
use flash_core::settings::{Table, Value};
use flash_core::{AppRecord, CoreClock, CoreConfig};

use crate::common::{Live, capture_clips, corpus, load_set, titles_of};

fn start_live(dir: &Path, clock: &Arc<CoreClock>, apps: &[AppRecord]) -> Live {
    let live = Live::start_with(CoreConfig {
        data_dir: dir.to_owned(),
        clock: Some(Arc::clone(clock)),
        ..CoreConfig::default()
    });
    live.core
        .apps_sync(apps)
        .unwrap_or_else(|e| panic!("sync: {e}"));
    live
}

fn scratch(name: &str) -> PathBuf {
    flash_testkit::held("replay", &name.replace(' ', "-"))
}

/// First rows of a core that never saw a pick, per query: what "baseline" means.
struct Baseline {
    live: Live,
    seen: HashMap<String, Vec<String>>,
}

impl Baseline {
    fn new(apps: &[AppRecord]) -> Baseline {
        let clock = Arc::new(CoreClock::fixed(1_767_225_600_000));
        Baseline {
            live: start_live(&scratch("baseline"), &clock, apps),
            seen: HashMap::new(),
        }
    }

    fn titles(&mut self, query: &str) -> Vec<String> {
        if let Some(t) = self.seen.get(query) {
            return t.clone();
        }
        let titles = titles_of(&self.live.search(query));
        self.seen.insert(query.to_owned(), titles.clone());
        titles
    }
}

fn text<'a>(table: &'a Table, key: &str) -> Option<&'a str> {
    table.get(key).and_then(Value::as_str)
}

fn first3(titles: &[String]) -> &[String] {
    &titles[..titles.len().min(3)]
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "advance_days is a few hundred days, far inside i64 milliseconds"
)]
#[expect(clippy::cast_precision_loss, reason = "MS_PER_DAY is exact in f64")]
fn advance(clock: &CoreClock, days: f64) {
    clock.set_fake(clock.now_ms() + (days * MS_PER_DAY as f64).round() as i64);
}

/// Runs one scenario; returns its failure lines (empty when it passed).
fn run(scenario: &Table, apps: &[AppRecord], baseline: &mut Baseline) -> Vec<String> {
    let name = text(scenario, "name").unwrap_or("unnamed");
    let start = scenario
        .get("start_ms")
        .and_then(Value::as_integer)
        .unwrap_or_else(|| panic!("{name}: start_ms missing"));
    let clock = Arc::new(CoreClock::fixed(start));
    let dir = scratch(name);
    let mut live = start_live(&dir, &clock, apps);
    capture_clips(&live.core, apps);
    let mut failures = Vec::new();
    let steps = scenario
        .get("step")
        .and_then(Value::as_array)
        .unwrap_or_default();
    for (number, step) in (1..).zip(steps) {
        let Some(step) = step.as_table() else {
            failures.push(format!("{name}: step {number} is not a table"));
            break;
        };
        if let Some(pick) = step.get("pick").and_then(Value::as_table) {
            let (query, title) = (
                text(pick, "query").unwrap_or(""),
                text(pick, "title").unwrap_or(""),
            );
            let times = pick.get("times").and_then(Value::as_integer).unwrap_or(1);
            for _ in 0..times {
                let block = live.search(query);
                let titles = titles_of(&block);
                let Some(row) = titles.iter().position(|t| t == title) else {
                    failures.push(format!(
                        "{name}: step {number}: pick {title:?} via {query:?}, but it is not in the results {:?}",
                        first3(&titles)
                    ));
                    return failures;
                };
                live.core
                    .activate(
                        block.query_no,
                        block.block_no,
                        u32::try_from(row).unwrap_or(u32::MAX),
                        Pick::Primary,
                    )
                    .unwrap_or_else(|e| panic!("activate: {e}"));
            }
        } else if let Some(days) = step.get("advance_days") {
            let days = days
                .as_float()
                .or_else(|| {
                    days.as_integer()
                        .and_then(|d| i32::try_from(d).ok())
                        .map(f64::from)
                })
                .unwrap_or(0.0);
            advance(&clock, days);
        } else if step.get("restart").and_then(Value::as_bool) == Some(true) {
            live.core
                .flush(Duration::from_secs(10))
                .unwrap_or_else(|e| panic!("flush: {e}"));
            drop(live);
            live = start_live(&dir, &clock, apps);
        } else if let Some(expect) = step.get("expect").and_then(Value::as_table) {
            let query = text(expect, "query").unwrap_or("");
            let got = titles_of(&live.search(query));
            let want: Vec<String> = if let Some(top) = text(expect, "top") {
                vec![top.to_owned()]
            } else if let Some(order) = expect.get("order").and_then(Value::as_array) {
                order
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            } else if expect.get("baseline").and_then(Value::as_bool) == Some(true) {
                baseline.titles(query).into_iter().take(1).collect()
            } else {
                failures.push(format!(
                    "{name}: step {number}: expect without top, order or baseline"
                ));
                continue;
            };
            let base = baseline.titles(query);
            println!(
                "{name}: step {number}: {query:?} want {want:?}, got {:?}, baseline {:?}",
                first3(&got),
                first3(&base)
            );
            if got.get(..want.len()) != Some(&want[..]) {
                failures.push(format!(
                    "{name}: step {number}: query {query:?}: expected first {want:?}, got {:?}",
                    first3(&got)
                ));
            }
        } else {
            failures.push(format!("{name}: step {number}: unknown step {step:?}"));
        }
    }
    failures
}

#[test]
fn replay_v1() {
    let file = load_set("replay-v1.toml");
    let scenarios = file
        .get("scenario")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("replay-v1.toml has no [[scenario]]"));
    let apps = corpus();
    let mut baseline = Baseline::new(&apps);
    let mut failures = Vec::new();
    for scenario in scenarios {
        let Some(scenario) = scenario.as_table() else {
            failures.push("a [[scenario]] is not a table".to_owned());
            continue;
        };
        failures.extend(run(scenario, &apps, &mut baseline));
    }
    assert!(scenarios.len() >= 7, "{} scenarios", scenarios.len());
    assert!(
        failures.is_empty(),
        "{} replay steps failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
