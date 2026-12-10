//! Offline Cron & Regex Tester (`Scope::DevTester`, `PluginId::DEV_TESTER`,
//! `RecordKind::DevTester`).
//!
//! Runs purely in memory with zero network or disk calls:
//! - Empty query offers clickable Cron and Regex examples.
//! - Input starting with `/` runs the linear-time Thompson NFA regex matcher (`/pattern/[gims] text`).
//! - Any other non-empty input is parsed as a 5-field cron schedule (or `@daily`/`@hourly`/etc.).

pub mod cron;
pub mod regex_nfa;
pub mod regex_parse;

#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use flash_search::{Hit, NO_KEY, Query, Sink, Tier};
use jiff::tz::TimeZone;
use serde::Serialize;

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::clock::CoreClock;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::plugins::calculator::CalculatorPlugin;
use crate::row_actions::{ActionsOut, COPY_NAME, ENTER, PRIMARY_ENTER, RowAction, RowPlace};
use crate::sync::lock;

use self::cron::{CronSchedule, format_relative, format_run_timestamp};
use self::regex_nfa::{CompiledRegex, RegexFlags, parse_regex_literal};

const HINT_CRON_EXPR: &str = "*/15 9-17 * * 1-5";
const HINT_REGEX_EXPR: &str = "/([a-z]+)-(\\d+)/gi item-42 foo-99";

const HINT_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Load Example",
    "Load Example",
)];
const CRON_ACTIONS: [RowAction; 3] = [
    RowAction::activate(Pick::Primary, ENTER, "Copy", "Copy"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Expression",
        "Copy Expression",
    ),
    COPY_NAME,
];
const REGEX_ACTIONS: [RowAction; 3] = [
    RowAction::activate(Pick::Primary, ENTER, "Copy Match", "Copy Match"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy JSON Summary",
        "Copy JSON Summary",
    ),
    COPY_NAME,
];

/// Offline Cron explainer/scheduler and linear-time Regex tester plugin.
pub struct DevTesterPlugin {
    enabled: bool,
    clock: Arc<CoreClock>,
    calculator: Option<Arc<CalculatorPlugin>>,
}

impl std::fmt::Debug for DevTesterPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DevTesterPlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl DevTesterPlugin {
    /// Creates the Cron & Regex Tester plugin.
    pub fn new(
        enabled: bool,
        clock: Arc<CoreClock>,
        calculator: Option<Arc<CalculatorPlugin>>,
    ) -> Self {
        Self {
            enabled,
            clock,
            calculator,
        }
    }

    fn time_zone(&self) -> TimeZone {
        self.calculator
            .as_ref()
            .and_then(|c| c.current_locale_tz().0)
            .unwrap_or_else(TimeZone::system)
    }
}

struct DevTesterView {
    enabled: bool,
    now_ms: i64,
    tz: TimeZone,
    cached: Mutex<Option<(String, Vec<TesterRow>)>>,
    #[cfg(test)]
    eval_calls: AtomicUsize,
}

#[derive(Clone)]
struct TesterRow {
    stable_id: String,
    title: String,
    subtitle: String,
    icon_key: String,
    accessory: String,
    arg: String,
}

#[derive(Serialize)]
struct JsonRegexMatch<'a> {
    #[serde(rename = "match")]
    matched: &'a str,
    start: usize,
    end: usize,
    groups: &'a [Option<String>],
}

fn encode_pair(primary: &str, alternate: &str) -> String {
    format!("{}:{primary}{alternate}", primary.len())
}

fn decode_pair(raw: &str) -> Option<(&str, &str)> {
    let (len_str, rest) = raw.split_once(':')?;
    let len: usize = len_str.parse().ok()?;
    let primary = rest.get(..len)?;
    let alternate = rest.get(len..)?;
    Some((primary, alternate))
}

