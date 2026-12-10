//! Launcher plugin for Rule-Based Folder Automation (`Scope::FolderRules`).

use std::sync::{Arc, Mutex};

use flash_search::{
    Candidate, DefaultMatcher, FoldedQuery, Hit, Matcher, NO_KEY, Pass, Query, Sink, Tier,
};

use super::engine::{FolderRule, FolderRulesState, PlannedOp, RuleAction};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{
    ActionsOut, ENTER, PRIMARY_ENTER, ROW_ACTION_FLAG_DESTRUCTIVE, RowAction, RowPlace, Shortcut,
};
use crate::sync::lock;

const ACT_RUN_ALL: &str = "act:run_all";
const ACT_UNDO: &str = "act:undo";
const PREVIEW_PREFIX: &str = "preview:";
const RULE_PREFIX: &str = "rule:";

const RUN_ALL_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Execute Planned Rules",
    "Run Rules",
)];

const UNDO_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Undo Last Run",
    "Undo",
)];

const PREVIEW_ACTIONS: [RowAction; 2] = [
    RowAction::activate(Pick::Primary, ENTER, "Reveal Source File", "Reveal"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Destination Path",
        "Copy Path",
    ),
];

const RULE_ACTIONS: [RowAction; 3] = [
    RowAction::activate(Pick::Primary, ENTER, "Run Rule Now", "Run Rule"),
    RowAction::activate(Pick::Alternate, PRIMARY_ENTER, "Toggle Enabled", "Toggle"),
    RowAction::activate_unkeyed(Pick::Action3, "Remove Rule", "Remove")
        .with_flags(ROW_ACTION_FLAG_DESTRUCTIVE),
];

/// Built-in plugin serving dry-run previews and rule execution for Mini Hazel.
pub struct FolderRulesPlugin {
    enabled: bool,
    state: Arc<FolderRulesState>,
}

impl std::fmt::Debug for FolderRulesPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FolderRulesPlugin")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl FolderRulesPlugin {
    /// Creates the plugin backed by `state`.
    #[must_use]
    pub(crate) fn new(enabled: bool, state: Arc<FolderRulesState>) -> Self {
        Self { enabled, state }
    }
}

impl Plugin for FolderRulesPlugin {
    fn id(&self) -> u16 {
        PluginId::FOLDER_RULES
    }

