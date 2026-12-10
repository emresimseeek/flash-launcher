//! Per-plugin page stacks, page compilation, form state, and `help.md` compilation.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use flash_pages::form::{
    CompiledForm, FIELD_FLAG_SUGGEST, FieldKind, NO_FIELD, compile_form, format_recipient,
    validate_values,
};
use flash_pages::html::compile_html;
use flash_pages::markdown::compile_markdown;
use flash_pages::model::Document;
use flash_plugin_capabilities::path::{is_link_or_reparse, resolve_no_links, validate_rel_path};
use flash_plugin_protocol::limits::{
    HELP_BYTES, PAGE_KEEP_SECS, PAGE_STACK_BYTES, PAGE_STACK_DEPTH,
};
use flash_plugin_protocol::message::SuggestItem;
use flash_plugin_protocol::pages::{Layout, Page, WindowPreset};
use flash_plugin_protocol::row::{
    Action as PluginAction, CheckedRow, QueryResult, check_action_for, check_rows_for,
};

use crate::abi_pages::{PAGE_FLAG_FILTER, PageInfo, PageKind, PageStateKind, PageStateRecord};
use crate::action::Action;
use crate::error::Error;
use crate::lists_pages::{build_page_document_list, build_page_form_list, build_page_state_list};
use crate::results::AlignedBytes;
use crate::row_actions::{
    ENTER, PRIMARY_ENTER, ROW_ACTION_FLAG_DESTRUCTIVE, RowAction, RowActionKind,
};

/// Compiled payload of one pushed page.
#[derive(Debug, Clone)]
pub enum PageBody {
    /// Static or dynamic sub-list with optional layout and title filtering.
    List {
        /// Page title.
        title: String,
        /// Checked rows.
        rows: Vec<CheckedRow>,
        /// Optional layout.
        layout: Layout,
        /// Whether typed text filters the rows.
        filter: bool,
        /// True when typing inside this list page sends live `query` RPCs (`api >= 1.12`).
        dynamic: bool,
        /// Optional header filter dropdown (`api >= 1.12`).
        filter_options: Option<Box<flash_plugin_protocol::rich_ui::ListFilter>>,
        /// Optional rich empty view (`api >= 1.12`).
        empty_view: Option<Box<flash_plugin_protocol::rich_ui::EmptyView>>,
        /// Optional pagination metadata (`api >= 1.12`).
        pagination: Option<flash_plugin_protocol::rich_ui::Pagination>,
        /// Optional featured hero row id (`api >= 1.13`).
        hero: Option<String>,
        /// Optional responsive window preset (`default`, `studio`, or `browser`).
        window: Option<WindowPreset>,
        /// Optional multi-filter header groups (`api >= 1.14`).
        filters: Vec<flash_plugin_protocol::rich_ui::ListFilter>,
        /// Optional semantic backdrop token (`api >= 1.14`).
        backdrop: Option<flash_plugin_protocol::visuals::BackdropToken>,
        /// Optional block-level progress bar (`api >= 1.14`).
        progress: Option<flash_plugin_protocol::visuals::BlockProgress>,
        /// True when the list page requests multiline input (`api >= 1.14`).
        multiline: bool,
    },
    /// Compiled Markdown detail page.
    Detail(Document),
    /// Compiled HTML reading page.
    Reading(Document),
    /// Compiled interactive form page.
    Form(CompiledForm),
}

/// Live state of a form page (errors, recipient suggestions, submitting flag).
#[derive(Debug, Clone, Default)]
pub struct FormRuntimeState {
    /// Current validation or plugin errors.
    pub errors: Vec<(u32, String)>,
    /// Current suggestions keyed by `field_no`.
    pub suggestions: BTreeMap<u32, Vec<SuggestItem>>,
    /// True while a `submit` request is in flight.
    pub submitting: bool,
}