impl DevTesterView {
    fn evaluate(&self, raw: &str) -> Vec<TesterRow> {
        #[cfg(test)]
        self.eval_calls.fetch_add(1, Ordering::Relaxed);
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return vec![
                TesterRow {
                    stable_id: "hint.cron".to_owned(),
                    title: format!("Try Cron: {HINT_CRON_EXPR}"),
                    subtitle: "Explain 5-field cron schedule and next 5 run times".to_owned(),
                    icon_key: "dev_tester.cron".to_owned(),
                    accessory: "Cron".to_owned(),
                    arg: encode_pair(HINT_CRON_EXPR, HINT_CRON_EXPR),
                },
                TesterRow {
                    stable_id: "hint.regex".to_owned(),
                    title: format!("Try Regex: {HINT_REGEX_EXPR}"),
                    subtitle: "Match /pattern/[gims] against sample text".to_owned(),
                    icon_key: "dev_tester.regex".to_owned(),
                    accessory: "Regex".to_owned(),
                    arg: encode_pair(HINT_REGEX_EXPR, HINT_REGEX_EXPR),
                },
            ];
        }
        if trimmed.starts_with('/') {
            evaluate_regex(trimmed)
        } else {
            evaluate_cron(trimmed, self.now_ms, &self.tz)
        }
    }
}

fn evaluate_cron(expr: &str, now_ms: i64, tz: &TimeZone) -> Vec<TesterRow> {
    let sched = match CronSchedule::parse(expr) {
        Ok(s) => s,
        Err(err) => {
            return vec![TesterRow {
                stable_id: "cron.err".to_owned(),
                title: "Invalid cron expression".to_owned(),
                subtitle: err.message.clone(),
                icon_key: "dev_tester.cron".to_owned(),
                accessory: "Error".to_owned(),
                arg: encode_pair(&err.message, expr),
            }];
        }
    };
    let explanation = sched.explain();
    let mut rows = vec![TesterRow {
        stable_id: "cron.explain".to_owned(),
        title: explanation.clone(),
        subtitle: expr.to_owned(),
        icon_key: "dev_tester.cron".to_owned(),
        accessory: "Schedule".to_owned(),
        arg: encode_pair(&explanation, expr),
    }];
    let runs = sched.next_runs(now_ms, tz, 5);
    if runs.is_empty() {
        let msg = "No upcoming run in the next 4 years".to_owned();
        rows.push(TesterRow {
            stable_id: "cron.never".to_owned(),
            title: msg.clone(),
            subtitle: "Check day-of-month and month fields".to_owned(),
            icon_key: "dev_tester.cron".to_owned(),
            accessory: "Never".to_owned(),
            arg: encode_pair(&msg, expr),
        });
        return rows;
    }
    for (idx, run) in runs.iter().enumerate() {
        let ts = format_run_timestamp(run);
        let rel = format_relative(now_ms, run);
        rows.push(TesterRow {
            stable_id: format!("cron.run.{idx}"),
            title: ts.clone(),
            subtitle: format!("Run #{} \u{00b7} {rel}", idx + 1),
            icon_key: "dev_tester.cron".to_owned(),
            accessory: format!("#{}", idx + 1),
            arg: encode_pair(&ts, expr),
        });
    }
    rows
}