    fn name(&self) -> &'static str {
        "folder_rules"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::FolderRules
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::FolderRules
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let table: &[RowAction] = if stable_id == ACT_RUN_ALL {
            &RUN_ALL_ACTIONS
        } else if stable_id == ACT_UNDO {
            &UNDO_ACTIONS
        } else if stable_id.starts_with(PREVIEW_PREFIX) {
            &PREVIEW_ACTIONS
        } else if stable_id.starts_with(RULE_PREFIX) {
            &RULE_ACTIONS
        } else {
            return;
        };
        for action in table {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        let (rules, planned, undo_count) = if self.enabled {
            (
                self.state.list_rules(),
                self.state.preview_all(),
                self.state.undo_count(),
            )
        } else {
            (Vec::new(), Vec::new(), 0)
        };
        Arc::new(FolderRulesView {
            rules,
            planned,
            undo_count,
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound {
                what: "folder_rule",
            });
        }
        if stable_id == ACT_RUN_ALL {
            if pick != Pick::Primary {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            let summary = self.state.execute_all()?;
            return Ok(Action::ShowMessage(format!(
                "Folder rules applied {} ops ({} skipped)",
                summary.applied, summary.skipped
            )));
        }
        if stable_id == ACT_UNDO {
            if pick != Pick::Primary {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            let undone = self.state.undo_last()?;
            return Ok(Action::ShowMessage(format!(
                "Undid {undone} folder rule operations"
            )));
        }
        if let Some(payload) = stable_id.strip_prefix(PREVIEW_PREFIX) {
            let (src, dst) = payload.split_once('\n').ok_or(Error::InvalidArgument {
                what: "folder_rule_plan",
            })?;
            return match pick {
                Pick::Primary => Ok(Action::RevealFile(src.to_owned())),
                Pick::Alternate => Ok(Action::CopyText(dst.to_owned())),
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }
        let Some(rule_id) = stable_id.strip_prefix(RULE_PREFIX) else {
            return Err(Error::NotFound {
                what: "folder_rule",
            });
        };
        match pick {
            Pick::Primary => {
                let summary = self.state.execute_rule(rule_id)?;
                Ok(Action::ShowMessage(format!(
                    "Rule applied {} ops ({} skipped)",
                    summary.applied, summary.skipped
                )))
            }
            Pick::Alternate => {
                let enabled = self.state.toggle_rule(rule_id)?;
                Ok(Action::ShowMessage(if enabled {
                    "Enabled folder rule".to_owned()
                } else {
                    "Disabled folder rule".to_owned()
                }))
            }
            Pick::Action3 => {
                self.state.remove_rule(rule_id)?;
                Ok(Action::ShowMessage("Removed folder rule".to_owned()))
            }
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }
}

#[derive(Clone)]
struct PreparedRuleRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
    tier: Tier,
    score: u16,
}

struct FolderRulesView {
    rules: Vec<FolderRule>,
    planned: Vec<PlannedOp>,
    undo_count: usize,
    cached: Mutex<Option<(String, Vec<PreparedRuleRow>)>>,
}

impl FolderRulesView {
    fn evaluate(&self, raw: &str) -> Vec<PreparedRuleRow> {
        let trimmed = raw.trim();
        let has_filter = !trimmed.is_empty();
        let mut rows = Vec::with_capacity(self.planned.len() + self.rules.len() + 2);

        if !has_filter {
            rows.push(PreparedRuleRow {
                stable_id: ACT_RUN_ALL.to_owned(),
                title: format!("Run Folder Rules ({} planned)", self.planned.len()),
                subtitle: format!(
                    "{} rules configured · dry-run preview shown below",
                    self.rules.len()
                ),
                accessory: "Run".to_owned(),
                tier: Tier::Exact,
                score: u16::MAX,
            });
            if self.undo_count > 0 {
                rows.push(PreparedRuleRow {
                    stable_id: ACT_UNDO.to_owned(),
                    title: format!("Undo Last Folder Rules Run ({} ops)", self.undo_count),
                    subtitle: "Reverse the most recent folder automation batch".to_owned(),
                    accessory: "Undo".to_owned(),
                    tier: Tier::Exact,
                    score: u16::MAX - 1,
                });
            }
        }

        let mut folded = FoldedQuery::new();
        let mut matcher = DefaultMatcher::new();
        if has_filter {
            folded.set(trimmed);
            matcher.prepare(&folded);
        }
        let mut cand_buf: Vec<Candidate> = Vec::with_capacity(3);

        for (idx, op) in self.planned.iter().enumerate() {
            let src_name = op
                .src
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file");
            let dst_str = op.dst.to_string_lossy();
            let title = format!("Preview {}: {src_name}", op.verb);
            let subtitle = format!("Rule \"{}\" -> {dst_str}", op.rule_name);
            let score = if has_filter {
                let t_low = title.to_ascii_lowercase();
                let s_low = subtitle.to_ascii_lowercase();
                cand_buf.clear();
                matcher.match_batch(
                    &[t_low.as_str(), s_low.as_str()],
                    0,
                    Pass::Exact,
                    &mut cand_buf,
                );
                let Some(best) = cand_buf.iter().map(|c| c.score).max() else {
                    continue;
                };
                best
            } else {
                u16::MAX
                    .saturating_sub(10)
                    .saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX))
            };
            rows.push(PreparedRuleRow {
                stable_id: format!("{PREVIEW_PREFIX}{}\n{}", op.src.display(), op.dst.display()),
                title,
                subtitle,
                accessory: "Dry-Run".to_owned(),
                tier: Tier::Prefix,
                score,
            });
        }

        for (idx, rule) in self.rules.iter().enumerate() {
            push_rule_row(
                rule,
                idx,
                has_filter,
                &mut matcher,
                &mut cand_buf,
                &mut rows,
            );
        }
        rows
    }
}

fn push_rule_row(
    rule: &FolderRule,
    idx: usize,
    has_filter: bool,
    matcher: &mut DefaultMatcher,
    cand_buf: &mut Vec<Candidate>,
    rows: &mut Vec<PreparedRuleRow>,
) {
    let action_desc = match &rule.action {
        RuleAction::MoveTo { dest_dir } => format!("Move -> {}", dest_dir.display()),
        RuleAction::CopyTo { dest_dir } => format!("Copy -> {}", dest_dir.display()),
        RuleAction::RenamePrefix { prefix } => format!("Prefix \"{prefix}\""),
    };
    let title = format!("Rule: {}", rule.name);
    let subtitle = format!("{} · {action_desc}", rule.source_dir.display());
    let score = if has_filter {
        let t_low = title.to_ascii_lowercase();
        let s_low = subtitle.to_ascii_lowercase();
        cand_buf.clear();
        matcher.match_batch(&[t_low.as_str(), s_low.as_str()], 0, Pass::Exact, cand_buf);
        let Some(best) = cand_buf.iter().map(|c| c.score).max() else {
            return;
        };
        best
    } else {
        u16::MAX
            .saturating_sub(600)
            .saturating_sub(u16::try_from(idx).unwrap_or(u16::MAX))
    };
    rows.push(PreparedRuleRow {
        stable_id: format!("{RULE_PREFIX}{}", rule.id),
        title,
        subtitle,
        accessory: if rule.enabled {
            "Enabled".to_owned()
        } else {
            "Disabled".to_owned()
        },
        tier: Tier::Prefix,
        score,
    });
}

impl PluginView for FolderRulesView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let mut guard = lock(&self.cached);
        let rows = match guard.as_ref() {
            Some((cached_raw, rows)) if cached_raw == q.raw => rows,
            _ => {
                let evaluated = self.evaluate(q.raw);
                &guard.insert((q.raw.to_owned(), evaluated)).1
            }
        };
        for (idx, row) in rows.iter().enumerate() {
            out.push(Hit {
                plugin: PluginId::FOLDER_RULES,
                slot: u32::try_from(idx).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                key: "",
                tier: row.tier,
                score: row.score,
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
        scratch.accessory = item.accessory;
        "files.folder_rules".clone_into(&mut scratch.icon_key);
        scratch.stable_id = item.stable_id;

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
