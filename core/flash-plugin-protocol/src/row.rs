//! Rows, actions and follow-ups, and how a reply becomes checked rows.
//!
//! A reply's `rows` and each row's `actions` are decoded one element at a time: a bad element drops
//! only itself, and elements past a cap are skipped without being decoded. Only a reply whose top
//! level has the wrong shape is a protocol error.

use std::collections::HashSet;
use std::path::Path;

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::value::RawValue;

pub use crate::lenient::{Lenient, LenientObject};

use crate::limits::{
    ACTIONS_PER_ROW, CLIP_TEXT_BYTES, PATH_BYTES, QUERY_TEXT_BYTES, QUERY_TEXT_MULTILINE_BYTES,
    ROW_ID_BYTES, ROWS_PER_REPLY, RUN_DATA_BYTES, RUN_ID_BYTES, TEXT_BYTES, URL_BYTES,
};
use crate::pages::{Layout, Page, WindowPreset, valid_file_name, validate_page};
use crate::rich_ui::{
    ActionMeta, CheckedRowMetric, EmptyView, ListFilter, Pagination, RowBadge, RowDetail,
    RowMetric, check_badges, check_empty_view, check_list_filter, check_list_filters,
    check_pagination, check_row_detail, check_row_metric, check_section, clean_action_meta,
    clean_glyph, clean_hex_color, clean_icon_name,
};
use crate::visuals::{
    BackdropToken, BlockProgress, CheckedRowVisual, RowCell, RowDisclosure, RowVisual,
    check_block_progress, check_row_cell, check_row_visual,
};

/// True when the raw JSON value is an object.
#[must_use]
pub fn is_object(raw: &RawValue) -> bool {
    raw.get().trim_start().starts_with('{')
}

/// One row of a reply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Row {
    /// 1-512 bytes, unique in the reply, no control character; the same in every reply for the
    /// same item.
    pub id: String,
    /// Not empty; cut at 4 KiB.
    pub title: String,
    /// Cut at 4 KiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// Shown at the right; cut at 4 KiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accessory: Option<String>,
    /// Optional image reference (files path, local absolute path, or declared-host https URL).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Optional agenda start (RFC 3339 date-time with offset/Z, or `"YYYY-MM-DD"` for all day).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    /// Optional agenda end in the same form as `start`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
    /// Marks a date-time `start` as an all-day entry on its local date.
    #[serde(default, skip_serializing_if = "is_false")]
    pub all_day: bool,
    /// Optional section heading grouping consecutive rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// Optional semantic token icon name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Optional semantic badge pills (at most 4).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub badges: Vec<RowBadge>,
    /// Optional split-view detail body rendered lazily on selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<RowDetail>,
    /// Optional KPI metric payload for dashboard cards or hero rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metric: Option<RowMetric>,
    /// Optional swatch hex colour (`#RGB` or `#RRGGBB`) for swatch grid cells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Optional large symbol/grapheme for glyph grid cells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glyph: Option<String>,
    /// Optional composable native visual primitive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visual: Option<RowVisual>,
    /// Optional explicit Bento dashboard grid cell placement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<RowCell>,
    /// Optional tree indentation level (0..=8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indent: Option<u8>,
    /// Optional tree disclosure state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disclosure: Option<RowDisclosure>,
    /// At most 20 are kept: Enter runs the first, the primary modifier with Enter the second.
    #[serde(default, skip_serializing_if = "Lenient::is_empty")]
    #[cfg_attr(feature = "schema", schemars(with = "Vec<Action>"))]
    pub actions: Lenient<Action, ACTIONS_PER_ROW>,
}

/// Where `openUrl` opens its address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum OpenUrlTarget {
    /// Open in the system's default browser (the default when omitted).
    #[default]
    Browser,
    /// Open inside Flash's web panel (falls back to browser when the app has not adopted it).
    Panel,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if requires &T"
)]
fn is_default_target(target: &OpenUrlTarget) -> bool {
    *target == OpenUrlTarget::Browser
}

