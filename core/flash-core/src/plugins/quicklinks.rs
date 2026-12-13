//! Quicklinks: named URL templates the user adds. `gh rust`
//! opens the `gh` quicklink with `{query}` filled by `rust`, percent-encoded.
//!
//! The rows live in SQLite and are mirrored here. A write is committed by the writer thread
//! before the new view is published, so an error always means nothing changed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arc_swap::ArcSwap;
use flash_http::{WebTargetKind, check_web_url};
use flash_store::{QuicklinkRow, WriteOp};
use percent_encoding::utf8_percent_encode;

pub(super) use super::quicklinks_view::{QuicklinksView, ScopedQuicklinksView};
use crate::abi::{
    MAX_APP_STRING_BYTES, Pick, PluginId, QUICKLINK_OPENS_IN_DEFAULT, QUICKLINK_OPENS_IN_FLASH,
    Scope,
};
use crate::action::Action;
use crate::devtools::url::UNRESERVED_ENCODE_SET;
use crate::error::Error;
use crate::plugin::{Plugin, PluginView};
use crate::plugins::apps::AppsPlugin;
pub use crate::plugins::quicklinks_link::{
    LinkTarget, QuicklinkLinkKind as LinkKind, RenderedQuicklink, link_target,
};
use crate::plugins::quicklinks_link::{
    QuicklinkLinkKind, check_link, classify_link, expand_for_kind, expand_home,
};
use crate::plugins::snippets::SnippetsPlugin;
use crate::plugins::snippets::template::{
    ArgumentSpec, RenderDeps, SnippetRenderRequest, has_extended_link_placeholder, render_link,
};
use crate::plugins::user_items::{self, IdCounter, parse_id};
use crate::row_actions::{
    ActionSpec, ActionsOut, ENTER, PRIMARY_ENTER, RowAction, RowActionKind, RowPlace, Shortcut,
    shortcuts_of,
};
use crate::tags::normalize_tags;

/// The placeholder the inline argument fills.
pub const PLACEHOLDER: &str = "{query}";
/// Longest name in UTF-8 bytes, after trimming: keeps row titles compact.
pub const MAX_NAME_BYTES: usize = user_items::MAX_NAME_BYTES;
/// Longest URL template in UTF-8 bytes: matches common browser and OS URL limits.
pub const MAX_URL_BYTES: usize = 4096;
/// Most quicklinks one user may keep: keeps linear rebuilds and search sets instantaneous.
pub const MAX_QUICKLINKS: usize = 10_000;

// How item keys name a quicklink: `quicklinks:<id>`.
pub(super) const KEY_PREFIX: &str = "quicklinks:";
pub(super) const NO_ID_LEFT: &str = "no quicklink id left";

/// Input for adding or updating a quicklink through `Core::put_quicklink`.
#[derive(Debug, Clone, Copy)]
pub struct QuicklinkInput<'a> {
    /// `0` adds a new quicklink; any other id updates that quicklink.
    pub id: i64,
    /// Display name, trimmed.
    pub name: &'a str,
    /// URL or file/folder path template.
    pub link: &'a str,
    /// Stable id of the app to open the link with; empty for default.
    pub open_with: &'a str,
    /// LF-joined tags; may be empty.
    pub tags: &'a str,
    /// Where a web quicklink opens (`0` = default browser, `1` = Flash web panel).
    pub opens_in: u32,
    /// When true, prefer focusing an existing matching browser tab before opening a new tab.
    pub prefer_existing_tab: bool,
}

/// One quicklink as the bridge lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quicklink {
    /// Never reused.
    pub id: i64,
    /// What the user calls it.
    pub name: String,
    /// The URL or path template.
    pub url_template: String,
    /// Stable id of the app to open the link with; empty for default.
    pub open_with: String,
    /// LF-joined tags; empty when none.
    pub tags: String,
    /// True when `open_with` is non-empty and names no currently installed app.
    pub is_app_missing: bool,
    /// Where a web quicklink opens (`0` = default browser, `1` = Flash web panel).
    pub opens_in: u32,
    /// When true, prefer focusing an existing matching browser tab before opening a new tab.
    pub prefer_existing_tab: bool,
}

