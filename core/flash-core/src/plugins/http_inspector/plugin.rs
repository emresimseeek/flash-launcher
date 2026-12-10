//! `Scope::HttpInspector` plugin implementation.

use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::parser::{InspectedRequest, inspect_input};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowPlace, Shortcut};
use crate::sync::lock;

const SUMMARY_ID: &str = "http:summary";
const ITEM_PREFIX: &str = "http:item:";
const GUIDE_ID: &str = "http:guide";

const HTTP_ACTIONS: [RowAction; 3] = [
    RowAction::activate(Pick::Primary, ENTER, "Copy Clean URL", "Copy URL"),
    RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Copy Fetch Snippet",
        "Copy Fetch",
    ),
    RowAction::activate_unkeyed(Pick::Action3, "Copy Parsed Report", "Copy Report"),
];

/// Built-in plugin exposing Pack-30 Offline HTTP/cURL & Query-String Inspector.
pub struct HttpInspectorPlugin {
    enabled: bool,
    last_request: Arc<Mutex<Option<InspectedRequest>>>,
}

impl HttpInspectorPlugin {
    /// Creates the plugin gated by `enabled`.
    #[must_use]
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            last_request: Arc::new(Mutex::new(None)),
        }
    }
}

impl Plugin for HttpInspectorPlugin {
    fn id(&self) -> u16 {
        PluginId::HTTP_INSPECTOR
    }

    fn name(&self) -> &'static str {
        "http_inspector"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::HttpInspector
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::HttpInspector
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if stable_id == SUMMARY_ID || stable_id.starts_with(ITEM_PREFIX) {
            for action in &HTTP_ACTIONS {
                out.push(action.clone());
            }
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(HttpInspectorView {
            last_request: Arc::clone(&self.last_request),
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::InvalidArgument {
                what: "http_inspector",
            });
        }
        if stable_id == GUIDE_ID {
            return Ok(Action::CopyText(
                "Paste a curl command or https:// URL to inspect offline (secrets redacted)"
                    .to_owned(),
            ));
        }
        let req = lock(&self.last_request).clone().ok_or(Error::NotFound {
            what: "http_request",
        })?;
        match pick {
            Pick::Primary => Ok(Action::CopyText(req.clean_url)),
            Pick::Alternate => Ok(Action::CopyText(req.format_fetch_snippet())),
            Pick::Action3 => Ok(Action::CopyText(req.format_report())),
            _ => Err(Error::InvalidArgument {
                what: "http_inspector_pick",
            }),
        }
    }
}

#[derive(Clone)]
struct PreparedHttpRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
}

struct HttpInspectorView {
    last_request: Arc<Mutex<Option<InspectedRequest>>>,
    cached: Mutex<Option<(String, Vec<PreparedHttpRow>)>>,
}

impl HttpInspectorView {
    fn rows_for_query(&self, raw: &str) -> Vec<PreparedHttpRow> {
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

    fn build_rows(&self, raw: &str) -> Vec<PreparedHttpRow> {
        if raw.trim().is_empty() {
            return vec![PreparedHttpRow {
                stable_id: GUIDE_ID.to_owned(),
                title: "Offline HTTP/cURL & Query-String Inspector".to_owned(),
                subtitle: "Paste a curl command or URL (0 network calls, auth/headers redacted)"
                    .to_owned(),
                accessory: "Offline".to_owned(),
            }];
        }

        let req = match inspect_input(raw) {
            Ok(parsed) => {
                *lock(&self.last_request) = Some(parsed.clone());
                parsed
            }
            Err(err) => {
                return vec![PreparedHttpRow {
                    stable_id: GUIDE_ID.to_owned(),
                    title: "Unable to parse HTTP/cURL input".to_owned(),
                    subtitle: err,
                    accessory: "Error".to_owned(),
                }];
            }
        };

        let mut rows = vec![PreparedHttpRow {
            stable_id: SUMMARY_ID.to_owned(),
            title: format!("{}  {}", req.method, req.clean_url),
            subtitle: format!(
                "{} params \u{00B7} {} headers \u{00B7} Enter to copy Clean URL",
                req.query_params.len(),
                req.headers.len(),
            ),
            accessory: req.method.clone(),
        }];

        let mut idx = 0usize;
        for param in &req.query_params {
            rows.push(PreparedHttpRow {
                stable_id: format!("{ITEM_PREFIX}q:{idx}"),
                title: format!("?{} = {}", param.name, param.value),
                subtitle: if param.redacted {
                    "Query parameter (redacted)".to_owned()
                } else {
                    "Query parameter".to_owned()
                },
                accessory: "Query".to_owned(),
            });
            idx += 1;
        }

        for header in &req.headers {
            rows.push(PreparedHttpRow {
                stable_id: format!("{ITEM_PREFIX}h:{idx}"),
                title: format!("{}: {}", header.name, header.value),
                subtitle: if header.redacted {
                    "Header (redacted)".to_owned()
                } else {
                    "Header".to_owned()
                },
                accessory: "Header".to_owned(),
            });
            idx += 1;
        }

        if let Some(body) = &req.body {
            let sub = if body.json_keys.is_empty() {
                "Payload size (raw body redacted)".to_owned()
            } else {
                format!("JSON keys: {}", body.json_keys.join(", "))
            };
            rows.push(PreparedHttpRow {
                stable_id: format!("{ITEM_PREFIX}body"),
                title: format!("Body: {} bytes", body.byte_len),
                subtitle: sub,
                accessory: "Body".to_owned(),
            });
        }
        rows
    }
}

impl PluginView for HttpInspectorView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let rows = self.rows_for_query(q.raw);
        let cap = out.capacity();
        for (idx, row) in rows.iter().take(cap).enumerate() {
            out.push(Hit {
                plugin: PluginId::HTTP_INSPECTOR,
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
        "net.http_inspector".clone_into(&mut scratch.icon_key);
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