/// What a row's action does, tagged by `kind`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Action {
    /// Opens an http, https or mailto URL of at most 8 KiB.
    OpenUrl {
        /// Cut at 4 KiB.
        title: String,
        /// Marks the action as one that destroys something.
        #[serde(default, skip_serializing_if = "is_false")]
        destructive: bool,
        /// The URL.
        url: String,
        /// Where the URL opens (`"browser"` by default, or `"panel"` for Flash's web panel).
        #[serde(default, skip_serializing_if = "is_default_target")]
        target: OpenUrlTarget,
        /// Optional rich UI metadata (`section`, `icon`, `shortcut`, `confirm`).
        #[serde(flatten)]
        meta: ActionMeta,
    },
    /// Opens an absolute path of at most 4096 bytes.
    OpenFile {
        /// Cut at 4 KiB.
        title: String,
        /// Marks the action as one that destroys something.
        #[serde(default, skip_serializing_if = "is_false")]
        destructive: bool,
        /// The path.
        path: String,
        /// Optional rich UI metadata.
        #[serde(flatten)]
        meta: ActionMeta,
    },
    /// Shows a path in Finder or File Explorer (absolute for local plugins, relative files path
    /// for box plugins).
    RevealFile {
        /// Cut at 4 KiB.
        title: String,
        /// Marks the action as one that destroys something.
        #[serde(default, skip_serializing_if = "is_false")]
        destructive: bool,
        /// The path.
        path: String,
        /// Optional rich UI metadata.
        #[serde(flatten)]
        meta: ActionMeta,
    },
    /// Copies an image file (PNG, GIF or JPEG) to the clipboard.
    CopyImage {
        /// Cut at 4 KiB.
        title: String,
        /// Marks the action as one that destroys something.
        #[serde(default, skip_serializing_if = "is_false")]
        destructive: bool,
        /// The path (absolute for local plugins, relative files path for box plugins).
        path: String,
        /// Optional rich UI metadata.
        #[serde(flatten)]
        meta: ActionMeta,
    },
    /// Copies a file reference to the clipboard.
    CopyFile {
        /// Cut at 4 KiB.
        title: String,
        /// Marks the action as one that destroys something.
        #[serde(default, skip_serializing_if = "is_false")]
        destructive: bool,
        /// The path (absolute for local plugins, relative files path for box plugins).
        path: String,
        /// Optional rich UI metadata.
        #[serde(flatten)]
        meta: ActionMeta,
    },
    /// Copies at most 256 KiB of text.
    CopyText {
        /// Cut at 4 KiB.
        title: String,
        /// Marks the action as one that destroys something.
        #[serde(default, skip_serializing_if = "is_false")]
        destructive: bool,
        /// The text.
        text: String,
        /// Optional rich UI metadata.
        #[serde(flatten)]
        meta: ActionMeta,
    },
    /// Pastes at most 256 KiB of text into the front app.
    PasteText {
        /// Cut at 4 KiB.
        title: String,
        /// Marks the action as one that destroys something.
        #[serde(default, skip_serializing_if = "is_false")]
        destructive: bool,
        /// The text.
        text: String,
        /// Optional rich UI metadata.
        #[serde(flatten)]
        meta: ActionMeta,
    },
    /// Replaces the search text in the plugin's scope (at most 1024 bytes) and searches it.
    SetQuery {
        /// Cut at 4 KiB.
        title: String,
        /// Marks the action as one that destroys something.
        #[serde(default, skip_serializing_if = "is_false")]
        destructive: bool,
        /// The text.
        text: String,
        /// Optional rich UI metadata.
        #[serde(flatten)]
        meta: ActionMeta,
    },
    /// Asks the plugin to perform it (`action`); the panel stays.
    Run {
        /// Cut at 4 KiB.
        title: String,
        /// Marks the action as one that destroys something.
        #[serde(default, skip_serializing_if = "is_false")]
        destructive: bool,
        /// 1-128 bytes, sent back in `action`.
        id: String,
        /// Any JSON of at most 4 KiB serialized, sent back in `action`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data: Option<Value>,
        /// Optional rich UI metadata.
        #[serde(flatten)]
        meta: ActionMeta,
    },
    /// Opens Flash's Settings window at this plugin's own page.
    OpenSettings {
        /// Cut at 4 KiB.
        title: String,
        /// Marks the action as one that destroys something.
        #[serde(default, skip_serializing_if = "is_false")]
        destructive: bool,
        /// Optional rich UI metadata.
        #[serde(flatten)]
        meta: ActionMeta,
    },
    /// Pushes a page onto the plugin's page stack; the panel stays open.
    Push {
        /// Cut at 4 KiB.
        title: String,
        /// Marks the action as one that destroys something.
        #[serde(default, skip_serializing_if = "is_false")]
        destructive: bool,
        /// The page to push.
        view: Box<Page>,
        /// Optional rich UI metadata.
        #[serde(flatten)]
        meta: ActionMeta,
    },
    /// Opens the system save dialog for a file and marks the saved copy as downloaded.
    SaveFile {
        /// Cut at 4 KiB.
        title: String,
        /// Marks the action as one that destroys something.
        #[serde(default, skip_serializing_if = "is_false")]
        destructive: bool,
        /// Source file reference (files path, or absolute path for a local plugin).
        path: String,
        /// Suggested file name (1-255 bytes, no path separators, control chars, or leading dot).
        name: String,
        /// Optional rich UI metadata.
        #[serde(flatten)]
        meta: ActionMeta,
    },
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_false(value: &bool) -> bool {
    !*value
}

