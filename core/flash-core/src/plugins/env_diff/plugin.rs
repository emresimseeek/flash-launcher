//! `Scope::EnvDiff` plugin implementation.

use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::engine::{EnvDiffReport, evaluate_query};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
use crate::sync::lock;

const SUMMARY_ID: &str = "envdiff:summary";
const FINDING_PREFIX: &str = "envdiff:item:";
const GUIDE_ID: &str = "envdiff:guide";

const ENV_DIFF_ACTIONS: [RowAction; 2] = [
    RowAction::activate(Pick::Primary, ENTER, "Copy Missing Keys Stub", "Copy Stub"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Redacted Report",
        "Copy Report",
    ),
];

/// Built-in plugin exposing Pack-30 Offline `.env` Diff & Template Validator.
pub struct EnvDiffPlugin {
    enabled: bool,
    last_report: Arc<Mutex<Option<EnvDiffReport>>>,
}

impl EnvDiffPlugin {
    /// Creates the plugin gated by `enabled`.
    #[must_use]
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            last_report: Arc::new(Mutex::new(None)),
        }
    }
}

impl Plugin for EnvDiffPlugin {
    fn id(&self) -> u16 {
        PluginId::ENV_DIFF
    }

    fn name(&self) -> &'static str {
        "env_diff"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::EnvDiff
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::EnvDiff
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == SUMMARY_ID || stable_id.starts_with(FINDING_PREFIX) {
            for action in &ENV_DIFF_ACTIONS {
                out.push(action.clone());
            }
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(EnvDiffView {
            last_report: Arc::clone(&self.last_report),
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument { what: "env_diff" });
        }
        if stable_id == GUIDE_ID {
            return Ok(Action::CopyText(
                "Paste .env and .env.example separated by ---, or enter .env | .env.example paths"
                    .to_owned(),
            ));
        }
        let report = lock(&self.last_report).clone().ok_or(Error::NotFound {
            what: "env_diff_report",
        })?;
        match pick {
            Pick::Primary => Ok(Action::CopyText(report.missing_keys_stub())),
            Pick::Alternate => Ok(Action::CopyText(report.format_redacted_report())),
            _ => Err(Error::InvalidArgument {
                what: "env_diff_pick",
            }),
        }
    }
}

#[derive(Clone)]
struct PreparedEnvRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
}

struct EnvDiffView {
    last_report: Arc<Mutex<Option<EnvDiffReport>>>,
    cached: Mutex<Option<(String, Vec<PreparedEnvRow>)>>,
}

impl EnvDiffView {
    fn rows_for_query(&self, raw: &str) -> Vec<PreparedEnvRow> {
        {
            let guard = lock(&self.cached);
            if let Some((prev_q, rows)) = guard.as_ref()
                && prev_q == raw
            {
                return rows.clone();
            }
        }
        let rows = self.build_rows(raw);
        *lock(&self.cached) = Some((raw.to_owned(), rows.clone()));
        rows
    }

    fn build_rows(&self, raw: &str) -> Vec<PreparedEnvRow> {
        if raw.trim().is_empty() {
            return vec![PreparedEnvRow {
                stable_id: GUIDE_ID.to_owned(),
                title: "Offline .env Diff & Template Validator".to_owned(),
                subtitle: "Paste .env --- .env.example or path1 | path2 (all values redacted)"
                    .to_owned(),
                accessory: "Redacted".to_owned(),
            }];
        }

        let report = match evaluate_query(raw) {
            Ok(rep) => {
                *lock(&self.last_report) = Some(rep.clone());
                rep
            }
            Err(err) => {
                return vec![PreparedEnvRow {
                    stable_id: GUIDE_ID.to_owned(),
                    title: "Unable to validate .env input".to_owned(),
                    subtitle: err,
                    accessory: "Error".to_owned(),
                }];
            }
        };

        let mut rows = vec![PreparedEnvRow {
            stable_id: SUMMARY_ID.to_owned(),
            title: format!(
                "{} keys checked \u{00B7} {} missing \u{00B7} {} findings",
                report.env_key_count,
                report.missing_keys.len(),
                report.findings.len(),
            ),
            subtitle: "All values masked · Enter to copy Missing Keys Stub".to_owned(),
            accessory: "Summary".to_owned(),
        }];

        for (idx, f) in report.findings.iter().enumerate() {
            let sens = if f.sensitive { " · SENSITIVE" } else { "" };
            rows.push(PreparedEnvRow {
                stable_id: format!("{FINDING_PREFIX}{idx}"),
                title: format!("[{}] {}", f.kind.label(), f.key),
                subtitle: format!("{}{sens}", f.detail),
                accessory: f.kind.label().to_owned(),
            });
        }
        rows
    }
}

impl PluginView for EnvDiffView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let rows = self.rows_for_query(q.raw);
        let cap = out.capacity();
        for (idx, row) in rows.iter().take(cap).enumerate() {
            out.push(Hit {
                plugin: PluginId::ENV_DIFF,
                slot: u32::try_from(idx).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                key: "",
                tier: if idx == 0 {
                    Tier::Exact
                } else {
                    Tier::Substring
                },
                score: u16::MAX.saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX)),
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
        let rows = self.rows_for_query(input.raw);
        let item = rows.get(hit.slot as usize)?;
        scratch.title.clone_from(&item.title);
        scratch.subtitle.clone_from(&item.subtitle);
        scratch.accessory.clone_from(&item.accessory);
        "dev.env_diff".clone_into(&mut scratch.icon_key);
        scratch.stable_id.clone_from(&item.stable_id);

        Some(Row {
            kind: RecordKind::Command,
            title: &scratch.title,
            subtitle: &scratch.subtitle,
            icon_key: &scratch.icon_key,
            accessory: &scratch.accessory,
            stable_id: &scratch.stable_id,
            title_is_key: false,
            arg: "",
        })
    }
}
