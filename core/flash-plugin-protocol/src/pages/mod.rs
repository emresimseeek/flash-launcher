//! View layouts, pushed pages, form fields, and address validation for plugin protocol 1.3.

mod validate;

use std::collections::BTreeMap;

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::limits::{ACTIONS_PER_ROW, ROWS_PER_REPLY};
use crate::rich_ui::{EmptyView, ListFilter, Pagination};
use crate::row::{Action, Lenient, Row};

pub use validate::{
    PageRefusal, valid_address, valid_file_name, valid_recipient_name, validate_page,
};

/// Submitted form values keyed by field id.
pub type FormValues = BTreeMap<String, Value>;

/// Aspect ratio of a grid cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub enum GridAspect {
    /// Square (1:1).
    #[default]
    #[serde(rename = "1")]
    Square,
    /// Landscape 3:2.
    #[serde(rename = "3/2")]
    ThreeTwo,
    /// Portrait 2:3.
    #[serde(rename = "2/3")]
    TwoThree,
    /// Landscape 4:3.
    #[serde(rename = "4/3")]
    FourThree,
    /// Portrait 3:4.
    #[serde(rename = "3/4")]
    ThreeFour,
    /// Widescreen 16:9.
    #[serde(rename = "16/9")]
    SixteenNine,
    /// Vertical 9:16.
    #[serde(rename = "9/16")]
    NineSixteen,
}

impl GridAspect {
    /// Numerator and denominator as `(width, height)`.
    #[must_use]
    pub const fn ratio(self) -> (u32, u32) {
        match self {
            GridAspect::Square => (1, 1),
            GridAspect::ThreeTwo => (3, 2),
            GridAspect::TwoThree => (2, 3),
            GridAspect::FourThree => (4, 3),
            GridAspect::ThreeFour => (3, 4),
            GridAspect::SixteenNine => (16, 9),
            GridAspect::NineSixteen => (9, 16),
        }
    }
}

/// How an image fits inside a grid cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum GridFit {
    /// Fit the whole image inside the cell without cropping.
    #[default]
    Contain,
    /// Fill the cell, cropping edges if needed.
    Fill,
}

/// Responsive launcher window preset a plugin or command may request.
///
/// Hosts size the window proportionally to the active display work area without manual resizing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum WindowPreset {
    /// Standard monitor-responsive launcher size.
    #[default]
    Default,
    /// Wider studio preset for visual editors, inspectors, and document tools.
    Studio,
    /// Largest browser preset for embedded web/mini-browser surfaces.
    Browser,
}

/// How a plugin scope or list page draws its grid cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum GridCellStyle {
    /// Image cells (default; uses `Row.image`).
    #[default]
    Image,
    /// Color swatch tiles (uses canonical `#RRGGBB` from `Row.color`).
    Swatch,
    /// Large typography glyph tiles (uses `Row.glyph`).
    Glyph,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if requires &T"
)]
fn is_default_cell_style(style: &GridCellStyle) -> bool {
    *style == GridCellStyle::Image
}

/// How a plugin scope or list page draws its rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Layout {
    /// Standard vertical list (with optional split-view detail pane).
    #[serde(rename_all = "camelCase")]
    List {
        /// When true, renders the selected row's `detail` markdown/metadata in a right split pane.
        #[serde(default, skip_serializing_if = "is_false")]
        split_view: bool,
    },
    /// Multi-column image, color swatch, or glyph grid.
    #[serde(rename_all = "camelCase")]
    Grid {
        /// Number of columns (1-12; default 5).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        columns: Option<u32>,
        /// Cell aspect ratio (default `"1"`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        aspect: Option<GridAspect>,
        /// Image fit mode (default `"contain"`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fit: Option<GridFit>,
        /// Cell presentation mode (`"image"`, `"swatch"`, or `"glyph"`).
        #[serde(default, skip_serializing_if = "is_default_cell_style")]
        cell_style: GridCellStyle,
    },
    /// Day-grouped agenda list.
    Agenda {
        /// Optional starting date `"YYYY-MM-DD"` to include empty days.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        /// Number of days from `from` (1-14; default 7).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        days: Option<u32>,
    },
    /// KPI metric dashboard with optional hero card and equal-width metric cards.
    #[serde(rename_all = "camelCase")]
    Dashboard {
        /// Number of equal-width card columns (2-6; default 3).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        columns: Option<u32>,
    },
}