fn evaluate_regex(trimmed: &str) -> Vec<TesterRow> {
    let (pattern, flags, sample) = match parse_regex_literal(trimmed) {
        Ok(parsed) => parsed,
        Err(err) => {
            let msg = format!("Regex error at col {}: {}", err.pos + 1, err.message);
            return vec![TesterRow {
                stable_id: "regex.err".to_owned(),
                title: msg.clone(),
                subtitle: "Syntax: /pattern/[gims] sample text".to_owned(),
                icon_key: "dev_tester.regex".to_owned(),
                accessory: "Error".to_owned(),
                arg: encode_pair(&msg, "[]"),
            }];
        }
    };
    let re = match CompiledRegex::compile(pattern, flags) {
        Ok(compiled) => compiled,
        Err(err) => {
            let msg = format!("Regex error at col {}: {}", err.pos + 1, err.message);
            return vec![TesterRow {
                stable_id: "regex.err".to_owned(),
                title: msg.clone(),
                subtitle: format!("Pattern /{pattern}/"),
                icon_key: "dev_tester.regex".to_owned(),
                accessory: "Error".to_owned(),
                arg: encode_pair(&msg, "[]"),
            }];
        }
    };
    let matches = re.find_matches(sample);
    let json_items: Vec<JsonRegexMatch<'_>> = matches
        .iter()
        .map(|m| JsonRegexMatch {
            matched: sample.get(m.start..m.end).unwrap_or(""),
            start: m.start,
            end: m.end,
            groups: &m.groups,
        })
        .collect();
    let json_summary = serde_json::to_string(&json_items).unwrap_or_else(|_| "[]".to_owned());
    let flag_summary = flags_label(flags);
    let first_copy = matches
        .first()
        .and_then(|m| sample.get(m.start..m.end))
        .unwrap_or(pattern);
    let count_title = match matches.len() {
        0 => "No matches".to_owned(),
        1 => "1 match found".to_owned(),
        n => format!("{n} matches found"),
    };
    let summary_sub = if flag_summary.is_empty() {
        format!("Pattern /{pattern}/")
    } else {
        format!("Pattern /{pattern}/ \u{00b7} flags: {flag_summary}")
    };
    let mut rows = vec![TesterRow {
        stable_id: "regex.summary".to_owned(),
        title: count_title,
        subtitle: summary_sub,
        icon_key: "dev_tester.regex".to_owned(),
        accessory: if flag_summary.is_empty() {
            "Regex".to_owned()
        } else {
            flag_summary
        },
        arg: encode_pair(first_copy, &json_summary),
    }];
    for (idx, m) in matches.iter().enumerate() {
        let slice = sample.get(m.start..m.end).unwrap_or("");
        let title = if slice.is_empty() {
            "(empty match)".to_owned()
        } else {
            slice.to_owned()
        };
        let mut sub_parts = vec![format!("{}..{}", m.start, m.end)];
        for (g_idx, g_val) in m.groups.iter().enumerate() {
            let val = g_val.as_deref().unwrap_or("\u{2014}");
            sub_parts.push(format!("${}={val}", g_idx + 1));
        }
        rows.push(TesterRow {
            stable_id: format!("regex.match.{idx}"),
            title,
            subtitle: sub_parts.join(" \u{00b7} "),
            icon_key: "dev_tester.regex".to_owned(),
            accessory: format!("Match #{}", idx + 1),
            arg: encode_pair(slice, &json_summary),
        });
    }
    rows
}

fn flags_label(flags: RegexFlags) -> String {
    flags.summary()
}

