//! Registry plugin `ExternalPageRows`: searches a plugin's top pushed list page in
//! `Scope::PluginPage`. Item keys are `pluginpage:<plugin>\0<page_no>\0<row_id>`.

use std::fmt::Write as _;
use std::sync::Arc;

use flash_plugin_host::{ProcessHost, RichQuery};
use flash_plugin_protocol::commands::split_plugin_command;
use flash_plugin_protocol::row::Action as PluginAction;
use flash_search::{Hit, KeySet, NO_KEY, Query, Sink, Tier, search_keys};

use super::box_actions::resolve_row_action;
use super::pages::ActiveListPage;
use super::rows::{AskedBy, ROW_ID_SEPARATOR, order_score};
use super::scope::{push_row_actions_for, split_filter_cursor};
use super::service::ExternalPlugins;
use crate::abi::{Pick, PluginId, RecordKind, Scope};
use crate::action::Action;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView, Row, RowInput, RowScratch};
use crate::row_actions::{ActionsOut, RowPlace};

/// Item-key prefix for rows of a pushed list page.
pub const PAGE_ROWS_NAME: &str = "pluginpage";

struct PageRowsView {
    page: Option<Arc<ActiveListPage>>,
    keys: Option<KeySet>,
    host: Option<Arc<dyn ProcessHost>>,
    query_no: u64,
    filter: Option<String>,
    cursor: Option<String>,
    // From the core's own page state, never the request, so the host widens the text only where
    // the plugin asked for it.
    multiline: bool,
}

impl PageRowsView {
    fn from_page(
        page: Option<Arc<ActiveListPage>>,
        host: Option<Arc<dyn ProcessHost>>,
        query_no: u64,
        filter: Option<String>,
        cursor: Option<String>,
    ) -> Self {
        let keys = page.as_ref().filter(|p| p.filter && !p.dynamic).map(|p| {
            let mut builder = KeySet::builder();
            for row in &p.rows {
                let extra: [&str; 1] = [row.subtitle.as_deref().unwrap_or("")];
                if extra[0].is_empty() {
                    builder.push_item(&row.title, &[]);
                } else {
                    builder.push_item(&row.title, &extra);
                }
            }
            builder.build()
        });
        let multiline = page.as_ref().is_some_and(|p| p.dynamic && p.multiline);
        Self {
            page,
            keys,
            host,
            query_no,
            filter,
            cursor,
            multiline,
        }
    }
}

