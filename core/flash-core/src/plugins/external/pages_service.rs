//! Service-level methods on [`ExternalPlugins`] for layouts, images, pages, forms, `help.md`,
//! and the scenario test feed hook.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use flash_plugin_host::PluginRows;
use flash_plugin_protocol::commands::split_plugin_command;
use flash_plugin_protocol::decode::{action_result_for, query_result_for, submit_result_for};
use flash_plugin_protocol::row::{Action as PluginAction, FollowUp};
use serde_json::value::RawValue;

use super::box_actions::resolve_row_action;
use super::layout::{RichLayoutExtras, build_block_layout_rich};
use super::pages::{PageStore, compile_plugin_help};
use super::pages_rows::PAGE_ROWS_NAME;
use super::rows::{AskedBy, ROW_ID_SEPARATOR, split_stable_id};
use super::scope::ROWS_NAME;
use super::service::{ExternalPlugins, data_folder_name, data_root, state_root};
use crate::abi::PluginState;
use crate::abi_pages::{BlockLayoutInfo, ImageOpenResult, LayoutRecord, PageInfo};
use crate::action::Action;
use crate::error::Error;
use crate::lists::row_actions_block;
use crate::lists_pages::build_page_document_list;
use crate::notice::Notice;
use crate::results::AlignedBytes;

impl ExternalPlugins {
    /// Returns the shared [`PageStore`] (used by `ExternalPageRows`).
    #[must_use]
    pub fn page_store(&self) -> Arc<PageStore> {
        Arc::clone(&self.pages)
    }

    /// True when the core was created with `FLASH_CONFIG_FLAG_PLUGIN_VIEWS`.
    #[must_use]
    pub fn views_enabled(&self) -> bool {
        self.views_enabled.load(Ordering::Acquire)
    }

    /// True when the core was created with `FLASH_CONFIG_FLAG2_PLUGIN_RICH_UI`.
    #[must_use]
    pub fn rich_ui_enabled(&self) -> bool {
        self.rich_ui_enabled.load(Ordering::Acquire)
    }

    /// True when the core was created with `FLASH_CONFIG_FLAG2_PLUGIN_VISUALS`.
    #[must_use]
    pub fn visuals_enabled(&self) -> bool {
        self.visuals_enabled.load(Ordering::Acquire)
    }

    /// Returns whether the web panel opt-in flag is enabled.
    pub fn web_panel_enabled(&self) -> bool {
        self.web_panel_enabled.load(Ordering::Acquire)
    }

    /// Compiles and pushes an inline `push` action's page onto `plugin`'s stack, posting
    /// `SHOW_PAGE` when views are enabled.
    pub(super) fn push_inline_page(
        &self,
        plugin: &str,
        page: flash_plugin_protocol::pages::Page,
        fallback_title: &str,
        is_box: bool,
    ) {
        if !self.views_enabled() {
            return;
        }
        let Some(wired) = self.wired.get() else {
            return;
        };
        let compiled = self.pages.compile(page, fallback_title, is_box, true);
        if let Some(pno) = self.pages.push(plugin, compiled) {
            wired.search.post(Notice::PluginAction {
                plugin: plugin.to_owned(),
                action: Action::ShowPage(format!("{plugin}\n{pno}")),
                origin: crate::abi::PLUGIN_ACTION_ORIGIN_SCOPE,
            });
        }
    }