/// `url_template` with every `{query}` replaced by `arg`, percent-encoded; an empty `arg`
/// replaces it with nothing and other braces stay literal.
#[must_use]
pub fn expand(url_template: &str, arg: &str) -> String {
    let encoded = utf8_percent_encode(arg, UNRESERVED_ENCODE_SET).to_string();
    url_template.replace(PLACEHOLDER, &encoded)
}

/// Checks a URL template: non-empty, within [`MAX_URL_BYTES`], no control chars, no ASCII
/// whitespace outside `{...}` placeholders, and an RFC 3986 scheme
/// (`ALPHA *( ALPHA / DIGIT / "+" / "-" / "." ) ":"`) at the start.
pub fn check_url(url: &str) -> Result<(), Error> {
    let bad = Err(Error::InvalidArgument {
        what: "quicklink url_template",
    });
    if url.is_empty() || url.len() > MAX_URL_BYTES {
        return bad;
    }
    let mut in_brace = false;
    for c in url.chars() {
        if c.is_control() {
            return bad;
        }
        match c {
            '{' => in_brace = true,
            '}' => in_brace = false,
            ' ' if in_brace => {}
            _ if c.is_ascii_whitespace() => return bad,
            _ => {}
        }
    }
    let Some((scheme, _)) = url.split_once(':') else {
        return bad;
    };
    let mut chars = scheme.chars();
    let starts_alpha = chars.next().is_some_and(|c| c.is_ascii_alphabetic());
    if !starts_alpha || !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
        return bad;
    }
    Ok(())
}

/// The raw text after the first whitespace-delimited word, trimmed at both ends, case and marks
/// as typed.
pub(crate) fn inline_argument(raw: &str) -> &str {
    let rest = raw.trim_start();
    let at = rest.find(char::is_whitespace).unwrap_or(rest.len());
    rest.get(at..).unwrap_or("").trim()
}

/// Feature flags passed to [`QuicklinksPlugin::with_features`].
#[derive(Debug, Clone, Copy, Default)]
pub struct QuicklinksFeatures {
    /// Enable Open With activation, drive-path classification, and Search Quicklinks scope.
    pub text_records: bool,
    /// Enable `{argument}` and extended placeholders in quicklinks.
    pub arguments: bool,
    /// Enable opening web quicklinks in Flash's web panel.
    pub web_panel: bool,
}

/// The quicklinks plugin.
pub struct QuicklinksPlugin {
    // Readers load lock-free; a write builds a new view and swaps it in after its commit.
    pub(super) current: ArcSwap<QuicklinksView>,
    // The next id, and the write lock: held across validate, commit and publish.
    pub(crate) ids: IdCounter,
    apps: Option<Arc<AppsPlugin>>,
    snippets: Option<Arc<SnippetsPlugin>>,
    home_dir: PathBuf,
    pub(super) features: QuicklinksFeatures,
    pub(super) sync_ids: std::sync::Mutex<HashMap<i64, String>>,
    pub(super) sync_random: std::sync::OnceLock<Arc<crate::devtools::random::RandomStream>>,
}

impl Default for QuicklinksPlugin {
    fn default() -> Self {
        Self::new()
    }
}

pub(super) fn put_op_with_sync_id(link: &Quicklink, sync_id: Option<String>) -> WriteOp {
    WriteOp::QuicklinkPut {
        id: link.id,
        name: link.name.clone(),
        url_template: link.url_template.clone(),
        open_with: link.open_with.clone(),
        tags: link.tags.clone(),
        sync_id,
        opens_in: link.opens_in,
        prefer_existing_tab: link.prefer_existing_tab,
    }
}

fn put_op(link: &Quicklink) -> WriteOp {
    put_op_with_sync_id(link, None)
}