impl PluginView for PageRowsView {
    fn search<'v>(&'v self, q: &mut Query<'_>, out: &mut Sink<'v>) {
        let Some(page) = &self.page else {
            return;
        };
        if page.dynamic
            && let Some(host) = &self.host
        {
            host.want_rich(
                &page.plugin,
                self.query_no,
                q.raw,
                RichQuery {
                    command: None,
                    args: Vec::new(),
                    filter: self.filter.as_deref(),
                    cursor: self.cursor.as_deref(),
                    view: Some(&page.id),
                    multiline: self.multiline,
                },
            );
        }
        if out.cancelled() {
            return;
        }
        if page.filter
            && !page.dynamic
            && !q.folded.is_empty()
            && let Some(keys) = &self.keys
        {
            search_keys(keys, PluginId::EXTERNAL_PAGE_ROWS, q, out);
            return;
        }
        for (index, row) in page.rows.iter().enumerate() {
            if out.cancelled() {
                return;
            }
            out.push(Hit {
                tier: Tier::Exact,
                score: order_score(index),
                title_len: 0,
                key: &row.title,
                plugin: PluginId::EXTERNAL_PAGE_ROWS,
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
        let page = self.page.as_ref()?;
        let row = page.rows.get(hit.slot as usize)?;
        scratch.clear();
        let _ = write!(
            scratch.stable_id,
            "{}{ROW_ID_SEPARATOR}{}{ROW_ID_SEPARATOR}{}",
            page.plugin, page.page_no, row.id
        );
        let _ = write!(scratch.arg, "{}", page.page_no);
        let RowScratch { stable_id, arg, .. } = scratch;
        Some(Row {
            kind: RecordKind::PluginItem,
            title: &row.title,
            subtitle: row.subtitle.as_deref().unwrap_or(""),
            icon_key: &page.plugin,
            accessory: row.accessory.as_deref().unwrap_or(""),
            stable_id,
            title_is_key: hit.key_index == 0,
            arg,
        })
    }
}

/// Registry plugin serving `Scope::PluginPage`.
pub struct ExternalPageRows {
    service: Arc<ExternalPlugins>,
    empty: Arc<PageRowsView>,
}

impl ExternalPageRows {
    /// Creates the page rows plugin backed by `service`.
    #[must_use]
    pub fn new(service: Arc<ExternalPlugins>) -> Self {
        Self {
            service,
            empty: Arc::new(PageRowsView {
                page: None,
                keys: None,
                host: None,
                query_no: 0,
                filter: None,
                cursor: None,
                multiline: false,
            }),
        }
    }

    fn parse_key(stable_id: &str) -> Option<(&str, u32, &str)> {
        let mut parts = stable_id.splitn(3, ROW_ID_SEPARATOR);
        let plugin = parts.next()?;
        let page_no: u32 = parts.next()?.parse().ok()?;
        let row_id = parts.next()?;
        Some((plugin, page_no, row_id))
    }
}

impl Plugin for ExternalPageRows {
    fn id(&self) -> u16 {
        PluginId::EXTERNAL_PAGE_ROWS
    }

    fn name(&self) -> &'static str {
        PAGE_ROWS_NAME
    }

    fn scope(&self) -> Scope {
        Scope::PluginPage
    }

    fn learns(&self) -> bool {
        false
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
        if scope != Scope::PluginPage || plugin.is_empty() {
            return self.view();
        }
        let (plugin, _) = split_plugin_command(plugin);
        if let Some(slot) = self.service.slot(plugin) {
            slot.note_query(query_no, AskedBy::Page);
        }
        let (filter, cursor) = split_filter_cursor(tag);
        let mut view = PageRowsView::from_page(
            self.service.page_store().active_list_page(plugin),
            self.service.host(),
            query_no,
            filter,
            cursor,
        );
        view.multiline &= self.service.multiline_input_shown();
        Arc::new(view)
    }

    fn activate(&self, stable_id: &str, _arg: &str, pick: Pick) -> Result<Action, Error> {
        if pick == Pick::PlainText {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        let (plugin_id, page_no, row_id) =
            Self::parse_key(stable_id).ok_or(Error::NotFound { what: "page row" })?;
        let (plugin_id, _) = split_plugin_command(plugin_id);
        let page = self
            .service
            .page_store()
            .active_list_page(plugin_id)
            .filter(|p| p.page_no == page_no)
            .ok_or(Error::NotFound { what: "page" })?;
        let row = page
            .rows
            .iter()
            .find(|r| r.id == row_id)
            .ok_or(Error::NotFound { what: "page row" })?;
        let action = row
            .actions
            .get(pick as usize)
            .ok_or(Error::NotFound { what: "action" })?;
        if let PluginAction::Run { id, data, .. } = action {
            if let Some(host) = self.service.host() {
                host.run_in_view(plugin_id, Some(&page.id), row_id, id, data.clone());
            }
            return Ok(Action::Pending);
        }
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
        if matches!(action, PluginAction::SaveFile { .. }) && !self.service.views_enabled() {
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

    fn row_actions_at(&self, stable_id: &str, _arg: &str, _place: RowPlace, out: &mut ActionsOut) {
        let Some((plugin_id, page_no, row_id)) = Self::parse_key(stable_id) else {
            return;
        };
        let (plugin_id, _) = split_plugin_command(plugin_id);
        let Some(page) = self
            .service
            .page_store()
            .active_list_page(plugin_id)
            .filter(|p| p.page_no == page_no)
        else {
            return;
        };
        if let Some(row) = page.rows.iter().find(|r| r.id == row_id) {
            push_row_actions_for(row, self.service.rich_ui_enabled(), out);
        }
    }
}