/// One compiled page sitting on a plugin's page stack.
#[derive(Debug, Clone)]
pub struct CompiledPage {
    /// Monotonic page number (from 1, never reused).
    pub page_no: u32,
    /// Plugin's own page id.
    pub id: String,
    /// Page title.
    pub title: String,
    /// Page kind.
    pub kind: PageKind,
    /// Compiled body.
    pub body: PageBody,
    /// Page-level actions (including generated `saveFile` actions for reading pages).
    pub actions: Vec<PluginAction>,
    /// Form runtime state (used only for `PageKind::Form`).
    pub state: FormRuntimeState,
    /// Whether the stack is kept on hide (`keep_ms` > 0).
    pub keep_ms: u32,
    /// Approximate memory footprint in bytes.
    pub approx_bytes: usize,
}

/// Result of resolving a `pick` index on a pushed page.
pub enum PageActionLookup {
    /// Pick 0 on a form page: submit with the form's default values.
    FormSubmit {
        /// Default field values (`field_id -> wire_value`).
        defaults: BTreeMap<String, String>,
    },
    /// A plugin-declared action (or reading attachment save action).
    Plugin {
        /// Page view id.
        view_id: String,
        /// Page title used as fallback title if the action pushes a child page.
        fallback_title: String,
        /// Resolved plugin action.
        action: Box<PluginAction>,
    },
}

/// Snapshot of the current top list page for `ExternalPageRows` (lock-free read on search).
#[derive(Debug, Clone, Default)]
pub struct ActiveListPage {
    /// Plugin id.
    pub plugin: String,
    /// Page view id.
    pub id: String,
    /// Page number.
    pub page_no: u32,
    /// Rows currently displayed.
    pub rows: Vec<CheckedRow>,
    /// Layout.
    pub layout: Layout,
    /// Whether typed text filters the rows.
    pub filter: bool,
    /// True when typing inside this list page sends live `query` RPCs (`api >= 1.12`).
    pub dynamic: bool,
    /// Optional header filter dropdown (`api >= 1.12`).
    pub filter_options: Option<flash_plugin_protocol::rich_ui::ListFilter>,
    /// Optional rich empty view (`api >= 1.12`).
    pub empty_view: Option<flash_plugin_protocol::rich_ui::EmptyView>,
    /// Optional pagination metadata (`api >= 1.12`).
    pub pagination: Option<flash_plugin_protocol::rich_ui::Pagination>,
    /// Optional featured hero row id (`api >= 1.13`).
    pub hero: Option<String>,
    /// Optional responsive window preset (`default`, `studio`, or `browser`).
    pub window: Option<WindowPreset>,
    /// Optional multi-filter header groups (`api >= 1.14`).
    pub filters: Vec<flash_plugin_protocol::rich_ui::ListFilter>,
    /// Optional semantic backdrop token (`api >= 1.14`).
    pub backdrop: Option<flash_plugin_protocol::visuals::BackdropToken>,
    /// Optional block-level progress bar (`api >= 1.14`).
    pub progress: Option<flash_plugin_protocol::visuals::BlockProgress>,
    /// True when the list page requests multiline input (`api >= 1.14`).
    pub multiline: bool,
}

/// Holds per-plugin page stacks and the monotonic page number counter.
pub struct PageStore {
    next_page_no: AtomicU32,
    stacks: Mutex<HashMap<String, Vec<CompiledPage>>>,
    top_list_pages: ArcSwap<HashMap<String, Arc<ActiveListPage>>>,
    keep_ms: u32,
}

impl Default for PageStore {
    fn default() -> Self {
        Self::new(u32::try_from(PAGE_KEEP_SECS * 1000).unwrap_or(120_000))
    }
}

impl PageStore {
    /// Creates an empty page store with `keep_ms` hide retention.
    #[must_use]
    pub fn new(keep_ms: u32) -> Self {
        Self {
            next_page_no: AtomicU32::new(1),
            stacks: Mutex::new(HashMap::new()),
            top_list_pages: ArcSwap::from_pointee(HashMap::new()),
            keep_ms,
        }
    }