    /// Computes layout metadata and optional layout records for a plugin's latest snapshot or
    /// active list page.
    pub fn block_layout_for_plugin(
        &self,
        plugin: &str,
        query_no: u64,
        is_page_scope: bool,
        now_ms: i64,
        tz: Option<&jiff::tz::TimeZone>,
        hour_12: bool,
    ) -> (BlockLayoutInfo, Vec<LayoutRecord>) {
        if !self.views_enabled() {
            return (BlockLayoutInfo::default(), Vec::new());
        }
        let (plugin, _) = split_plugin_command(plugin);
        let rich_ui = self.rich_ui_enabled();
        let visuals = self.visuals_enabled();
        if is_page_scope {
            let Some(page) = self.pages.active_list_page(plugin) else {
                return (BlockLayoutInfo::default(), Vec::new());
            };
            return build_block_layout_rich(
                &page.layout,
                &page.rows,
                now_ms,
                tz,
                hour_12,
                RichLayoutExtras {
                    filter: page.filter_options.as_ref(),
                    empty_view: page.empty_view.as_ref(),
                    pagination: page.pagination.as_ref(),
                    hero: page.hero.as_deref(),
                    window: page.window,
                    filters: &page.filters,
                    backdrop: page.backdrop,
                    progress: page.progress.as_ref(),
                    multiline: page.multiline,
                    dynamic_page: page.dynamic,
                    rich_ui_enabled: rich_ui,
                    visuals_enabled: visuals,
                },
            );
        }
        let view = self.view();
        let Some(entry) = view.by_id(plugin) else {
            return (BlockLayoutInfo::default(), Vec::new());
        };
        let Some(slot) = &entry.rows else {
            return (BlockLayoutInfo::default(), Vec::new());
        };
        let snap = slot.snapshot_for_query(query_no);
        build_block_layout_rich(
            &snap.rows.rows.layout,
            &snap.rows.rows.rows,
            now_ms,
            tz,
            hour_12,
            RichLayoutExtras {
                filter: snap.rows.rows.filter.as_ref(),
                empty_view: snap.rows.rows.empty_view.as_ref(),
                pagination: snap.rows.rows.pagination.as_ref(),
                hero: snap.rows.rows.hero.as_deref(),
                window: snap.rows.rows.window,
                filters: &snap.rows.rows.filters,
                backdrop: snap.rows.rows.backdrop,
                progress: snap.rows.rows.progress.as_ref(),
                multiline: snap.rows.rows.multiline,
                dynamic_page: false,
                rich_ui_enabled: rich_ui,
                visuals_enabled: visuals,
            },
        )
    }

    /// True when `plugin`'s scope (its top pushed page with `is_page_scope`) shows a reply that
    /// asked for multiline input; only then may its query carry more than `MAX_QUERY_BYTES`.
    ///
    /// The answer comes from the reply the core already holds, never from the app. A plugin scope
    /// counts only when that reply answered the same command (`id#command`), so another command
    /// of the plugin, or a scope entered before any reply, stays at `MAX_QUERY_BYTES`; a scope
    /// entered again keeps its newest reply and with it the larger cap. The plugin must be
    /// installed and on, and it follows the layout flag's gates so the cap widens only when the
    /// app was told to show a multiline editor. A page counts only when it is dynamic: a static
    /// page never hands the text to the plugin, it filters its own rows.
    #[must_use]
    pub fn asks_multiline(&self, plugin: &str, is_page_scope: bool) -> bool {
        if !self.multiline_input_shown() {
            return false;
        }
        let (plugin, command) = split_plugin_command(plugin);
        let view = self.view();
        let Some(entry) = view.by_id(plugin).filter(|e| e.state == PluginState::Ready) else {
            return false;
        };
        if is_page_scope {
            return self
                .pages
                .active_list_page(plugin)
                .is_some_and(|page| page.dynamic && page.multiline);
        }
        entry
            .rows
            .as_ref()
            .is_some_and(|slot| slot.snapshot_for_query(0).multiline_for(command))
    }

    /// Records, as the search is queued, which of `plugin`'s views (`id#command`, or its top page
    /// with `is_page_scope`) query `query_no` asks. The search thread notes it again before it
    /// sends the query; this earlier note covers a reply that arrives first, as one fed through the
    /// test feed, which answers the newest query.
    pub fn note_scope_query(&self, plugin: &str, query_no: u64, is_page_scope: bool) {
        let (plugin, command) = split_plugin_command(plugin);
        if let Some(slot) = self.slot(plugin) {
            let asked = if is_page_scope {
                AskedBy::Page
            } else {
                AskedBy::Scope(command.map(Into::into))
            };
            slot.note_query(query_no, asked);
        }
    }

    /// True when the app shows a multiline editor for a reply that asks for one: the same gates as
    /// the layout flag that tells it to.
    #[must_use]
    pub(super) fn multiline_input_shown(&self) -> bool {
        self.views_enabled() && self.visuals_enabled()
    }