pub(super) fn check_open_with(open_with: &str) -> Result<(), Error> {
    if open_with.len() > MAX_APP_STRING_BYTES || open_with.chars().any(char::is_control) {
        return Err(Error::InvalidArgument {
            what: "quicklink open_with",
        });
    }
    Ok(())
}

/// Returns true when `template` expands to a URL that `check_web_url` classifies as `Panel`.
pub(crate) fn is_panel_template(template: &str) -> bool {
    if template
        .as_bytes()
        .get(..7)
        .is_some_and(|b| b.eq_ignore_ascii_case(b"http://"))
    {
        let after_slashes = &template[7..];
        let auth_end = after_slashes
            .find(['/', '?', '#'])
            .unwrap_or(after_slashes.len());
        if after_slashes[..auth_end].contains(['{', '}']) {
            return false;
        }
    }
    let mut probe = String::with_capacity(template.len());
    let mut in_brace = false;
    for ch in template.chars() {
        match ch {
            '{' if !in_brace => {
                in_brace = true;
                probe.push('x');
            }
            '}' if in_brace => in_brace = false,
            _ if in_brace => {}
            _ => probe.push(ch),
        }
    }
    if in_brace {
        return false;
    }
    check_web_url(&probe).target == WebTargetKind::Panel
}

pub(crate) fn check_opens_in(opens_in: u32, link: &str, open_with: &str) -> Result<(), Error> {
    match opens_in {
        QUICKLINK_OPENS_IN_DEFAULT => Ok(()),
        QUICKLINK_OPENS_IN_FLASH => {
            if !open_with.is_empty() || !is_panel_template(link) {
                return Err(Error::InvalidArgument { what: "opens_in" });
            }
            Ok(())
        }
        _ => Err(Error::InvalidArgument { what: "opens_in" }),
    }
}

impl QuicklinksPlugin {
    /// Configured home directory used for `~/` path expansion, if non-empty.
    pub(crate) fn home_dir(&self) -> Option<&Path> {
        (!self.home_dir.as_os_str().is_empty()).then_some(self.home_dir.as_path())
    }

    /// No quicklinks; the next id is 1.
    #[must_use]
    pub fn new() -> Self {
        Self::with_features(QuicklinksFeatures::default(), None, None, PathBuf::new())
    }

    /// Creates the plugin with feature bits, optional apps/snippets handles, and home directory.
    #[must_use]
    pub fn with_features(
        features: QuicklinksFeatures,
        apps: Option<Arc<AppsPlugin>>,
        snippets: Option<Arc<SnippetsPlugin>>,
        home_dir: PathBuf,
    ) -> Self {
        Self {
            current: ArcSwap::from_pointee(QuicklinksView::build(Vec::new(), features.arguments)),
            ids: IdCounter::new(),
            apps,
            snippets,
            home_dir,
            features,
            sync_ids: std::sync::Mutex::new(HashMap::new()),
            sync_random: std::sync::OnceLock::new(),
        }
    }

    /// Attaches the core's random stream so newly added quicklinks receive a 128-bit `sync_id`.
    pub(crate) fn set_sync_random(&self, random: Arc<crate::devtools::random::RandomStream>) {
        let _ = self.sync_random.set(random);
    }

    pub(super) fn next_sync_id(&self) -> Option<String> {
        self.sync_random
            .get()
            .map(|r| crate::sync_engine::ids::next_record_id(r))
    }

    /// The rows loaded at start-up or after a backup restore.
    pub(crate) fn load(&self, rows: Vec<QuicklinkRow>, next_id: i64) {
        let mut sync_map = HashMap::new();
        let links = rows
            .into_iter()
            .map(|r| {
                if let Some(sid) = r.sync_id {
                    sync_map.insert(r.id, sid);
                }
                Quicklink {
                    id: r.id,
                    name: r.name,
                    url_template: r.url_template,
                    open_with: r.open_with,
                    tags: r.tags,
                    is_app_missing: false,
                    opens_in: r.opens_in,
                    prefer_existing_tab: r.prefer_existing_tab,
                }
            })
            .collect();
        self.current.store(Arc::new(QuicklinksView::build(
            links,
            self.features.arguments,
        )));
        *crate::sync::lock(&self.sync_ids) = sync_map;
        self.ids.store_loaded(next_id);
    }

