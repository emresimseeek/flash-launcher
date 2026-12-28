//! A plugin's own scope: every keystroke asks the plugin for rows and shows the newest snapshot
//! at once, so the search never waits. Rows keep the plugin's order, carry no highlights and
//! teach nothing. A row's stable id is `<plugin id>#<row id>`, the same in every snapshot, and its
//! argument names the snapshot the block was built from.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::sync::Arc;

use flash_plugin_host::{ProcessHost, RichQuery};
use flash_plugin_protocol::commands::split_plugin_command;
use flash_plugin_protocol::row::{Action as PluginAction, CheckedRow};
use flash_search::{Hit, NO_KEY, Query, Sink, Tier};

use super::box_actions::resolve_row_action;
use super::installed::PluginEntry;
use super::rows::{AskedBy, ROW_ID_SEPARATOR, RowsSlot, Snapshot, order_score, split_stable_id};
use super::service::ExternalPlugins;
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::row_actions::{
    ActionsOut, ENTER, PRIMARY_ENTER, ROW_ACTION_FLAG_DESTRUCTIVE, ROW_ACTION_FLAG_TERTIARY,
    RowAction, RowActionExtra, RowActionKind, RowPlace, Shortcut, parse_plugin_shortcut,
};

/// Decodes an optional `"<filter>\0<cursor>"` pair carried in `tag` for plugin scopes.
pub(super) fn split_filter_cursor(tag: &str) -> (Option<String>, Option<String>) {
    if tag.is_empty() {
        return (None, None);
    }
    let (f, c) = tag.split_once('\0').unwrap_or((tag, ""));
    (
        (!f.is_empty()).then(|| f.to_owned()),
        (!c.is_empty()).then(|| c.to_owned()),
    )
}

/// The item-key prefix of plugin rows: `pluginrows:<plugin id>#<row id>`.
pub const ROWS_NAME: &str = "pluginrows";
const SETUP_ROW_ID: &str = "__setup__";
const SETUP_ARG: &str = "setup";
const CHANGED_ROW_ID: &str = "__changed__";
const CHANGED_ARG: &str = "changed";

struct ActionPromptRow {
    plugin_id: String,
    row_id: &'static str,
    arg: &'static str,
    title: String,
    subtitle: String,
}

/// One query's view of one plugin's scope.
struct ScopeView {
    slot: Option<Arc<RowsSlot>>,
    snapshot: Arc<Snapshot>,
    host: Option<Arc<dyn ProcessHost>>,
    query_no: u64,
    command: Option<String>,
    args: Vec<String>,
    filter: Option<String>,
    cursor: Option<String>,
    sends_query: bool,
    shows_rows: bool,
    setup_row: Option<ActionPromptRow>,
    // From the core's own reply state, never the request, so the host widens the text only where
    // the plugin asked for it.
    multiline: bool,
}

impl PluginView for ScopeView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        if let Some(prompt) = &self.setup_row {
            out.push(Hit {
                tier: Tier::Exact,
                score: order_score(0),
                title_len: 0,
                key: &prompt.title,
                plugin: PluginId::EXTERNAL_ROWS,
                slot: 0,
                key_index: NO_KEY,
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
            return;
        }
        if let (Some(slot), Some(host), true) = (&self.slot, &self.host, self.sends_query) {
            host.want_rich(
                &slot.id,
                self.query_no,
                q.raw,
                RichQuery {
                    command: self.command.as_deref(),
                    args: self.args.clone(),
                    filter: self.filter.as_deref(),
                    cursor: self.cursor.as_deref(),
                    view: None,
                    multiline: self.multiline,
                },
            );
        }
        if !self.shows_rows || out.cancelled() {
            return;
        }
        for (index, row) in self.snapshot.rows.rows.rows.iter().enumerate() {
            out.push(Hit {
                tier: Tier::Exact,
                score: order_score(index),
                title_len: 0,
                key: &row.title,
                plugin: PluginId::EXTERNAL_ROWS,
                slot: u32::try_from(index).unwrap_or(u32::MAX),
                key_index: NO_KEY,
                pick: f64::NEG_INFINITY,
                frecency: f64::NEG_INFINITY,
                exactness: 0,
            });
        }
    }