    /// Opens and verifies an image reference for `plugin`.
    pub fn image_open(&self, plugin: &str, image_ref: &str) -> Result<ImageOpenResult, Error> {
        let (plugin, _) = split_plugin_command(plugin);
        let view = self.view();
        let entry = view
            .by_id(plugin)
            .ok_or(Error::NotFound { what: "plugin" })?;
        let wired = self.wired.get().ok_or(Error::ShuttingDown)?;
        let data_dir = data_root(&wired.data_dir).join(data_folder_name(plugin));
        let state_dir = state_root(&wired.data_dir).join(data_folder_name(plugin));
        let declared_hosts = wired.capabilities.declared_hosts(plugin);
        self.images.open(
            plugin,
            &data_dir,
            &state_dir,
            entry.is_box,
            &declared_hosts,
            image_ref,
            wired.capabilities.fetch(),
            Arc::clone(&wired.search),
        )
    }

    /// Reads `(PageInfo, list_block_bytes)` for `(plugin, page_no)`.
    pub fn page_get(&self, plugin: &str, page_no: u32) -> Result<(PageInfo, AlignedBytes), Error> {
        if !self.views_enabled() {
            return Err(Error::NotFound { what: "page" });
        }
        let (plugin, _) = split_plugin_command(plugin);
        self.pages.page_get(plugin, page_no)
    }

    /// Lists page-level actions for `(plugin, page_no)` as a `ROW_ACTIONS` list block.
    pub fn page_actions(&self, plugin: &str, page_no: u32) -> Result<AlignedBytes, Error> {
        if !self.views_enabled() {
            return Err(Error::NotFound { what: "page" });
        }
        let (plugin, _) = split_plugin_command(plugin);
        let actions = self.pages.page_actions(plugin, page_no)?;
        row_actions_block(&actions)
    }

    /// Activates page action `pick` on `(plugin, page_no)`.
    pub fn page_activate(&self, plugin: &str, page_no: u32, pick: u32) -> Result<Action, Error> {
        if !self.views_enabled() {
            return Err(Error::NotFound { what: "page" });
        }
        let (plugin, _) = split_plugin_command(plugin);
        let (view_id, fallback_title, action) =
            match self.pages.lookup_page_action(plugin, page_no, pick)? {
                super::pages::PageActionLookup::FormSubmit { defaults } => {
                    self.form_submit(plugin, page_no, &defaults)?;
                    return Ok(Action::Pending);
                }
                super::pages::PageActionLookup::Plugin {
                    view_id,
                    fallback_title,
                    action,
                } => (view_id, fallback_title, *action),
            };
        let is_box = self.view().by_id(plugin).is_some_and(|e| e.is_box);
        let wired = self.wired.get().ok_or(Error::ShuttingDown)?;
        match action {
            PluginAction::Push { view, .. } => {
                let compiled = self.pages.compile(*view, &fallback_title, is_box, true);
                if let Some(new_no) = self.pages.push(plugin, compiled) {
                    wired.search.post(Notice::PluginAction {
                        plugin: plugin.to_owned(),
                        action: Action::ShowPage(format!("{plugin}\n{new_no}")),
                        origin: crate::abi::PLUGIN_ACTION_ORIGIN_SCOPE,
                    });
                }
                Ok(Action::Pending)
            }
            PluginAction::Run { id, data, .. } => {
                wired
                    .host
                    .run_in_view(plugin, Some(&view_id), "", &id, data);
                Ok(Action::Pending)
            }
            other => resolve_row_action(
                &other,
                is_box,
                plugin,
                Some(&wired.data_dir),
                self.web_panel_enabled(),
            ),
        }
    }

    /// Closes `page_no` and every page above it (0 closes all), returning the new top page number.
    pub fn page_close(&self, plugin: &str, page_no: u32) -> u32 {
        let (plugin, _) = split_plugin_command(plugin);
        let top = self.pages.close(plugin, page_no);
        if top == 0 {
            self.images.clear_plugin(plugin);
            if let Some(wired) = self.wired.get() {
                wired.capabilities.clear_attachments(plugin);
            }
        }
        top
    }