    /// Compiles a protocol [`Page`] into a [`CompiledPage`] (pure CPU work; call off hot paths).
    #[must_use]
    pub fn compile(
        &self,
        page: Page,
        fallback_title: &str,
        is_box: bool,
        keep_on_hide: bool,
    ) -> CompiledPage {
        let page_no = self.next_page_no.fetch_add(1, Ordering::Relaxed);
        let keep_ms = if keep_on_hide { self.keep_ms } else { 0 };
        let (id, title, kind, body, actions, approx_bytes) = match page {
            page @ Page::List { .. } => compile_list_page(page, fallback_title, is_box),
            Page::Detail {
                id,
                title,
                actions,
                markdown,
                metadata,
                ..
            } => {
                let title = title.unwrap_or_else(|| fallback_title.to_owned());
                let doc = compile_markdown(&markdown, Some(&title), &metadata, true, is_box);
                let approx_bytes = doc.approx_bytes;
                (
                    id,
                    title,
                    PageKind::Detail,
                    PageBody::Detail(doc),
                    collect_actions(actions, is_box),
                    approx_bytes,
                )
            }
            page @ Page::Reading { .. } => compile_reading_page(page, fallback_title, is_box),
            Page::Form {
                id,
                title,
                actions,
                fields,
                submit_title,
            } => {
                let title = title.unwrap_or_else(|| fallback_title.to_owned());
                let form = compile_form(&title, submit_title.as_deref(), &fields);
                let approx_bytes = form.approx_bytes;
                (
                    id,
                    title,
                    PageKind::Form,
                    PageBody::Form(form),
                    collect_actions(actions, is_box),
                    approx_bytes,
                )
            }
        };
        CompiledPage {
            page_no,
            id,
            title,
            kind,
            body,
            actions,
            state: FormRuntimeState::default(),
            keep_ms,
            approx_bytes,
        }
    }

    /// Pushes `compiled` onto `plugin`'s stack, enforcing `PAGE_STACK_DEPTH` and `PAGE_STACK_BYTES`.
    /// Returns the new page number, or `None` if the page alone exceeds `PAGE_STACK_BYTES`.
    pub fn push(&self, plugin: &str, compiled: CompiledPage) -> Option<u32> {
        if compiled.approx_bytes > PAGE_STACK_BYTES {
            return None;
        }
        let page_no = compiled.page_no;
        let mut stacks = crate::sync::lock(&self.stacks);
        let stack = stacks.entry(plugin.to_owned()).or_default();
        while stack.len() >= PAGE_STACK_DEPTH {
            stack.remove(0);
        }
        while stack.iter().map(|p| p.approx_bytes).sum::<usize>() + compiled.approx_bytes
            > PAGE_STACK_BYTES
            && !stack.is_empty()
        {
            stack.remove(0);
        }
        stack.push(compiled);
        self.sync_top_list_pages(&stacks);
        Some(page_no)
    }

    /// Replaces the top page on `plugin`'s stack (or pushes if empty).
    pub fn replace(&self, plugin: &str, compiled: CompiledPage) -> Option<u32> {
        if compiled.approx_bytes > PAGE_STACK_BYTES {
            return None;
        }
        let page_no = compiled.page_no;
        let mut stacks = crate::sync::lock(&self.stacks);
        let stack = stacks.entry(plugin.to_owned()).or_default();
        stack.pop();
        while stack.iter().map(|p| p.approx_bytes).sum::<usize>() + compiled.approx_bytes
            > PAGE_STACK_BYTES
            && !stack.is_empty()
        {
            stack.remove(0);
        }
        stack.push(compiled);
        self.sync_top_list_pages(&stacks);
        Some(page_no)
    }

    /// Pops the top page of `plugin`'s stack, returning the new top page number (0 if empty).
    pub fn pop(&self, plugin: &str) -> u32 {
        let mut stacks = crate::sync::lock(&self.stacks);
        let top = if let Some(stack) = stacks.get_mut(plugin) {
            stack.pop();
            let top = stack.last().map_or(0, |p| p.page_no);
            if stack.is_empty() {
                stacks.remove(plugin);
            }
            top
        } else {
            0
        };
        self.sync_top_list_pages(&stacks);
        top
    }