    fn row<'a>(
        &'a self,
        hit: &Hit<'_>,
        _input: &RowInput<'a>,
        scratch: &'a mut RowScratch,
    ) -> Option<Row<'a>> {
        if let Some(prompt) = &self.setup_row {
            scratch.clear();
            scratch.stable_id.push_str(&prompt.plugin_id);
            scratch.stable_id.push(ROW_ID_SEPARATOR);
            scratch.stable_id.push_str(prompt.row_id);
            scratch.arg.push_str(prompt.arg);
            let RowScratch { stable_id, arg, .. } = scratch;
            return Some(Row {
                kind: RecordKind::Plugin,
                title: &prompt.title,
                subtitle: &prompt.subtitle,
                icon_key: &prompt.plugin_id,
                accessory: "",
                stable_id,
                title_is_key: false,
                arg,
            });
        }
        let slot = self.slot.as_ref()?;
        let row = self.snapshot.rows.rows.rows.get(hit.slot as usize)?;
        scratch.clear();
        scratch.stable_id.push_str(&slot.id);
        scratch.stable_id.push(ROW_ID_SEPARATOR);
        scratch.stable_id.push_str(&row.id);
        let _ = write!(scratch.arg, "{}", self.snapshot.number);
        let RowScratch { stable_id, arg, .. } = scratch;
        Some(Row {
            kind: RecordKind::PluginItem,
            title: &row.title,
            subtitle: row.subtitle.as_deref().unwrap_or(""),
            icon_key: &slot.id,
            accessory: row.accessory.as_deref().unwrap_or(""),
            stable_id,
            title_is_key: false,
            arg,
        })
    }
}

/// The rows plugin: answers only in a plugin scope.
pub struct ExternalRows {
    service: Arc<ExternalPlugins>,
    empty: Arc<ScopeView>,
}

impl ExternalRows {
    /// The rows of `service`'s plugins.
    #[must_use]
    pub fn new(service: Arc<ExternalPlugins>) -> ExternalRows {
        ExternalRows {
            service,
            empty: Arc::new(ScopeView {
                slot: None,
                snapshot: Arc::default(),
                host: None,
                query_no: 0,
                command: None,
                args: Vec::new(),
                filter: None,
                cursor: None,
                sends_query: false,
                shows_rows: false,
                setup_row: None,
                multiline: false,
            }),
        }
    }

    /// The snapshot and row an activation or an action list names.
    fn resolve(&self, stable_id: &str, arg: &str) -> Result<(Arc<Snapshot>, String), Error> {
        let not_found = Error::NotFound { what: "plugin row" };
        let (plugin, row_id) =
            split_stable_id(stable_id).ok_or(Error::NotFound { what: "plugin row" })?;
        let (plugin, _) = split_plugin_command(plugin);
        let number: u64 = arg
            .parse()
            .map_err(|_| Error::NotFound { what: "plugin row" })?;
        let view = self.service.view();
        let snapshot = view
            .by_id(plugin)
            .and_then(|e| e.rows.as_ref())
            .and_then(|slot| slot.snapshot(number))
            .ok_or(not_found)?;
        snapshot
            .row(row_id)
            .ok_or(Error::NotFound { what: "plugin row" })?;
        Ok((snapshot, row_id.to_owned()))
    }
}

impl Plugin for ExternalRows {
    fn id(&self) -> u16 {
        PluginId::EXTERNAL_ROWS
    }