    /// Pushes a detail page showing a `fullOutput` script command's captured stdout.
    pub(super) fn push_script_output_page(
        &self,
        plugin: &str,
        file: &str,
        title: &str,
        outcome: &flash_plugin_host::ScriptOutcome,
    ) {
        let body = match outcome {
            flash_plugin_host::ScriptOutcome::Exited { code: 0, last_line } => {
                format!("```text\n{last_line}\n```")
            }
            flash_plugin_host::ScriptOutcome::Exited { code, last_line } => {
                format!("Exited with status {code}.\n\n```text\n{last_line}\n```")
            }
            flash_plugin_host::ScriptOutcome::TimedOut => "The script timed out.".to_owned(),
            flash_plugin_host::ScriptOutcome::Changed => {
                "The script folder changed; approve it again to run.".to_owned()
            }
            flash_plugin_host::ScriptOutcome::NotStarted(_) => {
                "The script could not be started.".to_owned()
            }
            flash_plugin_host::ScriptOutcome::Busy => "Too many scripts are running.".to_owned(),
        };
        let page = flash_plugin_protocol::pages::Page::Detail {
            id: format!("script:{file}"),
            title: Some(title.to_owned()),
            actions: flash_plugin_protocol::row::Lenient::default(),
            markdown: body,
            metadata: Vec::new(),
            window: None,
        };
        self.push_inline_page(plugin, page, title, false);
    }

    /// Compiles `<plugin folder>/help.md` into a `PAGE_DOCUMENT` list block.
    pub fn plugin_help(&self, plugin: &str) -> Result<AlignedBytes, Error> {
        let (plugin, _) = split_plugin_command(plugin);
        let view = self.view();
        let entry = view
            .by_id(plugin)
            .ok_or(Error::NotFound { what: "plugin" })?;
        compile_plugin_help(std::path::Path::new(&entry.folder))
    }

    /// Reads the `PAGE_STATE` list block for `(plugin, page_no)`.
    pub fn page_state(&self, plugin: &str, page_no: u32) -> Result<AlignedBytes, Error> {
        if !self.views_enabled() {
            return Err(Error::NotFound { what: "page" });
        }
        let (plugin, _) = split_plugin_command(plugin);
        self.pages.page_state(plugin, page_no)
    }

    /// Validates and submits a form page's values.
    pub fn form_submit(
        &self,
        plugin: &str,
        page_no: u32,
        values: &BTreeMap<String, String>,
    ) -> Result<(), Error> {
        if !self.views_enabled() {
            return Err(Error::NotFound { what: "page" });
        }
        let (plugin, _) = split_plugin_command(plugin);
        let wired = self.wired.get().ok_or(Error::ShuttingDown)?;
        if let Some((view_id, mut validated)) =
            self.pages.prepare_form_submit(plugin, page_no, values)?
        {
            match open_form_attachments(&validated.attachment_paths) {
                Ok((refs_by_field, handles)) => {
                    for (field_id, refs) in refs_by_field {
                        validated.values.insert(field_id, refs);
                    }
                    if !handles.is_empty() {
                        wired.capabilities.register_attachments(plugin, handles);
                    }
                    wired.search.post(Notice::PageState {
                        plugin: plugin.to_owned(),
                        page_no,
                    });
                    wired.host.submit(plugin, &view_id, validated.values);
                }
                Err((field_id, msg)) => {
                    let mut errs = BTreeMap::new();
                    errs.insert(field_id, msg);
                    let _ = self.pages.finish_submit_errors(plugin, &errs);
                    wired.search.post(Notice::PageState {
                        plugin: plugin.to_owned(),
                        page_no,
                    });
                }
            }
            Ok(())
        } else {
            wired.search.post(Notice::PageState {
                plugin: plugin.to_owned(),
                page_no,
            });
            Ok(())
        }
    }

    /// Requests live recipient suggestions for `(plugin, page_no, field_no, text)`.
    pub fn form_suggest(
        &self,
        plugin: &str,
        page_no: u32,
        field_no: u32,
        text: &str,
    ) -> Result<(), Error> {
        if !self.views_enabled() {
            return Err(Error::NotFound { what: "page" });
        }
        let (plugin, _) = split_plugin_command(plugin);
        let wired = self.wired.get().ok_or(Error::ShuttingDown)?;
        if let Some((view_id, field_id)) = self
            .pages
            .prepare_form_suggest(plugin, page_no, field_no, text)?
        {
            wired.host.suggest(plugin, &view_id, &field_id, text);
        } else {
            wired.search.post(Notice::PageState {
                plugin: plugin.to_owned(),
                page_no,
            });
        }
        Ok(())
    }

