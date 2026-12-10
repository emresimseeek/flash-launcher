//! `Scope::PasswordAudit` plugin implementation (100% RAM-only, zero persistence).

use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::auditor::{PasswordAuditReport, audit_password, format_safe_audit_summary};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
use crate::sync::lock;

const SUMMARY_ID: &str = "pwaudit:summary";
const CRACK_ID: &str = "pwaudit:crack";
const FINDING_PREFIX: &str = "pwaudit:finding:";
const SUGGEST_PREFIX: &str = "pwaudit:suggest:";
const PROMPT_ID: &str = "pwaudit:prompt";

const AUDIT_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Copy Safe Audit Summary",
    "Copy Summary",
)];

const AUDIT_ALT_ACTIONS: [RowAction; 2] = [
    RowAction::activate(
        Pick::Primary,
        ENTER,
        "Copy Safe Audit Summary",
        "Copy Summary",
    ),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Safe Audit Summary",
        "Copy Summary",
    ),
];

/// Built-in plugin exposing Pack-30 #18 Offline Password Strength & Entropy Auditor.
///
/// Stores ONLY the sanitized `PasswordAuditReport` (never the raw password string).
pub struct PasswordAuditPlugin {
    enabled: bool,
    last_safe_report: Arc<Mutex<Option<PasswordAuditReport>>>,
}

impl PasswordAuditPlugin {
    /// Creates the stateless/RAM-only password auditor plugin.
    #[must_use]
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            last_safe_report: Arc::new(Mutex::new(None)),
        }
    }
}

impl Plugin for PasswordAuditPlugin {
    fn id(&self) -> u16 {
        PluginId::PASSWORD_AUDIT
    }

    fn name(&self) -> &'static str {
        "password_audit"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::PasswordAudit
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::PasswordAudit
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == PROMPT_ID {
            return;
        }
        let list: &[RowAction] = if stable_id == SUMMARY_ID {
            &AUDIT_ALT_ACTIONS
        } else {
            &AUDIT_ACTIONS
        };
        for action in list {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(PasswordAuditView {
            last_safe_report: Arc::clone(&self.last_safe_report),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument {
                what: "password_audit",
            });
        }
        if stable_id == PROMPT_ID {
            return Ok(Action::ShowMessage(
                "Type a password to audit in RAM (never saved, logged, or copied)".to_owned(),
            ));
        }
        let Some(report) = lock(&self.last_safe_report).clone() else {
            return Err(Error::NotFound {
                what: "password_audit",
            });
        };
        match pick {
            Pick::Primary | Pick::Alternate => {
                Ok(Action::CopyText(format_safe_audit_summary(&report)))
            }
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }
}

#[derive(Clone)]
struct PreparedAuditRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
}

struct PasswordAuditView {
    last_safe_report: Arc<Mutex<Option<PasswordAuditReport>>>,
}

impl PasswordAuditView {
    fn rows_for_query(&self, raw: &str) -> Vec<PreparedAuditRow> {
        if raw.is_empty() {
            return vec![PreparedAuditRow {
                stable_id: PROMPT_ID.to_owned(),
                title: "Type a password to audit offline in RAM".to_owned(),
                subtitle: "Zero persistence, zero logging, raw password never copied".to_owned(),
                accessory: "RAM Only".to_owned(),
            }];
        }

        let report = audit_password(raw);
        *lock(&self.last_safe_report) = Some(report.clone());

        let mut rows = Vec::with_capacity(4 + report.findings.len() + report.suggestions.len());
        rows.push(PreparedAuditRow {
            stable_id: SUMMARY_ID.to_owned(),
            title: format!(
                "{} · {:.1} bits ({} chars, pool {})",
                report.strength.label(),
                report.effective_entropy_bits,
                report.length,
                report.pool_size,
            ),
            subtitle: format!(
                "Shannon: {:.1} bits · Press Enter to copy safe audit summary",
                report.shannon_entropy_bits,
            ),
            accessory: report.strength.label().to_owned(),
        });
        rows.push(PreparedAuditRow {
            stable_id: CRACK_ID.to_owned(),
            title: format!(
                "Crack Time: Fast {} · Slow KDF {} · Online {}",
                report.crack_offline_fast, report.crack_slow_kdf, report.crack_online_throttled,
            ),
            subtitle: "Estimated median time across 10B/s, 10k/s, and 100/s attackers".to_owned(),
            accessory: "Estimates".to_owned(),
        });

        for (idx, finding) in report.findings.iter().enumerate() {
            rows.push(PreparedAuditRow {
                stable_id: format!("{FINDING_PREFIX}{idx}"),
                title: finding.clone(),
                subtitle: "Detected weak pattern (reduces effective entropy)".to_owned(),
                accessory: "Warning".to_owned(),
            });
        }
        for (idx, suggestion) in report.suggestions.iter().enumerate() {
            rows.push(PreparedAuditRow {
                stable_id: format!("{SUGGEST_PREFIX}{idx}"),
                title: suggestion.clone(),
                subtitle: "Actionable recommendation".to_owned(),
                accessory: "Tip".to_owned(),
            });
        }
        rows
    }
}

impl PluginView for PasswordAuditView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let rows = self.rows_for_query(q.raw);
        let cap = out.capacity();
        for (idx, row) in rows.iter().take(cap).enumerate() {
            out.push(Hit {
                plugin: PluginId::PASSWORD_AUDIT,
                slot: u32::try_from(idx).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                key: "",
                tier: Tier::Exact,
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
        "security.password_audit".clone_into(&mut scratch.icon_key);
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
