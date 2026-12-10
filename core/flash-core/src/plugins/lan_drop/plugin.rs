//! Launcher plugin for One-Click LAN Drop + QR (`Scope::LanDrop`).

use std::sync::{Arc, Mutex};

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use super::server::{ActiveShareInfo, LanDropState};
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch, Speed};
use crate::row_actions::{
    ActionsOut, ENTER, PRIMARY_ENTER, ROW_ACTION_FLAG_DESTRUCTIVE, RowAction, RowPlace, Shortcut,
};
use crate::sync::lock;

const ACT_COPY_URL: &str = "act:copy_url";
const ACT_QR: &str = "act:qr";
const ACT_STOP: &str = "act:stop";
const START_PREFIX: &str = "start:";
const HINT_ID: &str = "lan:hint";

const ACTIVE_URL_ACTIONS: [RowAction; 3] = [
    RowAction::activate(Pick::Primary, ENTER, "Copy Share URL", "Copy URL"),
    RowAction::activate(Pick::Alternate, PRIMARY_ENTER, "Show QR Code", "Show QR"),
    RowAction::activate_unkeyed(Pick::Action3, "Stop Share", "Stop")
        .with_flags(ROW_ACTION_FLAG_DESTRUCTIVE),
];

const QR_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Show QR Code",
    "Show QR",
)];

const STOP_ACTIONS: [RowAction; 1] =
    [
        RowAction::activate(Pick::Primary, ENTER, "Stop LAN Drop Share", "Stop")
            .with_flags(ROW_ACTION_FLAG_DESTRUCTIVE),
    ];

const START_ACTIONS: [RowAction; 1] = [RowAction::activate(
    Pick::Primary,
    ENTER,
    "Start LAN Drop Share",
    "Start Share",
)];

/// Built-in plugin serving PIN-protected single-file LAN Drop shares.
pub struct LanDropPlugin {
    enabled: bool,
    qr_codes_enabled: bool,
    state: Arc<LanDropState>,
}

impl std::fmt::Debug for LanDropPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LanDropPlugin")
            .field("enabled", &self.enabled)
            .field("qr_codes_enabled", &self.qr_codes_enabled)
            .finish_non_exhaustive()
    }
}

impl LanDropPlugin {
    /// Creates the plugin backed by `state`.
    #[must_use]
    pub(crate) fn new(enabled: bool, qr_codes_enabled: bool, state: Arc<LanDropState>) -> Self {
        Self {
            enabled,
            qr_codes_enabled,
            state,
        }
    }
}

impl Plugin for LanDropPlugin {
    fn id(&self) -> u16 {
        PluginId::LAN_DROP
    }

    fn name(&self) -> &'static str {
        "lan_drop"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn learns(&self) -> bool {
        false
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::LanDrop
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        self.enabled && scope == Scope::LanDrop
    }

    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        let table: &[RowAction] = if stable_id == ACT_COPY_URL {
            &ACTIVE_URL_ACTIONS
        } else if stable_id == ACT_QR {
            &QR_ACTIONS
        } else if stable_id == ACT_STOP {
            &STOP_ACTIONS
        } else if stable_id.starts_with(START_PREFIX) {
            &START_ACTIONS
        } else {
            return;
        };
        for action in table {
            out.push(action.clone());
        }
    }

    fn shortcuts(&self, _out: &mut Vec<Shortcut>) {}

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(LanDropView {
            state: Arc::clone(&self.state),
            active: self.state.active_share(),
            cached: Mutex::new(None),
        })
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if !self.enabled {
            return Err(Error::NotFound { what: "lan_drop" });
        }
        if stable_id == HINT_ID {
            return Ok(Action::ShowMessage(
                "Type a file path to start a PIN-protected LAN Drop share".to_owned(),
            ));
        }
        if let Some(raw_path) = stable_id.strip_prefix(START_PREFIX) {
            if pick != Pick::Primary {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            let path = self.state.expand_path(raw_path);
            let info = self.state.start_share(&path)?;
            return Ok(Action::ShowMessage(format!(
                "Sharing {} at {} (PIN {})",
                info.file_name, info.url, info.pin
            )));
        }
        if stable_id == ACT_STOP {
            if pick != Pick::Primary {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            let stopped = self.state.stop_share();
            return Ok(Action::ShowMessage(if stopped {
                "Stopped LAN Drop share".to_owned()
            } else {
                "No active LAN Drop share".to_owned()
            }));
        }
        if stable_id == ACT_QR {
            if pick != Pick::Primary {
                return Err(Error::InvalidArgument { what: "pick" });
            }
            let Some(info) = self.state.active_share() else {
                return Err(Error::NotFound { what: "lan_drop" });
            };
            return Ok(if self.qr_codes_enabled {
                Action::ShowQrCode(info.url)
            } else {
                Action::CopyText(info.url)
            });
        }
        if stable_id == ACT_COPY_URL {
            let Some(info) = self.state.active_share() else {
                return Err(Error::NotFound { what: "lan_drop" });
            };
            return match pick {
                Pick::Primary => Ok(Action::CopyText(info.url)),
                Pick::Alternate => Ok(if self.qr_codes_enabled {
                    Action::ShowQrCode(info.url)
                } else {
                    Action::CopyText(info.url)
                }),
                Pick::Action3 => {
                    self.state.stop_share();
                    Ok(Action::ShowMessage("Stopped LAN Drop share".to_owned()))
                }
                _ => Err(Error::InvalidArgument { what: "pick" }),
            };
        }
        Err(Error::NotFound { what: "lan_drop" })
    }
}