    /// The current view; a write publishes a new one before it returns, so a caller that
    /// compares pointers sees every edit that has returned.
    pub(crate) fn snapshot(&self) -> Arc<QuicklinksView> {
        self.current.load_full()
    }

    /// Every quicklink in id order, with `is_app_missing` computed against the current apps view.
    #[must_use]
    pub fn list(&self) -> Vec<Quicklink> {
        let apps = self.apps.as_ref().map(|a| a.snapshot());
        self.current
            .load()
            .links()
            .map(|l| {
                let mut copy = l.clone();
                copy.is_app_missing = !copy.open_with.is_empty()
                    && apps
                        .as_ref()
                        .is_none_or(|v| v.launch_for(&copy.open_with).is_none());
                copy
            })
            .collect()
    }

    /// Returns the argument specifications of quicklink `id`, or `NotFound`.
    pub(crate) fn item_arguments(&self, id: i64) -> Result<Vec<ArgumentSpec>, Error> {
        let view = self.current.load();
        let entry = view
            .by_id(id)
            .ok_or(Error::NotFound { what: "quicklink" })?;
        Ok(entry.arguments.clone())
    }

    /// Renders quicklink `id` with `request` and `deps` (`flash_quicklink_render`).
    pub(crate) fn render(
        &self,
        id: i64,
        request: &SnippetRenderRequest<'_>,
        deps: &RenderDeps<'_>,
    ) -> Result<RenderedQuicklink, Error> {
        let view = self.current.load();
        let entry = view
            .by_id(id)
            .ok_or(Error::NotFound { what: "quicklink" })?;
        let kind = classify_link(&entry.link.url_template, self.features.text_records)?;
        let is_url = kind == QuicklinkLinkKind::Url;
        let rendered = render_link(&entry.link.url_template, request, deps, is_url)?;
        let final_link = if is_url {
            rendered
        } else {
            expand_home(&rendered, &self.home_dir)
        };
        check_link(&final_link).map_err(|_| Error::InvalidArgument {
            what: "rendered link",
        })?;
        let launch = self.resolve_launch(&entry.link.open_with);
        let opens_in = if self.features.web_panel
            && entry.link.opens_in == QUICKLINK_OPENS_IN_FLASH
            && entry.link.open_with.is_empty()
            && is_url
            && check_web_url(&final_link).target == WebTargetKind::Panel
        {
            QUICKLINK_OPENS_IN_FLASH
        } else {
            QUICKLINK_OPENS_IN_DEFAULT
        };
        let prefer_existing_tab =
            entry.link.prefer_existing_tab && is_url && opens_in != QUICKLINK_OPENS_IN_FLASH;
        Ok(RenderedQuicklink {
            link: final_link,
            launch,
            kind: kind.code(),
            opens_in,
            prefer_existing_tab,
        })
    }

    fn resolve_launch(&self, open_with: &str) -> String {
        if !self.features.text_records || open_with.is_empty() {
            return String::new();
        }
        self.apps
            .as_ref()
            .and_then(|a| a.snapshot().launch_for(open_with).map(str::to_owned))
            .unwrap_or_default()
    }