impl Action {
    /// The action's title.
    #[must_use]
    pub fn title(&self) -> &str {
        match self {
            Action::OpenUrl { title, .. }
            | Action::OpenFile { title, .. }
            | Action::RevealFile { title, .. }
            | Action::CopyImage { title, .. }
            | Action::CopyFile { title, .. }
            | Action::CopyText { title, .. }
            | Action::PasteText { title, .. }
            | Action::SetQuery { title, .. }
            | Action::Run { title, .. }
            | Action::OpenSettings { title, .. }
            | Action::Push { title, .. }
            | Action::SaveFile { title, .. } => title,
        }
    }

    /// Whether the plugin marked it destructive.
    #[must_use]
    pub fn destructive(&self) -> bool {
        match self {
            Action::OpenUrl { destructive, .. }
            | Action::OpenFile { destructive, .. }
            | Action::RevealFile { destructive, .. }
            | Action::CopyImage { destructive, .. }
            | Action::CopyFile { destructive, .. }
            | Action::CopyText { destructive, .. }
            | Action::PasteText { destructive, .. }
            | Action::SetQuery { destructive, .. }
            | Action::Run { destructive, .. }
            | Action::OpenSettings { destructive, .. }
            | Action::Push { destructive, .. }
            | Action::SaveFile { destructive, .. } => *destructive,
        }
    }

    fn title_mut(&mut self) -> &mut String {
        match self {
            Action::OpenUrl { title, .. }
            | Action::OpenFile { title, .. }
            | Action::RevealFile { title, .. }
            | Action::CopyImage { title, .. }
            | Action::CopyFile { title, .. }
            | Action::CopyText { title, .. }
            | Action::PasteText { title, .. }
            | Action::SetQuery { title, .. }
            | Action::Run { title, .. }
            | Action::OpenSettings { title, .. }
            | Action::Push { title, .. }
            | Action::SaveFile { title, .. } => title,
        }
    }
    /// Optional rich UI presentation & confirmation metadata.
    #[must_use]
    pub fn meta(&self) -> &ActionMeta {
        match self {
            Action::OpenUrl { meta, .. }
            | Action::OpenFile { meta, .. }
            | Action::RevealFile { meta, .. }
            | Action::CopyImage { meta, .. }
            | Action::CopyFile { meta, .. }
            | Action::CopyText { meta, .. }
            | Action::PasteText { meta, .. }
            | Action::SetQuery { meta, .. }
            | Action::Run { meta, .. }
            | Action::OpenSettings { meta, .. }
            | Action::Push { meta, .. }
            | Action::SaveFile { meta, .. } => meta,
        }
    }

