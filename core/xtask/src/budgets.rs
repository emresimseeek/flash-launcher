//! The budget gate: criterion medians against committed absolute budgets and a per-machine
//! baseline with a fixed tolerance.

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};

use crate::TaskError;

/// Allowed drift above the local baseline before the gate fails.
pub const TOLERANCE: f64 = 1.15;

/// [`TOLERANCE`] as the percentage the gate's lines print.
const TOLERANCE_PERCENT: f64 = (TOLERANCE - 1.0) * 100.0;

/// One committed budget.
#[derive(Debug, Clone, PartialEq)]
pub struct Budget {
    /// `<group>/<id>` as criterion names it.
    pub id: String,
    /// Absolute limit for the median, in nanoseconds.
    pub max_median_ns: f64,
}

/// Why one budget failed.
#[derive(Debug, Clone, PartialEq)]
pub enum Miss {
    /// The bench produced no estimate; a bench that stopped running must not pass.
    NoMeasurement { id: String },
    /// Above the committed absolute budget.
    OverBudget {
        id: String,
        median_ns: f64,
        max_ns: f64,
    },
    /// Above the local baseline plus tolerance.
    OverBaseline {
        id: String,
        median_ns: f64,
        baseline_ns: f64,
    },
}

impl fmt::Display for Miss {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Miss::NoMeasurement { id } => write!(f, "{id}: no measurement (did the bench run?)"),
            Miss::OverBudget {
                id,
                median_ns,
                max_ns,
            } => write!(
                f,
                "{id}: median {median_ns:.0} ns is over the budget {max_ns:.0} ns"
            ),
            Miss::OverBaseline {
                id,
                median_ns,
                baseline_ns,
            } => write!(
                f,
                "{id}: median {median_ns:.0} ns is over the local baseline {baseline_ns:.0} ns + {TOLERANCE_PERCENT:.0}%"
            ),
        }
    }
}

/// The baseline column of the gate's per-id line: the baseline and the limit it allows.
pub fn baseline_column(baseline_ns: f64) -> String {
    format!(
        "{baseline_ns:.0} ns (+{TOLERANCE_PERCENT:.0}% = {:.0} ns)",
        baseline_ns * TOLERANCE
    )
}

#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    /// Failures; empty means pass.
    pub misses: Vec<Miss>,
    /// The baseline to write, when the gate wants one written (missing file, new id, rebaseline).
    pub new_baseline: Option<BTreeMap<String, f64>>,
}

/// Parses `budgets.toml` (`[[budget]] id = "...", max_median_ns = N`) for the machine running `os`
/// (`std::env::consts::OS`: "macos", "windows", ...).
///
/// An entry may also carry `max_median_ns_<os>` (for example `max_median_ns_windows`): on that OS
/// it replaces `max_median_ns`, because the same code measures differently there (Windows file
/// flushes and memory maps cost more than on macOS). Other OSes check the key but never use its
/// value, so a valid platform number never changes another platform's gate, while a misspelt or
/// unknown key fails the gate on every OS instead of silently leaving the shared budget in place
/// on the machine it was meant for.
pub fn parse_budgets(text: &str, os: &str) -> Result<Vec<Budget>, TaskError> {
    let config = |message: String| TaskError::Config(message);
    let table: toml::Table = text
        .parse()
        .map_err(|e| config(format!("budgets.toml: {e}")))?;
    let Some(entries) = table.get("budget").and_then(toml::Value::as_array) else {
        return Err(config("budgets.toml: no [[budget]] entries".to_owned()));
    };
    let own_key = format!("max_median_ns_{os}");
    entries
        .iter()
        .map(|entry| {
            let id = entry
                .get("id")
                .and_then(toml::Value::as_str)
                .ok_or_else(|| {
                    config("budgets.toml: every [[budget]] needs a string id".to_owned())
                })?;
            let shared = entry
                .get("max_median_ns")
                .and_then(as_number)
                .ok_or_else(|| {
                    config(format!("budgets.toml: {id} needs a numeric max_median_ns"))
                })?;
            if let Some(table) = entry.as_table() {
                check_platform_keys(id, table)?;
            }
            let max = entry.get(&own_key).and_then(as_number).unwrap_or(shared);
            Ok(Budget {
                id: id.to_owned(),
                max_median_ns: max,
            })
        })
        .collect()
}