    /// Adds or updates a quicklink through [`QuicklinkInput`]; accepts paths, `open_with`, and tags.
    pub(crate) fn put<'k>(
        &self,
        input: QuicklinkInput<'_>,
        named: impl IntoIterator<Item = &'k str>,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<i64, Error> {
        let name = user_items::check_name(input.name, "quicklink name")?;
        check_link(input.link)?;
        check_open_with(input.open_with)?;
        check_opens_in(input.opens_in, input.link, input.open_with)?;
        let tags = normalize_tags(input.tags, "quicklink tags")?;
        if input.id == 0 {
            let mut next = self.ids.lock();
            let current = self.current.load_full();
            if current.entries.len() >= MAX_QUICKLINKS {
                return Err(Error::InvalidArgument {
                    what: "too many quicklinks",
                });
            }
            let id = (*next).max(user_items::id_floor(named, KEY_PREFIX, NO_ID_LEFT)?);
            let after = user_items::next_after(id, NO_ID_LEFT)?;
            let link = Quicklink {
                id,
                name: name.to_owned(),
                url_template: input.link.to_owned(),
                open_with: input.open_with.to_owned(),
                tags,
                is_app_missing: false,
                opens_in: input.opens_in,
                prefer_existing_tab: input.prefer_existing_tab,
            };
            let sync_id = self.next_sync_id();
            commit(vec![put_op_with_sync_id(&link, sync_id.clone())])?;
            let mut links: Vec<Quicklink> = current.links().cloned().collect();
            links.push(link);
            self.current.store(Arc::new(QuicklinksView::build(
                links,
                self.features.arguments,
            )));
            if let Some(sid) = sync_id {
                crate::sync::lock(&self.sync_ids).insert(id, sid);
            }
            *next = after;
            Ok(id)
        } else {
            let _next = self.ids.lock();
            let current = self.current.load_full();
            current
                .by_id(input.id)
                .ok_or(Error::NotFound { what: "quicklink" })?;
            let updated = Quicklink {
                id: input.id,
                name: name.to_owned(),
                url_template: input.link.to_owned(),
                open_with: input.open_with.to_owned(),
                tags,
                is_app_missing: false,
                opens_in: input.opens_in,
                prefer_existing_tab: input.prefer_existing_tab,
            };
            commit(vec![put_op(&updated)])?;
            let links = current
                .links()
                .map(|l| {
                    if l.id == input.id {
                        updated.clone()
                    } else {
                        l.clone()
                    }
                })
                .collect();
            self.current.store(Arc::new(QuicklinksView::build(
                links,
                self.features.arguments,
            )));
            Ok(input.id)
        }
    }

    /// Adds a quicklink and returns its id (legacy URL-only path).
    pub(crate) fn add<'k>(
        &self,
        name: &str,
        url_template: &str,
        named: impl IntoIterator<Item = &'k str>,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<i64, Error> {
        check_url(url_template)?;
        self.put(
            QuicklinkInput {
                id: 0,
                name,
                link: url_template,
                open_with: "",
                tags: "",
                opens_in: QUICKLINK_OPENS_IN_DEFAULT,
                prefer_existing_tab: false,
            },
            named,
            commit,
        )
    }

    /// Renames or retargets quicklink `id` (legacy URL-only path; keeps existing `open_with` and `tags`).
    pub(crate) fn update(
        &self,
        id: i64,
        name: &str,
        url_template: &str,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.update_checked(id, name, url_template, false, commit)
            .map(|_| ())
    }

    /// Like `update`, but leaves a link that opens with an app untouched and returns `false`: the
    /// update keeps that app, so a new target would be one the caller chose for it. The check runs
    /// under the same lock as the write, so the entry cannot gain an app in between.
    pub(crate) fn update_unless_opens_with_app(
        &self,
        id: i64,
        name: &str,
        url_template: &str,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<bool, Error> {
        self.update_checked(id, name, url_template, true, commit)
    }

    fn update_checked(
        &self,
        id: i64,
        name: &str,
        url_template: &str,
        refuse_app_links: bool,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<bool, Error> {
        let name = user_items::check_name(name, "quicklink name")?;
        check_url(url_template)?;
        let _next = self.ids.lock();
        let current = self.current.load_full();
        let existing = current
            .by_id(id)
            .ok_or(Error::NotFound { what: "quicklink" })?;
        if refuse_app_links && !existing.link.open_with.is_empty() {
            return Ok(false);
        }
        check_opens_in(
            existing.link.opens_in,
            url_template,
            &existing.link.open_with,
        )?;
        let updated = Quicklink {
            id,
            name: name.to_owned(),
            url_template: url_template.to_owned(),
            open_with: existing.link.open_with.clone(),
            tags: existing.link.tags.clone(),
            is_app_missing: false,
            opens_in: existing.link.opens_in,
            prefer_existing_tab: existing.link.prefer_existing_tab,
        };
        commit(vec![put_op(&updated)])?;
        let links = current
            .links()
            .map(|l| {
                if l.id == id {
                    updated.clone()
                } else {
                    l.clone()
                }
            })
            .collect();
        self.current.store(Arc::new(QuicklinksView::build(
            links,
            self.features.arguments,
        )));
        Ok(true)
    }

    /// Removes quicklink `id`. Ranking rows, aliases and hotkeys naming it stay as dead keys, and
    /// the id is never handed out again.
    pub(crate) fn remove(
        &self,
        id: i64,
        commit: impl FnOnce(Vec<WriteOp>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let _next = self.ids.lock();
        let current = self.current.load_full();
        current
            .by_id(id)
            .ok_or(Error::NotFound { what: "quicklink" })?;
        commit(vec![WriteOp::QuicklinkDelete { id }])?;
        let links = current.links().filter(|l| l.id != id).cloned().collect();
        self.current.store(Arc::new(QuicklinksView::build(
            links,
            self.features.arguments,
        )));
        crate::sync::lock(&self.sync_ids).remove(&id);
        Ok(())
    }

    /// Whether the web panel feature flag is enabled on this core.
    #[must_use]
    pub(crate) fn web_panel_enabled(&self) -> bool {
        self.features.web_panel
    }

    /// Whether `TEXT_RECORDS` allows drive-letter path quicklinks.
    pub(crate) fn text_records_enabled(&self) -> bool {
        self.features.text_records
    }

    /// Returns the action for activating `entry` with `arg` (also used by fallbacks).
    #[expect(
        clippy::too_many_arguments,
        reason = "shared activation helper called by quicklinks, fallbacks, and bangs"
    )]
    pub(crate) fn activate_entry(
        &self,
        entry_id: i64,
        url_template: &str,
        open_with: &str,
        opens_in: u32,
        prefer_existing_tab: bool,
        arg: &str,
        pick: Pick,
    ) -> Action {
        let kind = classify_link(url_template, self.features.text_records)
            .unwrap_or(QuicklinkLinkKind::Url);
        let needs_render = (prefer_existing_tab
            && kind == QuicklinkLinkKind::Url
            && opens_in != QUICKLINK_OPENS_IN_FLASH)
            || (self.features.arguments
                && has_extended_link_placeholder(url_template, |name| {
                    self.snippets
                        .as_ref()
                        .is_some_and(|s| s.snippet_text_by_name(name).is_some())
                }));
        if needs_render {
            let is_alt_panel = pick == Pick::Alternate
                && self.features.web_panel
                && open_with.is_empty()
                && is_panel_template(url_template);
            return Action::OpenQuicklink(if is_alt_panel {
                format!("{entry_id}:alt\n{arg}")
            } else {
                format!("{entry_id}\n{arg}")
            });
        }
        let target = expand_for_kind(url_template, arg, kind, &self.home_dir);
        let launch = self.resolve_launch(open_with);
        if !launch.is_empty() {
            return Action::OpenWith(format!("{launch}\n{target}"));
        }
        match kind {
            QuicklinkLinkKind::Url => {
                if self.features.web_panel && check_web_url(&target).target == WebTargetKind::Panel
                {
                    let primary_in_flash = opens_in == QUICKLINK_OPENS_IN_FLASH;
                    let use_flash = if pick == Pick::Alternate {
                        !primary_in_flash
                    } else {
                        primary_in_flash
                    };
                    if use_flash {
                        return Action::OpenWebPanel(target);
                    }
                }
                Action::OpenUrl(target)
            }
            QuicklinkLinkKind::Path => Action::OpenFile(target),
        }
    }
}