    fn meta_mut(&mut self) -> &mut ActionMeta {
        match self {
            Action::OpenUrl { meta, .. }
            | Action::OpenFile { meta, .. }
            | Action::RevealFile { meta, .. }
            | Action::CopyImage { meta, .. }
            | Action::CopyFile { meta, .. }
            | Action::CopyText { meta, .. }
            | Action::PasteText { meta, .. }
            | Action::SetQuery { meta, .. }
            | Action::Run { meta, .. }
            | Action::OpenSettings { meta, .. }
            | Action::Push { meta, .. }
            | Action::SaveFile { meta, .. } => meta,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FollowUp {
    /// As the action of the same kind.
    OpenUrl {
        /// The URL.
        url: String,
        /// Where the URL opens (`"browser"` by default, or `"panel"` for Flash's web panel).
        #[serde(default, skip_serializing_if = "is_default_target")]
        target: OpenUrlTarget,
    },
    /// As the action of the same kind.
    OpenFile {
        /// The path.
        path: String,
    },
    /// As the action of the same kind.
    RevealFile {
        /// The path.
        path: String,
    },
    /// As the action of the same kind.
    CopyImage {
        /// The path.
        path: String,
    },
    /// As the action of the same kind.
    CopyFile {
        /// The path.
        path: String,
    },
    /// As the action of the same kind.
    CopyText {
        /// The text.
        text: String,
    },
    /// As the action of the same kind.
    PasteText {
        /// The text.
        text: String,
    },
    /// As the action of the same kind.
    SetQuery {
        /// The text.
        text: String,
    },
    /// Opens Flash's Settings window at this plugin's own page.
    OpenSettings,
    /// Pushes a page onto the plugin's page stack.
    Push {
        /// The page to push.
        view: Box<Page>,
    },
    /// Replaces the top page on the stack, or pushes when the stack is empty.
    Replace {
        /// The replacement page.
        view: Box<Page>,
    },
    /// Closes the top page on the stack.
    Pop,
    /// Closes every page on the stack, returning to the scope's own rows.
    PopToRoot,
    /// Hides the launcher panel.
    Close,
}

/// The result of a query.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    /// At most 500 are kept, in this order.
    #[cfg_attr(feature = "schema", schemars(with = "Vec<Row>"))]
    pub rows: Lenient<Row, ROWS_PER_REPLY>,
    /// Optional view layout (`list`, `grid`, or `agenda`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
    /// Optional header filter dropdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<ListFilter>,
    /// Optional rich empty state shown when `rows` is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_view: Option<EmptyView>,
    /// Optional cursor pagination metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pagination: Option<Pagination>,
    /// Optional row id promoted to the top Hero header.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hero: Option<String>,
    /// Optional responsive window size preset (`default`, `studio`, or `browser`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowPreset>,
    /// Optional multi-filter header groups (up to 4).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<ListFilter>,
    /// Optional semantic backdrop token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop: Option<BackdropToken>,
    /// Optional block-level progress bar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<BlockProgress>,
    /// Requests multiline query input (up to 16 KiB).
    #[serde(default, skip_serializing_if = "is_false")]
    pub multiline: bool,
}

/// The result of an action.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct ActionResult {
    /// Performed only while the plugin's scope is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(with = "Option<FollowUp>"))]
    pub then: Option<LenientObject<FollowUp>>,
    /// Asks Flash to query the plugin's current text again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<bool>,
    /// Optional single-line status message shown after `then` is performed (at most 512 bytes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Optional brief floating HUD text shown even if the panel hides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hud: Option<String>,
}

/// A row that passed every check, with its texts cut.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckedRow {
    /// The row id.
    pub id: String,
    /// The title.
    pub title: String,
    /// The subtitle.
    pub subtitle: Option<String>,
    /// The accessory.
    pub accessory: Option<String>,
    /// Optional checked image reference.
    pub image: Option<String>,
    /// Optional agenda start string.
    pub start: Option<String>,
    /// Optional agenda end string.
    pub end: Option<String>,
    /// Whether this agenda entry is all day.
    pub all_day: bool,
    /// Optional section heading.
    pub section: Option<String>,
    /// Optional semantic token icon name.
    pub icon: Option<String>,
    /// Semantic badge pills (at most 4).
    pub badges: Vec<RowBadge>,
    /// Optional split-view detail payload.
    pub detail: Option<RowDetail>,
    /// Optional normalized dashboard/hero KPI metric.
    pub metric: Option<CheckedRowMetric>,
    /// Optional canonical `#RRGGBB` swatch colour.
    pub color: Option<String>,
    /// Optional grid glyph symbol.
    pub glyph: Option<String>,
    /// Optional validated and pre-computed native visual primitive.
    pub visual: Option<CheckedRowVisual>,
    /// Optional validated Bento dashboard cell placement.
    pub cell: Option<RowCell>,
    /// Tree indentation depth (`0..=8`).
    pub indent: u8,
    /// Tree disclosure state.
    pub disclosure: RowDisclosure,
    /// The actions that passed their checks, in order.
    pub actions: Vec<Action>,
}