    /// Closes `page_no` and every page above it (0 closes every page), returning the new top.
    pub fn close(&self, plugin: &str, page_no: u32) -> u32 {
        let mut stacks = crate::sync::lock(&self.stacks);
        let top = if page_no == 0 {
            stacks.remove(plugin);
            0
        } else if let Some(stack) = stacks.get_mut(plugin) {
            if let Some(pos) = stack.iter().position(|p| p.page_no == page_no) {
                stack.truncate(pos);
            }
            let top = stack.last().map_or(0, |p| p.page_no);
            if stack.is_empty() {
                stacks.remove(plugin);
            }
            top
        } else {
            0
        };
        self.sync_top_list_pages(&stacks);
        top
    }

    /// Updates the top page when it is a `dynamic` `Page::List`, returning `true` if updated.
    pub fn update_dynamic_list(&self, plugin: &str, reply: &flash_plugin_host::PluginRows) -> bool {
        let mut stacks = crate::sync::lock(&self.stacks);
        let Some(top) = stacks.get_mut(plugin).and_then(|s| s.last_mut()) else {
            return false;
        };
        let PageBody::List {
            rows,
            layout,
            dynamic,
            filter_options,
            empty_view,
            pagination,
            hero,
            window,
            filters,
            backdrop,
            progress,
            multiline,
            ..
        } = &mut top.body
        else {
            return false;
        };
        if !*dynamic {
            return false;
        }
        rows.clone_from(&reply.rows.rows);
        *layout = reply.rows.layout.clone();
        *filter_options = reply.rows.filter.clone().map(Box::new);
        *empty_view = reply.rows.empty_view.clone().map(Box::new);
        pagination.clone_from(&reply.rows.pagination);
        hero.clone_from(&reply.rows.hero);
        if reply.rows.window.is_some() {
            *window = reply.rows.window;
        }
        filters.clone_from(&reply.rows.filters);
        *backdrop = reply.rows.backdrop;
        progress.clone_from(&reply.rows.progress);
        *multiline = reply.rows.multiline;
        self.sync_top_list_pages(&stacks);
        true
    }

    /// Returns the lock-free snapshot of `plugin`'s top list page, if the top page is a list page.
    #[must_use]
    pub fn active_list_page(&self, plugin: &str) -> Option<Arc<ActiveListPage>> {
        self.top_list_pages.load().get(plugin).cloned()
    }

    /// Reads `(PageInfo, list_block_bytes)` for `(plugin, page_no)`.
    pub fn page_get(&self, plugin: &str, page_no: u32) -> Result<(PageInfo, AlignedBytes), Error> {
        if page_no == 0 {
            return Err(Error::NotFound { what: "page" });
        }
        let stacks = crate::sync::lock(&self.stacks);
        let stack = stacks.get(plugin).ok_or(Error::NotFound { what: "page" })?;
        let (idx, page) = stack
            .iter()
            .enumerate()
            .find(|(_, p)| p.page_no == page_no)
            .ok_or(Error::NotFound { what: "page" })?;
        let (flags, list) = match &page.body {
            PageBody::List { title, filter, .. } => {
                let doc = Document::title_only(title);
                let flags = if *filter { PAGE_FLAG_FILTER } else { 0 };
                (flags, build_page_document_list(&doc)?)
            }
            PageBody::Detail(doc) | PageBody::Reading(doc) => (0, build_page_document_list(doc)?),
            PageBody::Form(form) => (0, build_page_form_list(form)?),
        };
        let info = PageInfo {
            kind: page.kind,
            page_no: page.page_no,
            depth: u32::try_from(idx + 1).unwrap_or(u32::MAX),
            flags,
            keep_ms: page.keep_ms,
        };
        Ok((info, list))
    }