// Quicklinks are never suggested, so they have nothing to hide.
pub(crate) const ACTIONS: &[ActionSpec] = &[
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open Link",
        "Open Link",
    )),
    ActionSpec::PinToggle,
    ActionSpec::Fixed(RowAction::other(
        RowActionKind::EditQuicklink,
        None,
        "Edit\u{2026}",
    )),
];

const WEB_ACTIONS_BROWSER_FIRST: &[ActionSpec] = &[
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open in Browser",
        "Open in Browser",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Open in Flash",
        "Open in Flash",
    )),
    ActionSpec::PinToggle,
    ActionSpec::Fixed(RowAction::other(
        RowActionKind::EditQuicklink,
        None,
        "Edit\u{2026}",
    )),
];

const WEB_ACTIONS_FLASH_FIRST: &[ActionSpec] = &[
    ActionSpec::Fixed(RowAction::activate(
        Pick::Primary,
        ENTER,
        "Open in Flash",
        "Open in Flash",
    )),
    ActionSpec::Fixed(RowAction::activate(
        Pick::Alternate,
        PRIMARY_ENTER,
        "Open in Browser",
        "Open in Browser",
    )),
    ActionSpec::PinToggle,
    ActionSpec::Fixed(RowAction::other(
        RowActionKind::EditQuicklink,
        None,
        "Edit\u{2026}",
    )),
];