    fn name(&self) -> &'static str {
        ROWS_NAME
    }

    fn scope(&self) -> Scope {
        Scope::Plugin
    }

    fn view(&self) -> Arc<dyn PluginView> {
        Arc::clone(&self.empty) as Arc<dyn PluginView>
    }

    fn view_in(
        &self,
        scope: Scope,
        plugin: &str,
        _clip_kinds: u32,
        tag: &str,
        query_no: u64,
    ) -> Arc<dyn PluginView> {
        let (plugin_id, command_id) = split_plugin_command(plugin);
        let view = self.service.view();
        let Some(entry) = view.by_id(plugin_id).filter(|_| scope == Scope::Plugin) else {
            return self.view();
        };
        self.service.set_active_command(plugin_id, command_id);
        if let Some(slot) = &entry.rows {
            slot.note_query(query_no, AskedBy::Scope(command_id.map(Into::into)));
        }
        let args = if command_id.is_some() {
            self.service.pending_command_args().get(plugin)
        } else {
            Vec::new()
        };
        let (filter, cursor) = split_filter_cursor(tag);
        let mut view = scope_view(
            entry,
            self.service.host(),
            query_no,
            command_id.map(ToOwned::to_owned),
            args,
            filter,
            cursor,
        );
        view.multiline =
            self.service.multiline_input_shown() && view.snapshot.multiline_for(command_id);
        Arc::new(view)
    }

    fn scope_left(&self, scope: Scope) {
        if scope == Scope::Plugin {
            self.service.pending_command_args().clear_all();
        }
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if pick == Pick::PlainText {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        if let Some((plugin_id, row_id)) = split_stable_id(stable_id)
            && ((arg == SETUP_ARG && row_id == SETUP_ROW_ID)
                || (arg == CHANGED_ARG && row_id == CHANGED_ROW_ID))
        {
            return Ok(Action::OpenPluginSettings(plugin_id.to_owned()));
        }
        let (snapshot, row_id) = self.resolve(stable_id, arg)?;
        let row = snapshot
            .row(&row_id)
            .ok_or(Error::NotFound { what: "plugin row" })?;
        let action = row
            .actions
            .get(pick as usize)
            .ok_or(Error::NotFound { what: "action" })?;
        if let PluginAction::Run { id, data, .. } = action {
            if let (Some((plugin, _)), Some(host)) =
                (split_stable_id(stable_id), self.service.host())
            {
                let cmd = self.service.active_command_for(plugin);
                host.run_in_command(plugin, cmd.as_deref(), None, &row_id, id, data.clone());
            }
            return Ok(Action::Pending);
        }
        let (plugin_id, _) =
            split_stable_id(stable_id).ok_or(Error::NotFound { what: "plugin row" })?;
        let is_box = self
            .service
            .view()
            .by_id(plugin_id)
            .is_some_and(|e| e.is_box);
        if let PluginAction::Push { view, .. } = action {
            if !self.service.views_enabled() {
                return Ok(Action::None);
            }
            self.service
                .push_inline_page(plugin_id, (**view).clone(), &row.title, is_box);
            return Ok(Action::Pending);
        }
        if let PluginAction::SaveFile { .. } = action
            && !self.service.views_enabled()
        {
            return Ok(Action::None);
        }
        let data_dir = self.service.data_dir();
        resolve_row_action(
            action,
            is_box,
            plugin_id,
            data_dir.as_deref(),
            self.service.web_panel_enabled(),
        )
    }

    fn learns(&self) -> bool {
        false
    }

    fn row_actions_at(&self, stable_id: &str, arg: &str, _place: RowPlace, out: &mut ActionsOut) {
        if arg == SETUP_ARG {
            out.push(RowAction::activate(
                Pick::Primary,
                ENTER,
                "Set Up Plugin",
                "Set Up Plugin",
            ));
            return;
        }
        if arg == CHANGED_ARG {
            out.push(RowAction::activate(
                Pick::Primary,
                ENTER,
                "Review Changes",
                "Review Changes",
            ));
            return;
        }
        let Ok((snapshot, row_id)) = self.resolve(stable_id, arg) else {
            return;
        };
        if let Some(row) = snapshot.row(&row_id) {
            push_row_actions_for(row, self.service.rich_ui_enabled(), out);
            // ConfigurePlugin is omitted on Linux until external plugins exist on Linux.
            #[cfg(not(target_os = "linux"))]
            out.push(RowAction {
                kind: RowActionKind::ConfigurePlugin,
                pick: Pick::Primary,
                shortcut: None,
                flags: 0,
                title: Cow::Borrowed("Configure Plugin"),
                footer: Cow::Borrowed(""),
                title_with_app: "",
                footer_with_app: "",
                extra: None,
            });
        }
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        out.extend([ENTER, PRIMARY_ENTER]);
    }
}