    /// Returns the page-level [`RowAction`] list for `(plugin, page_no)`.
    pub fn page_actions(&self, plugin: &str, page_no: u32) -> Result<Vec<RowAction>, Error> {
        if page_no == 0 {
            return Err(Error::NotFound { what: "page" });
        }
        let stacks = crate::sync::lock(&self.stacks);
        let page = find_page(&stacks, plugin, page_no)?;
        let is_form = page.kind == PageKind::Form;
        let mut out = Vec::with_capacity(page.actions.len() + usize::from(is_form));
        if let PageBody::Form(form) = &page.body {
            out.push(RowAction {
                kind: RowActionKind::Activate,
                pick: crate::abi::Pick::Primary,
                shortcut: Some(PRIMARY_ENTER),
                flags: 0,
                title: Cow::Owned(form.submit_title.clone()),
                footer: Cow::Owned(form.submit_title.clone()),
                title_with_app: "",
                footer_with_app: "",
                extra: None,
            });
        }
        let pick_offset = usize::from(is_form);
        for (idx, act) in page.actions.iter().enumerate() {
            let pick =
                crate::abi::Pick::from_u32(u32::try_from(idx + pick_offset).unwrap_or(u32::MAX))
                    .unwrap_or(crate::abi::Pick::Primary);
            let meta = act.meta();
            let shortcut = if is_form {
                meta.shortcut
                    .as_deref()
                    .and_then(crate::row_actions::parse_plugin_shortcut)
            } else if idx == 0 {
                Some(ENTER)
            } else if idx == 1 {
                Some(PRIMARY_ENTER)
            } else {
                meta.shortcut
                    .as_deref()
                    .and_then(crate::row_actions::parse_plugin_shortcut)
            };
            let title = act.title().to_owned();
            let footer = if !is_form && idx <= 1 {
                title.clone()
            } else {
                String::new()
            };
            let flags = if act.destructive() {
                ROW_ACTION_FLAG_DESTRUCTIVE
            } else {
                0
            };
            let extra = if !meta.is_empty() || idx + pick_offset >= 8 {
                Some(Box::new(crate::row_actions::RowActionExtra {
                    action_index: u32::try_from(idx + pick_offset).unwrap_or(u32::MAX),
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
                footer: Cow::Owned(footer),
                title_with_app: "",
                footer_with_app: "",
                extra,
            });
        }
        Ok(out)
    }

    /// Resolves `pick` on `(plugin, page_no)` into either a form submit (pick 0 on a form)
    /// or the corresponding `PluginAction` with the page's id and title.
    pub fn lookup_page_action(
        &self,
        plugin: &str,
        page_no: u32,
        pick: u32,
    ) -> Result<PageActionLookup, Error> {
        if page_no == 0 {
            return Err(Error::NotFound { what: "page" });
        }
        let stacks = crate::sync::lock(&self.stacks);
        let page = find_page(&stacks, plugin, page_no)?;
        if let PageBody::Form(form) = &page.body {
            if pick == 0 {
                let defaults = form
                    .fields
                    .iter()
                    .filter(|f| f.kind != FieldKind::Description)
                    .map(|f| (f.id.clone(), f.default_value.clone()))
                    .collect();
                return Ok(PageActionLookup::FormSubmit { defaults });
            }
            let action = page
                .actions
                .get((pick - 1) as usize)
                .cloned()
                .ok_or(Error::NotFound {
                    what: "page action",
                })?;
            return Ok(PageActionLookup::Plugin {
                view_id: page.id.clone(),
                fallback_title: page.title.clone(),
                action: Box::new(action),
            });
        }
        let action = page
            .actions
            .get(pick as usize)
            .cloned()
            .ok_or(Error::NotFound {
                what: "page action",
            })?;
        Ok(PageActionLookup::Plugin {
            view_id: page.id.clone(),
            fallback_title: page.title.clone(),
            action: Box::new(action),
        })
    }

    /// Reads the current `FLASH_LIST_KIND_PAGE_STATE` block for `(plugin, page_no)`.
    pub fn page_state(&self, plugin: &str, page_no: u32) -> Result<AlignedBytes, Error> {
        if page_no == 0 {
            return Err(Error::NotFound { what: "page" });
        }
        let stacks = crate::sync::lock(&self.stacks);
        let page = find_page(&stacks, plugin, page_no)?;
        let mut records = Vec::new();
        for (field_no, msg) in &page.state.errors {
            records.push(PageStateRecord {
                kind: PageStateKind::Error,
                field_no: *field_no,
                text: msg.clone(),
                value: String::new(),
            });
        }
        for (field_no, items) in &page.state.suggestions {
            for item in items {
                records.push(PageStateRecord {
                    kind: PageStateKind::Suggestion,
                    field_no: *field_no,
                    text: item.title.clone(),
                    value: format_recipient(&item.value),
                });
            }
        }
        if page.state.submitting {
            records.push(PageStateRecord {
                kind: PageStateKind::Submitting,
                field_no: NO_FIELD,
                text: String::new(),
                value: String::new(),
            });
        }
        build_page_state_list(&records)
    }

    /// Validates `values` against a form page, updating errors or setting `submitting = true`.
    /// Returns `Ok(Some((view_id, validated)))` when ready to send `submit`, or `Ok(None)` when
    /// validation produced field errors (already stored in `page.state.errors`).
    pub fn prepare_form_submit(
        &self,
        plugin: &str,
        page_no: u32,
        raw: &BTreeMap<String, String>,
    ) -> Result<Option<(String, flash_pages::form::ValidatedSubmit)>, Error> {
        let mut stacks = crate::sync::lock(&self.stacks);
        let page = find_page_mut(&mut stacks, plugin, page_no)?;
        let PageBody::Form(form) = &page.body else {
            return Err(Error::InvalidArgument {
                what: "page is not a form",
            });
        };
        if raw.len() > form.fields.len() {
            return Err(Error::InvalidArgument {
                what: "too many form values",
            });
        }
        for key in raw.keys() {
            if !form.fields.iter().any(|f| &f.id == key) {
                return Err(Error::InvalidArgument {
                    what: "unknown form field",
                });
            }
        }
        if page.state.submitting {
            return Ok(None);
        }
        match validate_values(form, raw) {
            Ok(validated) => {
                page.state.errors.clear();
                page.state.submitting = true;
                Ok(Some((page.id.clone(), validated)))
            }
            Err(errs) => {
                page.state.errors = errs.into_iter().map(|e| (e.field_no, e.message)).collect();
                page.state.submitting = false;
                Ok(None)
            }
        }
    }

    /// Validates a `form_suggest` call and returns `(view_id, field_id)` if a request should go
    /// to the plugin (`None` when `text` is empty and suggestions were cleared).
    pub fn prepare_form_suggest(
        &self,
        plugin: &str,
        page_no: u32,
        field_no: u32,
        text: &str,
    ) -> Result<Option<(String, String)>, Error> {
        let mut stacks = crate::sync::lock(&self.stacks);
        let page = find_page_mut(&mut stacks, plugin, page_no)?;
        let PageBody::Form(form) = &page.body else {
            return Err(Error::InvalidArgument {
                what: "page is not a form",
            });
        };
        let field = form
            .fields
            .get(field_no as usize)
            .ok_or(Error::InvalidArgument {
                what: "invalid field index",
            })?;
        if field.kind != FieldKind::Recipients || (field.flags & FIELD_FLAG_SUGGEST) == 0 {
            return Err(Error::InvalidArgument {
                what: "field does not support suggestions",
            });
        }
        if text.is_empty() {
            page.state.suggestions.remove(&field_no);
            return Ok(None);
        }
        Ok(Some((page.id.clone(), field.id.clone())))
    }

    /// Updates suggestion items on a form page (returns `page_no` if updated).
    pub fn set_suggestions(
        &self,
        plugin: &str,
        view_id: &str,
        field_id: &str,
        items: Vec<SuggestItem>,
    ) -> Option<u32> {
        let mut stacks = crate::sync::lock(&self.stacks);
        let stack = stacks.get_mut(plugin)?;
        let page = stack.iter_mut().rev().find(|p| p.id == view_id)?;
        let PageBody::Form(form) = &page.body else {
            return None;
        };
        let field_no = form.fields.iter().find(|f| f.id == field_id)?.field_no;
        page.state.suggestions.insert(field_no, items);
        Some(page.page_no)
    }

    /// Records submit errors on the top form page and clears `submitting`.
    pub fn finish_submit_errors(
        &self,
        plugin: &str,
        errors: &BTreeMap<String, String>,
    ) -> Option<u32> {
        let mut stacks = crate::sync::lock(&self.stacks);
        let stack = stacks.get_mut(plugin)?;
        let page = stack.last_mut()?;
        let PageBody::Form(form) = &page.body else {
            return None;
        };
        page.state.submitting = false;
        page.state.errors = errors
            .iter()
            .map(|(k, v)| {
                let fno = form
                    .fields
                    .iter()
                    .find(|f| &f.id == k)
                    .map_or(NO_FIELD, |f| f.field_no);
                (fno, v.clone())
            })
            .collect();
        Some(page.page_no)
    }

    /// Resolves a `saveFile` path under local/box policy and returns `ActionKind::SaveFile`.
    pub fn resolve_save_file(
        data_dir: &Path,
        is_box: bool,
        path: &str,
        name: &str,
    ) -> Result<Action, Error> {
        // The payload is the path, a line break, then the name: a line break in the path would
        // make the app save a different, shorter path.
        if !crate::action::is_line_field(path) {
            return Err(Error::InvalidArgument {
                what: "invalid saveFile path",
            });
        }
        if !crate::action::is_line_field(name) {
            return Err(Error::InvalidArgument {
                what: "invalid saveFile name",
            });
        }
        let resolved = if Path::new(path).is_absolute() {
            if is_box {
                return Err(Error::InvalidArgument {
                    what: "box saveFile path must be relative",
                });
            }
            Path::new(path).to_path_buf()
        } else {
            let parts = validate_rel_path(path).map_err(|_| Error::InvalidArgument {
                what: "invalid saveFile path",
            })?;
            resolve_no_links(data_dir, &parts).map_err(|_| Error::InvalidArgument {
                what: "invalid saveFile path",
            })?
        };
        let meta = fs::symlink_metadata(&resolved).map_err(|_| Error::NotFound {
            what: "saveFile source",
        })?;
        if is_link_or_reparse(&meta) || !meta.is_file() {
            return Err(Error::NotFound {
                what: "saveFile source",
            });
        }
        let abs = resolved.to_str().ok_or(Error::InvalidArgument {
            what: "non-UTF-8 path",
        })?;
        Ok(Action::SaveFile(format!("{abs}\n{name}")))
    }

    fn sync_top_list_pages(&self, stacks: &HashMap<String, Vec<CompiledPage>>) {
        let mut next = HashMap::new();
        for (plugin, stack) in stacks {
            if let Some(top) = stack.last()
                && let PageBody::List {
                    rows,
                    layout,
                    filter,
                    dynamic,
                    filter_options,
                    empty_view,
                    pagination,
                    hero,
                    window,
                    filters,
                    backdrop,
                    progress,
                    multiline,
                    ..
                } = &top.body
            {
                next.insert(
                    plugin.clone(),
                    Arc::new(ActiveListPage {
                        plugin: plugin.clone(),
                        id: top.id.clone(),
                        page_no: top.page_no,
                        rows: rows.clone(),
                        layout: layout.clone(),
                        filter: *filter,
                        dynamic: *dynamic,
                        filter_options: filter_options.as_deref().cloned(),
                        empty_view: empty_view.as_deref().cloned(),
                        pagination: pagination.clone(),
                        hero: hero.clone(),
                        window: *window,
                        filters: filters.clone(),
                        backdrop: *backdrop,
                        progress: progress.clone(),
                        multiline: *multiline,
                    }),
                );
            }
        }
        self.top_list_pages.store(Arc::new(next));
    }
}

/// Reads and compiles `<folder>/help.md` (at most `HELP_BYTES` UTF-8) into a `PageDocument` list.
pub fn compile_plugin_help(folder: &Path) -> Result<AlignedBytes, Error> {
    let path = folder.join("help.md");
    let meta = match fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(Error::NotFound { what: "help.md" });
        }
        Err(_) => {
            return Err(Error::InvalidArgument {
                what: "cannot read help.md",
            });
        }
    };
    if is_link_or_reparse(&meta) || !meta.is_file() {
        return Err(Error::InvalidArgument {
            what: "help.md is not a regular file",
        });
    }
    if meta.len() > HELP_BYTES as u64 {
        return Err(Error::InvalidArgument {
            what: "help.md exceeds size limit",
        });
    }
    let bytes = fs::read(&path).map_err(|_| Error::InvalidArgument {
        what: "cannot read help.md",
    })?;
    let text = std::str::from_utf8(&bytes).map_err(|_| Error::InvalidArgument {
        what: "help.md is not valid UTF-8",
    })?;
    let doc = compile_markdown(text, None, &[], false, false);
    build_page_document_list(&doc)
}