impl PluginView for DevTesterView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if !self.enabled {
            return;
        }
        let mut guard = lock(&self.cached);
        let rows = match guard.as_ref() {
            Some((cached_raw, rows)) if cached_raw == q.raw => rows,
            _ => {
                let evaluated = self.evaluate(q.raw);
                &guard.insert((q.raw.to_owned(), evaluated)).1
            }
        };
        for (idx, row) in rows.iter().enumerate() {
            let idx_u16 = u16::try_from(idx).unwrap_or(u16::MAX);
            out.push(Hit {
                plugin: PluginId::DEV_TESTER,
                slot: u32::try_from(idx).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                key: "",
                tier: Tier::Exact,
                score: u16::MAX.saturating_sub(idx_u16),
                title_len: u16::try_from(row.title.len()).unwrap_or(u16::MAX),
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        if !self.enabled {
            return None;
        }
        let mut guard = lock(&self.cached);
        if guard
            .as_ref()
            .is_none_or(|(cached_raw, _)| cached_raw != input.raw)
        {
            let evaluated = self.evaluate(input.raw);
            *guard = Some((input.raw.to_owned(), evaluated));
        }
        let item = guard.as_ref()?.1.get(hit.slot as usize)?.clone();
        drop(guard);
        scratch.title = item.title;
        scratch.subtitle = item.subtitle;
        scratch.icon_key = item.icon_key;
        scratch.accessory = item.accessory;
        scratch.stable_id = item.stable_id;
        scratch.arg = item.arg;
        Some(Row {
            kind: RecordKind::DevTester,
            title: &scratch.title,
            subtitle: &scratch.subtitle,
            icon_key: &scratch.icon_key,
            accessory: &scratch.accessory,
            stable_id: &scratch.stable_id,
            title_is_key: false,
            arg: &scratch.arg,
        })
    }
}

impl Plugin for DevTesterPlugin {
    fn id(&self) -> u16 {
        PluginId::DEV_TESTER
    }

    fn name(&self) -> &'static str {
        "dev_tester"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::DevTester
    }

    fn runs_for(&self, scope: Scope, _folded: &flash_search::FoldedQuery) -> bool {
        self.enabled && scope == Scope::DevTester
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(DevTesterView {
            enabled: self.enabled,
            now_ms: self.clock.now_ms(),
            tz: self.time_zone(),
            cached: Mutex::new(None),
            #[cfg(test)]
            eval_calls: AtomicUsize::new(0),
        })
    }

    fn learns(&self) -> bool {
        false
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let table: &[RowAction] = if stable_id.starts_with("hint.") {
            &HINT_ACTIONS
        } else if stable_id.starts_with("regex.") {
            &REGEX_ACTIONS
        } else {
            &CRON_ACTIONS
        };
        for action in table {
            out.push(action.clone());
        }
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound { what: "dev_tester" });
        }
        if !matches!(pick, Pick::Primary | Pick::Alternate) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let Some((primary, alternate)) = decode_pair(arg) else {
            return Err(Error::NotFound { what: "dev_tester" });
        };
        if stable_id.starts_with("hint.") {
            return Ok(Action::SetQuery(primary.to_owned()));
        }
        if pick == Pick::Alternate {
            Ok(Action::CopyText(alternate.to_owned()))
        } else {
            Ok(Action::CopyText(primary.to_owned()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flash_search::{Boosts, CHUNK, DefaultMatcher, FoldedQuery, Matcher};

    #[test]
    fn plugin_does_not_learn_and_view_caches_evaluation_across_rows() {
        let clock = Arc::new(CoreClock::fixed(1_796_633_400_000));
        let plugin = DevTesterPlugin::new(true, clock, None);
        assert!(!plugin.learns());

        let view = DevTesterView {
            enabled: true,
            now_ms: 1_796_633_400_000,
            tz: TimeZone::UTC,
            cached: Mutex::new(None),
            eval_calls: AtomicUsize::new(0),
        };
        let raw = "/([a-z]+)-(\\d+)/gi item-42 foo-99 bar-7";
        let mut folded = FoldedQuery::new();
        folded.set(raw);
        let mut matcher = DefaultMatcher::default();
        matcher.prepare(&folded);
        let mut candidates = Vec::new();
        let boosts = Boosts::default();
        let mut q = Query {
            raw,
            folded: &folded,
            matcher: &mut matcher,
            candidates: &mut candidates,
            chunk: CHUNK,
            boosts: &boosts,
        };
        let mut sink = Sink::new(16);
        view.search(&mut q, &mut sink);
        let hits = sink.finish();
        assert_eq!(hits.len(), 4);

        let input = RowInput {
            raw,
            folded: &folded,
            query_no: 1,
        };
        let mut scratch = RowScratch::default();
        for hit in hits {
            scratch.clear();
            assert!(view.row(hit, &input, &mut scratch).is_some());
        }
        assert_eq!(view.eval_calls.load(Ordering::Relaxed), 1);
    }
}
