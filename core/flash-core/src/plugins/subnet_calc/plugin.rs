//! `Scope::SubnetCalc` plugin implementation.

use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::calc::{SubnetResult, evaluate_query};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
use crate::sync::lock;

const SUMMARY_ID: &str = "sub:summary";
const DETAIL_PREFIX: &str = "sub:detail:";
const GUIDE_ID: &str = "sub:guide";

const SUBNET_ACTIONS: [RowAction; 3] = [
    RowAction::activate(Pick::Primary, ENTER, "Copy Subnet Report", "Copy Report"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Usable Range",
        "Copy Range",
    ),
    RowAction::activate_unkeyed(Pick::Action3, "Copy Network CIDR", "Copy CIDR"),
];

/// Built-in plugin exposing Pack-30 Offline IPv4 / IPv6 CIDR Subnet Calculator.
pub struct SubnetCalcPlugin {
    enabled: bool,
    last_result: Arc<Mutex<Option<SubnetResult>>>,
}

impl SubnetCalcPlugin {
    /// Creates the plugin gated by `enabled`.
    #[must_use]
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            last_result: Arc::new(Mutex::new(None)),
        }
    }
}

impl Plugin for SubnetCalcPlugin {
    fn id(&self) -> u16 {
        PluginId::SUBNET_CALC
    }

    fn name(&self) -> &'static str {
        "subnet_calc"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::SubnetCalc
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::SubnetCalc
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == SUMMARY_ID || stable_id.starts_with(DETAIL_PREFIX) {
            for action in &SUBNET_ACTIONS {
                out.push(action.clone());
            }
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(SubnetCalcView {
            last_result: Arc::clone(&self.last_result),
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument {
                what: "subnet_calc",
            });
        }
        if stable_id == GUIDE_ID {
            return Ok(Action::CopyText(
                "Examples: 192.168.1.42/24 | 2001:db8::1/64 | 10.0.4.2 in 10.0.0.0/16".to_owned(),
            ));
        }
        let result = lock(&self.last_result).clone().ok_or(Error::NotFound {
            what: "subnet_result",
        })?;
        match pick {
            Pick::Primary => Ok(Action::CopyText(result.format_report())),
            Pick::Alternate => Ok(Action::CopyText(result.usable_range())),
            Pick::Action3 => Ok(Action::CopyText(result.network_cidr())),
            _ => Err(Error::InvalidArgument {
                what: "subnet_pick",
            }),
        }
    }
}

#[derive(Clone)]
struct PreparedSubnetRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
}

struct SubnetCalcView {
    last_result: Arc<Mutex<Option<SubnetResult>>>,
    cached: Mutex<Option<(String, Vec<PreparedSubnetRow>)>>,
}

impl SubnetCalcView {
    fn rows_for_query(&self, raw: &str) -> Vec<PreparedSubnetRow> {
        {
            let guard = lock(&self.cached);
            if let Some((prev_q, rows)) = guard.as_ref()
                && prev_q == raw
            {
                return rows.clone();
            }
        }
        let rows = self.build_rows(raw.trim());
        *lock(&self.cached) = Some((raw.to_owned(), rows.clone()));
        rows
    }

    fn build_rows(&self, trimmed: &str) -> Vec<PreparedSubnetRow> {
        if trimmed.is_empty() {
            return vec![PreparedSubnetRow {
                stable_id: GUIDE_ID.to_owned(),
                title: "Enter IPv4/IPv6 CIDR or '<ip> in <cidr>'".to_owned(),
                subtitle: "Examples: 192.168.1.42/24, 2001:db8::1/64, 10.0.4.2 in 10.0.0.0/16"
                    .to_owned(),
                accessory: "CIDR".to_owned(),
            }];
        }

        let result = match evaluate_query(trimmed) {
            Ok(res) => {
                *lock(&self.last_result) = Some(res.clone());
                res
            }
            Err(err) => {
                return vec![PreparedSubnetRow {
                    stable_id: GUIDE_ID.to_owned(),
                    title: "Invalid CIDR or IP expression".to_owned(),
                    subtitle: err,
                    accessory: "Error".to_owned(),
                }];
            }
        };

        match result {
            SubnetResult::V4(v4) => {
                let mut rows = vec![
                    PreparedSubnetRow {
                        stable_id: SUMMARY_ID.to_owned(),
                        title: format!("{}/{} \u{00B7} {}", v4.network, v4.prefix, v4.scope_label),
                        subtitle: format!(
                            "{} usable hosts ({} total) \u{00B7} Mask {}",
                            v4.usable_hosts, v4.total_addresses, v4.subnet_mask,
                        ),
                        accessory: "IPv4".to_owned(),
                    },
                    PreparedSubnetRow {
                        stable_id: format!("{DETAIL_PREFIX}range"),
                        title: format!("Usable: {} - {}", v4.first_usable, v4.last_usable),
                        subtitle: format!(
                            "Broadcast {} \u{00B7} Wildcard {}",
                            v4.broadcast, v4.wildcard_mask,
                        ),
                        accessory: "Range".to_owned(),
                    },
                ];
                if let Some((a, b)) = v4.split_halves {
                    rows.push(PreparedSubnetRow {
                        stable_id: format!("{DETAIL_PREFIX}split"),
                        title: format!("Split: {a}  +  {b}"),
                        subtitle: format!("Two equal /{} child subnets", v4.prefix + 1),
                        accessory: "Split".to_owned(),
                    });
                }
                rows
            }
            SubnetResult::V6(v6) => vec![PreparedSubnetRow {
                stable_id: SUMMARY_ID.to_owned(),
                title: format!("{}/{}", v6.network, v6.prefix),
                subtitle: format!("Scope: {} \u{00B7} Prefix /{}", v6.scope_label, v6.prefix),
                accessory: "IPv6".to_owned(),
            }],
            SubnetResult::Membership(m) => {
                let verdict = if m.inside {
                    "MATCH (Inside)"
                } else {
                    "NO MATCH (Outside)"
                };
                vec![PreparedSubnetRow {
                    stable_id: SUMMARY_ID.to_owned(),
                    title: format!("{verdict} \u{00B7} {}", m.ip),
                    subtitle: format!("CIDR {} (network {})", m.cidr, m.network_cidr),
                    accessory: if m.inside { "Inside" } else { "Outside" }.to_owned(),
                }]
            }
        }
    }
}

impl PluginView for SubnetCalcView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let rows = self.rows_for_query(q.raw);
        let cap = out.capacity();
        for (idx, row) in rows.iter().take(cap).enumerate() {
            out.push(Hit {
                plugin: PluginId::SUBNET_CALC,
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
        "net.subnet_calc".clone_into(&mut scratch.icon_key);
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