fn collect_actions(
    actions: flash_plugin_protocol::row::Lenient<
        PluginAction,
        { flash_plugin_protocol::limits::ACTIONS_PER_ROW },
    >,
    is_box: bool,
) -> Vec<PluginAction> {
    actions
        .items
        .into_iter()
        .filter_map(|item| item.ok().and_then(|a| check_action_for(a, is_box)))
        .collect()
}

fn find_page<'a>(
    stacks: &'a HashMap<String, Vec<CompiledPage>>,
    plugin: &str,
    page_no: u32,
) -> Result<&'a CompiledPage, Error> {
    stacks
        .get(plugin)
        .and_then(|s| s.iter().find(|p| p.page_no == page_no))
        .ok_or(Error::NotFound { what: "page" })
}

fn find_page_mut<'a>(
    stacks: &'a mut HashMap<String, Vec<CompiledPage>>,
    plugin: &str,
    page_no: u32,
) -> Result<&'a mut CompiledPage, Error> {
    stacks
        .get_mut(plugin)
        .and_then(|s| s.iter_mut().find(|p| p.page_no == page_no))
        .ok_or(Error::NotFound { what: "page" })
}

fn compile_list_page(
    page: Page,
    fallback_title: &str,
    is_box: bool,
) -> (String, String, PageKind, PageBody, Vec<PluginAction>, usize) {
    let Page::List {
        id,
        title,
        actions,
        rows,
        layout,
        filter,
        dynamic,
        filter_options,
        empty_view,
        pagination,
        hero,
        window,
        filters,
        backdrop,
        progress,
        multiline,
    } = page
    else {
        unreachable!()
    };
    let title = title.unwrap_or_else(|| fallback_title.to_owned());
    let checked = check_rows_for(
        QueryResult {
            rows,
            layout,
            filter: filter_options,
            empty_view,
            pagination,
            hero,
            window,
            filters,
            backdrop,
            progress,
            multiline,
        },
        is_box,
    );
    let approx_bytes = 256 + checked.rows.len() * 128;
    let body = PageBody::List {
        title: title.clone(),
        rows: checked.rows,
        layout: checked.layout,
        filter,
        dynamic,
        filter_options: checked.filter.map(Box::new),
        empty_view: checked.empty_view.map(Box::new),
        pagination: checked.pagination,
        hero: checked.hero,
        window: checked.window,
        filters: checked.filters,
        backdrop: checked.backdrop,
        progress: checked.progress,
        multiline: checked.multiline,
    };
    (
        id,
        title,
        PageKind::List,
        body,
        collect_actions(actions, is_box),
        approx_bytes,
    )
}

fn compile_reading_page(
    page: Page,
    fallback_title: &str,
    is_box: bool,
) -> (String, String, PageKind, PageBody, Vec<PluginAction>, usize) {
    let Page::Reading {
        id,
        title,
        actions,
        html,
        headers,
        images,
        attachments,
    } = page
    else {
        unreachable!()
    };
    let title = title.unwrap_or_else(|| fallback_title.to_owned());
    let doc = compile_html(&html, Some(&title), &headers, &images, &attachments, is_box);
    let approx_bytes = doc.approx_bytes;
    let mut page_actions = collect_actions(actions, is_box);
    for att in attachments {
        page_actions.push(PluginAction::SaveFile {
            title: format!("Save \u{201C}{}\u{201D}\u{2026}", att.name),
            destructive: false,
            meta: flash_plugin_protocol::rich_ui::ActionMeta::default(),
            path: att.path,
            name: att.name,
        });
    }
    (
        id,
        title,
        PageKind::Reading,
        PageBody::Reading(doc),
        page_actions,
        approx_bytes,
    )
}