    /// Test hook: feeds a JSON reply line into `plugin` as if its process had answered it
    /// (`kind`: `"query"`, `"action"`, or `"submit"`).
    pub fn test_feed(&self, plugin: &str, kind: &str, json: &str) -> Result<(), Error> {
        let (plugin, _) = split_plugin_command(plugin);
        let view = self.view();
        let entry = view
            .by_id(plugin)
            .ok_or(Error::NotFound { what: "plugin" })?;
        let is_box = entry.is_box;
        let wired = self.wired.get().ok_or(Error::ShuttingDown)?;
        let raw: Box<RawValue> =
            serde_json::from_str(json).map_err(|_| Error::InvalidArgument {
                what: "invalid reply json",
            })?;
        match kind {
            "query" => {
                let rows = query_result_for(&raw, is_box).map_err(|_| Error::InvalidArgument {
                    what: "invalid query reply",
                })?;
                let plugin_rows = Arc::new(PluginRows {
                    query_no: 0,
                    text: String::new(),
                    rows,
                });
                let Some(slot) = &entry.rows else {
                    return Err(Error::NotFound { what: "plugin" });
                };
                let _ = slot.publish(plugin_rows, || 0);
                wired.search.mark_stale();
                Ok(())
            }
            "action" => {
                let outcome =
                    action_result_for(&raw, is_box).map_err(|_| Error::InvalidArgument {
                        what: "invalid action reply",
                    })?;
                self.apply_follow_up(plugin, is_box, outcome.then, outcome.message);
                Ok(())
            }
            "submit" => {
                let outcome =
                    submit_result_for(&raw, is_box).map_err(|_| Error::InvalidArgument {
                        what: "invalid submit reply",
                    })?;
                wired.capabilities.clear_attachments(plugin);
                if let Some(pno) = self.pages.finish_submit_errors(plugin, &outcome.errors) {
                    wired.search.post(Notice::PageState {
                        plugin: plugin.to_owned(),
                        page_no: pno,
                    });
                }
                self.apply_follow_up(plugin, is_box, outcome.then, outcome.message);
                Ok(())
            }
            "image" => {
                wired.search.post(Notice::PluginImage {
                    plugin: plugin.to_owned(),
                    image_ref: json.to_owned(),
                });
                Ok(())
            }
            _ => Err(Error::InvalidArgument {
                what: "unknown feed kind",
            }),
        }
    }

    pub(super) fn apply_follow_up(
        &self,
        plugin: &str,
        is_box: bool,
        then: Option<Result<FollowUp, String>>,
        message: Option<String>,
    ) {
        self.apply_follow_up_with_origin(
            plugin,
            is_box,
            then,
            message,
            crate::abi::PLUGIN_ACTION_ORIGIN_SCOPE,
        );
    }