impl Plugin for QuicklinksPlugin {
    fn row_actions(&self, stable_id: &str, _place: RowPlace, out: &mut ActionsOut) {
        if self.features.web_panel {
            let view = self.current.load();
            if let Some(entry) = parse_id(stable_id).and_then(|id| view.by_id(id))
                && entry.link.open_with.is_empty()
                && is_panel_template(&entry.link.url_template)
            {
                if entry.link.opens_in == QUICKLINK_OPENS_IN_FLASH {
                    out.extend(WEB_ACTIONS_FLASH_FIRST);
                } else {
                    out.extend(WEB_ACTIONS_BROWSER_FIRST);
                }
                return;
            }
        }
        out.extend(ACTIONS);
    }

    fn shortcuts(&self, out: &mut Vec<Shortcut>) {
        shortcuts_of(ACTIONS, out);
        if self.features.web_panel {
            shortcuts_of(WEB_ACTIONS_BROWSER_FIRST, out);
        }
    }

    fn id(&self) -> u16 {
        PluginId::QUICKLINKS
    }

    fn name(&self) -> &'static str {
        "quicklinks"
    }

    fn source_title(&self) -> Option<&'static str> {
        Some("Quicklinks")
    }

    fn linkable(&self) -> bool {
        true
    }

    fn answers_in(&self, scope: Scope) -> bool {
        scope == Scope::Root || (self.features.text_records && scope == Scope::Quicklinks)
    }

    fn view(&self) -> Arc<dyn PluginView> {
        self.current.load_full()
    }

    fn view_in(
        &self,
        scope: Scope,
        _plugin: &str,
        _clip_kinds: u32,
        tag: &str,
        _query_no: u64,
    ) -> Arc<dyn PluginView> {
        if scope == Scope::Quicklinks {
            return Arc::new(ScopedQuicklinksView {
                inner: self.current.load_full(),
                tag: (!tag.is_empty()).then(|| tag.into()),
            });
        }
        self.current.load_full()
    }

    fn activate(&self, stable_id: &str, arg: &str, pick: Pick) -> Result<Action, Error> {
        if matches!(
            pick,
            Pick::PlainText
                | Pick::PasteRtf
                | Pick::PasteHtml
                | Pick::PasteHtmlSource
                | Pick::PastePaths
                | Pick::ImageText
        ) {
            return Err(Error::InvalidArgument { what: "pick" });
        }
        // Both Primary and Alternate open the link.
        let view = self.current.load();
        let entry = parse_id(stable_id)
            .and_then(|id| view.by_id(id))
            .ok_or(Error::NotFound { what: "quicklink" })?;
        Ok(self.activate_entry(
            entry.link.id,
            &entry.link.url_template,
            &entry.link.open_with,
            entry.link.opens_in,
            entry.link.prefer_existing_tab,
            arg,
            pick,
        ))
    }
}