/// The OS names `max_median_ns_<os>` may use: the platforms flash is built on.
const KNOWN_OS: [&str; 3] = ["macos", "windows", "linux"];

/// Every key of budget `id` besides `id` and `max_median_ns` is `max_median_ns_<os>` for a known
/// OS and holds a positive finite number.
fn check_platform_keys(id: &str, table: &toml::Table) -> Result<(), TaskError> {
    for (key, value) in table {
        if key == "id" || key == "max_median_ns" {
            continue;
        }
        let is_known_os = key
            .strip_prefix("max_median_ns_")
            .is_some_and(|platform| KNOWN_OS.contains(&platform));
        if !is_known_os {
            return Err(TaskError::Config(format!(
                "budgets.toml: {id} has {key}; a [[budget]] holds id, max_median_ns and max_median_ns_<os> for an OS in {KNOWN_OS:?}"
            )));
        }
        if !as_number(value).is_some_and(|n| n.is_finite() && n > 0.0) {
            return Err(TaskError::Config(format!(
                "budgets.toml: {id} needs a positive finite number for {key}"
            )));
        }
    }
    Ok(())
}

#[expect(clippy::cast_precision_loss, reason = "budgets are far below 2^52 ns")]
fn as_number(value: &toml::Value) -> Option<f64> {
    value
        .as_float()
        .or_else(|| value.as_integer().map(|i| i as f64))
}

/// Parses `baseline.local.toml` (`[baseline]` table of id = median ns).
pub fn parse_baseline(text: &str) -> Result<BTreeMap<String, f64>, TaskError> {
    let config = |message: String| TaskError::Config(message);
    let table: toml::Table = text
        .parse()
        .map_err(|e| config(format!("baseline.local.toml: {e}")))?;
    let Some(baseline) = table.get("baseline").and_then(toml::Value::as_table) else {
        return Err(config(
            "baseline.local.toml: no [baseline] table".to_owned(),
        ));
    };
    baseline
        .iter()
        .map(|(id, value)| {
            as_number(value)
                .map(|n| (id.clone(), n))
                .ok_or_else(|| config(format!("baseline.local.toml: {id} is not a number")))
        })
        .collect()
}

pub fn render_baseline(baseline: &BTreeMap<String, f64>) -> String {
    let mut out = String::from(
        "# Per-machine budget baseline (median ns), written by `cargo xtask budgets`.\n\
         # Not committed. Rewrite it only on purpose with `just bench-rebaseline`.\n[baseline]\n",
    );
    for (id, median) in baseline {
        let _ = writeln!(out, "\"{id}\" = {median:?}");
    }
    out
}

/// Applies the gate. `medians` holds what the bench run measured; `baseline` is `None` when the
/// file does not exist yet.
pub fn evaluate(
    budgets: &[Budget],
    medians: &BTreeMap<String, f64>,
    baseline: Option<&BTreeMap<String, f64>>,
    is_rebaseline: bool,
) -> Verdict {
    let mut misses = Vec::new();
    let mut fresh = baseline.cloned().unwrap_or_default();
    let mut is_baseline_changed = baseline.is_none() || is_rebaseline;
    for budget in budgets {
        let Some(&median_ns) = medians.get(&budget.id) else {
            misses.push(Miss::NoMeasurement {
                id: budget.id.clone(),
            });
            continue;
        };
        if median_ns > budget.max_median_ns {
            misses.push(Miss::OverBudget {
                id: budget.id.clone(),
                median_ns,
                max_ns: budget.max_median_ns,
            });
            continue;
        }
        match baseline.and_then(|b| b.get(&budget.id)) {
            Some(&baseline_ns) if !is_rebaseline => {
                if median_ns > baseline_ns * TOLERANCE {
                    misses.push(Miss::OverBaseline {
                        id: budget.id.clone(),
                        median_ns,
                        baseline_ns,
                    });
                }
            }
            _ => {
                fresh.insert(budget.id.clone(), median_ns);
                is_baseline_changed = true;
            }
        }
    }
    // A baseline is only ever recorded from a run that passed every check.
    let new_baseline = (is_baseline_changed && misses.is_empty()).then_some(fresh);
    Verdict {
        misses,
        new_baseline,
    }
}

pub fn miss_id(miss: &Miss) -> &str {
    match miss {
        Miss::NoMeasurement { id }
        | Miss::OverBudget { id, .. }
        | Miss::OverBaseline { id, .. } => id,
    }
}

