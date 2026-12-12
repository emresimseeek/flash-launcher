//! Root Search status row plugin for Flash Focus and live `[focus]`/`[dictation]` setting router.

use std::sync::Arc;

use flash_search::{FoldedQuery, Hit, NO_KEY, Query, Sink, Tier};

use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::dictation::DictationService;
use crate::error::Error;
use crate::plugin::{Plugin, PluginEvent, PluginView, Reply, Row, RowInput, RowScratch, Speed};
use crate::settings::{DICTATION_SCHEMA, FOCUS_SCHEMA, Schema};

use super::FocusService;
use super::state::FocusStatus;

/// Root Search plugin surfacing a live status row whenever a Focus session is running,
/// and routing live `[focus]` / `[dictation]` setting updates to both services.
pub struct FocusPlugin {
    service: Arc<FocusService>,
    dictation: Arc<DictationService>,
}

impl FocusPlugin {
    /// Creates a new Root Search status plugin backed by `service` and `dictation`.
    #[must_use]
    pub fn new(service: Arc<FocusService>, dictation: Arc<DictationService>) -> Self {
        Self { service, dictation }
    }
}

struct FocusView {
    active: Option<(String, String, FocusStatus)>,
}

impl PluginView for FocusView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let Some((title, _, _)) = &self.active else {
            return;
        };
        let folded = q.folded.text();
        if folded.is_empty()
            || "focus".starts_with(folded)
            || title.to_ascii_lowercase().contains(folded)
        {
            out.push(Hit {
                plugin: PluginId::FOCUS,
                slot: 0,
                key_index: NO_KEY,
                key: "",
                tier: Tier::Pinned,
                score: u16::MAX,
                title_len: 0,
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
        }
    }

    fn row<'a>(
        &'a self,
        _hit: &Hit<'_>,
        _input: &RowInput<'a>,
        _scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        let (title, subtitle, status) = self.active.as_ref()?;
        let accessory = match status {
            FocusStatus::Active => "Focus Active",
            FocusStatus::Paused => "Focus Paused",
            FocusStatus::Snoozed => "Focus Snoozed",
            FocusStatus::Idle => return None,
        };
        Some(Row {
            kind: RecordKind::Command,
            title: title.as_str(),
            subtitle: subtitle.as_str(),
            icon_key: "cmd:focus.toggle",
            accessory,
            stable_id: "focus.live_status",
            title_is_key: false,
            arg: "",
        })
    }
}

impl Plugin for FocusPlugin {
    fn id(&self) -> u16 {
        PluginId::FOCUS
    }

    fn name(&self) -> &'static str {
        "focus"
    }

    fn speed(&self) -> Speed {
        Speed::Fast
    }

    fn scope(&self) -> Scope {
        Scope::Root
    }

    fn runs_for(&self, scope: Scope, _folded: &FoldedQuery) -> bool {
        scope == Scope::Root && self.service.is_active()
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::new(FocusView {
            active: self.service.snapshot_for_root(),
        })
    }

    fn activate(&self, _stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        match pick {
            Pick::Primary => Ok(Action::FlashCommand("focus_pause".to_owned())),
            Pick::Alternate => Ok(Action::FlashCommand("focus_complete".to_owned())),
            _ => Err(Error::InvalidArgument { what: "pick" }),
        }
    }

    fn learns(&self) -> bool {
        false
    }

    fn settings(&self) -> Option<&'static Schema> {
        Some(&FOCUS_SCHEMA)
    }

    fn on_event(&self, event: &PluginEvent<'_>) -> Result<Reply, Error> {
        match event {
            PluginEvent::SettingsChanged { section, values }
                if *section == FOCUS_SCHEMA.section =>
            {
                self.service.update_defaults(values);
                Ok(Reply::None)
            }
            PluginEvent::SettingsChanged { section, values }
                if *section == DICTATION_SCHEMA.section =>
            {
                self.dictation.update_settings(values);
                Ok(Reply::None)
            }
            _ => Ok(Reply::None),
        }
    }
}