    pub(super) fn apply_follow_up_with_origin(
        &self,
        plugin: &str,
        is_box: bool,
        then: Option<Result<FollowUp, String>>,
        message: Option<String>,
        origin: u32,
    ) {
        let Some(wired) = self.wired.get() else {
            return;
        };
        if let Some(Ok(fu)) = then {
            match fu {
                FollowUp::Push { view } if self.views_enabled() => {
                    let compiled = self.pages.compile(*view, plugin, is_box, true);
                    if let Some(pno) = self.pages.push(plugin, compiled) {
                        wired.search.post(Notice::PluginAction {
                            plugin: plugin.to_owned(),
                            action: Action::ShowPage(format!("{plugin}\n{pno}")),
                            origin,
                        });
                    }
                }
                FollowUp::Replace { view } if self.views_enabled() => {
                    let compiled = self.pages.compile(*view, plugin, is_box, true);
                    if let Some(pno) = self.pages.replace(plugin, compiled) {
                        wired.search.post(Notice::PluginAction {
                            plugin: plugin.to_owned(),
                            action: Action::ShowPage(format!("{plugin}\n{pno}")),
                            origin,
                        });
                    }
                }
                FollowUp::Pop if self.views_enabled() => {
                    let top = self.pages.pop(plugin);
                    wired.search.post(Notice::PluginAction {
                        plugin: plugin.to_owned(),
                        action: Action::ShowPage(format!("{plugin}\n{top}")),
                        origin,
                    });
                }
                FollowUp::PopToRoot if self.views_enabled() => {
                    let _ = self.pages.close(plugin, 0);
                    wired.search.post(Notice::PluginAction {
                        plugin: plugin.to_owned(),
                        action: Action::ShowPage(format!("{plugin}\n0")),
                        origin,
                    });
                }
                FollowUp::Close if self.views_enabled() => {
                    wired.search.post(Notice::PluginAction {
                        plugin: plugin.to_owned(),
                        action: Action::HidePanel,
                        origin,
                    });
                }
                other => {
                    if let Some(act) = super::box_actions::resolve_follow_up(
                        other,
                        is_box,
                        plugin,
                        &wired.data_dir,
                        self.web_panel_enabled(),
                    ) {
                        wired.search.post(Notice::PluginAction {
                            plugin: plugin.to_owned(),
                            action: act,
                            origin,
                        });
                    }
                }
            }
        }
        if let Some(msg) = message {
            wired.search.post(Notice::PluginAction {
                plugin: plugin.to_owned(),
                action: Action::ShowMessage(msg),
                origin,
            });
        }
    }

    /// Lazily compiles a plugin row's optional split-view `RowDetail` into a `PageDocument` list.
    pub fn row_detail_for_key(&self, key: &str, arg: &str) -> Result<AlignedBytes, Error> {
        if !self.rich_ui_enabled() {
            return Err(Error::NotFound { what: "row detail" });
        }
        let (plugin_id, row) = self.resolve_plugin_row(key, arg)?;
        let detail = row
            .detail
            .as_ref()
            .ok_or(Error::NotFound { what: "row detail" })?;
        let is_box = self.view().by_id(&plugin_id).is_some_and(|e| e.is_box);
        let doc = flash_pages::markdown::compile_markdown(
            &detail.markdown,
            None,
            &detail.metadata,
            true,
            is_box,
        );
        build_page_document_list(&doc)
    }

    /// Activates any plugin row action by 0-based `action_index` (`0..20`), bypassing the 8-pick limit.
    pub fn activate_action_for_key(
        &self,
        key: &str,
        arg: &str,
        action_index: u32,
    ) -> Result<Action, Error> {
        if !self.rich_ui_enabled() {
            return Err(Error::InvalidArgument {
                what: "action_index",
            });
        }
        let (plugin_id, view_id, row) = self.resolve_plugin_row_with_view(key, arg)?;
        let action = row
            .actions
            .get(action_index as usize)
            .ok_or(Error::NotFound { what: "action" })?;
        if let PluginAction::Run { id, data, .. } = action {
            if let Some(host) = self.host() {
                if let Some(view) = view_id.as_deref() {
                    host.run_in_view(&plugin_id, Some(view), &row.id, id, data.clone());
                } else {
                    let cmd = self.active_command_for(&plugin_id);
                    host.run_in_command(
                        &plugin_id,
                        cmd.as_deref(),
                        None,
                        &row.id,
                        id,
                        data.clone(),
                    );
                }
            }
            return Ok(Action::Pending);
        }
        let is_box = self.view().by_id(&plugin_id).is_some_and(|e| e.is_box);
        if let PluginAction::Push { view, .. } = action {
            if !self.views_enabled() {
                return Ok(Action::None);
            }
            self.push_inline_page(&plugin_id, (**view).clone(), &row.title, is_box);
            return Ok(Action::Pending);
        }
        if matches!(action, PluginAction::SaveFile { .. }) && !self.views_enabled() {
            return Ok(Action::None);
        }
        let data_dir = self.data_dir();
        resolve_row_action(
            action,
            is_box,
            &plugin_id,
            data_dir.as_deref(),
            self.web_panel_enabled(),
        )
    }

    fn resolve_plugin_row(
        &self,
        key: &str,
        arg: &str,
    ) -> Result<(String, flash_plugin_protocol::row::CheckedRow), Error> {
        let (plugin_id, _view_id, row) = self.resolve_plugin_row_with_view(key, arg)?;
        Ok((plugin_id, row))
    }