/// A reply's rows after the checks, with what was dropped counted for the plugin's log.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rows {
    /// The kept rows, in the plugin's order.
    pub rows: Vec<CheckedRow>,
    /// Normalized layout for these rows.
    pub layout: Layout,
    /// Optional checked header filter dropdown.
    pub filter: Option<ListFilter>,
    /// Optional checked empty-view metadata.
    pub empty_view: Option<EmptyView>,
    /// Optional checked pagination metadata.
    pub pagination: Option<Pagination>,
    /// Optional checked hero row id present in `rows`.
    pub hero: Option<String>,
    /// Optional responsive window preset requested by this reply.
    pub window: Option<WindowPreset>,
    /// Optional checked multi-filter header groups.
    pub filters: Vec<ListFilter>,
    /// Optional semantic backdrop token.
    pub backdrop: Option<BackdropToken>,
    /// Optional block-level progress bar.
    pub progress: Option<BlockProgress>,
    /// True when the reply requests multiline query input.
    pub multiline: bool,
    /// Rows dropped for a check.
    pub dropped_rows: usize,
    /// Rows past the cap, never decoded.
    pub skipped_rows: usize,
    /// Actions dropped for a check or an unknown kind.
    pub dropped_actions: usize,
    /// Actions past the per-row cap, never decoded.
    pub skipped_actions: usize,
    /// The first decode error, for the plugin's log.
    pub first_error: Option<String>,
}

/// Cuts `text` to at most `max` bytes on a char boundary.
pub fn cut(text: &mut String, max: usize) {
    if text.len() > max {
        let end = floor_char_boundary(text, max);
        text.truncate(end);
    }
}

fn floor_char_boundary(text: &str, max: usize) -> usize {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// Cuts a query text on a char boundary to the most Flash sends: [`QUERY_TEXT_MULTILINE_BYTES`]
/// when the scope's current reply asked for multiline input, [`QUERY_TEXT_BYTES`] otherwise.
#[must_use]
pub fn cut_query_text(text: &str, multiline: bool) -> &str {
    let max = if multiline {
        QUERY_TEXT_MULTILINE_BYTES
    } else {
        QUERY_TEXT_BYTES
    };
    &text[..floor_char_boundary(text, max)]
}

pub(crate) fn url_ok(url: &str) -> bool {
    if url.len() > URL_BYTES {
        return false;
    }
    let Some((scheme, rest)) = url.split_once(':') else {
        return false;
    };
    let scheme_ok = ["http", "https", "mailto"]
        .iter()
        .any(|s| scheme.eq_ignore_ascii_case(s));
    scheme_ok && !rest.is_empty() && !url.chars().any(char::is_control)
}

pub(crate) fn path_ok(path: &str) -> bool {
    path.len() <= PATH_BYTES && !path.contains('\0') && Path::new(path).is_absolute()
}

pub(crate) fn box_path_ok(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= PATH_BYTES
        && !path.contains('\0')
        && !Path::new(path).is_absolute()
}

/// Whether `reference` has a valid image reference shape: files path, local absolute path,
/// or `https://` URL.
#[must_use]
pub fn image_ref_ok(reference: &str, is_box: bool) -> bool {
    if reference.is_empty()
        || reference.len() > URL_BYTES
        || reference.chars().any(char::is_control)
    {
        return false;
    }
    let bytes = reference.as_bytes();
    if bytes
        .get(..8)
        .is_some_and(|b| b.eq_ignore_ascii_case(b"https://"))
    {
        return reference.len() > 8;
    }
    if reference.contains("://")
        || bytes
            .get(..5)
            .is_some_and(|b| b.eq_ignore_ascii_case(b"data:") || b.eq_ignore_ascii_case(b"file:"))
    {
        return false;
    }
    if is_box {
        box_path_ok(reference)
    } else {
        path_ok(reference) || box_path_ok(reference)
    }
}

fn open_url_ok(url: &str, target: OpenUrlTarget, is_box: bool) -> Result<(), &'static str> {
    if !url_ok(url) {
        return Err("url");
    }
    if target == OpenUrlTarget::Panel && !crate::web_url::is_panel_url_for(url, is_box) {
        return Err("url");
    }
    Ok(())
}