impl Default for Layout {
    fn default() -> Self {
        Layout::List { split_view: false }
    }
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if requires &T"
)]
fn is_false(value: &bool) -> bool {
    !*value
}

/// One label/value entry at the top of a detail page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct MetadataEntry {
    /// Label (1-64 bytes).
    pub label: String,
    /// Display text (at most 1 KiB).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Optional clickable URL (`http`, `https`, or `mailto`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// One header entry at the top of a reading page (From, To, Date, Subject).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct HeaderEntry {
    /// Header label (1-64 bytes).
    pub label: String,
    /// Header value (at most 1 KiB).
    pub text: String,
}

/// One attachment listed on a reading page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AttachmentEntry {
    /// Display file name (1-255 bytes, no path separators or control characters).
    pub name: String,
    /// File reference in the plugin's files folder (or absolute path for a local plugin).
    pub path: String,
    /// Optional byte size for display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
}

/// One choice in a `choice` or `tags` form field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct FieldChoice {
    /// Wire value (1-128 bytes, unique within the field).
    pub value: String,
    /// Display label (1-128 bytes).
    pub title: String,
}

/// One email recipient token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct Recipient {
    /// Optional display name (at most 128 bytes, no control characters or line breaks).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// ASCII email address validated by [`valid_address`].
    pub address: String,
}

/// Reference to a user-picked attachment sent to a plugin during `submit`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AttachmentRef {
    /// Opaque reference (`"att:<n>"`) valid only while this submit is in flight.
    #[serde(rename = "ref")]
    pub reference: String,
    /// File's base name.
    pub name: String,
    /// Exact file size in bytes.
    pub size_bytes: u64,
}