fn scope_view(
    entry: &PluginEntry,
    host: Option<Arc<dyn ProcessHost>>,
    query_no: u64,
    command: Option<String>,
    args: Vec<String>,
    filter: Option<String>,
    cursor: Option<String>,
) -> ScopeView {
    if entry.state == crate::abi::PluginState::NeedsSetup {
        let title = format!("Set Up {}\u{2026}", entry.name);
        let subtitle = if entry.missing_setting_title.is_empty() {
            "Setup is required".to_owned()
        } else {
            format!("{} is required", entry.missing_setting_title)
        };
        return ScopeView {
            slot: None,
            snapshot: Arc::default(),
            host: None,
            query_no,
            command: None,
            args: Vec::new(),
            filter: None,
            cursor: None,
            sends_query: false,
            shows_rows: false,
            setup_row: Some(ActionPromptRow {
                plugin_id: entry.id.clone(),
                row_id: SETUP_ROW_ID,
                arg: SETUP_ARG,
                title,
                subtitle,
            }),
            multiline: false,
        };
    }
    if entry.state == crate::abi::PluginState::Changed {
        let title = format!("Review Changes for {}\u{2026}", entry.name);
        let subtitle = "Changed since it was installed — press Enter to review".to_owned();
        return ScopeView {
            slot: None,
            snapshot: Arc::default(),
            host: None,
            query_no,
            command: None,
            args: Vec::new(),
            filter: None,
            cursor: None,
            sends_query: false,
            shows_rows: false,
            setup_row: Some(ActionPromptRow {
                plugin_id: entry.id.clone(),
                row_id: CHANGED_ROW_ID,
                arg: CHANGED_ARG,
                title,
                subtitle,
            }),
            multiline: false,
        };
    }
    let shows_rows = entry.state == crate::abi::PluginState::Ready;
    let snapshot = match (&entry.rows, shows_rows) {
        (Some(slot), true) => slot.pin_for(query_no),
        _ => Arc::default(),
    };
    ScopeView {
        slot: entry.rows.clone(),
        snapshot,
        host,
        query_no,
        command,
        args,
        filter,
        cursor,
        sends_query: entry.takes_queries(),
        shows_rows,
        setup_row: None,
        multiline: false,
    }
}

/// One entry per action: the pick is its index, Enter runs the first, the primary modifier with
/// Enter the second; the footer names those two.
#[cfg(test)]
pub(crate) fn push_row_actions(row: &CheckedRow, out: &mut ActionsOut) {
    push_row_actions_for(row, false, out);
}

/// Pushes row actions with optional M6 rich UI V3 metadata (`section`, `icon`, `shortcut`, `confirm`)
/// and support for up to `ACTIONS_PER_ROW` (20) actions when `rich_ui` is enabled.
pub(crate) fn push_row_actions_for(row: &CheckedRow, rich_ui: bool, out: &mut ActionsOut) {
    for (index, action) in row.actions.iter().enumerate() {
        let pick = if index < 8 {
            let Some(p) = u32::try_from(index).ok().and_then(Pick::from_u32) else {
                continue;
            };
            p
        } else if rich_ui {
            Pick::Primary
        } else {
            break;
        };
        let meta = action.meta();
        let shortcut = match index {
            0 => Some(ENTER),
            1 => Some(PRIMARY_ENTER),
            _ if rich_ui => meta.shortcut.as_deref().and_then(parse_plugin_shortcut),
            _ => None,
        };
        let title = action.title().to_owned();
        let footer = if index < 2 {
            Cow::Owned(title.clone())
        } else {
            Cow::Borrowed("")
        };
        let mut flags = if action.destructive() {
            ROW_ACTION_FLAG_DESTRUCTIVE
        } else {
            0
        };
        if index == 2 && !action.destructive() {
            flags |= ROW_ACTION_FLAG_TERTIARY;
        }
        let extra = if rich_ui && (index >= 8 || !meta.is_empty()) {
            Some(Box::new(RowActionExtra {
                action_index: u32::try_from(index).unwrap_or(u32::MAX),
                section: meta.section.clone().map_or(Cow::Borrowed(""), Cow::Owned),
                icon: meta.icon.clone().map_or(Cow::Borrowed(""), Cow::Owned),
                confirm_title: meta
                    .confirm
                    .as_ref()
                    .map_or(Cow::Borrowed(""), |c| Cow::Owned(c.title.clone())),
                confirm_message: meta
                    .confirm
                    .as_ref()
                    .and_then(|c| c.message.clone())
                    .map_or(Cow::Borrowed(""), Cow::Owned),
                confirm_primary: meta
                    .confirm
                    .as_ref()
                    .and_then(|c| c.primary.clone())
                    .map_or(Cow::Borrowed(""), Cow::Owned),
            }))
        } else {
            None
        };
        out.push(RowAction {
            kind: RowActionKind::Activate,
            pick,
            shortcut,
            flags,
            title: Cow::Owned(title),
            footer,
            title_with_app: "",
            footer_with_app: "",
            extra,
        });
    }
}