/// Why an action or a follow-up fails its field checks.
fn kind_fields_ok(action: &Action, is_box: bool) -> Result<(), &'static str> {
    match action {
        Action::OpenUrl { url, target, .. } => open_url_ok(url, *target, is_box),
        Action::OpenFile { path, .. } => {
            if is_box {
                return Err("kind");
            }
            path_ok(path).then_some(()).ok_or("path")
        }
        Action::RevealFile { path, .. }
        | Action::CopyImage { path, .. }
        | Action::CopyFile { path, .. } => {
            let ok = if is_box {
                box_path_ok(path)
            } else {
                path_ok(path)
            };
            ok.then_some(()).ok_or("path")
        }
        Action::CopyText { text, .. } | Action::PasteText { text, .. } => {
            (text.len() <= CLIP_TEXT_BYTES).then_some(()).ok_or("text")
        }
        Action::SetQuery { text, .. } => {
            (text.len() <= QUERY_TEXT_BYTES).then_some(()).ok_or("text")
        }
        Action::Run { id, data, .. } => {
            if id.is_empty() || id.len() > RUN_ID_BYTES {
                return Err("id");
            }
            if let Some(data) = data
                && serde_json::to_string(data).map_or(true, |s| s.len() > RUN_DATA_BYTES)
            {
                return Err("data");
            }
            Ok(())
        }
        Action::OpenSettings { .. } => Ok(()),
        Action::Push { view, .. } => validate_page(view, 0).map_err(|r| r.code),
        Action::SaveFile { path, name, .. } => {
            if !valid_file_name(name, true) {
                return Err("name");
            }
            let ok = if is_box {
                box_path_ok(path)
            } else {
                path_ok(path) || box_path_ok(path)
            };
            ok.then_some(()).ok_or("path")
        }
    }
}

/// Checks one action for a local plugin and cuts its title; `None` means it is dropped.
#[must_use]
pub fn check_action(action: Action) -> Option<Action> {
    check_action_for(action, false)
}

/// Checks one action under local (`is_box = false`) or box (`is_box = true`) path and kind rules.
#[must_use]
pub fn check_action_for(mut action: Action, is_box: bool) -> Option<Action> {
    kind_fields_ok(&action, is_box).ok()?;
    cut(action.title_mut(), TEXT_BYTES);
    clean_action_meta(action.meta_mut());
    Some(action)
}

/// Checks a follow-up's fields for a local plugin; `Err` names the field that broke them.
pub fn check_follow_up(follow_up: &FollowUp) -> Result<(), &'static str> {
    check_follow_up_for(follow_up, false)
}