    fn resolve_plugin_row_with_view(
        &self,
        key: &str,
        arg: &str,
    ) -> Result<
        (
            String,
            Option<String>,
            flash_plugin_protocol::row::CheckedRow,
        ),
        Error,
    > {
        let (prefix, stable_id) = key
            .split_once(':')
            .ok_or(Error::NotFound { what: "plugin row" })?;
        if prefix == ROWS_NAME {
            let (plugin_id, row_id) =
                split_stable_id(stable_id).ok_or(Error::NotFound { what: "plugin row" })?;
            let number: u64 = arg
                .parse()
                .map_err(|_| Error::NotFound { what: "plugin row" })?;
            let view = self.view();
            let snapshot = view
                .by_id(plugin_id)
                .and_then(|e| e.rows.as_ref())
                .and_then(|slot| slot.snapshot(number))
                .ok_or(Error::NotFound { what: "plugin row" })?;
            let row = snapshot
                .row(row_id)
                .ok_or(Error::NotFound { what: "plugin row" })?
                .clone();
            return Ok((plugin_id.to_owned(), None, row));
        }
        if prefix == PAGE_ROWS_NAME {
            let mut parts = stable_id.splitn(3, ROW_ID_SEPARATOR);
            let plugin_id = parts.next().ok_or(Error::NotFound { what: "page row" })?;
            let page_no: u32 = parts
                .next()
                .and_then(|s| s.parse().ok())
                .ok_or(Error::NotFound { what: "page row" })?;
            let row_id = parts.next().ok_or(Error::NotFound { what: "page row" })?;
            let page = self
                .pages
                .active_list_page(plugin_id)
                .filter(|p| p.page_no == page_no)
                .ok_or(Error::NotFound { what: "page" })?;
            let row = page
                .rows
                .iter()
                .find(|r| r.id == row_id)
                .ok_or(Error::NotFound { what: "page row" })?
                .clone();
            return Ok((plugin_id.to_owned(), Some(page.id.clone()), row));
        }
        Err(Error::NotFound { what: "plugin row" })
    }
}

type OpenedAttachments = (
    Vec<(String, serde_json::Value)>,
    std::collections::HashMap<String, Arc<std::fs::File>>,
);

fn open_form_attachments(
    fields: &[(u32, String, u64, Vec<String>)],
) -> Result<OpenedAttachments, (String, String)> {
    use flash_plugin_capabilities::path::is_link_or_reparse;
    use flash_plugin_protocol::limits::ATTACH_BYTES;

    let mut handles = std::collections::HashMap::new();
    let mut out = Vec::with_capacity(fields.len());
    let mut next_id: u32 = 1;
    let mut total_bytes: u64 = 0;

    for (_field_no, field_id, max_bytes, paths) in fields {
        let cap = (*max_bytes).min(ATTACH_BYTES);
        let mut refs = Vec::with_capacity(paths.len());
        for raw_path in paths {
            let path = std::path::Path::new(raw_path);
            let meta = std::fs::symlink_metadata(path)
                .map_err(|_| (field_id.clone(), "File not found".to_owned()))?;
            if is_link_or_reparse(&meta) || !meta.is_file() {
                return Err((field_id.clone(), "Not a regular file".to_owned()));
            }
            let size = meta.len();
            if size > cap {
                return Err((field_id.clone(), "File too large".to_owned()));
            }
            total_bytes = total_bytes.saturating_add(size);
            if total_bytes > ATTACH_BYTES {
                return Err((field_id.clone(), "Attachments too large".to_owned()));
            }
            let file = std::fs::File::open(path)
                .map_err(|_| (field_id.clone(), "Could not open file".to_owned()))?;
            let ref_id = format!("att:{next_id}");
            next_id += 1;
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_owned();
            handles.insert(ref_id.clone(), Arc::new(file));
            refs.push(serde_json::json!({
                "ref": ref_id,
                "name": name,
                "sizeBytes": size,
            }));
        }
        out.push((field_id.clone(), serde_json::Value::Array(refs)));
    }
    Ok((out, handles))
}