/// The ids of `misses`, each once, in gate order: what the retry re-measures.
pub fn miss_ids(misses: &[Miss]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for miss in misses {
        let id = miss_id(miss);
        if !ids.iter().any(|known| known == id) {
            ids.push(id.to_owned());
        }
    }
    ids
}

/// One id per line, the content of `<target dir>/budget-misses.txt`.
pub fn render_misses(ids: &[String]) -> String {
    let mut out = String::new();
    for id in ids {
        let _ = writeln!(out, "{id}");
    }
    out
}

/// The criterion filter that runs exactly `ids`: criterion matches its filter as an unanchored
/// regex, so each id is escaped and the whole is anchored, or `search/paths_1m` would also re-run
/// `search/paths_1m_multi`.
pub fn retry_filter(ids: &[String]) -> String {
    let escaped: Vec<String> = ids
        .iter()
        .map(|id| {
            let mut out = String::with_capacity(id.len());
            for c in id.chars() {
                if r"\.+*?()|[]{}^$".contains(c) {
                    out.push('\\');
                }
                out.push(c);
            }
            out
        })
        .collect();
    format!("^({})$", escaped.join("|"))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{
        Budget, Miss, baseline_column, evaluate, miss_ids, parse_baseline, parse_budgets,
        render_baseline, render_misses, retry_filter,
    };
    use crate::non_blank_lines;

    fn budget(max: f64) -> Vec<Budget> {
        vec![Budget {
            id: "g/a".into(),
            max_median_ns: max,
        }]
    }

    fn map(value: f64) -> BTreeMap<String, f64> {
        BTreeMap::from([("g/a".to_owned(), value)])
    }

    #[test]
    fn parses_budgets() {
        let text = "[[budget]]\nid = \"g/a\"\nmax_median_ns = 1500\n\n[[budget]]\nid = \"g/b\"\nmax_median_ns = 2.5\n";
        let parsed = parse_budgets(text, "macos").unwrap();
        assert_eq!(
            parsed,
            vec![
                Budget {
                    id: "g/a".into(),
                    max_median_ns: 1500.0
                },
                Budget {
                    id: "g/b".into(),
                    max_median_ns: 2.5
                },
            ]
        );
    }

    #[test]
    fn a_budget_without_a_string_id_is_refused() {
        assert_eq!(
            parse_budgets("[[budget]]\nid = 3\n", "macos")
                .unwrap_err()
                .to_string(),
            "budgets.toml: every [[budget]] needs a string id"
        );
    }

    #[test]
    fn baseline_round_trips() {
        let base = BTreeMap::from([("g/a".to_owned(), 1234.5), ("g/b".to_owned(), 99.0)]);
        assert_eq!(parse_baseline(&render_baseline(&base)).unwrap(), base);
    }

    #[test]
    fn missing_measurement_fails() {
        let v = evaluate(&budget(100.0), &BTreeMap::new(), None, false);
        assert_eq!(v.misses, vec![Miss::NoMeasurement { id: "g/a".into() }]);
        assert_eq!(v.new_baseline, None);
    }

    #[test]
    fn over_the_absolute_budget_fails() {
        let v = evaluate(&budget(100.0), &map(101.0), Some(&map(100.0)), false);
        assert_eq!(
            v.misses,
            vec![Miss::OverBudget {
                id: "g/a".into(),
                median_ns: 101.0,
                max_ns: 100.0
            }]
        );
    }

    #[test]
    fn missing_baseline_is_written_and_passes() {
        let v = evaluate(&budget(100.0), &map(50.0), None, false);
        assert_eq!(v.misses, vec![]);
        assert_eq!(v.new_baseline, Some(map(50.0)));
    }

    #[test]
    fn drift_over_tolerance_fails() {
        let v = evaluate(&budget(1000.0), &map(116.0), Some(&map(100.0)), false);
        assert_eq!(
            v.misses,
            vec![Miss::OverBaseline {
                id: "g/a".into(),
                median_ns: 116.0,
                baseline_ns: 100.0
            }]
        );
    }

    #[test]
    fn drift_within_tolerance_passes_and_keeps_the_baseline() {
        let v = evaluate(&budget(1000.0), &map(114.0), Some(&map(100.0)), false);
        assert_eq!(v.misses, vec![]);
        assert_eq!(v.new_baseline, None);
    }

    #[test]
    fn rebaseline_rewrites_the_baseline() {
        let v = evaluate(&budget(1000.0), &map(500.0), Some(&map(100.0)), true);
        assert_eq!(v.misses, vec![]);
        assert_eq!(v.new_baseline, Some(map(500.0)));
    }

    #[test]
    fn rebaseline_never_skips_the_absolute_budget() {
        let over = evaluate(&budget(100.0), &map(500.0), Some(&map(100.0)), true);
        assert_eq!(
            over.misses,
            vec![Miss::OverBudget {
                id: "g/a".into(),
                median_ns: 500.0,
                max_ns: 100.0
            }]
        );
        assert_eq!(over.new_baseline, None);
    }

    #[test]
    fn the_committed_file_gives_macos_exactly_the_shared_budgets() {
        // Whatever Windows numbers the file gains, the Mac gate must keep reading max_median_ns.
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/budgets/budgets.toml"
        );
        let text = std::fs::read_to_string(path).unwrap();
        let table: toml::Table = text.parse().unwrap();
        let shared: Vec<(String, f64)> = table["budget"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                let id = e["id"].as_str().unwrap().to_owned();
                (id, super::as_number(&e["max_median_ns"]).unwrap())
            })
            .collect();
        assert_eq!(maxes(&parse_budgets(&text, "macos").unwrap()), shared);
    }

    #[test]
    fn heap_budgets_are_not_time_budgets() {
        // [[heap]] entries belong to the test that measures them; the gate reads only [[budget]], so
        // a heap entry neither counts nor needs a median.
        let text = "[[budget]]\nid = \"g/a\"\nmax_median_ns = 10\n\n[[heap]]\nid = \"index/open_1m_heap\"\nmax_bytes = 65536\n";
        assert_eq!(parse_budgets(text, "macos").unwrap(), budget(10.0));
    }

    const PLATFORM: &str = "[[budget]]\nid = \"g/a\"\nmax_median_ns = 100\nmax_median_ns_windows = 250\n\n[[budget]]\nid = \"g/b\"\nmax_median_ns = 300\n";

    fn maxes(budgets: &[Budget]) -> Vec<(String, f64)> {
        budgets
            .iter()
            .map(|b| (b.id.clone(), b.max_median_ns))
            .collect()
    }

    #[test]
    fn a_platform_budget_applies_only_on_its_own_os() {
        let shared = vec![("g/a".to_owned(), 100.0), ("g/b".to_owned(), 300.0)];
        // macOS and Linux read exactly what they read before the key existed.
        assert_eq!(maxes(&parse_budgets(PLATFORM, "macos").unwrap()), shared);
        assert_eq!(maxes(&parse_budgets(PLATFORM, "linux").unwrap()), shared);
        // Windows takes its own number where one is given and the shared one elsewhere.
        assert_eq!(
            maxes(&parse_budgets(PLATFORM, "windows").unwrap()),
            vec![("g/a".to_owned(), 250.0), ("g/b".to_owned(), 300.0)]
        );
    }

    #[test]
    fn a_file_without_platform_keys_parses_the_same_on_every_os() {
        let text = "[[budget]]\nid = \"g/a\"\nmax_median_ns = 100\n";
        let mac = parse_budgets(text, "macos").unwrap();
        assert_eq!(parse_budgets(text, "windows").unwrap(), mac);
        assert_eq!(parse_budgets(text, "linux").unwrap(), mac);
    }

    /// The error `parse_budgets` gives for `g/a` carrying the extra line `line`, on `os`.
    fn platform_error(line: &str, os: &str) -> String {
        let text = format!("[[budget]]\nid = \"g/a\"\nmax_median_ns = 100\n{line}\n");
        parse_budgets(&text, os).unwrap_err().to_string()
    }

    // A wrong OS name, a misspelt key, a stray key: none may fall back to the shared budget.
    #[test]
    fn an_unknown_platform_key_fails_on_every_os() {
        for (line, key) in [
            ("max_median_ns_widnows = 250", "max_median_ns_widnows"),
            ("max_medain_ns_windows = 250", "max_medain_ns_windows"),
            ("max_median_windows = 250", "max_median_windows"),
            ("max-median-ns-windows = 250", "max-median-ns-windows"),
            ("note = \"fast on Windows\"", "note"),
        ] {
            for os in ["macos", "windows", "linux"] {
                assert_eq!(
                    platform_error(line, os),
                    format!(
                        "budgets.toml: g/a has {key}; a [[budget]] holds id, max_median_ns and max_median_ns_<os> for an OS in [\"macos\", \"windows\", \"linux\"]"
                    ),
                    "{line} on {os}"
                );
            }
        }
    }

    #[test]
    fn a_platform_value_that_is_no_limit_fails_on_every_os() {
        for line in [
            "max_median_ns_windows = \"fast\"",
            "max_median_ns_windows = 0",
            "max_median_ns_windows = -5",
            "max_median_ns_windows = inf",
        ] {
            for os in ["macos", "windows", "linux"] {
                assert_eq!(
                    platform_error(line, os),
                    "budgets.toml: g/a needs a positive finite number for max_median_ns_windows",
                    "{line} on {os}"
                );
            }
        }
    }

    #[test]
    fn a_platform_budget_is_a_hard_limit_on_its_os() {
        let budgets = parse_budgets(PLATFORM, "windows").unwrap();
        let medians = BTreeMap::from([("g/a".to_owned(), 251.0), ("g/b".to_owned(), 10.0)]);
        let v = evaluate(&budgets, &medians, None, false);
        assert_eq!(
            v.misses,
            vec![Miss::OverBudget {
                id: "g/a".into(),
                median_ns: 251.0,
                max_ns: 250.0
            }]
        );
    }

    #[test]
    fn a_new_bench_joins_an_existing_baseline() {
        let budgets = vec![
            Budget {
                id: "g/a".into(),
                max_median_ns: 1000.0,
            },
            Budget {
                id: "g/b".into(),
                max_median_ns: 1000.0,
            },
        ];
        let medians = BTreeMap::from([("g/a".to_owned(), 100.0), ("g/b".to_owned(), 200.0)]);
        let v = evaluate(&budgets, &medians, Some(&map(100.0)), false);
        assert_eq!(v.misses, vec![]);
        assert_eq!(v.new_baseline, Some(medians));
    }

    #[test]
    fn miss_ids_are_unique_and_in_order() {
        let misses = vec![
            Miss::OverBaseline {
                id: "calc/eval_mix".into(),
                median_ns: 2.5,
                baseline_ns: 1.9,
            },
            Miss::NoMeasurement {
                id: "index/build_1m".into(),
            },
            Miss::OverBudget {
                id: "calc/eval_mix".into(),
                median_ns: 2.5,
                max_ns: 2.0,
            },
        ];
        assert_eq!(miss_ids(&misses), vec!["calc/eval_mix", "index/build_1m"]);
    }

    // Criterion's filter is an unanchored regex: `search/paths_1m` alone would also run
    // `search/paths_1m_multi`.
    #[test]
    fn each_miss_prints_its_gate_line() {
        let lines: Vec<String> = [
            Miss::NoMeasurement { id: "g/a".into() },
            Miss::OverBudget {
                id: "g/b".into(),
                median_ns: 101.4,
                max_ns: 100.0,
            },
            Miss::OverBaseline {
                id: "g/c".into(),
                median_ns: 116.0,
                baseline_ns: 100.0,
            },
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        assert_eq!(
            lines,
            [
                "g/a: no measurement (did the bench run?)",
                "g/b: median 101 ns is over the budget 100 ns",
                "g/c: median 116 ns is over the local baseline 100 ns + 15%",
            ]
        );
    }

    #[test]
    fn the_baseline_column_shows_the_allowed_limit() {
        assert_eq!(baseline_column(1000.0), "1000 ns (+15% = 1150 ns)");
    }

    #[test]
    fn the_retry_filter_is_anchored() {
        assert_eq!(
            retry_filter(&["calc/eval_mix".into(), "index/build_1m".into()]),
            "^(calc/eval_mix|index/build_1m)$"
        );
    }

    // A `.` would match any char.
    #[test]
    fn the_retry_filter_escapes_regex_characters() {
        assert_eq!(retry_filter(&["a.b+c".into()]), r"^(a\.b\+c)$");
    }

    #[test]
    fn the_misses_file_round_trips() {
        let ids = vec!["calc/eval_mix".to_owned(), "index/build_1m".to_owned()];
        assert_eq!(non_blank_lines(&render_misses(&ids)), ids);
    }

    #[test]
    fn a_blank_misses_file_lists_no_id() {
        assert_eq!(non_blank_lines("\n  \n"), Vec::<String>::new());
    }
}