/// One field of a form page, tagged by `kind`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Field {
    /// Single-line text input.
    #[serde(rename_all = "camelCase")]
    Text {
        /// Unique field id (`[A-Za-z0-9_.-]`, 1-64 bytes).
        id: String,
        /// Field label (1-128 bytes).
        title: String,
        /// Whether a non-empty value is required.
        #[serde(default)]
        required: bool,
        /// Optional help text under the field (at most 512 bytes).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        info: Option<String>,
        /// Placeholder text (at most 128 bytes).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
        /// Default text value.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<String>,
        /// Maximum characters (1-1024, default 256).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_chars: Option<u32>,
    },
    /// Multi-line text input.
    #[serde(rename_all = "camelCase")]
    TextArea {
        /// Unique field id.
        id: String,
        /// Field label.
        title: String,
        /// Whether a non-empty value is required.
        #[serde(default)]
        required: bool,
        /// Optional help text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        info: Option<String>,
        /// Placeholder text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
        /// Default text value.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<String>,
        /// Maximum characters (1-100000, default 10000).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_chars: Option<u32>,
    },
    /// Finite numeric input.
    #[serde(rename_all = "camelCase")]
    Number {
        /// Unique field id.
        id: String,
        /// Field label.
        title: String,
        /// Whether a number is required.
        #[serde(default)]
        required: bool,
        /// Optional help text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        info: Option<String>,
        /// Placeholder text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
        /// Default finite number.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<f64>,
    },
    /// Boolean toggle switch.
    #[serde(rename_all = "camelCase")]
    Toggle {
        /// Unique field id.
        id: String,
        /// Field label.
        title: String,
        /// Optional help text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        info: Option<String>,
        /// Optional inline label next to the checkbox/switch (at most 128 bytes).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        /// Default boolean value (default `false`).
        #[serde(default)]
        default: bool,
    },
    /// Single-choice selector.
    #[serde(rename_all = "camelCase")]
    Choice {
        /// Unique field id.
        id: String,
        /// Field label.
        title: String,
        /// Whether a choice is required.
        #[serde(default)]
        required: bool,
        /// Optional help text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        info: Option<String>,
        /// Available options (1-256).
        choices: Vec<FieldChoice>,
        /// Default selected choice value.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<String>,
    },
    /// Multi-choice tag selector.
    #[serde(rename_all = "camelCase")]
    Tags {
        /// Unique field id.
        id: String,
        /// Field label.
        title: String,
        /// Whether at least one tag is required.
        #[serde(default)]
        required: bool,
        /// Optional help text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        info: Option<String>,
        /// Available options (1-256).
        choices: Vec<FieldChoice>,
        /// Default selected values.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<Vec<String>>,
    },
    /// Date or date-time picker.
    #[serde(rename_all = "camelCase")]
    Date {
        /// Unique field id.
        id: String,
        /// Field label.
        title: String,
        /// Whether a date is required.
        #[serde(default)]
        required: bool,
        /// Optional help text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        info: Option<String>,
        /// Include time of day (default `false`).
        #[serde(default)]
        with_time: bool,
        /// Default `"YYYY-MM-DD"` or RFC 3339 instant.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<String>,
    },
    /// Email recipients token field.
    #[serde(rename_all = "camelCase")]
    Recipients {
        /// Unique field id.
        id: String,
        /// Field label.
        title: String,
        /// Whether at least one recipient is required.
        #[serde(default)]
        required: bool,
        /// Optional help text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        info: Option<String>,
        /// Default recipients.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<Vec<Recipient>>,
        /// Whether the plugin answers `suggest` requests for this field.
        #[serde(default)]
        suggest: bool,
        /// Maximum recipients (1-100, default 50).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_count: Option<u32>,
    },
    /// User-picked file attachments strip.
    #[serde(rename_all = "camelCase")]
    Attachments {
        /// Unique field id.
        id: String,
        /// Field label.
        title: String,
        /// Whether at least one file is required.
        #[serde(default)]
        required: bool,
        /// Optional help text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        info: Option<String>,
        /// Maximum number of attachments (1-10, default 10).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_count: Option<u32>,
        /// Maximum bytes per file / submit (1 to 25 MiB, default 25 MiB).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_bytes: Option<u64>,
    },
    /// Plain explanatory text block (no submitted value).
    #[serde(rename_all = "camelCase")]
    Description {
        /// Unique field id.
        id: String,
        /// Plain text (1-4096 bytes).
        text: String,
        /// Optional help text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        info: Option<String>,
    },
    /// Masked secret input (never logged or saved in form drafts).
    #[serde(rename_all = "camelCase")]
    Password {
        /// Unique field id.
        id: String,
        /// Field label.
        title: String,
        /// Whether a non-empty value is required.
        #[serde(default)]
        required: bool,
        /// Optional help text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        info: Option<String>,
        /// Optional placeholder.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
        /// Optional maximum characters (1-1024).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_chars: Option<u32>,
    },
    /// File or directory picker field (read-only `att:N` handles for Box plugins).
    #[serde(rename_all = "camelCase")]
    FilePicker {
        /// Unique field id.
        id: String,
        /// Field label.
        title: String,
        /// Whether at least one selection is required.
        #[serde(default)]
        required: bool,
        /// Optional help text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        info: Option<String>,
        /// Allow selecting multiple items (up to 10).
        #[serde(default)]
        allow_multiple: bool,
        /// Allow choosing directories (local plugins only).
        #[serde(default)]
        can_choose_directories: bool,
        /// Allow choosing files (default `true`).
        #[serde(default = "default_true")]
        can_choose_files: bool,
        /// Optional allowed file extensions (without leading dot, at most 16).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        extensions: Vec<String>,
    },
}

impl Field {
    /// The field's id.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Field::Text { id, .. }
            | Field::TextArea { id, .. }
            | Field::Number { id, .. }
            | Field::Toggle { id, .. }
            | Field::Choice { id, .. }
            | Field::Tags { id, .. }
            | Field::Date { id, .. }
            | Field::Recipients { id, .. }
            | Field::Attachments { id, .. }
            | Field::Description { id, .. }
            | Field::Password { id, .. }
            | Field::FilePicker { id, .. } => id,
        }
    }
}