#[derive(Clone)]
struct PreparedDropRow {
    stable_id: String,
    title: String,
    subtitle: String,
    accessory: String,
    tier: Tier,
    score: u16,
}

struct LanDropView {
    state: Arc<LanDropState>,
    active: Option<ActiveShareInfo>,
    cached: Mutex<Option<(String, Vec<PreparedDropRow>)>>,
}

impl LanDropView {
    fn evaluate(&self, raw: &str) -> Vec<PreparedDropRow> {
        let trimmed = raw.trim();
        let mut rows = Vec::with_capacity(4);

        if !trimmed.is_empty() {
            let candidate = self.state.expand_path(trimmed);
            if candidate.is_file() {
                let name = candidate
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file");
                rows.push(PreparedDropRow {
                    stable_id: format!("{START_PREFIX}{}", candidate.display()),
                    title: format!("Start LAN Drop: {name}"),
                    subtitle: candidate.to_string_lossy().into_owned(),
                    accessory: "PIN + QR".to_owned(),
                    tier: Tier::Exact,
                    score: u16::MAX,
                });
            }
        }

        if let Some(info) = &self.active {
            rows.push(PreparedDropRow {
                stable_id: ACT_COPY_URL.to_owned(),
                title: format!("LAN Drop Active: {} (PIN {})", info.file_name, info.pin),
                subtitle: info.url.clone(),
                accessory: format!("{} downloads", info.downloads),
                tier: Tier::Exact,
                score: u16::MAX - 1,
            });
            rows.push(PreparedDropRow {
                stable_id: ACT_QR.to_owned(),
                title: "Show LAN Drop QR Code".to_owned(),
                subtitle: info.url.clone(),
                accessory: "QR".to_owned(),
                tier: Tier::Prefix,
                score: u16::MAX - 2,
            });
            rows.push(PreparedDropRow {
                stable_id: ACT_STOP.to_owned(),
                title: "Stop LAN Drop Share".to_owned(),
                subtitle: "Close local HTTP listener immediately".to_owned(),
                accessory: "Stop".to_owned(),
                tier: Tier::Prefix,
                score: u16::MAX - 3,
            });
        } else if rows.is_empty() {
            rows.push(PreparedDropRow {
                stable_id: HINT_ID.to_owned(),
                title: "LAN Drop (Idle · 0 open sockets)".to_owned(),
                subtitle: "Type a file path to start a PIN-protected local download link"
                    .to_owned(),
                accessory: "Idle".to_owned(),
                tier: Tier::Exact,
                score: u16::MAX,
            });
        }

        rows
    }
}

impl PluginView for LanDropView {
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
                plugin: PluginId::LAN_DROP,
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
        "network.lan_drop".clone_into(&mut scratch.icon_key);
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