/// Checks a follow-up's fields under local or box path and kind rules.
pub fn check_follow_up_for(follow_up: &FollowUp, is_box: bool) -> Result<(), &'static str> {
    match follow_up {
        FollowUp::OpenUrl { url, target } => open_url_ok(url, *target, is_box),
        FollowUp::OpenFile { path } => {
            if is_box {
                return Err("kind");
            }
            path_ok(path).then_some(()).ok_or("path")
        }
        FollowUp::RevealFile { path }
        | FollowUp::CopyImage { path }
        | FollowUp::CopyFile { path } => {
            let ok = if is_box {
                box_path_ok(path)
            } else {
                path_ok(path)
            };
            ok.then_some(()).ok_or("path")
        }
        FollowUp::CopyText { text } | FollowUp::PasteText { text } => {
            (text.len() <= CLIP_TEXT_BYTES).then_some(()).ok_or("text")
        }
        FollowUp::SetQuery { text } => (text.len() <= QUERY_TEXT_BYTES).then_some(()).ok_or("text"),
        FollowUp::OpenSettings | FollowUp::Pop | FollowUp::PopToRoot | FollowUp::Close => Ok(()),
        FollowUp::Push { view } | FollowUp::Replace { view } => {
            validate_page(view, 0).map_err(|r| r.code)
        }
    }
}

/// Whether a row id can be kept: 1-512 bytes and no control character, so its item key is valid.
#[must_use]
pub fn row_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= ROW_ID_BYTES && !id.chars().any(char::is_control)
}

/// Turns a decoded reply into checked rows for a local plugin.
#[must_use]
pub fn check_rows(result: QueryResult) -> Rows {
    check_rows_for(result, false)
}

/// Turns a decoded reply into checked rows under local (`is_box = false`) or box (`is_box = true`)
/// action rules: drops bad rows (never cuts them), drops bad actions, cuts the display texts.
#[must_use]
pub fn check_rows_for(result: QueryResult, is_box: bool) -> Rows {
    let mut out = Rows {
        layout: result.layout.unwrap_or_default(),
        filter: check_list_filter(result.filter),
        empty_view: check_empty_view(result.empty_view),
        pagination: check_pagination(result.pagination),
        window: result.window,
        filters: check_list_filters(result.filters),
        backdrop: result.backdrop,
        progress: check_block_progress(result.progress),
        multiline: result.multiline,
        skipped_rows: result.rows.skipped,
        ..Rows::default()
    };
    let mut seen: HashSet<String> = HashSet::with_capacity(result.rows.items.len());
    for item in result.rows.items {
        let row = match item {
            Ok(row) => row,
            Err(error) => {
                out.dropped_rows += 1;
                out.first_error.get_or_insert(error);
                continue;
            }
        };
        if row.title.is_empty() || !row_id_ok(&row.id) || seen.contains(&row.id) {
            out.dropped_rows += 1;
            continue;
        }
        seen.insert(row.id.clone());
        let Row {
            id,
            mut title,
            mut subtitle,
            mut accessory,
            image,
            start,
            end,
            all_day,
            section,
            icon,
            badges,
            detail,
            metric,
            color,
            glyph,
            visual,
            cell,
            indent,
            disclosure,
            actions,
        } = row;
        cut(&mut title, TEXT_BYTES);
        if let Some(text) = subtitle.as_mut() {
            cut(text, TEXT_BYTES);
        }
        if let Some(text) = accessory.as_mut() {
            cut(text, TEXT_BYTES);
        }
        out.skipped_actions += actions.skipped;
        let mut kept = Vec::with_capacity(actions.items.len());
        for action in actions.items {
            match action.map(|a| check_action_for(a, is_box)) {
                Ok(Some(action)) => kept.push(action),
                Ok(None) => out.dropped_actions += 1,
                Err(error) => {
                    out.dropped_actions += 1;
                    out.first_error.get_or_insert(error);
                }
            }
        }
        out.rows.push(CheckedRow {
            id,
            title,
            subtitle,
            accessory,
            image: image.filter(|r| image_ref_ok(r, is_box)),
            start,
            end,
            all_day,
            section: check_section(section),
            icon: clean_icon_name(icon),
            badges: check_badges(badges),
            detail: check_row_detail(detail),
            metric: check_row_metric(metric),
            color: clean_hex_color(color),
            glyph: clean_glyph(glyph),
            visual: check_row_visual(visual, is_box),
            cell: check_row_cell(cell),
            indent: indent.unwrap_or(0).min(8),
            disclosure: disclosure.unwrap_or_default(),
            actions: kept,
        });
    }
    if let Some(hero_id) = result.hero.filter(|id| row_id_ok(id) && seen.contains(id)) {
        out.hero = Some(hero_id);
    }
    out
}