/// A page pushed onto a plugin's page stack, tagged by `kind`.
#[expect(
    clippy::large_enum_variant,
    reason = "Page::List carries optional API 1.0 layout, multi-filter, backdrop, and progress metadata"
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Page {
    /// Static sub-list with optional layout and title filtering.
    #[serde(rename_all = "camelCase")]
    List {
        /// Page identifier echoed in `action` (1-128 bytes, no control chars).
        id: String,
        /// Optional page title (at most 256 bytes).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        /// Optional page-level actions (at most 8).
        #[serde(default, skip_serializing_if = "Lenient::is_empty")]
        #[cfg_attr(feature = "schema", schemars(with = "Vec<Action>"))]
        actions: Lenient<Action, ACTIONS_PER_ROW>,
        /// Static rows (at most 500).
        #[cfg_attr(feature = "schema", schemars(with = "Vec<Row>"))]
        rows: Lenient<Row, ROWS_PER_REPLY>,
        /// Optional layout (`list`, `grid`, or `agenda`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layout: Option<Layout>,
        /// Whether typed text filters the rows by title (default `true`).
        #[serde(default = "default_true")]
        filter: bool,
        /// When true, typing inside this list page sends live `query` RPCs (`view: id`).
        #[serde(default, skip_serializing_if = "is_false")]
        dynamic: bool,
        /// Optional header filter dropdown.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filter_options: Option<ListFilter>,
        /// Optional rich empty state.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        empty_view: Option<EmptyView>,
        /// Optional cursor pagination metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pagination: Option<Pagination>,
        /// Optional row id promoted to the top Hero header.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hero: Option<String>,
        /// Optional responsive window size preset (`default`, `studio`, or `browser`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window: Option<WindowPreset>,
        /// Optional multi-filter header groups (up to 4).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        filters: Vec<ListFilter>,
        /// Optional semantic backdrop token.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        backdrop: Option<crate::visuals::BackdropToken>,
        /// Optional block-level progress bar.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        progress: Option<crate::visuals::BlockProgress>,
        /// Requests multiline query input (up to 16 KiB).
        #[serde(default, skip_serializing_if = "is_false")]
        multiline: bool,
    },
    /// Markdown detail page with optional metadata pairs.
    #[serde(rename_all = "camelCase")]
    Detail {
        /// Page identifier.
        id: String,
        /// Optional page title.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        /// Optional page-level actions.
        #[serde(default, skip_serializing_if = "Lenient::is_empty")]
        #[cfg_attr(feature = "schema", schemars(with = "Vec<Action>"))]
        actions: Lenient<Action, ACTIONS_PER_ROW>,
        /// `CommonMark` document text.
        markdown: String,
        /// Optional metadata pairs (at most 32).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        metadata: Vec<MetadataEntry>,
        /// Optional responsive window size preset (`default`, `studio`, or `browser`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window: Option<WindowPreset>,
    },
    /// Read-only mail reading page compiled from HTML in the core.
    #[serde(rename_all = "camelCase")]
    Reading {
        /// Page identifier.
        id: String,
        /// Optional page title.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        /// Optional page-level actions.
        #[serde(default, skip_serializing_if = "Lenient::is_empty")]
        #[cfg_attr(feature = "schema", schemars(with = "Vec<Action>"))]
        actions: Lenient<Action, ACTIONS_PER_ROW>,
        /// Raw HTML body compiled into safe document runs.
        html: String,
        /// Optional message headers (From, To, Date, Subject; at most 32).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        headers: Vec<HeaderEntry>,
        /// Content-ID (`cid:`) image references (at most 64).
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        images: BTreeMap<String, String>,
        /// Optional attachments list (at most 32).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<AttachmentEntry>,
    },
    /// Interactive data-entry form.
    #[serde(rename_all = "camelCase")]
    Form {
        /// Page identifier echoed in `submit` and `suggest`.
        id: String,
        /// Optional page title.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        /// Optional page-level actions (reached via Actions menu).
        #[serde(default, skip_serializing_if = "Lenient::is_empty")]
        #[cfg_attr(feature = "schema", schemars(with = "Vec<Action>"))]
        actions: Lenient<Action, ACTIONS_PER_ROW>,
        /// Form fields (1-64).
        fields: Vec<Field>,
        /// Submit button title (default `"Submit"`, at most 64 bytes).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        submit_title: Option<String>,
    },
}

fn default_true() -> bool {
    true
}

impl Page {
    /// The page's identifier.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Page::List { id, .. }
            | Page::Detail { id, .. }
            | Page::Reading { id, .. }
            | Page::Form { id, .. } => id,
        }
    }

    /// The page's optional title.
    #[must_use]
    pub fn title(&self) -> Option<&str> {
        match self {
            Page::List { title, .. }
            | Page::Detail { title, .. }
            | Page::Reading { title, .. }
            | Page::Form { title, .. } => title.as_deref(),
        }
    }
}
